//! "Discover": free ebooks from Project Gutenberg and Standard Ebooks. Each catalogue is
//! downloaded once to the configuration folder, kept in memory already normalised and searched
//! there: instant and offline afterwards. An EPUB is downloaded to a temporary file for the
//! normal import to copy into the library.

mod gutenberg;
mod standard;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};

pub const PAGE_SIZE: usize = 36;
/// An EPUB bigger than this is refused: real ones are a few Mio.
pub const MAX_EPUB_BYTES: u64 = 100 << 20;
const USER_AGENT: &str = "Reliure/1.0";
const GUTENBERG_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
const STANDARD_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// One-time download of ~21 Mio on a slow link.
const CATALOG_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    All,
    Gutenberg,
    StandardEbooks,
}

/// Where a book comes from (never `All`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Origin {
    #[default]
    Gutenberg,
    StandardEbooks,
}

/// One catalogue entry, reduced to what the page and the import need.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Book {
    pub origin: Origin,
    /// The number for Gutenberg, the repository name for Standard Ebooks.
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub languages: Vec<String>,
    pub subjects: Vec<String>,
    pub cover_url: String,
    /// The addresses to try, in order.
    pub epub_urls: Vec<String>,
}

/// A book and its lower-cased search text, made once when the catalogue is read.
#[derive(Debug, Clone)]
struct Entry {
    book: Book,
    key: String,
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    pub source: Source,
    /// Words, all of which must be in the title or the authors.
    pub search: String,
    /// ISO 639-1 codes; empty means any.
    pub languages: Vec<String>,
    /// From 1.
    pub page: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Page {
    pub count: usize,
    pub page: usize,
    pub has_next: bool,
    pub has_prev: bool,
    pub books: Vec<Book>,
}

/// Where the catalogues come from; tests point them at a local server.
#[derive(Debug, Clone)]
pub struct Urls {
    pub gutenberg_catalog: String,
    pub gutenberg_site: String,
    pub github_repos: String,
    pub standard_site: String,
}

impl Default for Urls {
    fn default() -> Self {
        Urls {
            gutenberg_catalog: gutenberg::CATALOG_URL.into(),
            gutenberg_site: gutenberg::SITE_URL.into(),
            github_repos: standard::REPOS_URL.into(),
            standard_site: standard::SITE_URL.into(),
        }
    }
}

/// The two catalogues, loaded on first use.
pub struct Discover {
    dir: PathBuf,
    urls: Urls,
    agent: ureq::Agent,
    gutenberg: Mutex<Option<Arc<Vec<Entry>>>>,
    standard: Mutex<Option<Arc<Vec<Entry>>>>,
}

impl Discover {
    /// `dir` holds the cached catalogues (`<config>/discover/`).
    pub fn new(dir: PathBuf) -> Discover {
        Discover::with_urls(dir, Urls::default())
    }

    pub fn with_urls(dir: PathBuf, urls: Urls) -> Discover {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(CATALOG_TIMEOUT))
            .user_agent(USER_AGENT)
            .build()
            .into();
        Discover {
            dir,
            urls,
            agent,
            gutenberg: Mutex::new(None),
            standard: Mutex::new(None),
        }
    }

    /// Forgets the parsed catalogues (the files stay): they are read again on the next search.
    pub fn release(&self) {
        *lock(&self.gutenberg) = None;
        *lock(&self.standard) = None;
    }

    /// One page of results. With `Source::All` the page of each catalogue is shown, one after the
    /// other, and the counts add up. The first search may download a catalogue.
    pub fn search(&self, query: &Query) -> Result<Page> {
        let mut result = Page {
            page: query.page.max(1),
            ..Page::default()
        };
        let sources = [
            (Source::Gutenberg, Origin::Gutenberg),
            (Source::StandardEbooks, Origin::StandardEbooks),
        ];
        for (source, origin) in sources {
            if query.source != Source::All && query.source != source {
                continue;
            }
            let page = paginate(&self.entries(origin)?, query);
            result.count += page.count;
            result.has_next |= page.has_next;
            result.has_prev |= page.has_prev;
            result.books.extend(page.books);
        }
        Ok(result)
    }

    /// An entry by origin and id.
    pub fn book(&self, origin: Origin, id: &str) -> Result<Option<Book>> {
        Ok(self
            .entries(origin)?
            .iter()
            .find(|entry| entry.book.id == id)
            .map(|entry| entry.book.clone()))
    }

