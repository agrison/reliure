//! Port of `core_test.go` and `sort_test.go` (writing, relations, deletion).

mod common;

use common::*;
use reliure_core::{books, relations};

#[test]
fn create_and_load() {
    let db = db();
    let id = db.write(|tx| books::create(tx, &sample_book())).unwrap();
    assert!(id > 0);

    let got = db
        .read(|conn| books::load(conn, id))
        .unwrap()
        .expect("the book exists");
    assert_eq!(
        (got.title.as_str(), got.language.as_str()),
        ("La Main gauche de la nuit", "fr")
    );
    assert_eq!(got.title_sort, "Main gauche de la nuit, La");
    assert_eq!(got.series.as_ref().unwrap().name, "Cycle de l'Ekumen");
    assert_eq!(got.series_index, Some(4.0));
    assert_eq!(got.authors.len(), 2);
    assert_eq!(
        (
            got.authors[0].author.name.as_str(),
            got.authors[0].role.as_str()
        ),
        ("Ursula K. Le Guin", "aut")
    );
    assert_eq!(got.authors[1].role, "trl");
    assert_eq!(got.tags.len(), 2);
    assert_eq!((got.files.len(), got.files[0].sha256.as_str()), (1, "abc"));
    assert_eq!(got.files[0].book_id, id);
    assert!(got.added_at.as_second() > 0 && got.updated_at.as_second() > 0);
}

#[test]
fn an_author_without_role_is_an_author() {
    let db = db();
    let id = db
        .write(|tx| books::create(tx, &authored("Fondation", "Isaac Asimov")))
        .unwrap();
    let got = db.read(|conn| books::load(conn, id)).unwrap().unwrap();
    assert_eq!(got.authors[0].role, "aut");
}

#[test]
fn the_sort_name_of_an_author_is_derived() {
    assert_eq!(
        relations::derive_sort_name("Ursula K. Le Guin"),
        "Guin, Ursula K. Le"
    );
    assert_eq!(relations::derive_sort_name("Voltaire"), "Voltaire");
    assert_eq!(relations::derive_sort_name("  "), "  ");
    let db = db();
    let author = db
        .write(|tx| relations::author_get_or_create(tx, "Ursula K. Le Guin"))
        .unwrap();
    assert_eq!(author.sort_name, "Guin, Ursula K. Le");
}

#[test]
fn get_or_create_does_not_duplicate() {
    let db = db();
    let (first, second) = db
        .write(|tx| {
            Ok((
                relations::author_get_or_create(tx, "Isaac Asimov")?,
                relations::author_get_or_create(tx, "  Isaac Asimov ")?,
            ))
        })
        .unwrap();
    assert_eq!(first.id, second.id);
    assert_eq!(count(&db, "author"), 1);
    assert!(
        db.write(|tx| relations::tag_get_or_create(tx, "  "))
            .is_err()
    );
}

#[test]
fn an_author_is_shared_across_books() {
    let db = db();
    db.write(|tx| {
        books::create(tx, &authored("Fondation", "Isaac Asimov"))?;
        books::create(tx, &authored("Les Robots", "Isaac Asimov"))
    })
    .unwrap();
    assert_eq!(count(&db, "author"), 1);
    assert_eq!(count(&db, "book_author"), 2);
}

#[test]
fn update_replaces_relations_and_leaves_files_alone() {
    let db = db();
    let id = db.write(|tx| books::create(tx, &sample_book())).unwrap();
    let mut book = db.read(|conn| books::load(conn, id)).unwrap().unwrap();
    book.title = "The Left Hand of Darkness".into();
    book.language = "en".into();
    book.authors = vec![contribution("Ursula K. Le Guin", "aut", 0)];
    book.tags = vec![tag("sci-fi")];
    book.series = None;
    db.write(|tx| books::update(tx, &book)).unwrap();

    let got = db.read(|conn| books::load(conn, id)).unwrap().unwrap();
    assert_eq!(
        (got.title.as_str(), got.language.as_str()),
        ("The Left Hand of Darkness", "en")
    );
    assert!(got.series.is_none());
    assert_eq!(got.authors.len(), 1);
    assert_eq!(
        got.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["sci-fi"]
    );
    assert_eq!(got.files.len(), 1);
}

#[test]
fn update_of_an_unknown_book_fails() {
    let db = db();
    let book = reliure_core::models::Book {
        id: 999,
        ..titled("Ghost")
    };
    assert!(db.write(|tx| books::update(tx, &book)).is_err());
    assert!(db.write(|tx| books::update(tx, &titled("No id"))).is_err());
}

#[test]
fn delete_cascades_and_cleans_both_indexes() {
    let db = db();
    let id = db.write(|tx| books::create(tx, &sample_book())).unwrap();
    db.write(|tx| {
        tx.execute(
            "INSERT INTO content_fts (book_id, ordinal, page, body) VALUES (?1, 0, 1, 'un texte')",
            [id],
        )?;
        tx.execute(
            "INSERT INTO content_index (book_id, indexed_at) VALUES (?1, 'x')",
            [id],
        )?;
        Ok(())
    })
    .unwrap();
    db.write(|tx| books::delete(tx, id)).unwrap();

    assert!(db.read(|conn| books::load(conn, id)).unwrap().is_none());
    for table in [
        "book",
        "book_author",
        "book_tag",
        "file",
        "book_fts",
        "content_fts",
        "content_index",
    ] {
        assert_eq!(count(&db, table), 0, "{table} not cleaned");
    }
    assert!(db.write(|tx| books::delete(tx, 999)).is_err());
}

