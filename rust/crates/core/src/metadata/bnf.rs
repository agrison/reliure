//! The Bibliothèque nationale de France (SRU, Dublin Core): the authority for French editions
//! (titles, publishers, language). It returns neither a cover nor an ISBN.

use anyhow::Result;
use quick_xml::Reader;
use quick_xml::events::Event;

use super::text::{digits_only, normalize_lang};
use super::{Candidate, Client, Query, Source};
use crate::content::extract::entity;

pub const DEFAULT_URL: &str = "https://catalogue.bnf.fr/api/SRU";

pub fn search(client: &Client, query: &Query) -> Result<Vec<Candidate>> {
    let cql = cql(query);
    if cql.is_empty() {
        return Ok(Vec::new());
    }
    let body = client.get_text(
        &client.bnf_url,
        &[
            ("version", "1.2"),
            ("operation", "searchRetrieve"),
            ("query", &cql),
            ("recordSchema", "dublincore"),
            ("maximumRecords", "10"),
        ],
    )?;
    Ok(records(&body)?
        .into_iter()
        .filter_map(|record| {
            let title = clean_title(record.first("title"));
            (!title.is_empty()).then(|| Candidate {
                source: Source::Bnf,
                source_id: ark(&record.values("identifier")),
                title,
                authors: creators(&record.values("creator")),
                publisher: clean_publisher(record.first("publisher")),
                published: year(record.first("date")),
                language: normalize_lang(record.first("language")),
                ..Candidate::default()
            })
        })
        .collect())
}

/// ISBN first, else the title (and the first author).
fn cql(query: &Query) -> String {
    let isbn = digits_only(&query.isbn);
    if isbn.len() >= 10 {
        return format!(r#"bib.isbn all "{isbn}""#);
    }
    let title = query.title.trim();
    if title.is_empty() {
        return String::new();
    }
    let escape = |text: &str| text.replace('"', " ");
    let mut clause = format!(r#"bib.title all "{}""#, escape(title));
    if !query.first_author().is_empty() {
        clause.push_str(&format!(
            r#" and bib.author all "{}""#,
            escape(query.first_author())
        ));
    }
    clause
}

/// The Dublin Core elements of one record, by local name (the namespaces are ignored).
#[derive(Default)]
struct Record(Vec<(String, String)>);

impl Record {
    fn values(&self, name: &str) -> Vec<&str> {
        self.0
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    fn first(&self, name: &str) -> &str {
        self.values(name).first().copied().unwrap_or("")
    }
}

fn records(xml: &str) -> Result<Vec<Record>> {
    const FIELDS: [&str; 6] = [
        "title",
        "creator",
        "publisher",
        "date",
        "language",
        "identifier",
    ];
    let mut reader = Reader::from_str(xml);
    let (mut records, mut current) = (Vec::new(), None::<Record>);
    let mut in_field = false;
    // Text comes in pieces (one per entity): they all go to the last value of the record.
    let append = |record: &mut Record, text: &str| {
        if let Some((_, value)) = record.0.last_mut() {
            value.push_str(text);
        }
    };
    loop {
        match reader.read_event()? {
            Event::Start(start) => {
                let name = start.local_name().as_ref().to_string();
                if name == "recordData" {
                    current = Some(Record::default());
                } else if let Some(record) = current.as_mut()
                    && FIELDS.contains(&name.as_str())
                {
                    record.0.push((name, String::new()));
                    in_field = true;
                }
            }
            Event::Text(text) if in_field => {
                if let Some(record) = current.as_mut() {
                    append(record, &text);
                }
            }
            Event::GeneralRef(name) if in_field => {
                if let Some(record) = current.as_mut() {
                    let name: &str = &name;
                    match entity(&format!("&{name};")) {
                        Some((c, _)) => append(record, &c.to_string()),
                        None => append(record, &format!("&{name};")),
                    }
                }
            }
            Event::End(end) => {
                if end.local_name().as_ref() == "recordData" {
                    records.extend(current.take());
                }
                in_field = false;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    for record in &mut records {
        for (_, value) in &mut record.0 {
            *value = value.trim().to_owned();
        }
    }
    Ok(records)
}

/// Drops the statement of responsibility: `L'assassin royal / Robin Hobb`.
fn clean_title(title: &str) -> String {
    title.split(" / ").next().unwrap_or("").trim().to_owned()
}

/// `Hobb, Robin (1952-....). Auteur du texte` → `Hobb, Robin`. The "Last, First" form is kept: the
/// dialog offers to flip it.
fn creators(creators: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for creator in creators {
        let name = clean_creator(creator);
        if !name.is_empty()
            && !out
                .iter()
                .any(|seen| seen.to_lowercase() == name.to_lowercase())
        {
            out.push(name);
        }
    }
    out
}

fn clean_creator(text: &str) -> String {
    let text = text.split('(').next().unwrap_or("");
    let text = text.split(". ").next().unwrap_or("");
    text.trim().trim_matches(['.', ',', ';', ' ']).to_owned()
}

/// Drops the place at the end: `J'ai lu (Paris)`.
fn clean_publisher(text: &str) -> String {
    text.rfind(" (")
        .map_or(text, |at| &text[..at])
        .trim()
        .to_owned()
}

/// The first four-digit year of a noisy date.
fn year(date: &str) -> String {
    let bytes = date.as_bytes();
    (0..bytes.len().saturating_sub(3))
        .find(|&at| bytes[at..at + 4].iter().all(u8::is_ascii_digit))
        .map_or_else(|| date.trim().to_owned(), |at| date[at..at + 4].to_owned())
}

/// The ark identifier when there is one, a stable key.
fn ark(identifiers: &[&str]) -> String {
    identifiers
        .iter()
        .find(|id| id.contains("ark:"))
        .or(identifiers.first())
        .map_or_else(String::new, |id| (*id).to_owned())
}
