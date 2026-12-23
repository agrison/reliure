mod common;

use std::io::{BufReader, Read as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::thread;
use std::time::Duration;

use reliure_core::calibre::Session;
use reliure_core::calibre::protocol::{op, read_message, write_message};
use reliure_core::device::{BookStates, Entry, Inventory, Store};
use reliure_core::device_sync;
use reliure_core::models::{Book, BookFile};
use reliure_core::shelves::DevicePresence;
use reliure_core::snapshot::Library;
use serde_json::{Value, json};

const DEVICE: &str = "KOReader Kindle";

fn entry(book_id: i64, file_id: i64, path: &str) -> Entry {
    Entry {
        book_id,
        file_id,
        remote_path: path.into(),
        format: "epub".into(),
        ..Entry::default()
    }
}

#[test]
fn replaces_by_file_id_or_case_insensitive_legacy_path() {
    let mut inventory = Inventory::new(DEVICE);
    inventory.upsert([entry(1, 10, "Old.epub"), entry(2, 0, "Auteur/Été.epub")]);
    inventory.upsert([entry(1, 10, "New.epub"), entry(3, 0, "AUTEUR/été.epub")]);
    assert_eq!(inventory.entries.len(), 2);
    assert_eq!(inventory.by_book_id()[&1].remote_path, "New.epub");
    assert_eq!(inventory.by_book_id()[&3].remote_path, "AUTEUR/été.epub");
}

#[test]
fn cache_round_trip_and_offline_book_states() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().into());
    let name = "KO/Reader:Test";
    let mut inventory = store.load(name).unwrap();
    assert_eq!(inventory.device_name, name);
    assert!(inventory.entries.is_empty());
    inventory.upsert([entry(42, 20, "Author/Book.epub")]);
    let bytes = store.save(&mut inventory).unwrap();
    assert_eq!(
        bytes,
        std::fs::read(dir.path().join("KO_Reader_Test.json")).unwrap()
    );
    let cached = store.load(name).unwrap();
    assert_eq!(cached.schema_version, 1);
    assert_eq!(cached, inventory);
    assert_eq!(BookStates::default().status(42), DevicePresence::Unknown);
    let presence = BookStates::from_inventory(&cached);
    assert_eq!(presence.status(42), DevicePresence::Present);
    assert_eq!(presence.status(7), DevicePresence::Absent);
    assert_eq!(store.all_book_ids().unwrap(), [42].into());
}

#[test]
fn reads_legacy_json_and_does_not_overwrite_unreadable_or_newer_inventories() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().into());
    let path = dir.path().join("Reader.json");
    std::fs::write(&path, br#"{"entries":null}"#).unwrap();
    let inventory = store.load("Reader").unwrap();
    assert_eq!(inventory.schema_version, 1);
    assert!(inventory.entries.is_empty());
    for data in [r#"{"schema_version":2}"#, "{bad"] {
        std::fs::write(&path, data).unwrap();
        assert!(store.load("Reader").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), data);
        assert!(store.all_book_ids().unwrap().is_empty());
    }
}

fn fixture(dir: &Path) -> (reliure_core::db::Db, Library, Vec<i64>) {
    let db = common::db();
    let mut ids = Vec::new();
    for number in 1..=3 {
        let path = dir.join(format!("book-{number}.epub"));
        let pdf = dir.join(format!("book-{number}.pdf"));
        std::fs::write(&path, b"EPUB").unwrap();
        std::fs::write(&pdf, b"PDF").unwrap();
        let book = Book {
            remote_path_override_enabled: number == 1,
            remote_path_override: "Cycle/Été.EPUB".into(),
            files: vec![
                BookFile {
                    path: pdf.display().to_string(),
                    format: "pdf".into(),
                    ..BookFile::default()
                },
                BookFile {
                    path: path.display().to_string(),
                    format: "epub".into(),
                    size: 4,
                    ..BookFile::default()
                },
            ],
            ..common::titled(&format!("Livre {number}"))
        };
        ids.push(common::add(&db, &book));
    }
    let library = common::load_library(&db);
    (db, library, ids)
}

fn connection() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    peer.set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    (stream, peer)
}

fn reply(peer: &mut TcpStream, opcode: i64, value: Value) {
    write_message(peer, opcode, value.as_object().unwrap()).unwrap();
}

