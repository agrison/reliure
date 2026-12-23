//! Book files stored in the database (fiche 30).

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::epub::build_epub;
use reliure_core::books;
use reliure_core::catalog::{Catalog, remove_book};
use reliure_core::db::Db;
use reliure_core::embedded::{self, embed, embed_all, extract, extract_all, local_path};
use reliure_core::formats::{self, Format};
use reliure_core::library::{ImportConfig, ImportMode, hash_file, import, write_file_metadata};
use reliure_core::models::{Book, BookFile};

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A book by "Auteur" whose one file is `path`.
fn add_book(db: &Db, title: &str, path: &Path) -> Book {
    let (sha256, size) = hash_file(path).unwrap();
    let format = if path.extension().is_some_and(|e| e == "pdf") {
        "pdf"
    } else {
        "epub"
    };
    let mut book = common::authored(title, "Auteur");
    book.files = vec![BookFile {
        path: path.to_string_lossy().into(),
        format: format.into(),
        size,
        sha256,
        ..BookFile::default()
    }];
    let id = common::add(db, &book);
    db.read(|c| books::load(c, id)).unwrap().unwrap()
}

fn file_of(db: &Db, book: &Book) -> BookFile {
    db.read(|c| books::load(c, book.id)).unwrap().unwrap().files[0].clone()
}

fn epub(dir: &Path, title: &str) -> PathBuf {
    let opf = format!(
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title>
<dc:creator>Auteur</dc:creator></metadata>
<manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest>
<spine><itemref idref="c"/></spine></package>"#
    );
    build_epub(
        dir,
        "content.opf",
        &opf,
        &[("c.xhtml", b"<html><body><p>Texte</p></body></html>")],
        true,
    )
}

#[test]
fn a_file_goes_into_the_database_and_back_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    let library = dir.path().join("Library");
    let managed = library.join("Auteur/Conte/Conte.pdf");
    // Several pieces of 1 MB, and a last one that is not full.
    let bytes: Vec<u8> = (0..3_500_000u32).map(|i| (i * 7 % 251) as u8).collect();
    write(&managed, &bytes);
    let book = add_book(&db, "Conte", &managed);
    let sha = book.files[0].sha256.clone();
    let library_dir = library.to_string_lossy().into_owned();

    embed(&db, book.files[0].id, Some(&library_dir)).unwrap();
    let stored = file_of(&db, &book);
    assert!(stored.is_embedded());
    assert_eq!(stored.file_name(), "Conte.pdf");
    assert_eq!(
        (stored.sha256.as_str(), stored.size),
        (sha.as_str(), bytes.len() as i64)
    );
    assert!(
        !managed.exists(),
        "the copy in the library folder is deleted"
    );
    assert!(!library.join("Auteur").exists(), "and its empty folders");
    assert_eq!(db.read(embedded::stored_bytes).unwrap(), bytes.len() as i64);

    let copy = local_path(&db, &stored).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), bytes);
    let modified = fs::metadata(&copy).unwrap().modified().unwrap();
    assert_eq!(
        local_path(&db, &stored).unwrap(),
        copy,
        "the copy is reused"
    );
    assert_eq!(fs::metadata(&copy).unwrap().modified().unwrap(), modified);

    let back = extract(&db, stored.id, &book, &library_dir).unwrap();
    assert!(back.starts_with(&library));
    assert_eq!(hash_file(&back).unwrap().0, sha);
    let stored = file_of(&db, &book);
    assert_eq!(stored.path, back.to_string_lossy());
    assert_eq!(db.read(embedded::stored_bytes).unwrap(), 0);
}

#[test]
fn the_users_own_file_is_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    let own = dir.path().join("Mes livres/conte.epub");
    write(&own, b"le livre de l'utilisateur");
    let book = add_book(&db, "Conte", &own);
    let library_dir = dir.path().join("Library").to_string_lossy().into_owned();
    embed(&db, book.files[0].id, Some(&library_dir)).unwrap();
    assert!(own.exists());
    assert!(file_of(&db, &book).is_embedded());
}

