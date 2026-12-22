//! Mirrors KOReader's reading state into the library: from a folder of `.sdr` sidecars, or
//! from the connected reader. Reliure reads; it never writes anything back to KOReader.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::db::Db;
use crate::koreader::{self, Sidecar};
use crate::models::Book;
use crate::reading::{self, ReadingState};
use crate::snapshot::Library;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncResult {
    /// Sidecars read.
    pub scanned: usize,
    pub matched: usize,
    /// Sidecars of no book of the library (folder) or books without a sidecar (reader).
    pub unmatched: usize,
    /// Books whose local state the sync changed.
    pub updated: usize,
    pub with_progress: usize,
    pub annotations: usize,
    /// Sidecars that could not be parsed.
    pub unreadable: usize,
}

/// What the sidecars of one book say, grouped before the merge.
#[derive(Default)]
struct Gathered {
    state: ReadingState,
    annotations: Vec<reading::Annotation>,
}

impl Gathered {
    /// Several sidecars (an epub and a pdf) can belong to one book: most progress and pages,
    /// best status, latest date, last non-zero rating, every annotation.
    fn add(&mut self, sidecar: &Sidecar) {
        let state = &mut self.state;
        state.percent = state.percent.max(sidecar.percent_finished);
        state.pages = state.pages.max(sidecar.total_pages);
        state.status = reading::best_status(&state.status, &sidecar.status).to_owned();
        if sidecar.modified_at > state.last_read_at {
            state.last_read_at = sidecar.modified_at.clone();
        }
        if sidecar.rating > 0 {
            state.rating = sidecar.rating;
        }
        self.annotations
            .extend(sidecar.annotations.iter().map(|a| reading::Annotation {
                text: a.text.clone(),
                note: a.note.clone(),
                chapter: a.chapter.clone(),
                drawer: a.drawer.clone(),
                created_at: a.datetime.clone(),
                ..reading::Annotation::default()
            }));
    }
}

/// Reads every sidecar under `dir` and matches it to a book by title + first author, then by
/// file name, then by a unique title.
pub fn sync_folder(db: &Db, library: &Library, dir: &Path) -> Result<SyncResult> {
    if dir.as_os_str().is_empty() {
        bail!("no KOReader folder set");
    }
    let (sidecars, errors) = koreader::scan(dir);
    for error in &errors {
        log::warn!("koreader: sidecar parse failed: {error}");
    }
    let index = MatchIndex::new(&library.books);
    let mut result = SyncResult {
        scanned: sidecars.len(),
        unreadable: errors.len(),
        ..SyncResult::default()
    };
    let mut gathered: HashMap<i64, Gathered> = HashMap::new();
    for sidecar in &sidecars {
        match index.find(sidecar) {
            Some(id) => gathered.entry(id).or_default().add(sidecar),
            None => result.unmatched += 1,
        }
    }
    store(db, gathered, "", &mut result)?;
    log::info!(
        "koreader folder sync: scanned {} matched {} updated {} unmatched {}",
        result.scanned,
        result.matched,
        result.updated,
        result.unmatched
    );
    Ok(result)
}

