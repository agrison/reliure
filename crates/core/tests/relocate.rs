//! Giving moved files their new place (fiche 29).

mod common;

use std::fs;
use std::path::Path;

use reliure_core::books;
use reliure_core::catalog::{apply_moved, find_moved, missing, relocate};
use reliure_core::library::hash_file;
use reliure_core::models::{Book, BookFile};

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A book whose one file is `path` (its fingerprint read from disk).
fn book_with(db: &reliure_core::db::Db, title: &str, path: &Path) -> BookFile {
    let (sha256, size) = hash_file(path).unwrap();
    let mut book: Book = common::titled(title);
    book.files = vec![BookFile {
        path: path.to_string_lossy().into(),
        format: "epub".into(),
        size,
        sha256,
        ..BookFile::default()
    }];
    let id = common::add(db, &book);
    db.read(|c| books::load(c, id)).unwrap().unwrap().files[0].clone()
}

#[test]
fn a_moved_file_is_given_its_new_place() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    let old = dir.path().join("disk1/conte.epub");
    write(&old, "un conte");
    let file = book_with(&db, "Conte", &old);
    let new = dir.path().join("disk2/livres/conte.epub");
    fs::create_dir_all(new.parent().unwrap()).unwrap();
    fs::rename(&old, &new).unwrap();
    assert_eq!(missing([&file]).len(), 1);

    let relocated = relocate(&db, file.id, &new).unwrap();
    assert!(!relocated.changed);
    let stored = db.read(|c| books::file(c, file.id)).unwrap().unwrap();
    assert_eq!(stored.path, new.to_string_lossy());
    assert!(missing([&stored]).is_empty());

    // Rewritten by another program: accepted, and said.
    write(&new, "un conte, réécrit");
    assert!(relocate(&db, file.id, &new).unwrap().changed);
    let stored = db.read(|c| books::file(c, file.id)).unwrap().unwrap();
    assert_eq!(stored.size, "un conte, réécrit".len() as i64);
}

#[test]
fn a_wrong_format_or_a_taken_place_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    let (a, b) = (dir.path().join("a.epub"), dir.path().join("b.epub"));
    write(&a, "a");
    write(&b, "b");
    let first = book_with(&db, "A", &a);
    book_with(&db, "B", &b);
    let pdf = dir.path().join("a.pdf");
    write(&pdf, "%PDF");
    assert!(relocate(&db, first.id, &pdf).is_err());
    assert!(
        relocate(&db, first.id, &b).is_err(),
        "the file of another book"
    );
    assert!(relocate(&db, first.id, &dir.path().join("nowhere.epub")).is_err());
    let stored = db.read(|c| books::file(c, first.id)).unwrap().unwrap();
    assert_eq!(stored.path, a.to_string_lossy());
}

#[test]
fn missing_files_are_found_again_in_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    let old = dir.path().join("old");
    let (one, two, lost) = (
        old.join("un.epub"),
        old.join("deux.epub"),
        old.join("perdu.epub"),
    );
    write(&one, "premier livre");
    write(&two, "second livre");
    write(&lost, "perdu");
    let files = vec![
        book_with(&db, "Un", &one),
        book_with(&db, "Deux", &two),
        book_with(&db, "Perdu", &lost),
    ];
    let new = dir.path().join("new");
    write(&new.join("a/un.epub"), "premier livre");
    // Two files named like the second one, of the same size: the fingerprint decides.
    write(&new.join("b/deux.epub"), "autre  livre");
    write(&new.join("c/deux.epub"), "second livre");
    fs::remove_dir_all(&old).unwrap();

    let found = find_moved(&files, &new).unwrap();
    assert_eq!(found.still_missing, 1);
    assert_eq!(
        found.matches,
        vec![
            (files[0].id, new.join("a/un.epub")),
            (files[1].id, new.join("c/deux.epub")),
        ]
    );
    // Nothing written yet.
    let stored = db.read(|c| books::file(c, files[0].id)).unwrap().unwrap();
    assert_eq!(stored.path, one.to_string_lossy());

    assert_eq!(apply_moved(&db, &found.matches).unwrap(), 2);
    let stored = db.read(|c| books::file(c, files[1].id)).unwrap().unwrap();
    assert_eq!(stored.path, new.join("c/deux.epub").to_string_lossy());
}
