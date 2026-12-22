//! The watched folder: what gets imported, what gets deleted, and the thread end to end.

mod common;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use reliure_core::library::{ImportMode, Outcome};
use reliure_core::settings::Settings;
use reliure_core::watch_folder::{self, Event, Watcher};
use zip::write::{SimpleFileOptions, ZipWriter};

fn epub(dir: &Path, name: &str, title: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    let mut zip = ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    let mut add = |n: &str, c: &str| {
        zip.start_file(n, SimpleFileOptions::default()).unwrap();
        zip.write_all(c.as_bytes()).unwrap();
    };
    add(
        "META-INF/container.xml",
        r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
    );
    add(
        "content.opf",
        &format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="u"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:creator>Ada</dc:creator></metadata><manifest><item id="c" href="c.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c"/></spine></package>"#
        ),
    );
    add("c.xhtml", &format!("<html><body>{title}</body></html>"));
    zip.finish().unwrap();
    path
}

struct Setup {
    root: tempfile::TempDir,
    db: Arc<reliure_core::db::Db>,
    settings: Settings,
}

impl Setup {
    fn new(mode: ImportMode, delete_source: bool) -> Setup {
        let root = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        settings.import_mode = mode;
        settings.library_dir = root.path().join("Library").to_string_lossy().into();
        settings.watch_folder_enabled = true;
        settings.watch_folder_dir = root.path().join("Watched").to_string_lossy().into();
        settings.watch_folder_delay_seconds = 1;
        settings.watch_folder_delete_source = delete_source;
        std::fs::create_dir_all(root.path().join("Watched")).unwrap();
        Setup {
            db: Arc::new(common::db()),
            settings,
            root,
        }
    }

    fn watched(&self) -> PathBuf {
        self.root.path().join("Watched")
    }

    fn covers(&self) -> PathBuf {
        self.root.path().join("covers")
    }

    fn import(&self, path: &Path) -> anyhow::Result<Outcome> {
        watch_folder::import_file(&self.db, &self.settings, &self.covers(), path)
    }
}

#[test]
fn the_source_is_deleted_after_a_copy_import_when_asked() {
    let setup = Setup::new(ImportMode::Copy, true);
    let source = epub(&setup.watched(), "a.epub", "Alpha");
    assert_eq!(setup.import(&source).unwrap(), Outcome::Imported);
    assert!(!source.exists());
    assert_eq!(common::count(&setup.db, "book"), 1);
    let library = PathBuf::from(&setup.settings.library_dir);
    assert!(library.join("Ada").join("Alpha").is_dir());
}

#[test]
fn a_duplicate_counts_as_done_and_its_source_goes_too() {
    let setup = Setup::new(ImportMode::Copy, true);
    let first = epub(&setup.watched(), "a.epub", "Alpha");
    let second = setup.root.path().join("Other").join("copy.epub");
    std::fs::create_dir_all(second.parent().unwrap()).unwrap();
    std::fs::copy(&first, &second).unwrap();
    setup.import(&first).unwrap();
    assert_eq!(setup.import(&second).unwrap(), Outcome::Duplicate);
    assert!(!second.exists());
    assert_eq!(common::count(&setup.db, "book"), 1);
}

#[test]
fn without_the_option_or_in_reference_mode_the_source_stays() {
    for (mode, delete) in [(ImportMode::Copy, false), (ImportMode::Reference, true)] {
        let setup = Setup::new(mode, delete);
        let source = epub(&setup.watched(), "a.epub", "Alpha");
        assert_eq!(setup.import(&source).unwrap(), Outcome::Imported);
        assert!(source.exists(), "{mode:?} delete={delete}");
    }
}

#[test]
fn the_source_stays_when_the_import_fails() {
    let mut setup = Setup::new(ImportMode::Copy, true);
    // The library "folder" is a file: nothing can be copied there.
    let blocker = setup.root.path().join("not-a-folder");
    std::fs::write(&blocker, "x").unwrap();
    setup.settings.library_dir = blocker.to_string_lossy().into();
    let source = epub(&setup.watched(), "a.epub", "Alpha");
    assert!(setup.import(&source).is_err());
    assert!(source.exists());
    assert_eq!(common::count(&setup.db, "book"), 0);
}

#[test]
fn what_is_under_the_library_folder_is_ignored_in_copy_mode_only() {
    let mut setup = Setup::new(ImportMode::Copy, false);
    // The watched folder contains the library.
    setup.settings.watch_folder_dir = setup.root.path().to_string_lossy().into();
    epub(&setup.watched(), "outside.epub", "Outside");
    epub(
        &PathBuf::from(&setup.settings.library_dir).join("Ada"),
        "inside.epub",
        "Inside",
    );
    let names = |settings: &Settings| -> Vec<String> {
        watch_folder::list(Path::new(&settings.watch_folder_dir), settings)
            .unwrap()
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(names(&setup.settings), ["outside.epub"]);
    setup.settings.import_mode = ImportMode::Reference;
    assert_eq!(names(&setup.settings).len(), 2);
}

#[test]
fn a_missing_folder_is_an_error() {
    let setup = Setup::new(ImportMode::Copy, false);
    let missing = setup.root.path().join("unplugged");
    assert!(watch_folder::list(&missing, &setup.settings).is_err());
}

#[test]
fn the_thread_follows_the_settings_and_imports_a_file_once() {
    let mut setup = Setup::new(ImportMode::Copy, true);
    setup.settings.watch_folder_enabled = false;
    setup.settings.save(&setup.db).unwrap();
    let (sender, receiver) = mpsc::channel();
    let watcher = Watcher::start(Arc::clone(&setup.db), setup.covers(), move |event| {
        let _ = sender.send(event);
    });

    // Switched on while the thread runs; a file is dropped afterwards.
    setup.settings.watch_folder_enabled = true;
    setup.settings.save(&setup.db).unwrap();
    let source = epub(&setup.watched(), "a.epub", "Alpha");

    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut imported = 0;
    let mut running = false;
    while std::time::Instant::now() < deadline && imported == 0 {
        match receiver.recv_timeout(Duration::from_millis(500)) {
            Ok(Event::Imported) => imported += 1,
            Ok(Event::Status(status)) => running |= status.running && status.error.is_none(),
            Err(_) => {}
        }
    }
    assert_eq!(imported, 1);
    assert!(running, "the status said it was looking");
    assert!(!source.exists(), "the source was deleted");
    // Nothing more to import: no second event.
    assert!(
        receiver
            .recv_timeout(Duration::from_secs(5))
            .map_or(true, |event| !matches!(event, Event::Imported))
    );
    assert_eq!(common::count(&setup.db, "book"), 1);
    drop(watcher);
}
