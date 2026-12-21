//! Port of the search tests of `core_test.go`, plus hostile input.

mod common;

use common::*;
use reliure_core::models::Book;
use reliure_core::search::{Scope, fts_query, search};
use reliure_core::{books, db::Db};

fn titles(db: &Db, text: &str, scope: Scope) -> Vec<String> {
    db.read(|conn| {
        let ids = search(conn, text, scope, 0)?;
        Ok(ids
            .into_iter()
            .map(|id| books::load(conn, id).unwrap().unwrap().title)
            .collect())
    })
    .unwrap()
}

fn library() -> Db {
    let db = db();
    db.write(|tx| {
        books::create(tx, &sample_book())?;
        books::create(tx, &authored("Fondation", "Isaac Asimov"))?;
        books::create(tx, &titled("Orphelin"))?;
        Ok(())
    })
    .unwrap();
    db
}

#[test]
fn search_covers_title_author_series_tag_and_prefix() {
    let db = library();
    for (query, expected) in [
        ("nuit", "La Main gauche de la nuit"),
        ("asimov", "Fondation"),
        ("Ekumen", "La Main gauche de la nuit"),
        ("classique", "La Main gauche de la nuit"),
        ("fonda", "Fondation"),
    ] {
        assert_eq!(titles(&db, query, Scope::All), [expected], "query {query}");
    }
}

#[test]
fn search_ignores_accents_both_ways() {
    let db = db();
    db.write(|tx| books::create(tx, &authored("L'Étranger", "Albert Camus")))
        .unwrap();
    assert_eq!(titles(&db, "etranger", Scope::All).len(), 1);
    assert_eq!(titles(&db, "ÉTRANGER", Scope::All).len(), 1);
}

#[test]
fn search_follows_updates() {
    let db = db();
    let id = db
        .write(|tx| books::create(tx, &titled("Titre provisoire")))
        .unwrap();
    let book = Book {
        id,
        ..titled("Neuromancien")
    };
    db.write(|tx| books::update(tx, &book)).unwrap();
    assert!(titles(&db, "provisoire", Scope::All).is_empty());
    assert_eq!(titles(&db, "Neuromancien", Scope::All).len(), 1);
}

#[test]
fn an_empty_query_finds_nothing() {
    let db = library();
    assert!(titles(&db, "   ", Scope::All).is_empty());
    assert!(titles(&db, "", Scope::All).is_empty());
}

#[test]
fn hostile_input_is_harmless() {
    let db = library();
    for query in [
        "\"",
        "\"\"\"",
        "*",
        "a*",
        "AND",
        "OR NOT",
        "(",
        ")",
        "title:x",
        "-nuit",
        "^",
        "NEAR(a b)",
        "a\"b",
        "'; DROP TABLE book; --",
        "é\u{0}",
    ] {
        db.read(|conn| search(conn, query, Scope::All, 0).map(|_| ()))
            .unwrap_or_else(|error| panic!("query {query:?} failed: {error:#}"));
    }
    assert_eq!(common::count(&db, "book"), 3);
}

#[test]
fn the_query_is_built_term_by_term() {
    assert_eq!(fts_query("le petit"), "\"le\"* \"petit\"*");
    assert_eq!(fts_query("  a\"b  \"  "), "\"ab\"*");
    assert_eq!(fts_query(" "), "");
}

#[test]
fn search_can_be_limited_to_a_scope() {
    let db = library();
    let (author, series, tag, orphan) = db
        .read(|conn| {
            let one = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
            Ok((
                one("SELECT id FROM author WHERE name = 'Isaac Asimov'"),
                one("SELECT id FROM series LIMIT 1"),
                one("SELECT id FROM tag WHERE name = 'classique'"),
                one("SELECT id FROM book WHERE title = 'Orphelin'"),
            ))
        })
        .unwrap();
    // (scope, a term that must be found, the title it finds, a term that must not be found)
    let cases = [
        (Scope::Author(author), "fondation", "Fondation", "nuit"),
        (
            Scope::Series(series),
            "nuit",
            "La Main gauche de la nuit",
            "fondation",
        ),
        (
            Scope::Tag(tag),
            "nuit",
            "La Main gauche de la nuit",
            "fondation",
        ),
        (Scope::Book(orphan), "orphelin", "Orphelin", "nuit"),
        // 0 means "without".
        (Scope::Author(0), "orphelin", "Orphelin", "fondation"),
        (Scope::Series(0), "fondation", "Fondation", "nuit"),
        (Scope::Tag(0), "fondation", "Fondation", "nuit"),
    ];
    for (scope, found, title, absent) in cases {
        assert_eq!(titles(&db, found, scope), [title], "{scope:?} {found}");
        assert!(
            titles(&db, absent, scope).is_empty(),
            "{scope:?} must not find {absent}"
        );
    }
}

#[test]
fn the_limit_applies() {
    let db = db();
    db.write(|tx| {
        for i in 0..5 {
            books::create(tx, &titled(&format!("Livre {i}")))?;
        }
        Ok(())
    })
    .unwrap();
    let count = |limit| {
        db.read(|c| search(c, "livre", Scope::All, limit))
            .unwrap()
            .len()
    };
    assert_eq!((count(2), count(0), count(200)), (2, 5, 5));
}
