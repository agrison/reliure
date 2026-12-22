mod common;

use std::collections::HashMap;

use jiff::Timestamp;
use reliure_core::models::{Book, Tag};
use reliure_core::reading::{self, ReadingState};
use reliure_core::shelves::{self, DevicePresence, Rule, SmartShelf};
use reliure_core::snapshot::Library;

fn rule(field: &str, operator: &str, value: &str) -> Rule {
    Rule {
        field: field.into(),
        operator: operator.into(),
        value: value.into(),
    }
}

fn now() -> Timestamp {
    "2026-12-21T18:00:00Z".parse().unwrap()
}

#[test]
fn existing_shelves_match_the_go_reference() {
    let db = common::db();
    let dune = common::add(
        &db,
        &Book {
            tags: vec![Tag {
                name: "SF".into(),
                ..Tag::default()
            }],
            ..common::titled("Dune")
        },
    );
    let poetry = common::add(&db, &common::titled("Poésie"));
    let (sf, unread, either) = db
        .write(|tx| {
            for id in [dune, poetry] {
                tx.execute(
                    "UPDATE book SET added_at = ?1 WHERE id = ?2",
                    (now().to_string(), id),
                )?;
            }
            reading::upsert_state(
                tx,
                &ReadingState {
                    book_id: dune,
                    status: "reading".into(),
                    percent: 0.4,
                    ..ReadingState::default()
                },
            )?;
            let sf = shelves::save(
                tx,
                &SmartShelf {
                    name: "SF en cours".into(),
                    match_all: true,
                    rules: vec![
                        rule("tag", "is", "SF"),
                        rule("reading_status", "is", "reading"),
                    ],
                    ..SmartShelf::default()
                },
            )?;
            let unread = shelves::save(
                tx,
                &SmartShelf {
                    name: "Non lus récents".into(),
                    match_all: true,
                    rules: vec![
                        rule("reading_status", "is", "unread"),
                        rule("added_within_days", "is", "30"),
                    ],
                    ..SmartShelf::default()
                },
            )?;
            let either = shelves::save(
                tx,
                &SmartShelf {
                    name: "En cours ou poésie".into(),
                    rules: vec![
                        rule("reading_status", "is", "reading"),
                        rule("title", "is", "Poésie"),
                    ],
                    ..SmartShelf::default()
                },
            )?;
            Ok((sf, unread, either))
        })
        .unwrap();
    let mut library = db.read(Library::load).unwrap();
    library.evaluate_shelves(None, now());
    assert_eq!(library.by_shelf(sf.id), [dune]);
    assert_eq!(library.by_shelf(unread.id), [poetry]);
    assert_eq!(library.by_shelf(either.id), [dune, poetry]);
    assert_eq!(shelves::count(&sf, &library, None, now()), 1);
    assert_eq!(
        shelves::count(&SmartShelf::default(), &library, None, now()),
        2
    );
}

#[test]
fn string_operators_handle_multiple_values_missing_fields_and_accents() {
    let library = Library::default();
    let book = Book {
        tags: ["Été", "Voyage"]
            .into_iter()
            .map(|name| Tag {
                name: name.into(),
                ..Tag::default()
            })
            .collect(),
        ..common::titled("Dune")
    };
    for (field, op, value, expected) in [
        (" TAG ", " IS ", " été ", true),
        ("tag", "", "ete", false),
        ("tag", "is_not", "été", false),
        ("tag", "is_not", "ete", true),
        ("tag", "contains", "YAG", true),
        ("tag", "contains", "", false),
        ("tag", "not_contains", "yag", false),
        ("tag", "not_contains", "", true),
        ("tag", "exists", "", true),
        ("language", "not_exists", "", true),
        ("unknown", "exists", "", false),
        ("unknown", "is", "", false),
        ("unknown", "is_not", "", true),
        ("unknown", "not_contains", "", true),
        ("unknown", "not_exists", "", true),
        ("tag", "bogus", "été", false),
    ] {
        let rule = rule(field, op, value);
        assert_eq!(
            shelves::matches(&rule, &book, &library, None, now()),
            expected,
            "{rule:?}"
        );
    }
}

#[test]
fn device_rules_distinguish_disconnected_absent_and_unknown() {
    let library = Library::default();
    let book = Book {
        id: 1,
        ..Book::default()
    };
    let rule_matches = |operator, value, device| {
        shelves::matches(
            &rule("on_device", operator, value),
            &book,
            &library,
            device,
            now(),
        )
    };
    assert!(rule_matches("is_not", "UNKNOWN", None));
    assert!(!rule_matches("is_not", "present", None));
    let absent = HashMap::from([(1, DevicePresence::Absent)]);
    let present = HashMap::from([(1, DevicePresence::Present)]);
    let unknown = HashMap::new();
    assert!(rule_matches("is", "absent", Some(&absent)));
    assert!(!rule_matches("is", "absent", Some(&present)));
    assert!(rule_matches("is", "unknown", Some(&unknown)));
}

#[test]
fn recent_books_keep_the_utc_time_of_day_and_ignore_the_operator() {
    let library = Library::default();
    let mut book = Book {
        added_at: "2026-12-20T18:00:00Z".parse().unwrap(),
        ..Book::default()
    };
    let recent = rule("added_within_days", "not_exists", "1");
    assert!(shelves::matches(&recent, &book, &library, None, now()));
    for value in ["-1", "foo"] {
        assert!(!shelves::matches(
            &rule("added_within_days", "is", value),
            &book,
            &library,
            None,
            now()
        ));
    }
    book.added_at = "2026-12-20T17:59:59Z".parse().unwrap();
    assert!(!shelves::matches(&recent, &book, &library, None, now()));
}
