//! Port of `library_service_test.go` and `reading_service_test.go`, plus the risky cases of
//! moving and removing files.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;

use reliure_core::books;
use reliure_core::catalog::{
    BookUpdate, Catalog, ReadingInput, batch_set_series, is_managed, remove_book, set_rating,
    set_reading_state, update_book,
};
use reliure_core::models::{Book, BookFile, Contribution};
use reliure_core::reading;

struct Fixture {
    catalog: Catalog,
    book_id: i64,
    managed: PathBuf,
    external: PathBuf,
    library_dir: PathBuf,
    root: tempfile::TempDir,
}

fn write(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "x").unwrap();
}

fn file(path: &Path, sha: &str) -> BookFile {
    BookFile {
        path: path.to_string_lossy().into(),
        format: "epub".into(),
        size: 1,
        sha256: sha.into(),
        ..BookFile::default()
    }
}

/// One book with a managed file (`Library/Author/Title/Title.epub`) and an external one.
fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let library_dir = root.path().join("Library");
    let managed = library_dir.join("Author").join("Title").join("Title.epub");
    let external = root.path().join("External").join("Title.epub");
    write(&managed);
    write(&external);
    let db = Arc::new(common::db());
    let mut book = Book {
        title: "Title".into(),
        files: vec![file(&managed, "managed"), file(&external, "external")],
        ..Book::default()
    };
    book.authors = vec![common::contribution("Author", "aut", 0)];
    let book_id = db.write(|tx| books::create(tx, &book)).unwrap();
    let mut settings = reliure_core::settings::Settings::default();
    settings.library_dir = library_dir.to_string_lossy().into();
    let mut catalog = Catalog::new(db, settings, root.path().join("covers"));
    catalog.trash = |path| Ok(std::fs::remove_file(path)?);
    Fixture {
        catalog,
        book_id,
        managed,
        external,
        library_dir,
        root,
    }
}

fn load(f: &Fixture) -> Book {
    f.catalog
        .db
        .read(|c| books::load(c, f.book_id))
        .unwrap()
        .unwrap()
}

fn update_of(book: &Book) -> BookUpdate {
    BookUpdate {
        id: book.id,
        title: book.title.clone(),
        authors: book.author_names().iter().map(|s| s.to_string()).collect(),
        ..BookUpdate::default()
    }
}

#[test]
fn managed_means_inside_the_library_by_components() {
    let root = tempfile::tempdir().unwrap();
    let library = root.path().join("Library");
    let lib = library.to_string_lossy().to_string();
    let p = |path: PathBuf| path.to_string_lossy().to_string();
    assert!(is_managed(
        &p(library.join("Author").join("Book").join("book.epub")),
        &lib
    ));
    assert!(!is_managed(&lib, &lib), "the folder itself");
    assert!(
        !is_managed(&format!("{lib}-old/book.epub"), &lib),
        "sibling with the same prefix"
    );
    assert!(!is_managed(
        &p(root.path().join("Elsewhere").join("book.epub")),
        &lib
    ));
    assert!(
        !is_managed(&p(library.join("book.epub")), ""),
        "no library folder"
    );
    assert!(!is_managed("", &lib));
    assert!(
        !is_managed(
            &p(library.join("..").join("Elsewhere").join("a.epub")),
            &lib
        ),
        "dot dot"
    );
}

// ----- removal -----

static TRASHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

#[test]
fn removing_trashes_only_managed_files() {
    let mut f = fixture();
    f.catalog.trash = |path| {
        TRASHED.lock().unwrap().push(path.to_path_buf());
        Ok(std::fs::remove_file(path)?)
    };
    let result = remove_book(&f.catalog, f.book_id).unwrap();
    assert_eq!((result.trashed, result.kept), (1, 1));
    assert_eq!(*TRASHED.lock().unwrap(), [f.managed.clone()]);
    assert!(!f.managed.exists());
    assert!(f.external.exists());
    assert!(
        f.catalog
            .db
            .read(|c| books::load(c, f.book_id))
            .unwrap()
            .is_none()
    );
}

#[test]
fn the_book_stays_when_the_trash_fails() {
    let mut f = fixture();
    f.catalog.trash = |_| anyhow::bail!("trash failed");
    assert!(remove_book(&f.catalog, f.book_id).is_err());
    assert!(load(&f).title == "Title");
    assert!(f.managed.exists() && f.external.exists());
}

#[test]
fn a_managed_file_already_gone_does_not_block_the_removal() {
    let f = fixture();
    std::fs::remove_file(&f.managed).unwrap();
    let result = remove_book(&f.catalog, f.book_id).unwrap();
    assert_eq!((result.trashed, result.kept), (0, 1));
}

