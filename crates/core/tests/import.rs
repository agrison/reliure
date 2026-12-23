//! Importing books, paths on the reader and metadata written back into files.

mod common;

use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use reliure_core::books;
use reliure_core::db::Db;
use reliure_core::formats::{self, Format};
use reliure_core::library::remote_path;
use reliure_core::library::{
    ImportConfig, ImportMode, Outcome, Progress, Summary, import, sanitize, scan,
    write_file_metadata,
};
use reliure_core::models::{Author, Book, BookFile, Contribution, Series, Tag};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

struct Setup {
    db: Db,
    config: ImportConfig,
    root: tempfile::TempDir,
}

fn setup(merge: bool) -> Setup {
    let root = tempfile::tempdir().unwrap();
    let mut config = ImportConfig::new(
        ImportMode::Copy,
        root.path().join("Library"),
        root.path().join("covers"),
    );
    config.thumbnail_max = 120;
    config.workers = 4;
    config.merge = merge;
    Setup {
        db: common::db(),
        config,
        root,
    }
}

fn run(setup: &Setup, paths: Vec<PathBuf>) -> Summary {
    import(
        &setup.db,
        &setup.config,
        paths,
        &AtomicBool::new(false),
        |_| {},
    )
}

fn all_books(db: &Db) -> Vec<Book> {
    let ids: Vec<i64> = db
        .read(|c| {
            Ok(c.prepare("SELECT id FROM book ORDER BY id")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?)
        })
        .unwrap();
    ids.into_iter()
        .map(|id| db.read(|c| books::load(c, id)).unwrap().unwrap())
        .collect()
}

