//! Port of `browse_test.go`, `smart_shelf_test.go` and the list tests of `core_test.go`, now on
//! the in-memory `Library`.

mod common;

use common::*;
use reliure_core::models::{Book, Contribution};
use reliure_core::shelves::{self, Rule, SmartShelf};
use reliure_core::snapshot::{SortBy, Sorting};

fn indexed(title: &str, series_name: &str, index: f64) -> Book {
    Book {
        series: Some(series(series_name)),
        series_index: Some(index),
        ..titled(title)
    }
}

#[test]
fn books_are_sorted_by_title_ignoring_case_and_accents() {
    let db = db();
    for title in ["étoile", "Zèbre", "arbre", "Éclair", "Boule"] {
        add(&db, &titled(title));
    }
    let library = load_library(&db);
    let ids = library.all(SortBy::Title);
    assert_eq!(
        titles_of(&library, &ids),
        ["arbre", "Boule", "Éclair", "étoile", "Zèbre"]
    );
}

#[test]
fn the_sort_title_wins_over_the_title() {
    let db = db();
    add(
        &db,
        &Book {
            title_sort: "Fondation, La".into(),
            ..titled("La Fondation")
        },
    );
    add(&db, &titled("Galaxie"));
    add(&db, &titled("Aube"));
    let library = load_library(&db);
    assert_eq!(
        titles_of(&library, &library.all(SortBy::Title)),
        ["Aube", "La Fondation", "Galaxie"]
    );
}

#[test]
fn browse_by_added_puts_the_newest_first() {
    let db = db();
    for title in ["First", "Second", "Third"] {
        add(&db, &titled(title));
    }
    let library = load_library(&db);
    assert_eq!(
        titles_of(&library, &library.all(SortBy::Added)),
        ["Third", "Second", "First"]
    );
}

#[test]
fn every_key_can_be_reversed() {
    let db = db();
    add(&db, &indexed("B2", "Beta", 2.0));
    add(&db, &indexed("B1", "Beta", 1.0));
    add(&db, &indexed("A1", "Alpha", 1.0));
    add(&db, &titled("Alone"));
    let library = load_library(&db);
    let order = |by, descending| titles_of(&library, &library.all_by(Sorting { by, descending }));
    assert_eq!(order(SortBy::Title, false), ["A1", "Alone", "B1", "B2"]);
    assert_eq!(order(SortBy::Title, true), ["B2", "B1", "Alone", "A1"]);
    // Books without a series stay last in both directions.
    assert_eq!(order(SortBy::Series, false), ["A1", "B1", "B2", "Alone"]);
    assert_eq!(order(SortBy::Series, true), ["B2", "B1", "A1", "Alone"]);
    assert_eq!(order(SortBy::Added, false), ["B2", "B1", "A1", "Alone"]);
    assert_eq!(order(SortBy::Added, true), ["Alone", "A1", "B1", "B2"]);
}

#[test]
fn browse_by_author_uses_the_sort_name() {
    let db = db();
    add(&db, &authored("Book Z", "Roger Zelazny"));
    add(&db, &authored("Book A", "Isaac Asimov"));
    add(&db, &titled("No author"));
    let library = load_library(&db);
    let ids = library.all(SortBy::Author);
    // "Asimov, Isaac" < "Zelazny, Roger"; a book without author sorts first, as in SQLite.
    assert_eq!(titles_of(&library, &ids), ["No author", "Book A", "Book Z"]);
}

#[test]
fn an_empty_author_sort_name_falls_back_to_the_name() {
    let db = db();
    let id = add(&db, &authored("X", "Zed Zed"));
    let author_id = load_library(&db).book(id).unwrap().authors[0].author.id;
    add(&db, &authored("Y", "Bob Alpha"));
    db.write(|tx| reliure_core::relations::set_author_sort(tx, author_id, ""))
        .unwrap();
    let library = load_library(&db);
    assert_eq!(
        titles_of(&library, &library.all(SortBy::Author)),
        ["Y", "X"]
    );
}