#[test]
fn metadata_written_into_a_stored_file_is_stored_again() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    let path = epub(dir.path(), "Ancien titre");
    let book = add_book(&db, "Ancien titre", &path);
    embed(&db, book.files[0].id, None).unwrap();
    let before = file_of(&db, &book);

    let mut book = db.read(|c| books::load(c, book.id)).unwrap().unwrap();
    book.title = "Nouveau titre".into();
    write_file_metadata(&db, &book).unwrap();

    let after = file_of(&db, &book);
    assert!(after.is_embedded());
    assert_ne!(after.sha256, before.sha256);
    let copy = local_path(&db, &after).unwrap();
    assert_eq!(hash_file(&copy).unwrap().0, after.sha256);
    assert_eq!(
        formats::metadata(Format::Epub, &copy).title,
        "Nouveau titre"
    );
}

#[test]
fn a_removed_book_sends_a_copy_to_the_trash_and_its_bytes_go() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(common::db());
    let own = dir.path().join("conte.epub");
    write(&own, b"conte");
    let book = add_book(&db, "Conte", &own);
    embed(&db, book.files[0].id, None).unwrap();
    fs::remove_file(&own).unwrap();

    let mut catalog = Catalog::new(
        db.clone(),
        reliure_core::settings::Settings::default(),
        dir.path().join("covers"),
    );
    catalog.trash = |path| {
        assert_eq!(path.file_name().unwrap(), "conte.epub");
        assert_eq!(fs::read(path)?, b"conte");
        Ok(fs::remove_file(path)?)
    };
    let removed = remove_book(&catalog, book.id).unwrap();
    assert_eq!(removed.trashed, 1);
    assert_eq!(common::count(&db, "file_data"), 0);
}

#[test]
fn the_database_mode_imports_into_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    let source = epub(&dir.path().join("src"), "Importé");
    let config = ImportConfig::new(
        ImportMode::Embed,
        dir.path().join("Library"),
        dir.path().join("covers"),
    );
    let summary = import(
        &db,
        &config,
        vec![source.clone()],
        &AtomicBool::new(false),
        |_| {},
    );
    assert_eq!(summary.imported, 1);
    assert!(source.exists(), "the original stays");
    assert!(
        !dir.path().join("Library").exists(),
        "nothing copied on disk"
    );
    let id: i64 = db
        .read(|c| Ok(c.query_row("SELECT id FROM book", [], |r| r.get(0))?))
        .unwrap();
    let file = db.read(|c| books::load(c, id)).unwrap().unwrap().files[0].clone();
    assert!(file.is_embedded());
    assert_eq!(file.file_name(), "book.epub");
    assert_eq!(
        fs::read(local_path(&db, &file).unwrap()).unwrap(),
        fs::read(&source).unwrap()
    );
}

#[test]
fn every_file_goes_in_and_out_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::db();
    let library = dir.path().join("Library");
    let library_dir = library.to_string_lossy().into_owned();
    let (a, b) = (library.join("A/a.epub"), library.join("B/b.epub"));
    write(&a, b"premier");
    write(&b, b"second");
    let books = [add_book(&db, "A", &a), add_book(&db, "B", &b)];
    let mut seen = Vec::new();
    let result = embed_all(&db, &library_dir, |done, total| seen.push((done, total))).unwrap();
    assert_eq!((result.done, result.failed), (2, 0));
    assert_eq!(seen, [(1, 2), (2, 2)]);
    assert!(books.iter().all(|b| file_of(&db, b).is_embedded()));

    let result = extract_all(&db, &library_dir, |_, _| {}).unwrap();
    assert_eq!((result.done, result.failed), (2, 0));
    for book in &books {
        let file = file_of(&db, book);
        assert!(!file.is_embedded());
        assert!(Path::new(&file.path).is_file());
    }
    assert_eq!(common::count(&db, "file_data"), 0);
}
