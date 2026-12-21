//! Helpers shared by the integration tests of `reliure-core`.
#![allow(dead_code)]

pub mod epub;

use reliure_core::db::Db;
use reliure_core::models::{Author, Book, BookFile, Contribution, Series, Tag};

pub fn db() -> Db {
    Db::open_in_memory().unwrap()
}

pub fn contribution(name: &str, role: &str, position: i64) -> Contribution {
    Contribution {
        author: Author {
            name: name.into(),
            ..Author::default()
        },
        role: role.into(),
        position,
    }
}

pub fn tag(name: &str) -> Tag {
    Tag {
        name: name.into(),
        ..Tag::default()
    }
}

pub fn series(name: &str) -> Series {
    Series {
        name: name.into(),
        ..Series::default()
    }
}

/// A book with a series, two contributors, two tags and a file.
pub fn sample_book() -> Book {
    Book {
        title: "La Main gauche de la nuit".into(),
        title_sort: "Main gauche de la nuit, La".into(),
        language: "fr".into(),
        description: "Roman de science-fiction.".into(),
        series: Some(series("Cycle de l'Ekumen")),
        series_index: Some(4.0),
        authors: vec![
            contribution("Ursula K. Le Guin", "aut", 0),
            contribution("Jean Bailhache", "trl", 1),
        ],
        tags: vec![tag("science-fiction"), tag("classique")],
        files: vec![BookFile {
            path: "/lib/LeGuin/MainGauche.epub".into(),
            format: "epub".into(),
            size: 1234,
            sha256: "abc".into(),
            ..BookFile::default()
        }],
        ..Book::default()
    }
}

pub fn titled(title: &str) -> Book {
    Book {
        title: title.into(),
        ..Book::default()
    }
}

pub fn authored(title: &str, author: &str) -> Book {
    Book {
        authors: vec![contribution(author, "", 0)],
        ..titled(title)
    }
}

pub fn count(db: &Db, table: &str) -> i64 {
    db.read(|conn| Ok(conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?))
        .unwrap()
}

/// Titles of the books `ids`, in order.
pub fn titles_of(library: &reliure_core::snapshot::Library, ids: &[i64]) -> Vec<String> {
    ids.iter()
        .map(|id| library.book(*id).unwrap().title.clone())
        .collect()
}

pub fn load_library(db: &Db) -> reliure_core::snapshot::Library {
    db.read(reliure_core::snapshot::Library::load).unwrap()
}

/// Creates `book` and returns its id.
pub fn add(db: &Db, book: &Book) -> i64 {
    db.write(|tx| reliure_core::books::create(tx, book))
        .unwrap()
}
