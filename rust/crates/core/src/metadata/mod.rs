//! Book metadata from online catalogues, to enrich an imported book: authors, description,
//! cover, series… Three free sources without a key (Google Books, Open Library, the BnF) are
//! asked in parallel; their answers are merged and ranked, and the user picks field by field.
//! Nothing here touches the library: the results are neutral [`Candidate`] values.

mod bnf;
mod google;
mod openlibrary;
mod text;

use std::collections::HashMap;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};

pub use text::{digits_only, normalize_lang, strip_html};

/// Time allowed to each source, and to a cover.
const TIMEOUT: Duration = Duration::from_secs(12);
/// Covers bigger than this are refused.
pub const MAX_COVER_BYTES: u64 = 12 << 20;
/// Names Reliure to the public APIs (Open Library asks for a descriptive one). Nothing about
/// the user or the library goes out in a request.
const USER_AGENT: &str = "Reliure/1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    GoogleBooks,
    OpenLibrary,
    Bnf,
}

impl Source {
    pub const ALL: [Source; 3] = [Self::GoogleBooks, Self::OpenLibrary, Self::Bnf];

    pub fn name(self) -> &'static str {
        match self {
            Self::GoogleBooks => "googlebooks",
            Self::OpenLibrary => "openlibrary",
            Self::Bnf => "bnf",
        }
    }
}

/// The book to look up. Everything is optional; an ISBN is the most precise, then title and
/// first author.
#[derive(Debug, Clone, Default)]
pub struct Query {
    pub title: String,
    pub authors: Vec<String>,
    pub isbn: String,
    /// The language wanted (`fr`): ranking only.
    pub language: String,
}

impl Query {
    fn first_author(&self) -> &str {
        self.authors.first().map_or("", |author| author.trim())
    }
}

/// One edition returned by a source. A source fills what it has.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Candidate {
    pub source: Source,
    /// The source's own id.
    pub source_id: String,
    pub title: String,
    pub subtitle: String,
    pub authors: Vec<String>,
    pub publisher: String,
    /// Free text, ISO 8601 when known.
    pub published: String,
    pub description: String,
    /// ISO 639-1 when it could be worked out.
    pub language: String,
    /// The ISBN-13 when there is one.
    pub isbn: String,
    pub series: String,
    pub series_index: Option<f64>,
    pub tags: Vec<String>,
    pub cover_url: String,
    pub page_count: i64,
}

/// What a search found, and which sources could not answer.
#[derive(Debug, Default)]
pub struct Found {
    pub candidates: Vec<Candidate>,
    /// `(source, error)` of the sources that failed while others answered.
    pub failed: Vec<(Source, String)>,
}

/// An HTTP agent and the address of each source; tests point them at a local server.
pub struct Client {
    agent: ureq::Agent,
    pub google_url: String,
    pub openlibrary_url: String,
    pub bnf_url: String,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .user_agent(USER_AGENT)
            .build()
            .into();
        Self {
            agent,
            google_url: google::DEFAULT_URL.into(),
            openlibrary_url: openlibrary::DEFAULT_URL.into(),
            bnf_url: bnf::DEFAULT_URL.into(),
        }
    }

    /// Asks the three sources at once, merges the editions they agree on and ranks them. An error
    /// only when **every** source failed: partial answers are better than none.
    pub fn search(&self, query: &Query) -> Result<Found> {
        let answers: Vec<(Source, Result<Vec<Candidate>>)> = thread::scope(|scope| {
            let handles: Vec<_> = Source::ALL
                .into_iter()
                .map(|source| {
                    (
                        source,
                        scope.spawn(move || match source {
                            Source::GoogleBooks => google::search(self, query),
                            Source::OpenLibrary => openlibrary::search(self, query),
                            Source::Bnf => bnf::search(self, query),
                        }),
                    )
                })
                .collect();
            handles
                .into_iter()
                .map(|(source, handle)| {
                    let answer = handle
                        .join()
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("the source panicked")));
                    (source, answer)
                })
                .collect()
        });
        let mut found = Found::default();
        let mut all = Vec::new();
        let mut last_error = String::new();
        for (source, answer) in answers {
            match answer {
                Ok(mut candidates) => all.append(&mut candidates),
                Err(error) => {
                    last_error = format!("{error:#}");
                    found.failed.push((source, last_error.clone()));
                }
            }
        }
        if found.failed.len() == Source::ALL.len() {
            bail!("all metadata sources failed: {last_error}");
        }
        found.candidates = merge(all);
        rank(&mut found.candidates, &normalize_lang(&query.language));
        Ok(found)
    }

    /// Downloads a cover, refusing more than [`MAX_COVER_BYTES`].
    pub fn fetch_image(&self, url: &str) -> Result<Vec<u8>> {
        if url.is_empty() {
            bail!("empty image url");
        }
        let mut response = self.agent.get(url).call().context("fetching the cover")?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_COVER_BYTES)
            .read_to_vec()
            .context("reading the cover")
    }

    /// GET a text body; an error status is an error.
    fn get_text(&self, url: &str, query: &[(&str, &str)]) -> Result<String> {
        let mut request = self.agent.get(url);
        for (key, value) in query {
            request = request.query(key, value);
        }
        let mut response = request.call()?;
        Ok(response.body_mut().read_to_string()?)
    }
}

