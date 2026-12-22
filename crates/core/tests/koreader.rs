mod common;

use std::path::Path;

use reliure_core::device::Entry;
use reliure_core::koreader_sync::{sidecar_lpaths, sync_device, sync_folder};
use reliure_core::models::{Book, BookFile};
use reliure_core::reading;

const SIDECAR: &str = r#"return {
    ["percent_finished"] = 0.5,
    ["doc_props"] = { ["title"] = "Match Me", ["authors"] = "Some Author" },
    ["summary"] = { ["status"] = "reading", ["modified"] = "2026-07-10" },
    ["annotations"] = {
        [1] = { ["text"] = "a highlight", ["chapter"] = "Ch 1", ["datetime"] = "2026-07-09 10:00:00" },
        [2] = { ["text"] = "another", ["note"] = "note!", ["datetime"] = "2026-07-09 11:00:00" },
    },
}"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

#[test]
fn a_folder_sync_matches_and_persists() {
    let db = common::db();
    let book = common::add(&db, &common::authored("Match Me", "Some Author"));
    let other = common::add(&db, &common::authored("Different", "Nobody"));
    let root = tempfile::tempdir().unwrap();
    write(&root.path().join("Match Me.sdr/metadata.epub.lua"), SIDECAR);
    write(
        &root.path().join("Orphan.sdr/metadata.epub.lua"),
        r#"return { ["doc_props"] = { ["title"] = "Not In Library" }, ["percent_finished"] = 0.1 }"#,
    );
    let library = common::load_library(&db);
    let result = sync_folder(&db, &library, root.path()).unwrap();
    assert_eq!(
        (result.scanned, result.matched, result.unmatched),
        (2, 1, 1)
    );
    assert_eq!((result.annotations, result.updated), (2, 1));
    db.read(|conn| {
        let state = reading::state(conn, book)?.unwrap();
        assert_eq!((state.percent, state.status.as_str()), (0.5, "reading"));
        assert!(reading::state(conn, other)?.is_none());
        assert_eq!(reading::annotations(conn, book)?.len(), 2);
        Ok(())
    })
    .unwrap();
    // A second run changes nothing and creates no duplicate.
    let again = sync_folder(&db, &library, root.path()).unwrap();
    assert_eq!((again.updated, again.annotations), (0, 2));
    assert_eq!(common::count(&db, "annotation"), 2);
}

#[test]
fn a_sidecar_without_annotation_clears_them_and_a_manual_rating_survives() {
    let db = common::db();
    let book = common::add(&db, &common::authored("Match Me", "Some Author"));
    db.write(|tx| reading::set_rating(tx, book, 4)).unwrap();
    let root = tempfile::tempdir().unwrap();
    let sidecar = root.path().join("Match Me.sdr/metadata.epub.lua");
    write(&sidecar, SIDECAR);
    let library = common::load_library(&db);
    sync_folder(&db, &library, root.path()).unwrap();
    assert_eq!(common::count(&db, "annotation"), 2);
    write(
        &sidecar,
        r#"return { ["doc_props"] = { ["title"] = "Match Me", ["authors"] = "Some Author" }, ["summary"] = { ["rating"] = 1 } }"#,
    );
    sync_folder(&db, &library, root.path()).unwrap();
    assert_eq!(common::count(&db, "annotation"), 0);
    let rating = db
        .read(|conn| Ok(reading::state(conn, book)?.unwrap().rating))
        .unwrap();
    assert_eq!(rating, 4);
}