fn png_cover() -> Vec<u8> {
    let image = image::RgbImage::from_fn(60, 90, |x, y| {
        image::Rgb([(x * 4) as u8, (y * 2) as u8, 200])
    });
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A valid EPUB; `filler` changes the bytes (so the SHA-256) of otherwise identical books.
fn make_epub(
    dir: &Path,
    name: &str,
    title: &str,
    author: &str,
    series: &str,
    filler: &str,
    cover: Option<&[u8]>,
) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let mut meta = String::new();
    if !series.is_empty() {
        meta += &format!(
            r#"<meta name="calibre:series" content="{series}"/><meta name="calibre:series_index" content="1"/>"#
        );
    }
    let mut manifest = String::new();
    if cover.is_some() {
        meta += r#"<meta name="cover" content="cov"/>"#;
        manifest = r#"<item id="cov" href="cover.png" media-type="image/png"/>"#.into();
    }
    let opf = format!(
        r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>{title}</dc:title><dc:creator opf:role="aut">{author}</dc:creator><dc:language>fr</dc:language>{meta}
  </metadata>
  <manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/>{manifest}</manifest>
  <spine><itemref idref="c"/></spine>
</package>"#
    );
    let path = dir.join(name);
    let mut zip = ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    let mut add = |n: &str, c: &[u8]| {
        zip.start_file(n, SimpleFileOptions::default()).unwrap();
        zip.write_all(c).unwrap();
    };
    add("META-INF/container.xml", br#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#);
    add("content.opf", opf.as_bytes());
    add(
        "c.xhtml",
        format!("<html><body>{filler}</body></html>").as_bytes(),
    );
    if let Some(cover) = cover {
        add("cover.png", cover);
    }
    zip.finish().unwrap();
    path
}

fn make_pdf(dir: &Path, name: &str, title: &str, author: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(
        &path,
        format!("%PDF-1.7\n1 0 obj\n<< /Title ({title}) /Author ({author}) >>\nendobj\n%%EOF\n"),
    )
    .unwrap();
    path
}

#[test]
fn a_book_is_created_with_its_copy_and_its_cover() {
    let s = setup(true);
    let src = make_epub(
        &s.root.path().join("in"),
        "book.epub",
        "Dune",
        "Frank Herbert",
        "Dune",
        "x",
        Some(&png_cover()),
    );
    let summary = run(&s, vec![src]);
    assert_eq!((summary.imported, summary.total), (1, 1));
    let books = all_books(&s.db);
    let book = &books[0];
    assert_eq!(book.title, "Dune");
    assert_eq!(book.authors[0].author.name, "Frank Herbert");
    assert_eq!(book.series.as_ref().unwrap().name, "Dune");
    let want = s
        .config
        .library_dir
        .join("Frank Herbert")
        .join("Dune")
        .join("Dune.epub");
    assert_eq!(book.files[0].path, want.to_string_lossy());
    assert!(want.exists());
    assert_eq!(book.cover_path, format!("{}.jpg", book.id));
    assert!(s.config.covers_dir.join(&book.cover_path).exists());
    assert_eq!(book.files[0].sha256.len(), 64);
}

#[test]
fn a_pdf_becomes_an_editable_book() {
    let s = setup(true);
    let src = make_pdf(
        &s.root.path().join("in"),
        "paper.pdf",
        "Designing Data-Intensive Applications",
        "Martin Kleppmann",
    );
    assert_eq!(run(&s, vec![src]).imported, 1);
    let mut book = all_books(&s.db).remove(0);
    assert_eq!(book.files[0].format, "pdf");
    let want = s
        .config
        .library_dir
        .join("Martin Kleppmann")
        .join("Designing Data-Intensive Applications")
        .join("Designing Data-Intensive Applications.pdf");
    assert_eq!(book.files[0].path, want.to_string_lossy());
    book.title = "DDIA".into();
    book.tags = vec![common::tag("architecture")];
    s.db.write(|tx| books::update(tx, &book)).unwrap();
    let updated = all_books(&s.db).remove(0);
    assert_eq!(
        (updated.title.as_str(), updated.tags[0].name.as_str()),
        ("DDIA", "architecture")
    );
}

#[test]
fn reference_mode_indexes_in_place_and_keeps_the_original() {
    let mut s = setup(true);
    s.config.mode = ImportMode::Reference;
    let src = make_epub(
        &s.root.path().join("MyBooks"),
        "orig.epub",
        "Solaris",
        "Stanislas Lem",
        "",
        "x",
        Some(&png_cover()),
    );
    assert_eq!(run(&s, vec![src.clone()]).imported, 1);
    let book = all_books(&s.db).remove(0);
    assert_eq!(book.files[0].path, src.to_string_lossy());
    assert!(src.exists());
    assert!(
        !book.cover_path.is_empty(),
        "the cover is cached in both modes"
    );
    assert!(!s.config.library_dir.exists(), "nothing is copied");
    assert_eq!(run(&s, vec![src]).duplicates, 1);
}

#[test]
fn a_database_failure_keeps_the_original_in_reference_mode() {
    let mut s = setup(true);
    s.config.mode = ImportMode::Reference;
    let src = make_epub(&s.root.path().join("in"), "x.epub", "T", "A", "", "x", None);
    s.db.write(|tx| Ok(tx.execute_batch("DROP TABLE book_tag; DROP TABLE book_author;")?))
        .unwrap();
    let summary = run(&s, vec![src.clone()]);
    assert_eq!(summary.failed, 1);
    assert!(src.exists(), "the user's file must survive a failed import");
}

#[test]
fn a_database_failure_removes_the_copy_but_not_the_original() {
    let s = setup(true);
    let src = make_epub(&s.root.path().join("in"), "x.epub", "T", "A", "", "x", None);
    s.db.write(|tx| Ok(tx.execute_batch("DROP TABLE book_tag; DROP TABLE book_author;")?))
        .unwrap();
    assert_eq!(run(&s, vec![src.clone()]).failed, 1);
    assert!(src.exists());
    assert!(
        !s.config
            .library_dir
            .join("A")
            .join("T")
            .join("T.epub")
            .exists()
    );
}

#[test]
fn an_identical_file_is_a_duplicate() {
    let s = setup(true);
    let src = make_epub(
        &s.root.path().join("in"),
        "book.epub",
        "1984",
        "George Orwell",
        "",
        "same",
        None,
    );
    run(&s, vec![src.clone()]);
    let summary = run(&s, vec![src]);
    assert_eq!((summary.duplicates, summary.imported), (1, 0));
    assert_eq!(all_books(&s.db).len(), 1);
}

#[test]
fn two_identical_files_in_one_import_give_one_book_and_one_duplicate() {
    let s = setup(true);
    let dir = s.root.path().join("in");
    let a = make_epub(&dir, "a.epub", "Twin", "Same", "", "same", None);
    let b = dir.join("b.epub");
    std::fs::copy(&a, &b).unwrap();
    let summary = run(&s, vec![a, b]);
    assert_eq!((summary.imported, summary.duplicates), (1, 1));
}

#[test]
fn the_same_title_and_author_attach_as_another_file() {
    let s = setup(true);
    let dir = s.root.path().join("in");
    let a = make_epub(
        &dir,
        "a.epub",
        "Neuromancer",
        "William Gibson",
        "",
        "content-A",
        None,
    );
    let b = make_epub(
        &dir,
        "b.epub",
        "Neuromancer",
        "William Gibson",
        "",
        "content-B-different",
        Some(&png_cover()),
    );
    let summary = run(&s, vec![a, b]);
    assert_eq!((summary.imported, summary.attached), (1, 1));
    let books = all_books(&s.db);
    assert_eq!((books.len(), books[0].files.len()), (1, 2));
    assert!(
        !books[0].cover_path.is_empty(),
        "the second file brings the missing cover"
    );
}

#[test]
fn without_merge_two_books_with_distinct_files_are_created() {
    let s = setup(false);
    let dir = s.root.path().join("in");
    let a = make_epub(&dir, "a.epub", "Hyperion", "Dan Simmons", "", "A", None);
    let b = make_epub(
        &dir,
        "b.epub",
        "Hyperion",
        "Dan Simmons",
        "",
        "B-diff",
        None,
    );
    assert_eq!(run(&s, vec![a, b]).imported, 2);
    let books = all_books(&s.db);
    assert_eq!(books.len(), 2);
    assert_ne!(books[0].files[0].path, books[1].files[0].path);
    assert!(books[1].files[0].path.ends_with("Hyperion (2).epub"));
}

#[test]
fn progress_is_reported_once_per_file() {
    let s = setup(true);
    let paths: Vec<PathBuf> = (0..25)
        .map(|i| {
            make_epub(
                &s.root.path().join("in"),
                &format!("b{i:02}.epub"),
                &format!("Title {i:02}"),
                &format!("Author {i:02}"),
                "",
                "f",
                None,
            )
        })
        .collect();
    let mut dones = Vec::new();
    let summary = import(
        &s.db,
        &s.config,
        paths,
        &AtomicBool::new(false),
        |p: Progress| {
            assert_eq!(p.total, 25);
            dones.push(p.done);
        },
    );
    assert_eq!((summary.imported, summary.cancelled), (25, false));
    assert_eq!(
        dones,
        (1..=25).collect::<Vec<_>>(),
        "Done counts 1..n in order"
    );
    assert_eq!(all_books(&s.db).len(), 25);
}

#[test]
fn a_broken_epub_is_imported_degraded_and_an_unsupported_file_fails() {
    let s = setup(true);
    let broken = s.root.path().join("Broken Book.epub");
    std::fs::write(&broken, "garbage").unwrap();
    let unsupported = s.root.path().join("notes.txt");
    std::fs::write(&unsupported, "hi").unwrap();
    let mut seen = Vec::new();
    let summary = import(
        &s.db,
        &s.config,
        vec![broken, unsupported],
        &AtomicBool::new(false),
        |p| seen.push(p),
    );
    assert_eq!((summary.imported, summary.failed), (1, 1));
    let by_name = |name: &str| seen.iter().find(|p| p.path.ends_with(name)).unwrap();
    assert_eq!(by_name("Broken Book.epub").outcome, Outcome::Imported);
    assert_eq!(by_name("Broken Book.epub").title, "Broken Book");
    assert_eq!(by_name("notes.txt").outcome, Outcome::Failed);
    assert!(by_name("notes.txt").error.is_some());
}

#[test]
fn a_cancelled_import_does_nothing() {
    let s = setup(true);
    let src = make_epub(&s.root.path().join("in"), "b.epub", "T", "A", "", "f", None);
    let summary = import(&s.db, &s.config, vec![src], &AtomicBool::new(true), |_| {
        panic!("no progress expected")
    });
    assert_eq!((summary.total, summary.cancelled), (0, true));
    assert!(all_books(&s.db).is_empty());
}

#[test]
fn cancelling_during_the_import_stops_the_rest() {
    let s = setup(true);
    let paths: Vec<PathBuf> = (0..40)
        .map(|i| {
            make_epub(
                &s.root.path().join("in"),
                &format!("b{i:02}.epub"),
                &format!("T{i}"),
                &format!("A{i}"),
                "",
                "f",
                None,
            )
        })
        .collect();
    let cancel = AtomicBool::new(false);
    let summary = import(&s.db, &s.config, paths, &cancel, |p| {
        if p.done == 3 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(
        summary.cancelled && summary.total >= 3 && summary.total < 40,
        "{summary:?}"
    );
    assert_eq!(all_books(&s.db).len(), summary.total);
}

#[test]
fn scan_is_recursive_sorted_and_skips_hidden_folders() {
    let s = setup(true);
    let src = s.root.path().join("src");
    make_epub(&src, "a.epub", "A", "X", "", "f", None);
    make_pdf(&src.join("sub"), "b.pdf", "B", "Y");
    std::fs::write(src.join("readme.txt"), "x").unwrap();
    make_epub(&src.join(".hidden"), "c.epub", "C", "Z", "", "f", None);
    let found = scan(&src).unwrap();
    assert_eq!(found, [src.join("a.epub"), src.join("sub").join("b.pdf")]);
    assert!(scan(&src.join("missing")).is_err());
}

#[test]
fn names_are_made_safe_for_the_file_system() {
    for (input, expected) in [
        ("Normal Title", "Normal Title"),
        ("a/b:c*d?", "a_b_c_d_"),
        ("  trailing dots.. ", "trailing dots"),
        ("", "_"),
        ("   ", "_"),
        ("a\u{1}b", "a_b"),
    ] {
        assert_eq!(sanitize(input), expected, "{input:?}");
    }
    assert_eq!(sanitize(&"é".repeat(300)).chars().count(), 150);
}

// ----- remote path -----

fn dune() -> Book {
    Book {
        title: "Dune: Messiah".into(),
        language: "fr".into(),
        series_index: Some(3.0),
        series: Some(Series {
            name: "Dune".into(),
            ..Series::default()
        }),
        authors: vec![Contribution {
            author: Author {
                name: "Frank Herbert".into(),
                ..Author::default()
            },
            ..Contribution::default()
        }],
        tags: vec![Tag {
            name: "SF".into(),
            ..Tag::default()
        }],
        ..Book::default()
    }
}

#[test]
fn the_remote_path_expands_variables() {
    assert_eq!(
        remote_path::render("{authors}/{series}/{series_index} {title}", &dune()),
        "Frank Herbert/Dune/03 Dune_ Messiah"
    );
    assert_eq!(
        remote_path::render("{tags} - {author} ({language})", &dune()),
        "SF - Frank Herbert (fr)"
    );
    let mut half = dune();
    half.series_index = Some(2.5);
    assert_eq!(remote_path::render("{series_index}", &half), "2.5");
}

#[test]
fn the_remote_path_drops_empty_segments_and_has_a_default() {
    let alone = Book {
        title: "Standalone".into(),
        ..Book::default()
    };
    assert_eq!(
        remote_path::render("{authors}/{series}/{series_index} {title}", &alone),
        "Standalone"
    );
    assert_eq!(remote_path::render("  ", &alone), "Standalone");
    assert_eq!(
        remote_path::render("{series}", &alone),
        "Standalone",
        "nothing left: the title"
    );
}

// ----- metadata writing -----

#[test]
fn metadata_is_written_into_the_epub() {
    let dir = tempfile::tempdir().unwrap();
    let path = make_epub(
        dir.path(),
        "book.epub",
        "Old Title",
        "Old Author",
        "Old Series",
        "x",
        None,
    );
    let book = Book {
        title: "New Title".into(),
        title_sort: "Title, New".into(),
        language: "en".into(),
        authors: vec![Contribution {
            author: Author {
                name: "New Author".into(),
                sort_name: "Author, New".into(),
                ..Author::default()
            },
            role: "aut".into(),
            position: 0,
        }],
        series: Some(Series {
            name: "New Series".into(),
            ..Series::default()
        }),
        series_index: Some(3.0),
        tags: vec![Tag {
            name: "sci-fi".into(),
            ..Tag::default()
        }],
        files: vec![BookFile {
            path: path.to_string_lossy().into(),
            format: "epub".into(),
            ..BookFile::default()
        }],
        ..Book::default()
    };
    write_file_metadata(&common::db(), &book).unwrap();
    let md = formats::metadata(Format::Epub, &path);
    assert_eq!(
        (md.title.as_str(), md.title_sort.as_str()),
        ("New Title", "Title, New")
    );
    assert_eq!(
        (
            md.contributors[0].name.as_str(),
            md.contributors[0].sort_name.as_str()
        ),
        ("New Author", "Author, New")
    );
    assert_eq!(
        (md.series.as_str(), md.series_index),
        ("New Series", Some(3.0))
    );
    assert_eq!(md.tags, ["sci-fi"]);
}

#[test]
fn unknown_files_and_pdfs_are_skipped_when_writing() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = make_pdf(dir.path(), "a.pdf", "T", "A");
    let before = std::fs::read(&pdf).unwrap();
    let book = Book {
        title: "X".into(),
        files: vec![
            BookFile {
                path: "/tmp/whatever.xyz".into(),
                format: "xyz".into(),
                ..BookFile::default()
            },
            BookFile {
                path: pdf.to_string_lossy().into(),
                format: "pdf".into(),
                ..BookFile::default()
            },
        ],
        ..Book::default()
    };
    write_file_metadata(&common::db(), &book).unwrap();
    assert_eq!(std::fs::read(&pdf).unwrap(), before);
}