/// Removes the editions two sources both returned (same ISBN-13, or same title + first author +
/// language): the first is kept and gets the fields it lacks from the others.
fn merge(all: Vec<Candidate>) -> Vec<Candidate> {
    let mut merged: Vec<Candidate> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for candidate in all {
        let Some(key) = dedup_key(&candidate) else {
            merged.push(candidate);
            continue;
        };
        match index.get(&key) {
            Some(&at) => fill_missing(&mut merged[at], candidate),
            None => {
                index.insert(key, merged.len());
                merged.push(candidate);
            }
        }
    }
    merged
}

fn dedup_key(candidate: &Candidate) -> Option<String> {
    let isbn = digits_only(&candidate.isbn);
    if isbn.len() == 13 {
        return Some(format!("isbn:{isbn}"));
    }
    let title = candidate.title.trim().to_lowercase();
    if title.is_empty() {
        return None;
    }
    let author = candidate
        .authors
        .first()
        .map_or(String::new(), |a| a.trim().to_lowercase());
    Some(format!(
        "ta:{title}|{author}|{}",
        normalize_lang(&candidate.language)
    ))
}

fn fill_missing(into: &mut Candidate, other: Candidate) {
    fn text(into: &mut String, other: String) {
        if into.is_empty() {
            *into = other;
        }
    }
    text(&mut into.subtitle, other.subtitle);
    text(&mut into.publisher, other.publisher);
    text(&mut into.published, other.published);
    text(&mut into.description, other.description);
    text(&mut into.language, other.language);
    text(&mut into.isbn, other.isbn);
    text(&mut into.cover_url, other.cover_url);
    if into.authors.is_empty() {
        into.authors = other.authors;
    }
    if into.series.is_empty() {
        into.series = other.series;
        into.series_index = other.series_index;
    }
    if into.tags.is_empty() {
        into.tags = other.tags;
    }
    if into.page_count == 0 {
        into.page_count = other.page_count;
    }
}

/// The wanted language first, then the richer entries. A **stable** sort: the order of the
/// sources breaks ties.
fn rank(candidates: &mut [Candidate], preferred: &str) {
    candidates.sort_by_key(|candidate| std::cmp::Reverse(score(candidate, preferred)));
}

fn score(candidate: &Candidate, preferred: &str) -> u32 {
    let mut score = 0;
    if !preferred.is_empty() && normalize_lang(&candidate.language) == preferred {
        score += 100;
    }
    if !candidate.cover_url.is_empty() {
        score += 20;
    }
    if !candidate.description.is_empty() {
        score += 15;
    }
    if !candidate.isbn.is_empty() {
        score += 8;
    }
    if !candidate.series.is_empty() {
        score += 5;
    }
    if !candidate.tags.is_empty() {
        score += 3;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(title: &str, language: &str, isbn: &str) -> Candidate {
        Candidate {
            title: title.into(),
            language: language.into(),
            isbn: isbn.into(),
            ..Candidate::default()
        }
    }

    #[test]
    fn editions_of_two_sources_are_merged_and_the_language_wanted_comes_first() {
        let mut a = candidate("Le livre", "fr", "9782857046783");
        a.description = "desc".into();
        let mut b = candidate("Le livre", "fr", "978-2-85704-678-3");
        b.cover_url = "u".into();
        let english = candidate("The Book", "en", "9780553573404");
        let mut merged = merge(vec![english, a, b]);
        assert_eq!(merged.len(), 2);
        rank(&mut merged, "fr");
        assert_eq!(merged[0].language, "fr");
        assert_eq!(
            (merged[0].description.as_str(), merged[0].cover_url.as_str()),
            ("desc", "u")
        );
    }

    #[test]
    fn without_isbn_the_title_author_and_language_make_the_key() {
        let mut a = candidate("Dune", "fr", "");
        a.authors = vec!["Frank Herbert".into()];
        let mut b = a.clone();
        b.title = " dune ".into();
        b.publisher = "Pocket".into();
        let merged = merge(vec![a, b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].publisher, "Pocket");
        assert!(dedup_key(&Candidate::default()).is_none());
    }

    #[test]
    fn ranking_is_stable() {
        let mut list = vec![
            candidate("a", "", ""),
            candidate("b", "", ""),
            candidate("c", "", ""),
        ];
        rank(&mut list, "fr");
        let titles: Vec<&str> = list.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["a", "b", "c"]);
    }
}
