//! Open Library: wide coverage, especially of editions and non-English titles. An ISBN uses the
//! edition-precise Books API (the cover and identifiers are those of the edition asked for);
//! a title uses the fuzzy search.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::Deserialize;

use super::text::{digits_only, normalize_lang};
use super::{Candidate, Client, Query, Source};

pub const DEFAULT_URL: &str = "https://openlibrary.org";
const MAX_SUBJECTS: usize = 8;

pub fn search(client: &Client, query: &Query) -> Result<Vec<Candidate>> {
    let base = client.openlibrary_url.trim_end_matches('/');
    let isbn = digits_only(&query.isbn);
    if isbn.len() >= 10 {
        return by_isbn(client, base, &isbn);
    }
    if !query.title.trim().is_empty() {
        return by_text(client, base, query);
    }
    Ok(Vec::new())
}

// ----- ISBN: /api/books?jscmd=data -----

#[derive(Deserialize, Default)]
#[serde(default)]
struct Edition {
    key: String,
    title: String,
    subtitle: String,
    authors: Vec<Named>,
    publishers: Vec<Named>,
    publish_date: String,
    cover: Cover,
    identifiers: Identifiers,
    subjects: Vec<Named>,
    number_of_pages: i64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Named {
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Cover {
    large: String,
    medium: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Identifiers {
    isbn_13: Vec<String>,
    isbn_10: Vec<String>,
}

fn by_isbn(client: &Client, base: &str, isbn: &str) -> Result<Vec<Candidate>> {
    let key = format!("ISBN:{isbn}");
    let body = client.get_text(
        &format!("{base}/api/books"),
        &[("bibkeys", &key), ("format", "json"), ("jscmd", "data")],
    )?;
    // Keyed by "ISBN:<isbn>"; at most one entry.
    let editions: BTreeMap<String, Edition> = serde_json::from_str(&body)?;
    Ok(editions
        .into_values()
        .filter(|edition| !edition.title.trim().is_empty())
        .map(|edition| {
            let names = |list: &[Named]| -> Vec<String> {
                list.iter()
                    .filter(|n| !n.name.is_empty())
                    .map(|n| n.name.clone())
                    .collect()
            };
            let isbn_found = edition
                .identifiers
                .isbn_13
                .first()
                .or(edition.identifiers.isbn_10.first())
                .cloned()
                .unwrap_or_else(|| isbn.to_owned());
            let cover = if edition.cover.large.is_empty() {
                edition.cover.medium.clone()
            } else {
                edition.cover.large.clone()
            };
            Candidate {
                source: Source::OpenLibrary,
                source_id: edition.key.clone(),
                title: edition.title.clone(),
                subtitle: edition.subtitle.clone(),
                authors: names(&edition.authors),
                publisher: edition
                    .publishers
                    .first()
                    .map_or_else(String::new, |p| p.name.clone()),
                published: edition.publish_date.clone(),
                isbn: isbn_found,
                cover_url: cover,
                tags: trim_subjects(names(&edition.subjects)),
                page_count: edition.number_of_pages,
                ..Candidate::default()
            }
        })
        .collect())
}

// ----- Text: /search.json -----

#[derive(Deserialize, Default)]
#[serde(default)]
struct SearchResponse {
    docs: Vec<Doc>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Doc {
    key: String,
    title: String,
    author_name: Vec<String>,
    first_publish_year: i64,
    isbn: Vec<String>,
    language: Vec<String>,
    cover_i: i64,
    publisher: Vec<String>,
    subject: Vec<String>,
}

fn by_text(client: &Client, base: &str, query: &Query) -> Result<Vec<Candidate>> {
    let mut params = vec![("title", query.title.trim())];
    if !query.first_author().is_empty() {
        params.push(("author", query.first_author()));
    }
    params.push(("limit", "10"));
    params.push((
        "fields",
        "key,title,author_name,first_publish_year,isbn,language,cover_i,publisher,subject",
    ));
    let body = client.get_text(&format!("{base}/search.json"), &params)?;
    let response: SearchResponse = serde_json::from_str(&body)?;
    Ok(response
        .docs
        .into_iter()
        .filter(|doc| !doc.title.trim().is_empty())
        .map(|doc| Candidate {
            source: Source::OpenLibrary,
            source_id: doc.key,
            title: doc.title,
            authors: doc.author_name,
            publisher: doc.publisher.into_iter().next().unwrap_or_default(),
            published: if doc.first_publish_year > 0 {
                doc.first_publish_year.to_string()
            } else {
                String::new()
            },
            language: doc
                .language
                .first()
                .map_or_else(String::new, |l| normalize_lang(l)),
            isbn: preferred_isbn(&doc.isbn),
            tags: trim_subjects(doc.subject),
            cover_url: if doc.cover_i > 0 {
                format!("https://covers.openlibrary.org/b/id/{}-L.jpg", doc.cover_i)
            } else {
                String::new()
            },
            ..Candidate::default()
        })
        .collect())
}

/// A 13-digit ISBN among the (often many) listed, else the first.
fn preferred_isbn(isbns: &[String]) -> String {
    isbns
        .iter()
        .find(|isbn| digits_only(isbn).len() == 13)
        .or(isbns.first())
        .cloned()
        .unwrap_or_default()
}

/// The subject list is often huge: keep a handful of usable tags.
fn trim_subjects(mut subjects: Vec<String>) -> Vec<String> {
    subjects.truncate(MAX_SUBJECTS);
    subjects
}
