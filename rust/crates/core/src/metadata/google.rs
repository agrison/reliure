//! Google Books: the richest single source (descriptions, categories, covers, language).

use anyhow::Result;
use serde::Deserialize;

use super::text::{digits_only, normalize_lang, strip_html};
use super::{Candidate, Client, Query, Source};

pub const DEFAULT_URL: &str = "https://www.googleapis.com/books/v1/volumes";
const MAX_RESULTS: &str = "10";

#[derive(Deserialize, Default)]
#[serde(default)]
struct Volumes {
    items: Vec<Item>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Item {
    id: String,
    #[serde(rename = "volumeInfo")]
    info: Info,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Info {
    title: String,
    subtitle: String,
    authors: Vec<String>,
    publisher: String,
    published_date: String,
    description: String,
    language: String,
    page_count: i64,
    categories: Vec<String>,
    industry_identifiers: Vec<Identifier>,
    image_links: ImageLinks,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Identifier {
    #[serde(rename = "type")]
    kind: String,
    identifier: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ImageLinks {
    thumbnail: String,
    small_thumbnail: String,
}

pub fn search(client: &Client, query: &Query) -> Result<Vec<Candidate>> {
    let expression = expression(query);
    if expression.is_empty() {
        return Ok(Vec::new());
    }
    let body = client.get_text(
        &client.google_url,
        &[
            ("q", &expression),
            ("printType", "books"),
            ("maxResults", MAX_RESULTS),
        ],
    )?;
    let volumes: Volumes = serde_json::from_str(&body)?;
    Ok(volumes
        .items
        .into_iter()
        .filter(|item| !item.info.title.trim().is_empty())
        .map(|item| {
            let info = item.info;
            Candidate {
                source: Source::GoogleBooks,
                source_id: item.id,
                title: info.title,
                subtitle: info.subtitle,
                authors: info.authors,
                publisher: info.publisher,
                published: info.published_date,
                description: strip_html(&info.description),
                language: normalize_lang(&info.language),
                tags: info.categories,
                page_count: info.page_count,
                isbn: isbn(&info.industry_identifiers),
                cover_url: cover(&info.image_links),
                ..Candidate::default()
            }
        })
        .collect())
}

/// ISBN first, else `intitle:` and the first author as `inauthor:`.
fn expression(query: &Query) -> String {
    let isbn = digits_only(&query.isbn);
    if isbn.len() >= 10 {
        return format!("isbn:{isbn}");
    }
    let mut parts = Vec::new();
    if !query.title.trim().is_empty() {
        parts.push(format!("intitle:{}", query.title.trim()));
    }
    if !query.first_author().is_empty() {
        parts.push(format!("inauthor:{}", query.first_author()));
    }
    parts.join(" ")
}

/// The ISBN-13 among the identifiers, else the ISBN-10.
fn isbn(identifiers: &[Identifier]) -> String {
    let find = |kind: &str| identifiers.iter().find(|id| id.kind == kind);
    find("ISBN_13")
        .or_else(|| find("ISBN_10"))
        .map_or_else(String::new, |id| id.identifier.clone())
}

/// https, and without the page curl so the thumbnail is a clean cover.
fn cover(links: &ImageLinks) -> String {
    let url = if links.thumbnail.is_empty() {
        &links.small_thumbnail
    } else {
        &links.thumbnail
    };
    url.replacen("http://", "https://", 1)
        .replacen("&edge=curl", "", 1)
}