    /// Downloads the EPUB of `book` to a temporary file (deleted when dropped). Gutenberg tries
    /// its addresses in order. Refuses an empty file and one over [`MAX_EPUB_BYTES`].
    pub fn download(&self, book: &Book) -> Result<tempfile::NamedTempFile> {
        let mut last_error = anyhow::anyhow!("no EPUB address for {:?}", book.title);
        for url in &book.epub_urls {
            match self.download_one(url) {
                Ok(file) => return Ok(file),
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }

    fn download_one(&self, url: &str) -> Result<tempfile::NamedTempFile> {
        let mut response = self
            .agent
            .get(url)
            .call()
            .with_context(|| format!("GET {url}"))?;
        let mut reader = response
            .body_mut()
            .with_config()
            .limit(MAX_EPUB_BYTES)
            .reader();
        let mut file = tempfile::Builder::new()
            .prefix("reliure-discover-")
            .suffix(".epub")
            .tempfile()?;
        let written = std::io::copy(&mut reader, &mut file).context("downloading the EPUB")?;
        if written == 0 {
            bail!("empty download");
        }
        file.flush()?;
        Ok(file)
    }

    fn entries(&self, origin: Origin) -> Result<Arc<Vec<Entry>>> {
        let (slot, file, max_age) = match origin {
            Origin::Gutenberg => (&self.gutenberg, "pg_catalog.csv", GUTENBERG_MAX_AGE),
            Origin::StandardEbooks => (&self.standard, "standardebooks.json", STANDARD_MAX_AGE),
        };
        // Held while loading: a second search waits for the first instead of downloading again.
        let mut slot = lock(slot);
        if let Some(entries) = slot.as_ref() {
            return Ok(Arc::clone(entries));
        }
        let path = self.dir.join(file);
        if is_stale(&path, max_age)
            && let Err(error) = self.refresh(origin, &path)
        {
            if !path.exists() {
                return Err(error);
            }
            // An old catalogue beats none.
            log::warn!("catalogue not refreshed, using the old one: {error:#}");
        }
        let entries = Arc::new(match origin {
            Origin::Gutenberg => {
                gutenberg::parse(fs::File::open(&path)?, &self.urls.gutenberg_site)?
            }
            Origin::StandardEbooks => standard::parse(&fs::read(&path)?, &self.urls.standard_site)?,
        });
        *slot = Some(Arc::clone(&entries));
        Ok(entries)
    }

    /// Downloads to a temporary file in the same folder, then renames: an interrupted download
    /// never leaves a truncated catalogue that would be trusted for a month.
    fn refresh(&self, origin: Origin, path: &Path) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        match origin {
            Origin::Gutenberg => {
                let mut response = self.agent.get(&self.urls.gutenberg_catalog).call()?;
                let mut reader = response.body_mut().with_config().limit(200 << 20).reader();
                std::io::copy(&mut reader, &mut file).context("downloading the catalogue")?;
            }
            Origin::StandardEbooks => {
                let repos = self.fetch_repos()?;
                serde_json::to_writer(&mut file, &repos)?;
            }
        }
        file.flush()?;
        file.persist(path)?;
        Ok(())
    }

    fn fetch_repos(&self) -> Result<Vec<standard::Repo>> {
        let mut repos = Vec::new();
        for page in 1.. {
            let mut response = self
                .agent
                .get(&self.urls.github_repos)
                .header("Accept", "application/vnd.github+json")
                .query("per_page", standard::PAGE_SIZE.to_string())
                .query("type", "public")
                .query("sort", "full_name")
                .query("page", page.to_string())
                .call()
                .context("downloading the Standard Ebooks list")?;
            let body = response.body_mut().read_to_string()?;
            let batch: Vec<standard::Repo> = serde_json::from_str(&body)?;
            let full = batch.len() == standard::PAGE_SIZE;
            repos.extend(batch);
            if !full {
                break;
            }
        }
        Ok(repos)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_stale(path: &Path, max_age: Duration) -> bool {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_none_or(|age| age > max_age)
}

/// The entries matching `query`, cut to its page.
fn paginate(entries: &[Entry], query: &Query) -> Page {
    let tokens: Vec<String> = query
        .search
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let languages: Vec<String> = query
        .languages
        .iter()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect();
    let matching: Vec<&Entry> = entries
        .iter()
        .filter(|entry| tokens.iter().all(|token| entry.key.contains(token)))
        .filter(|entry| {
            languages.is_empty()
                || entry
                    .book
                    .languages
                    .iter()
                    .any(|l| languages.contains(&l.to_lowercase()))
        })
        .collect();
    let page = query.page.max(1);
    let start = ((page - 1) * PAGE_SIZE).min(matching.len());
    let end = (start + PAGE_SIZE).min(matching.len());
    Page {
        count: matching.len(),
        page,
        has_next: end < matching.len(),
        has_prev: page > 1,
        books: matching[start..end]
            .iter()
            .map(|e| e.book.clone())
            .collect(),
    }
}