#[test]
fn removing_deletes_the_cover_thumbnail() {
    let f = fixture();
    std::fs::create_dir_all(&f.catalog.covers_dir).unwrap();
    std::fs::write(f.catalog.covers_dir.join("1.jpg"), "x").unwrap();
    f.catalog
        .db
        .write(|tx| books::set_cover(tx, f.book_id, "1.jpg"))
        .unwrap();
    remove_book(&f.catalog, f.book_id).unwrap();
    assert!(!f.catalog.covers_dir.join("1.jpg").exists());
}

// ----- update -----

#[test]
fn a_new_title_and_author_move_the_managed_file_only() {
    let f = fixture();
    let update = BookUpdate {
        title: "New Title".into(),
        authors: vec!["New Author".into()],
        series: "Cycle".into(),
        series_index: "2,5".into(),
        tags: vec!["edited".into(), "Edited".into(), "test".into()],
        language: "fr".into(),
        ..update_of(&load(&f))
    };
    update_book(&f.catalog, &update).unwrap();
    let wanted = f
        .library_dir
        .join("New Author")
        .join("New Title")
        .join("New Title.epub");
    assert!(wanted.exists());
    assert!(!f.managed.exists());
    assert!(
        !f.library_dir.join("Author").exists(),
        "empty parents are removed"
    );
    assert!(f.library_dir.exists(), "never the library itself");
    assert!(f.external.exists());
    let book = load(&f);
    let paths: Vec<&str> = book.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&wanted.to_string_lossy().as_ref()));
    assert!(paths.contains(&f.external.to_string_lossy().as_ref()));
    assert_eq!((book.series_index, book.tags.len()), (Some(2.5), 2));
}

#[test]
fn a_taken_target_gets_a_number() {
    let f = fixture();
    let other = f
        .library_dir
        .join("New Author")
        .join("New Title")
        .join("New Title.epub");
    write(&other);
    update_book(
        &f.catalog,
        &BookUpdate {
            title: "New Title".into(),
            authors: vec!["New Author".into()],
            ..update_of(&load(&f))
        },
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "x");
    assert!(other.with_file_name("New Title (2).epub").exists());
}

#[test]
fn a_change_of_case_only_keeps_one_file_and_no_number() {
    let f = fixture();
    update_book(
        &f.catalog,
        &BookUpdate {
            title: "TITLE".into(),
            authors: vec!["author".into()],
            ..update_of(&load(&f))
        },
    )
    .unwrap();
    let book = load(&f);
    let path = &book
        .files
        .iter()
        .find(|file| file.sha256 == "managed")
        .unwrap()
        .path;
    assert!(!path.contains("(2)"), "{path}");
    assert!(Path::new(path).exists(), "{path}");
    assert_eq!(book.title, "TITLE");
}

#[test]
fn roles_other_than_author_survive_a_title_change() {
    let f = fixture();
    let mut book = load(&f);
    book.authors = vec![
        common::contribution("Author", "aut", 0),
        common::contribution("Translator", "trl", 1),
        common::contribution("Contributor", "ctb", 2),
    ];
    f.catalog.db.write(|tx| books::update(tx, &book)).unwrap();
    update_book(
        &f.catalog,
        &BookUpdate {
            title: "Another".into(),
            authors: vec![
                "Author".into(),
                "translator".into(),
                "Contributor".into(),
                "Brand New".into(),
            ],
            ..update_of(&book)
        },
    )
    .unwrap();
    let roles: Vec<(String, String)> = load(&f)
        .authors
        .into_iter()
        .map(|c: Contribution| (c.author.name, c.role))
        .collect();
    assert_eq!(
        roles,
        [
            ("Author".into(), "aut".into()),
            ("translator".into(), "trl".into()),
            ("Contributor".into(), "ctb".into()),
            ("Brand New".into(), "aut".into())
        ]
    );
}

#[test]
fn an_invalid_update_changes_nothing() {
    let f = fixture();
    let book = load(&f);
    assert!(
        update_book(
            &f.catalog,
            &BookUpdate {
                title: "  ".into(),
                ..update_of(&book)
            }
        )
        .is_err()
    );
    for bad in ["abc", "NaN", "inf", "1.2.3"] {
        assert!(
            update_book(
                &f.catalog,
                &BookUpdate {
                    series: "S".into(),
                    series_index: bad.into(),
                    ..update_of(&book)
                }
            )
            .is_err(),
            "{bad}"
        );
    }
    assert!(
        update_book(
            &f.catalog,
            &BookUpdate {
                id: 999,
                ..update_of(&book)
            }
        )
        .is_err()
    );
    assert_eq!(load(&f).title, "Title");
    assert!(f.managed.exists());
}