fn handset(peer: &mut TcpStream) -> BufReader<TcpStream> {
    let mut reader = BufReader::new(peer.try_clone().unwrap());
    assert_eq!(
        read_message(&mut reader).unwrap().op,
        op::GET_INITIALIZATION_INFO
    );
    reply(
        peer,
        op::OK,
        json!({"versionOK":true,"canSendOkToSendbook":true}),
    );
    assert_eq!(
        read_message(&mut reader).unwrap().op,
        op::GET_DEVICE_INFORMATION
    );
    reply(peer, op::OK, json!({"device_info":{"device_name": DEVICE}}));
    assert_eq!(
        read_message(&mut reader).unwrap().op,
        op::SET_CALIBRE_DEVICE_INFO
    );
    reply(peer, op::OK, json!({}));
    reader
}

#[test]
fn sends_two_of_three_books_and_uploads_exactly_the_committed_inventory() {
    let dir = tempfile::tempdir().unwrap();
    let (db, library, ids) = fixture(dir.path());
    let store = Store::new(dir.path().join("devices"));
    let (stream, mut peer) = connection();
    let listener = thread::spawn(move || {
        let mut reader = handset(&mut peer);
        for index in 1..=3 {
            let frame = read_message(&mut reader).unwrap();
            assert_eq!(frame.op, op::SEND_BOOK);
            assert_eq!(frame.payload["length"], 4, "EPUB preferred over PDF");
            let expected = if index == 1 {
                "Cycle/Été.EPUB".into()
            } else {
                format!("Romans/Livre {index}.epub")
            };
            assert_eq!(frame.payload["lpath"], expected);
            if index == 2 {
                reply(&mut peer, op::ERROR, json!({"message":"rejected"}));
            } else {
                reply(
                    &mut peer,
                    op::OK,
                    json!({"lpath":format!("Liseuse/{index}.epub")}),
                );
                let mut bytes = vec![0; 4];
                reader.read_exact(&mut bytes).unwrap();
                assert_eq!(bytes, b"EPUB");
            }
        }
        let frame = read_message(&mut reader).unwrap();
        assert_eq!(frame.payload["lpath"], ".reliure");
        reply(&mut peer, op::OK, json!({}));
        let mut data = vec![0; frame.payload["length"].as_u64().unwrap() as usize];
        reader.read_exact(&mut data).unwrap();
        data
    });
    let session = Session::handshake(stream, "Reliure", "test", Duration::from_secs(3)).unwrap();
    let mut progress = Vec::new();
    let result = device_sync::send_books(
        &session,
        &db,
        &store,
        &library,
        "Romans/{title}",
        &ids,
        |update| {
            progress.push(update.done);
        },
    );
    assert_eq!(
        (result.sent, result.failed, result.inventory_sent),
        (2, 1, true)
    );
    assert_eq!(progress, [1, 2, 3]);
    assert!(result.first_error.unwrap().contains("rejected"));
    assert_eq!(
        listener.join().unwrap(),
        std::fs::read(dir.path().join("devices").join(format!("{DEVICE}.json"))).unwrap()
    );
    let inventory = store.load(DEVICE).unwrap();
    assert_eq!(
        inventory.by_book_id()[&ids[0]].remote_path,
        "Liseuse/1.epub"
    );
    assert!(!inventory.by_book_id().contains_key(&ids[1]));
    assert_eq!(
        inventory.by_book_id()[&ids[2]].remote_path,
        "Liseuse/3.epub"
    );
}

#[test]
fn disconnecting_during_second_book_still_saves_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let (db, library, ids) = fixture(dir.path());
    let store = Store::new(dir.path().join("devices"));
    let (stream, mut peer) = connection();
    let listener = thread::spawn(move || {
        let mut reader = handset(&mut peer);
        assert_eq!(read_message(&mut reader).unwrap().op, op::SEND_BOOK);
        reply(&mut peer, op::OK, json!({}));
        let mut bytes = vec![0; 4];
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(read_message(&mut reader).unwrap().op, op::SEND_BOOK);
    });
    let session = Session::handshake(stream, "Reliure", "test", Duration::from_secs(3)).unwrap();
    let mut attempts = Vec::new();
    let result = device_sync::send_books(
        &session,
        &db,
        &store,
        &library,
        "{title}",
        &ids,
        |progress| {
            attempts.push(progress.done);
        },
    );
    listener.join().unwrap();
    assert_eq!(
        (result.sent, result.failed, result.inventory_sent),
        (1, 2, false)
    );
    assert!(result.inventory_error.unwrap().contains("saved locally"));
    assert_eq!(attempts, [1, 2]);
    let cache = store.load(DEVICE).unwrap();
    assert_eq!(cache.entries.len(), 1);
    assert_eq!(cache.entries[0].book_id, ids[0]);
}