/// For each sent book, asks `fetch` (the reader, by remote path) for its sidecar. The inventory
/// gives the book directly, so there is no guessing. Absent sidecar = never opened = counted
/// as unmatched, not as an error.
pub fn sync_device(
    db: &Db,
    entries: &[crate::device::Entry],
    device: &str,
    mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<SyncResult> {
    let mut result = SyncResult::default();
    let mut gathered: HashMap<i64, Gathered> = HashMap::new();
    for entry in entries {
        let mut data = None;
        for lpath in sidecar_lpaths(&entry.remote_path, &entry.format) {
            match fetch(&lpath) {
                Ok(Some(found)) => {
                    data = Some(found);
                    break;
                }
                Ok(None) => {}
                // A lost connection ends here; the inventory is still consistent.
                Err(error) => return Err(error),
            }
        }
        let Some(data) = data else {
            result.unmatched += 1;
            continue;
        };
        match koreader::parse(&data) {
            Ok(sidecar) => {
                result.scanned += 1;
                gathered.entry(entry.book_id).or_default().add(&sidecar);
            }
            Err(error) => {
                result.unreadable += 1;
                log::warn!(
                    "koreader: sidecar of book {} unreadable: {error:#}",
                    entry.book_id
                );
            }
        }
    }
    store(db, gathered, device, &mut result)?;
    Ok(result)
}

/// The paths where KOReader may keep the sidecar of a book sent to `remote_path`: its default
/// strips the extension (`Book.epub` → `Book.sdr/metadata.epub.lua`), older layouts keep it.
pub fn sidecar_lpaths(remote_path: &str, format: &str) -> Vec<String> {
    let path = remote_path.replace('\\', "/");
    let name_start = path.rfind('/').map_or(0, |at| at + 1);
    let extension_at = path[name_start..]
        .rfind('.')
        .map(|at| name_start + at)
        .unwrap_or(path.len());
    let mut format = format.trim_start_matches('.').to_lowercase();
    if format.is_empty() {
        format = path[extension_at..].trim_start_matches('.').to_lowercase();
    }
    let meta = format!("metadata.{format}.lua");
    vec![
        format!("{}.sdr/{meta}", &path[..extension_at]),
        format!("{path}.sdr/{meta}"),
    ]
}

/// Merges and writes everything in one transaction: all files are read before the first write.
/// An annotation list replaces the stored one only because the sidecar was read correctly: a
/// sidecar without annotation clears them, as they were deleted on the reader.
fn store(
    db: &Db,
    gathered: HashMap<i64, Gathered>,
    device: &str,
    result: &mut SyncResult,
) -> Result<()> {
    result.matched = gathered.len();
    let (updated, with_progress, annotations) = db.write(|tx| {
        let (mut updated, mut with_progress, mut annotations) = (0, 0, 0);
        for (book_id, mut found) in gathered {
            found.state.book_id = book_id;
            found.state.device = device.to_owned();
            let outcome = reading::merge_device_state(tx, &found.state)?;
            updated += usize::from(outcome.changed);
            with_progress +=
                usize::from(found.state.percent > 0.0 || !found.state.status.is_empty());
            reading::replace_annotations(tx, book_id, &found.annotations)?;
            annotations += found.annotations.len();
        }
        Ok((updated, with_progress, annotations))
    })?;
    result.updated = updated;
    result.with_progress = with_progress;
    result.annotations = annotations;
    Ok(())
}

/// How a sidecar finds its book.
struct MatchIndex {
    by_title_author: HashMap<String, i64>,
    by_title: HashMap<String, Vec<i64>>,
    by_file_name: HashMap<String, i64>,
}

impl MatchIndex {
    fn new(books: &[Book]) -> Self {
        let mut index = Self {
            by_title_author: HashMap::new(),
            by_title: HashMap::new(),
            by_file_name: HashMap::new(),
        };
        for book in books {
            let title = normalize(&book.title);
            if !title.is_empty() {
                let author = normalize(book.author_names().first().copied().unwrap_or_default());
                if !author.is_empty() {
                    index
                        .by_title_author
                        .entry(format!("{title}|{author}"))
                        .or_insert(book.id);
                }
                index.by_title.entry(title).or_default().push(book.id);
            }
            for file in &book.files {
                let name = PathBuf::from(&file.path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if !name.is_empty() {
                    index.by_file_name.insert(name, book.id);
                }
            }
        }
        index
    }

    fn find(&self, sidecar: &Sidecar) -> Option<i64> {
        let title = normalize(&sidecar.title);
        if !title.is_empty() {
            let author = normalize(sidecar.authors.first().map_or("", String::as_str));
            if !author.is_empty()
                && let Some(id) = self.by_title_author.get(&format!("{title}|{author}"))
            {
                return Some(*id);
            }
        }
        if !sidecar.doc_basename.is_empty()
            && let Some(id) = self.by_file_name.get(&sidecar.doc_basename.to_lowercase())
        {
            return Some(*id);
        }
        match self.by_title.get(&title).map(Vec::as_slice) {
            Some([only]) if !title.is_empty() => Some(*only),
            _ => None,
        }
    }
}

/// Lower case, single spaces: a tolerant comparison.
fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