#[test]
fn an_author_is_listed_with_its_books_series_first() {
    let db = db();
    let asimov = |title: &str, series_name: &str, index: f64| Book {
        authors: vec![contribution("Isaac Asimov", "aut", 0)],
        ..if series_name.is_empty() {
            titled(title)
        } else {
            indexed(title, series_name, index)
        }
    };
    add(&db, &asimov("Les Robots", "", 0.0));
    add(&db, &asimov("Fondation et Empire", "Fondation", 2.0));
    add(&db, &asimov("Fondation", "Fondation", 1.0));
    add(&db, &authored("Dune", "Frank Herbert"));
    let library = load_library(&db);
    let id = library
        .authors
        .iter()
        .find(|g| g.name == "Isaac Asimov")
        .unwrap()
        .id;
    assert_eq!(
        titles_of(&library, &library.by_author(id)),
        ["Fondation", "Fondation et Empire", "Les Robots"]
    );
}

#[test]
fn a_series_is_listed_by_index() {
    let db = db();
    for (title, index) in [
        ("Le Messie de Dune", 2.0),
        ("Dune", 1.0),
        ("Les Enfants de Dune", 3.0),
    ] {
        add(&db, &indexed(title, "Dune", index));
    }
    let library = load_library(&db);
    let id = library.series[0].id;
    assert_eq!(
        titles_of(&library, &library.by_series(id)),
        ["Dune", "Le Messie de Dune", "Les Enfants de Dune"]
    );
}

#[test]
fn books_are_listed_by_tag() {
    let db = db();
    add(
        &db,
        &Book {
            tags: vec![tag("sci-fi")],
            ..titled("Tagged")
        },
    );
    add(&db, &titled("Untagged"));
    let library = load_library(&db);
    let id = library.tags[0].id;
    assert_eq!(titles_of(&library, &library.by_tag(id)), ["Tagged"]);
}

fn names(groups: &[reliure_core::snapshot::Group]) -> Vec<(&str, usize)> {
    groups.iter().map(|g| (g.name.as_str(), g.count)).collect()
}

#[test]
fn groups_are_counted_and_sorted_by_displayed_name() {
    let db = db();
    let book = |title: &str, author: &str, series_name: &str, tag_name: &str| Book {
        authors: vec![contribution(author, "", 0)],
        series: Some(series(series_name)),
        tags: vec![tag(tag_name)],
        ..titled(title)
    };
    add(&db, &book("A", "Asimov", "Foundation", "classic"));
    add(&db, &book("B", "Asimov", "Foundation", "classic"));
    add(&db, &book("C", "Émile Zola", "Dune", "epic"));
    add(&db, &book("D", "Eco", "Dune", "Épique"));
    let library = load_library(&db);
    assert_eq!(
        names(&library.authors),
        [("Asimov", 2), ("Eco", 1), ("Émile Zola", 1)]
    );
    assert_eq!(names(&library.series), [("Dune", 2), ("Foundation", 2)]);
    assert_eq!(
        names(&library.tags),
        [("classic", 2), ("epic", 1), ("Épique", 1)]
    );
}

#[test]
fn a_book_linked_twice_to_an_author_counts_once() {
    let db = db();
    let book = Book {
        authors: vec![
            contribution("Same Person", "aut", 0),
            contribution("Same Person", "trl", 1),
        ],
        ..titled("Double")
    };
    add(&db, &book);
    assert_eq!(names(&load_library(&db).authors), [("Same Person", 1)]);
}

