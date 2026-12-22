use jiff::Timestamp;
use serde_json::{Value, json};

use super::protocol::Payload;
use crate::models::Book;

pub fn book(book: &Book) -> Payload {
    let mut authors = book.author_names();
    let author_sort = book
        .authors
        .iter()
        .find_map(|author| {
            let sort_name = author.author.sort_name.as_str();
            (!sort_name.is_empty()).then_some(sort_name)
        })
        .or_else(|| authors.first().copied())
        .unwrap_or_default();
    if authors.is_empty() {
        authors.push("Unknown");
    }
    let tags: Vec<&str> = book.tags.iter().map(|tag| tag.name.as_str()).collect();
    let languages: Vec<&str> = (!book.language.is_empty())
        .then_some(book.language.as_str())
        .into_iter()
        .collect();
    let uuid = if book.isbn.is_empty() {
        format!("reliure-{}", book.id)
    } else {
        book.isbn.clone()
    };
    let series = book
        .series
        .as_ref()
        .map_or("", |series| series.name.as_str());

    let mut data = Payload::from_iter([
        ("title".into(), json!(book.title)),
        ("authors".into(), json!(authors)),
        ("uuid".into(), json!(uuid)),
        ("tags".into(), json!(tags)),
        ("languages".into(), json!(languages)),
        ("comments".into(), json!(book.description)),
        ("publisher".into(), json!("")),
        ("series".into(), json!(series)),
        ("series_index".into(), json!(book.series_index)),
        ("title_sort".into(), json!(book.title_sort)),
        ("author_sort".into(), json!(author_sort)),
    ]);
    if book.updated_at != Timestamp::UNIX_EPOCH {
        let seconds =
            Timestamp::from_second(book.updated_at.as_second()).unwrap_or(book.updated_at);
        let date = seconds.to_string();
        data.insert(
            "last_modified".into(),
            Value::String(date.trim_end_matches('Z').to_owned() + "+00:00"),
        );
    }
    if !book.published_at.is_empty() {
        data.insert("pubdate".into(), json!(book.published_at));
    }
    data
}

pub fn file(lpath: &str) -> Payload {
    let basename = lpath.rsplit('/').next().unwrap_or(lpath);
    Payload::from_iter([
        ("title".into(), json!(basename)),
        ("authors".into(), json!(["Reliure"])),
        ("uuid".into(), json!("reliure-inventory")),
        ("tags".into(), json!(["Reliure"])),
        ("languages".into(), json!([])),
        ("comments".into(), json!("Reliure device inventory")),
    ])
}
