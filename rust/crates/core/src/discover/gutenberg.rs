//! Project Gutenberg: the official catalogue CSV (tens of thousands of rows), downloaded once.
//! The cover and EPUB addresses follow a fixed naming, so no per-book request is needed.
//! (The Gutendex proxy was tried: far too slow.)

use std::io::Read;

use anyhow::{Context, Result};
use regex::Regex;
use std::sync::LazyLock;

use super::{Book, Entry, Origin};

pub const CATALOG_URL: &str = "https://www.gutenberg.org/cache/epub/feeds/pg_catalog.csv";
pub const SITE_URL: &str = "https://www.gutenberg.org";
const MAX_SUBJECTS: usize = 6;

/// The life dates after an author: `Verne, Jules, 1828-1905` → `, 1828-1905`.
static AUTHOR_DATES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r",\s*\d{3,4}[0-9?bcBC.\-\s]*$").expect("valid regex"));

/// The text books of the catalogue. A malformed row is skipped, not fatal.
pub fn parse(reader: impl Read, site: &str) -> Result<Vec<Entry>> {
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(reader);
    let header = csv
        .headers()
        .context("reading the catalogue header")?
        .clone();
    let column = |name: &str| header.iter().position(|h| h.trim() == name);
    let (id, kind, title, language, authors, subjects) = (
        column("Text#"),
        column("Type"),
        column("Title"),
        column("Language"),
        column("Authors"),
        column("Subjects"),
    );
    let mut entries = Vec::with_capacity(80_000);
    for record in csv.records().filter_map(Result::ok) {
        let get = |at: Option<usize>| at.and_then(|i| record.get(i)).unwrap_or("");
        if get(kind) != "Text" {
            continue;
        }
        let Ok(number) = get(id).trim().parse::<u32>() else {
            continue;
        };
        let title = get(title).trim();
        if title.is_empty() {
            continue;
        }
        let authors = clean_authors(get(authors));
        let mut subjects = split_list(get(subjects));
        subjects.truncate(MAX_SUBJECTS);
        let key = format!("{title} {}", authors.join(" ")).to_lowercase();
        entries.push(Entry {
            book: Book {
                origin: Origin::Gutenberg,
                id: number.to_string(),
                title: title.to_owned(),
                authors,
                languages: split_list(get(language)),
                subjects,
                cover_url: format!("{site}/cache/epub/{number}/pg{number}.cover.medium.jpg"),
                epub_urls: epub_urls(site, number),
            },
            key,
        });
    }
    entries.sort_by_key(|entry| entry.book.id.parse::<u32>().unwrap_or(0));
    Ok(entries)
}

/// The images build first, then the plain one.
fn epub_urls(site: &str, number: u32) -> Vec<String> {
    ["epub3.images", "epub.images", "epub.noimages"]
        .iter()
        .map(|variant| format!("{site}/ebooks/{number}.{variant}"))
        .collect()
}

pub fn clean_authors(raw: &str) -> Vec<String> {
    raw.split(';')
        .map(|author| AUTHOR_DATES.replace(author.trim(), "").trim().to_owned())
        .map(|author| author.trim_matches([',', ';', ' ']).to_owned())
        .filter(|author| !author.is_empty())
        .collect()
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authors_lose_their_life_dates() {
        for (raw, want) in [
            ("Verne, Jules, 1828-1905", vec!["Verne, Jules"]),
            ("Stendhal, 1783-1842", vec!["Stendhal"]),
            (
                "Dickens, Charles, 1812-1870; Leech, John, 1817-1864",
                vec!["Dickens, Charles", "Leech, John"],
            ),
            ("Anonymous", vec!["Anonymous"]),
        ] {
            assert_eq!(clean_authors(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn urls_follow_the_naming() {
        let urls = epub_urls("https://example.org", 796);
        assert_eq!(urls[0], "https://example.org/ebooks/796.epub3.images");
        assert_eq!(urls.len(), 3);
    }
}