#[test]
fn books_without_author_series_or_tag_form_a_last_group() {
    let db = db();
    let full = Book {
        authors: vec![contribution("Author", "", 0)],
        series: Some(series("Series")),
        tags: vec![tag("Tag")],
        ..titled("Complete")
    };
    add(&db, &full);
    add(&db, &titled("Empty"));
    add(
        &db,
        &Book {
            authors: vec![],
            ..Book {
                series: full.series.clone(),
                tags: full.tags.clone(),
                ..titled("No Author")
            }
        },
    );
    add(
        &db,
        &Book {
            series: None,
            ..Book {
                authors: full.authors.clone(),
                tags: full.tags.clone(),
                ..titled("No Series")
            }
        },
    );
    add(
        &db,
        &Book {
            tags: vec![],
            ..Book {
                authors: full.authors.clone(),
                series: full.series.clone(),
                ..titled("No Tag")
            }
        },
    );
    let library = load_library(&db);

    for (groups, expected) in [
        (&library.authors, vec!["Empty", "No Author"]),
        (&library.series, vec!["Empty", "No Series"]),
        (&library.tags, vec!["Empty", "No Tag"]),
    ] {
        let last = groups.last().unwrap();
        assert_eq!((last.id, last.count, last.name.as_str()), (0, 2, ""));
        let ids = match groups {
            g if std::ptr::eq(g, &library.authors) => library.by_author(0),
            g if std::ptr::eq(g, &library.series) => library.by_series(0),
            _ => library.by_tag(0),
        };
        assert_eq!(titles_of(&library, &ids), expected);
    }
    // No group without books: nothing missing means no "without" group.
    let only_full = db_with(&[full]);
    assert!(only_full.authors.iter().all(|g| g.id != 0));
}

fn db_with(books: &[Book]) -> reliure_core::snapshot::Library {
    let db = db();
    for book in books {
        add(
            &db,
            &Book {
                files: vec![],
                ..book.clone()
            },
        );
    }
    load_library(&db)
}

#[test]
fn the_library_loads_every_relation_of_every_book() {
    let db = db();
    add(&db, &sample_book());
    let library = load_library(&db);
    let book = &library.books[0];
    assert_eq!(book.authors.len(), 2);
    assert_eq!(book.tags.len(), 2);
    assert_eq!(book.files.len(), 1);
    assert_eq!(book.series.as_ref().unwrap().name, "Cycle de l'Ekumen");
    assert_eq!(library.book(book.id).unwrap().title, book.title);
    assert!(library.book(999).is_none());
}

#[test]
fn rated_books_come_best_first() {
    let db = db();
    let (a, b, c) = (
        add(&db, &titled("A")),
        add(&db, &titled("B")),
        add(&db, &titled("C")),
    );
    db.write(|tx| {
        reliure_core::reading::set_rating(tx, a, 3)?;
        reliure_core::reading::set_rating(tx, b, 5)?;
        reliure_core::reading::set_rating(tx, c, 3)
    })
    .unwrap();
    let library = load_library(&db);
    assert_eq!(library.rated(), [b, a, c]);
}