#[test]
fn matching_is_tolerant_then_falls_back_to_the_file_name_then_a_unique_title() {
    let db = common::db();
    let by_file = Book {
        files: vec![BookFile {
            path: "/lib/le-livre.epub".into(),
            format: "epub".into(),
            ..BookFile::default()
        }],
        ..common::authored("Le Livre", "Jean Dupont")
    };
    let first = common::add(&db, &by_file);
    let unique = common::add(&db, &common::authored("Unique Title", "Alice"));
    let twin_a = common::add(&db, &common::authored("Twin", "A"));
    common::add(&db, &common::authored("Twin", "B"));
    let library = common::load_library(&db);
    let root = tempfile::tempdir().unwrap();
    let make = |name: &str, title: &str, authors: &str| {
        write(
            &root.path().join(format!("{name}.sdr/metadata.epub.lua")),
            &format!(
                r#"return {{ ["percent_finished"] = 0.3, ["doc_props"] = {{ ["title"] = "{title}", ["authors"] = "{authors}" }} }}"#
            ),
        );
    };
    make("x1", "le  livre", "JEAN DUPONT"); // case and spaces
    make("le-livre.epub", "wrong", "wrong"); // file name; same book as above
    make("x3", "unique title", "someone else"); // unique title
    make("x4", "twin", "nobody"); // ambiguous title: unmatched
    let result = sync_folder(&db, &library, root.path()).unwrap();
    assert_eq!(
        (result.scanned, result.matched, result.unmatched),
        (4, 2, 1)
    );
    let states = db.read(reading::all_states).unwrap();
    let ids: Vec<i64> = states.iter().map(|s| s.book_id).collect();
    assert!(ids.contains(&first) && ids.contains(&unique) && !ids.contains(&twin_a));
}

#[test]
fn sidecar_paths_follow_koreader_layouts() {
    assert_eq!(
        sidecar_lpaths("Robin Hobb/Assassin/01 L'apprenti.epub", "epub"),
        [
            "Robin Hobb/Assassin/01 L'apprenti.sdr/metadata.epub.lua",
            "Robin Hobb/Assassin/01 L'apprenti.epub.sdr/metadata.epub.lua",
        ]
    );
    assert_eq!(
        sidecar_lpaths("dir/Book.pdf", "")[0],
        "dir/Book.sdr/metadata.pdf.lua"
    );
    assert_eq!(
        sidecar_lpaths("dir.d/Book", ".EPUB")[0],
        "dir.d/Book.sdr/metadata.epub.lua"
    );
}

fn entry(book_id: i64, path: &str) -> Entry {
    Entry {
        book_id,
        remote_path: path.into(),
        format: "epub".into(),
        ..Entry::default()
    }
}

#[test]
fn a_device_sync_uses_the_inventory_and_tolerates_missing_sidecars() {
    let db = common::db();
    let read = common::add(&db, &common::titled("Read"));
    let unopened = common::add(&db, &common::titled("Unopened"));
    let broken = common::add(&db, &common::titled("Broken"));
    let entries = [
        entry(read, "A/Read.epub"),
        entry(unopened, "A/Unopened.epub"),
        entry(broken, "A/Broken.epub"),
    ];
    let mut asked = Vec::new();
    let result = sync_device(&db, &entries, "Kindle", |lpath| {
        asked.push(lpath.to_owned());
        Ok(match lpath {
            "A/Read.epub.sdr/metadata.epub.lua" => Some(SIDECAR.as_bytes().to_vec()), // second layout
            "A/Broken.sdr/metadata.epub.lua" => Some(b"not lua {{".to_vec()),
            _ => None,
        })
    })
    .unwrap();
    assert_eq!(
        (
            result.scanned,
            result.matched,
            result.unmatched,
            result.unreadable
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(asked[0], "A/Read.sdr/metadata.epub.lua");
    let state = db
        .read(|conn| Ok(reading::state(conn, read)?.unwrap()))
        .unwrap();
    assert_eq!(
        (state.status.as_str(), state.device.as_str()),
        ("reading", "Kindle")
    );
    assert_eq!(common::count(&db, "annotation"), 2);
}

#[test]
fn a_lost_connection_stops_the_device_sync_without_writing_half_of_it() {
    let db = common::db();
    let first = common::add(&db, &common::titled("One"));
    let second = common::add(&db, &common::titled("Two"));
    let entries = [entry(first, "One.epub"), entry(second, "Two.epub")];
    let mut calls = 0;
    let outcome = sync_device(&db, &entries, "Kindle", |_| {
        calls += 1;
        if calls == 1 {
            Ok(Some(SIDECAR.as_bytes().to_vec()))
        } else {
            anyhow::bail!("connection lost")
        }
    });
    assert!(outcome.is_err());
    assert_eq!(common::count(&db, "reading_state"), 0);
}