#[test]
fn an_empty_title_is_refused() {
    let db = db();
    assert!(db.write(|tx| books::create(tx, &titled("  "))).is_err());
    assert_eq!(count(&db, "book"), 0);
}

#[test]
fn a_duplicate_file_path_rolls_everything_back() {
    let db = db();
    let with_file = |title: &str| reliure_core::models::Book {
        files: vec![reliure_core::models::BookFile {
            path: "/dup.epub".into(),
            format: "epub".into(),
            ..Default::default()
        }],
        ..titled(title)
    };
    db.write(|tx| books::create(tx, &with_file("A"))).unwrap();
    assert!(db.write(|tx| books::create(tx, &with_file("B"))).is_err());
    assert_eq!(count(&db, "book"), 1);
    assert_eq!(count(&db, "book_fts"), 1);
}

#[test]
fn files_can_be_added_and_moved() {
    let db = db();
    let id = db.write(|tx| books::create(tx, &titled("Dune"))).unwrap();
    let file = reliure_core::models::BookFile {
        path: "/a.pdf".into(),
        format: "pdf".into(),
        ..Default::default()
    };
    let file_id = db.write(|tx| books::add_file(tx, id, &file)).unwrap();
    db.write(|tx| books::update_file_path(tx, file_id, "/b.pdf"))
        .unwrap();
    let got = db.read(|conn| books::load(conn, id)).unwrap().unwrap();
    assert_eq!(got.files[0].path, "/b.pdf");
    assert!(
        got.files[0].added_at.as_second() > 0,
        "a file without date gets now"
    );
    assert!(
        db.write(|tx| books::update_file_path(tx, 999, "/x"))
            .is_err()
    );
}

#[test]
fn duplicates_are_found_by_sha_and_by_title_and_author() {
    let db = db();
    let id = db.write(|tx| books::create(tx, &sample_book())).unwrap();
    let nameless = db
        .write(|tx| books::create(tx, &titled("Sans auteur")))
        .unwrap();
    db.read(|conn| {
        assert_eq!(books::find_by_sha(conn, "abc")?, Some(id));
        assert_eq!(books::find_by_sha(conn, "nope")?, None);
        assert_eq!(books::find_by_sha(conn, " ")?, None);
        assert_eq!(
            books::find_by_title_author(conn, "la main GAUCHE de la nuit", "ursula k. le guin")?,
            Some(id)
        );
        assert_eq!(
            books::find_by_title_author(conn, "La Main gauche de la nuit", "Someone Else")?,
            None
        );
        // An empty author only matches books that have none.
        assert_eq!(
            books::find_by_title_author(conn, "sans auteur", "")?,
            Some(nameless)
        );
        assert_eq!(
            books::find_by_title_author(conn, "La Main gauche de la nuit", "")?,
            None
        );
        assert_eq!(books::find_by_title_author(conn, " ", "")?, None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn the_title_sort_can_be_set_and_cleared() {
    let db = db();
    let id = db
        .write(|tx| {
            books::create(
                tx,
                &reliure_core::models::Book {
                    title_sort: "Foundation".into(),
                    ..titled("Foundation")
                },
            )
        })
        .unwrap();
    db.write(|tx| books::set_title_sort(tx, id, "  Fondation, La  "))
        .unwrap();
    let sort =
        |db: &reliure_core::db::Db| db.read(|c| books::load(c, id)).unwrap().unwrap().title_sort;
    assert_eq!(sort(&db), "Fondation, La");
    db.write(|tx| books::set_title_sort(tx, id, "")).unwrap();
    assert_eq!(sort(&db), "");
    assert!(db.write(|tx| books::set_title_sort(tx, 999, "x")).is_err());
}

#[test]
fn the_author_sort_can_be_set_and_cleared() {
    let db = db();
    let id = db
        .write(|tx| books::create(tx, &authored("X", "Ursula K. Le Guin")))
        .unwrap();
    let author_id = db.read(|c| books::load(c, id)).unwrap().unwrap().authors[0]
        .author
        .id;
    let sort = |db: &reliure_core::db::Db| {
        db.read(|c| relations::author_by_id(c, author_id))
            .unwrap()
            .unwrap()
            .sort_name
    };
    db.write(|tx| relations::set_author_sort(tx, author_id, "Le Guin, Ursula K."))
        .unwrap();
    assert_eq!(sort(&db), "Le Guin, Ursula K.");
    db.write(|tx| relations::set_author_sort(tx, author_id, ""))
        .unwrap();
    assert_eq!(sort(&db), "");
}

#[test]
fn the_cover_can_be_set() {
    let db = db();
    let id = db.write(|tx| books::create(tx, &titled("Dune"))).unwrap();
    db.write(|tx| books::set_cover(tx, id, "1.jpg")).unwrap();
    assert_eq!(
        db.read(|c| books::load(c, id)).unwrap().unwrap().cover_path,
        "1.jpg"
    );
}