#[test]
fn books_in_a_status_come_most_recently_read_first() {
    let db = db();
    let (old, recent) = (add(&db, &titled("Old")), add(&db, &titled("Recent")));
    db.write(|tx| {
        for (id, date) in [
            (old, "2026-01-01 10:00:00"),
            (recent, "2026-07-01 10:00:00"),
        ] {
            let state = reliure_core::reading::ReadingState {
                book_id: id,
                status: "reading".into(),
                last_read_at: date.into(),
                ..Default::default()
            };
            reliure_core::reading::upsert_state(tx, &state)?;
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(load_library(&db).by_status("reading"), [recent, old]);
}

#[test]
fn sorting_ids_keeps_the_given_subset() {
    let db = db();
    let ids: Vec<i64> = ["C", "A", "B"]
        .iter()
        .map(|t| add(&db, &titled(t)))
        .collect();
    let library = load_library(&db);
    let subset = [ids[0], ids[1]];
    assert_eq!(
        titles_of(&library, &library.sorted(&subset, SortBy::Title)),
        ["A", "C"]
    );
}

#[test]
fn shelves_can_be_saved_listed_updated_and_deleted() {
    let db = db();
    let rules = vec![
        Rule {
            field: "tag".into(),
            operator: "is".into(),
            value: "SF".into(),
        },
        Rule {
            field: "reading_status".into(),
            operator: "is".into(),
            value: "reading".into(),
        },
    ];
    let saved = db
        .write(|tx| {
            shelves::save(
                tx,
                &SmartShelf {
                    name: " SF en cours ".into(),
                    match_all: true,
                    rules: rules.clone(),
                    ..Default::default()
                },
            )
        })
        .unwrap();
    assert!(saved.id > 0);
    assert_eq!(
        (saved.name.as_str(), saved.rules.len(), saved.position),
        ("SF en cours", 2, 1)
    );
    assert_eq!(db.read(shelves::list).unwrap().len(), 1);

    let second = db
        .write(|tx| {
            shelves::save(
                tx,
                &SmartShelf {
                    name: "B".into(),
                    match_all: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    assert_eq!(second.position, 2, "a new shelf goes last");

    let edited = SmartShelf {
        name: "SF".into(),
        match_all: false,
        rules: rules[..1].to_vec(),
        ..saved
    };
    let updated = db.write(|tx| shelves::save(tx, &edited)).unwrap();
    assert_eq!(
        (
            updated.name.as_str(),
            updated.match_all,
            updated.rules.len()
        ),
        ("SF", false, 1)
    );

    db.write(|tx| shelves::delete(tx, updated.id)).unwrap();
    assert_eq!(db.read(shelves::list).unwrap().len(), 1);
    assert!(db.write(|tx| shelves::delete(tx, updated.id)).is_err());
    assert!(
        db.write(|tx| shelves::save(
            tx,
            &SmartShelf {
                name: " ".into(),
                ..Default::default()
            }
        ))
        .is_err()
    );
}

#[test]
fn a_shelf_with_unreadable_rules_does_not_break_the_load() {
    let db = db();
    let saved = db
        .write(|tx| {
            shelves::save(
                tx,
                &SmartShelf {
                    name: "Broken".into(),
                    match_all: true,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    db.write(|tx| {
        tx.execute(
            "UPDATE smart_shelf SET rules_json = '{oops' WHERE id = ?1",
            [saved.id],
        )?;
        Ok(())
    })
    .unwrap();
    let library = load_library(&db);
    assert_eq!(
        (library.shelves.len(), library.shelves[0].rules.len()),
        (1, 0)
    );
}

#[test]
fn a_contribution_keeps_its_role_through_the_library() {
    let db = db();
    let id = add(
        &db,
        &Book {
            authors: vec![Contribution {
                role: "trl".into(),
                ..contribution("Jean", "trl", 0)
            }],
            ..titled("T")
        },
    );
    assert_eq!(load_library(&db).book(id).unwrap().authors[0].role, "trl");
}

/// Timing of a full load. Run: `cargo test -p reliure-core --release --test library -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark"]
fn loading_ten_thousand_books() {
    let db = db();
    db.write(|tx| {
        for i in 0..10_000 {
            let book = Book {
                authors: vec![contribution(&format!("Auteur {}", i % 2000), "aut", 0)],
                series: Some(series(&format!("Série {}", i % 300))),
                series_index: Some((i % 12) as f64),
                tags: vec![tag(&format!("tag {}", i % 40))],
                description: "Lorem ipsum dolor sit amet ".repeat(30),
                files: vec![reliure_core::models::BookFile {
                    path: format!("/x/{i}.epub"),
                    format: "epub".into(),
                    ..Default::default()
                }],
                ..titled(&format!("Livre {i}"))
            };
            reliure_core::books::create(tx, &book)?;
        }
        Ok(())
    })
    .unwrap();
    let start = std::time::Instant::now();
    let library = load_library(&db);
    println!(
        "BENCH Library::load of {} books: {:?}",
        library.books.len(),
        start.elapsed()
    );
    let start = std::time::Instant::now();
    let ids = library.all(SortBy::Author);
    println!(
        "BENCH sort by author: {:?} ({} ids)",
        start.elapsed(),
        ids.len()
    );
    let start = std::time::Instant::now();
    let by_author = library.by_author(library.authors[0].id);
    println!(
        "BENCH by_author: {:?} ({} ids)",
        start.elapsed(),
        by_author.len()
    );
}