#[cfg(unix)]
#[test]
fn a_move_that_cannot_happen_restores_files_and_database() {
    use std::os::unix::fs::PermissionsExt as _;
    let f = fixture();
    // The author folder of the target is read-only: creating the title folder fails.
    let author_dir = f.library_dir.join("New Author");
    std::fs::create_dir_all(&author_dir).unwrap();
    std::fs::set_permissions(&author_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let denied = std::fs::create_dir(author_dir.join("probe")).is_err();
    let result = update_book(
        &f.catalog,
        &BookUpdate {
            title: "New Title".into(),
            authors: vec!["New Author".into()],
            tags: vec!["t".into()],
            ..update_of(&load(&f))
        },
    );
    std::fs::set_permissions(&author_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    if !denied {
        return; // running with rights that ignore permissions (root)
    }
    assert!(result.is_err());
    assert!(f.managed.exists(), "the file is back");
    let book = load(&f);
    assert_eq!(
        (book.title.as_str(), book.tags.len()),
        ("Title", 0),
        "the old metadata are back"
    );
    assert_eq!(book.author_names(), ["Author"]);
    assert!(
        book.files
            .iter()
            .any(|file| file.path == f.managed.to_string_lossy())
    );
}

#[test]
fn metadata_are_written_into_the_epub_only_when_enabled() {
    let mut f = fixture();
    let real = f
        .root
        .path()
        .join("Library")
        .join("Author")
        .join("Title")
        .join("Title.epub");
    let source = common::epub::build_epub(
        f.root.path(),
        "content.opf",
        common::epub::EPUB2_OPF,
        &[],
        true,
    );
    std::fs::copy(&source, &real).unwrap();
    update_book(
        &f.catalog,
        &BookUpdate {
            title: "Title".into(),
            description: "A".into(),
            ..update_of(&load(&f))
        },
    )
    .unwrap();
    let md = reliure_core::formats::metadata(reliure_core::formats::Format::Epub, &real);
    assert_eq!(
        md.title, "La Main gauche de la nuit",
        "not written by default"
    );
    f.catalog.settings.write_metadata_to_file = true;
    update_book(
        &f.catalog,
        &BookUpdate {
            title: "Title".into(),
            ..update_of(&load(&f))
        },
    )
    .unwrap();
    let md = reliure_core::formats::metadata(reliure_core::formats::Format::Epub, &real);
    assert_eq!(md.title, "Title");
}

// ----- batch -----

#[test]
fn a_batch_numbers_the_series_in_order_and_is_all_or_nothing() {
    let f = fixture();
    let second = f
        .catalog
        .db
        .write(|tx| books::create(tx, &common::titled("Second")))
        .unwrap();
    batch_set_series(&f.catalog, &[f.book_id, second], "Batch Cycle", Some(4.0)).unwrap();
    let get = |id| f.catalog.db.read(|c| books::load(c, id)).unwrap().unwrap();
    assert_eq!(
        (
            get(f.book_id).series.unwrap().name,
            get(f.book_id).series_index
        ),
        ("Batch Cycle".into(), Some(4.0))
    );
    assert_eq!(get(second).series_index, Some(5.0));
    // A missing id undoes the whole batch.
    assert!(batch_set_series(&f.catalog, &[f.book_id, 9999], "Other", None).is_err());
    assert_eq!(get(f.book_id).series.unwrap().name, "Batch Cycle");
    // An empty series clears.
    batch_set_series(&f.catalog, &[f.book_id], "", None).unwrap();
    assert!(get(f.book_id).series.is_none() && get(f.book_id).series_index.is_none());
    assert!(batch_set_series(&f.catalog, &[], "S", None).is_err());
}

// ----- reading -----

#[test]
fn the_reading_state_is_set_by_hand() {
    let f = fixture();
    let state = || f.catalog.db.read(|c| reading::state(c, f.book_id)).unwrap();
    let input = |status: &str, percent: f64, page: i64, total: i64| ReadingInput {
        status: status.into(),
        percent,
        page,
        total_pages: total,
        clear: false,
    };

    set_reading_state(&f.catalog, f.book_id, &input("reading", 0.25, 0, 0)).unwrap();
    assert_eq!(
        (state().unwrap().status, state().unwrap().percent),
        ("reading".into(), 0.25)
    );

    set_reading_state(&f.catalog, f.book_id, &input("", 0.0, 120, 240)).unwrap();
    let s = state().unwrap();
    assert_eq!(
        (s.pages, s.percent, s.status.as_str()),
        (240, 0.5, "reading")
    );
    assert_eq!(s.last_read_at.len(), 10, "{}", s.last_read_at);

    set_rating(&f.catalog, f.book_id, 4).unwrap();
    set_reading_state(&f.catalog, f.book_id, &input("complete", 0.1, 0, 0)).unwrap();
    let s = state().unwrap();
    assert_eq!(
        (s.status.as_str(), s.percent, s.rating, s.rating_manual),
        ("complete", 1.0, 4, true)
    );

    set_reading_state(&f.catalog, f.book_id, &input("", 7.0, 0, 0)).unwrap();
    assert_eq!(state().unwrap().percent, 1.0, "clamped");

    set_reading_state(
        &f.catalog,
        f.book_id,
        &ReadingInput {
            clear: true,
            ..ReadingInput::default()
        },
    )
    .unwrap();
    assert!(state().is_none());
}

// ----- quick edit -----

use reliure_core::catalog::{RowFailure, quick_rows, quick_save, split_quick_list};
use reliure_core::snapshot::Library;

fn quick_rows_of(f: &Fixture) -> Vec<reliure_core::catalog::QuickRow> {
    quick_rows(&f.catalog.db.read(Library::load).unwrap())
}

#[test]
fn quick_rows_are_saved_and_the_new_date_allows_a_second_save() {
    let f = fixture();
    let mut rows = quick_rows_of(&f);
    assert_eq!(
        (rows.len(), rows[0].id, rows[0].title.as_str()),
        (1, f.book_id, "Title")
    );
    rows[0].title = "Edited".into();
    rows[0].authors = "Ada Lovelace; Grace Hopper\nA, b".into();
    rows[0].tags = "math, computing".into();
    rows[0].series = "Pioneers".into();
    rows[0].series_index = "1".into();
    let result = quick_save(&f.catalog, &rows);
    assert_eq!((result.updated, result.failed), (1, 0));
    let book = load(&f);
    assert_eq!(book.title, "Edited");
    assert_eq!(
        book.author_names(),
        ["Ada Lovelace", "Grace Hopper", "A", "b"]
    );
    assert_eq!(
        (
            book.series.unwrap().name,
            book.series_index,
            book.tags.len()
        ),
        ("Pioneers".into(), Some(1.0), 2)
    );
    // The description is not in the table and survives.
    // Saving again with the date returned works; with the old date it is a conflict.
    rows[0].updated_at = result.rows[0].1.clone();
    rows[0].title = "Edited twice".into();
    assert_eq!(quick_save(&f.catalog, &rows).updated, 1);
}

#[test]
fn a_changed_book_is_a_conflict_for_its_row_only() {
    let f = fixture();
    let second = f
        .catalog
        .db
        .write(|tx| books::create(tx, &common::titled("Second")))
        .unwrap();
    let mut rows = quick_rows_of(&f);
    assert_eq!(rows.len(), 2);
    let stale = rows.iter().position(|r| r.id == f.book_id).unwrap();
    rows[stale].updated_at = "2000-01-01T00:00:00Z".into();
    rows[stale].title = "Should Not Save".into();
    let good = rows.iter().position(|r| r.id == second).unwrap();
    rows[good].title = "Second saved".into();
    let result = quick_save(&f.catalog, &rows);
    assert_eq!((result.updated, result.failed), (1, 1));
    assert_eq!(result.errors, [(f.book_id, RowFailure::Conflict)]);
    assert_eq!(load(&f).title, "Title");
}

#[test]
fn an_invalid_row_fails_alone() {
    let f = fixture();
    let second = f
        .catalog
        .db
        .write(|tx| books::create(tx, &common::titled("Second")))
        .unwrap();
    let mut rows = quick_rows_of(&f);
    for row in &mut rows {
        if row.id == f.book_id {
            row.series = "S".into();
            row.series_index = "abc".into();
        } else {
            row.title = "Fine".into();
        }
    }
    let result = quick_save(&f.catalog, &rows);
    assert_eq!((result.updated, result.failed), (1, 1));
    assert!(
        matches!(&result.errors[0], (id, RowFailure::Other(m)) if *id == f.book_id && m.contains("series index"))
    );
    assert_eq!(
        f.catalog
            .db
            .read(|c| books::load(c, second))
            .unwrap()
            .unwrap()
            .title,
        "Fine"
    );
}

#[test]
fn quick_lists_split_on_commas_semicolons_and_lines() {
    assert_eq!(split_quick_list("a, b;c\n d ,, "), ["a", "b", "c", "d"]);
}
