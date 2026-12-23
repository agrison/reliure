//! Send the requested books, then commit the successful transfers to the reader's inventory.

use std::io::Write as _;

use anyhow::{Context, Result, ensure};
use jiff::Timestamp;

use crate::calibre::Session;
use crate::db::Db;
use crate::device::{Entry, INVENTORY_FILENAME, Store};
use crate::embedded;
use crate::library::remote_path;
use crate::models::{Book, BookFile};
use crate::snapshot::Library;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SendProgress {
    pub done: usize,
    pub total: usize,
    pub title: String,
}

#[derive(Debug, Default)]
pub struct SendResult {
    pub sent: usize,
    pub failed: usize,
    pub first_error: Option<String>,
    pub inventory_sent: bool,
    pub inventory_error: Option<String>,
}

pub fn send_books(
    session: &Session,
    db: &Db,
    store: &Store,
    library: &Library,
    template: &str,
    ids: &[i64],
    mut on_progress: impl FnMut(SendProgress),
) -> SendResult {
    let mut result = SendResult::default();
    let mut entries = Vec::new();
    let total = ids.len();
    for (index, id) in ids.iter().enumerate() {
        if !session.is_open() {
            result
                .first_error
                .get_or_insert_with(|| "Calibre session closed".into());
            break;
        }
        let book = library.book(*id);
        on_progress(SendProgress {
            done: index + 1,
            total,
            title: book.map_or_else(String::new, |book| book.title.clone()),
        });
        let sent = book
            .context("book no longer exists")
            .and_then(|book| send_one(session, db, book, template, index + 1, total));
        match sent {
            Ok(entry) => entries.push(entry),
            Err(error) => {
                if result.first_error.is_none() {
                    result.first_error = Some(format!("{error:#}"));
                }
            }
        }
    }
    result.sent = entries.len();
    result.failed = total - result.sent;
    if !entries.is_empty() {
        match sync_inventory(session, store, entries) {
            Ok(()) => result.inventory_sent = true,
            Err(error) => result.inventory_error = Some(format!("{error:#}")),
        }
    }
    result
}

fn send_one(
    session: &Session,
    db: &Db,
    book: &Book,
    template: &str,
    index: usize,
    total: usize,
) -> Result<Entry> {
    let file = sendable_file(book).context("book has no file to send")?;
    let format = file.format.to_ascii_lowercase();
    let path = remote_lpath(template, book, &format)?;
    let (remote_path, size) =
        session.send_book_receipt(book, &embedded::local_path(db, file)?, &path, index, total)?;
    let size = i64::try_from(size)?;
    Ok(Entry {
        book_id: book.id,
        file_id: file.id,
        remote_path,
        format,
        size,
        sha256: if size == file.size {
            file.sha256.clone()
        } else {
            String::new()
        },
        sent_at: Timestamp::now().to_string(),
        title: book.title.clone(),
        authors: book.author_names().into_iter().map(str::to_owned).collect(),
    })
}

fn sendable_file(book: &Book) -> Option<&BookFile> {
    book.files
        .iter()
        .find(|file| file.format.eq_ignore_ascii_case("epub"))
        .or_else(|| book.files.first())
}

fn remote_lpath(template: &str, book: &Book, format: &str) -> Result<String> {
    ensure!(
        !format.is_empty() && format.bytes().all(|byte| byte.is_ascii_alphanumeric()),
        "invalid book format"
    );
    let mut path = remote_path::for_book(template, book);
    ensure!(
        remote_path::is_inbox_path(&path),
        "book path must be relative to the device inbox"
    );
    let name = path.rsplit('/').next().unwrap_or(&path);
    if !name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(format))
    {
        path.push('.');
        path.push_str(format);
    }
    Ok(path)
}

fn sync_inventory(session: &Session, store: &Store, entries: Vec<Entry>) -> Result<()> {
    let info = session
        .device_info()
        .context("Calibre handshake not complete")?;
    let mut inventory = store.load(info.name.trim())?;
    inventory.upsert(entries);
    let data = store.save(&mut inventory)?;
    ensure!(
        session.is_open(),
        "inventory saved locally, but the Calibre session closed"
    );
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(&data)?;
    file.flush()?;
    session.send_file(file.path(), INVENTORY_FILENAME, None, 1, 1)?;
    Ok(())
}
