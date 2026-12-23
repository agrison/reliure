//! Book files stored inside the database (`file_data`), for a library held in one file. The
//! bytes are written and read in pieces, never the whole book in memory. Everything that needs
//! the file on disk (reader, sending, covers, text) asks `local_path`, which extracts a copy
//! into a cache folder when the file lives in the database.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rusqlite::blob::ZeroBlob;
use rusqlite::{Connection, MAIN_DB, params};
use sha2::{Digest, Sha256};

use crate::books;
use crate::catalog::is_managed;
use crate::db::Db;
use crate::library::{dest_path, place_file};
use crate::models::{Book, BookFile, EMBEDDED_PREFIX};

/// Bytes copied at a time.
const CHUNK: usize = 1 << 20;

/// SQLite refuses a value over 1,000,000,000 bytes (`SQLITE_MAX_LENGTH`).
const MAX_SIZE: u64 = 1_000_000_000;

/// The stored path of a file kept in the database: unique, and still ending with its name.
pub fn stored_path(file_id: i64, name: &str) -> String {
    format!("{EMBEDDED_PREFIX}{file_id}/{name}")
}

/// Where the extracted copies go: beside the database, or in the temporary folder for a
/// database in memory (tests).
pub fn cache_dir(db: &Db) -> PathBuf {
    match db.path.parent() {
        Some(dir) if db.path != Path::new(":memory:") => dir.join("cache").join("embedded"),
        _ => std::env::temp_dir().join(format!("reliure-embedded-{}", std::process::id())),
    }
}

/// Removes the extracted copies (at start: they are made again when needed).
pub fn clear_cache(db: &Db) {
    let dir = cache_dir(db);
    if dir.exists()
        && let Err(error) = fs::remove_dir_all(&dir)
    {
        log::warn!("cannot clear the cache of stored books: {error}");
    }
}

/// A path on disk to read `file` from: its own path, or for a file kept in the database a copy
/// extracted into the cache. The copy is named after the file and its fingerprint, so a copy
/// of older bytes is never served; it is reused while its size is right.
pub fn local_path(db: &Db, file: &BookFile) -> Result<PathBuf> {
    if !file.is_embedded() {
        return Ok(PathBuf::from(&file.path));
    }
    let dir = cache_dir(db);
    let short: String = file.sha256.chars().take(16).collect();
    let path = dir.join(format!(
        "{}-{short}.{}",
        file.id,
        file.format.to_lowercase()
    ));
    if fs::metadata(&path).is_ok_and(|m| m.len() == u64::try_from(file.size).unwrap_or(0)) {
        return Ok(path);
    }
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    db.read(|conn| write_out(conn, file.id, &path))?;
    Ok(path)
}

/// Copies the stored bytes of `file_id` to `dest`, through a temporary file of its own.
fn write_out(conn: &Connection, file_id: i64, dest: &Path) -> Result<()> {
    let mut blob = conn
        .blob_open(MAIN_DB, c"file_data", c"data", file_id, true)
        .with_context(|| format!("file {file_id} has no stored bytes"))?;
    let folder = dest.parent().context("cache file without folder")?;
    let mut out = tempfile::NamedTempFile::new_in(folder)?;
    io::copy(&mut blob, &mut out)?;
    out.as_file().sync_all()?;
    out.persist(dest)?;
    Ok(())
}

/// Stores the bytes of `source` as the data of `file_id` (replacing any). Returns the
/// SHA-256 and the size read on the way.
fn store_bytes(conn: &Connection, file_id: i64, source: &Path) -> Result<(String, i64)> {
    let size = fs::metadata(source)
        .with_context(|| format!("reading {}", source.display()))?
        .len();
    if size > MAX_SIZE {
        bail!(
            "{} is too large to be stored in the database",
            source.display()
        );
    }
    conn.execute(
        "INSERT OR REPLACE INTO file_data (file_id, data) VALUES (?1, ?2)",
        params![file_id, ZeroBlob(size)],
    )?;
    let mut blob = conn.blob_open(MAIN_DB, c"file_data", c"data", file_id, false)?;
    let mut input = File::open(source)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; CHUNK];
    let mut written = 0u64;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        if written + read as u64 > size {
            bail!("{} grew while it was being stored", source.display());
        }
        hasher.update(&buffer[..read]);
        blob.write_all(&buffer[..read])?;
        written += read as u64;
    }
    if written != size {
        bail!("{} shrank while it was being stored", source.display());
    }
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((hex, i64::try_from(size)?))
}

/// Moves a file into the database. With `library_dir`, a copy Reliure made in that folder is
/// deleted afterwards; a file of the user's own (outside it) is always left where it is.
pub fn embed(db: &Db, file_id: i64, library_dir: Option<&str>) -> Result<()> {
    let Some(file) = db.read(|c| books::file(c, file_id))? else {
        bail!("file {file_id} not found");
    };
    if file.is_embedded() {
        return Ok(());
    }
    let source = PathBuf::from(&file.path);
    let path = stored_path(file_id, file.file_name());
    db.write(|tx| {
        let (sha, size) = store_bytes(tx, file_id, &source)?;
        books::update_file(tx, file_id, &path, size, &sha)
    })?;
    if let Some(library_dir) = library_dir
        && is_managed(&file.path, library_dir)
    {
        remove_with_empty_folders(&source, Path::new(library_dir));
    }
    log::info!("file {file_id} stored in the database");
    Ok(())
}

/// Puts a stored file back on disk, where the copy mode would put it in `library_dir`, and
/// removes its bytes from the database. Returns its new path.
pub fn extract(db: &Db, file_id: i64, book: &Book, library_dir: &str) -> Result<PathBuf> {
    let Some(file) = db.read(|c| books::file(c, file_id))? else {
        bail!("file {file_id} not found");
    };
    if !file.is_embedded() {
        return Ok(PathBuf::from(&file.path));
    }
    if library_dir.is_empty() {
        bail!("no library folder to put the file in");
    }
    let copy = local_path(db, &file)?;
    let author = book
        .author_names()
        .first()
        .copied()
        .unwrap_or("")
        .to_string();
    let wanted = dest_path(
        Path::new(library_dir),
        &author,
        &book.title,
        Path::new(file.file_name()),
        &file.format,
    );
    let placed = place_file(&copy, &wanted)?;
    let path = placed.to_string_lossy().into_owned();
    let written = db.write(|tx| {
        books::update_file(tx, file_id, &path, file.size, &file.sha256)?;
        tx.execute("DELETE FROM file_data WHERE file_id = ?1", [file_id])?;
        Ok(())
    });
    if let Err(error) = written {
        let _ = fs::remove_file(&placed);
        return Err(error);
    }
    let _ = fs::remove_file(&copy);
    log::info!("file {file_id} put back on disk");
    Ok(placed)
}

/// After the extracted copy of a stored file was changed (metadata written into it): stores it
/// again, with its new fingerprint and size.
pub fn store_back(db: &Db, file: &BookFile, copy: &Path) -> Result<()> {
    db.write(|tx| {
        let (sha, size) = store_bytes(tx, file.id, copy)?;
        books::update_file(tx, file.id, &file.path, size, &sha)
    })
}

/// What a run over every file did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BulkResult {
    pub done: usize,
    pub failed: usize,
    pub first_error: Option<String>,
}

impl BulkResult {
    fn add(&mut self, outcome: Result<()>) {
        match outcome {
            Ok(()) => self.done += 1,
            Err(error) => {
                self.failed += 1;
                log::warn!("moving a book file failed: {error:#}");
                self.first_error.get_or_insert_with(|| format!("{error:#}"));
            }
        }
    }
}

/// Stores every file of the library that is on disk. `on_progress(done, total)`.
pub fn embed_all(
    db: &Db,
    library_dir: &str,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<BulkResult> {
    let ids: Vec<i64> = db.read(|conn| {
        let mut statement =
            conn.prepare("SELECT id FROM file WHERE path NOT LIKE ?1 ORDER BY id")?;
        let ids = statement
            .query_map([format!("{EMBEDDED_PREFIX}%")], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    })?;
    let mut result = BulkResult::default();
    for (index, id) in ids.iter().enumerate() {
        result.add(embed(db, *id, Some(library_dir)));
        on_progress(index + 1, ids.len());
    }
    Ok(result)
}

/// Puts every stored file back on disk in `library_dir`, then gives the space back
/// (`VACUUM`). `on_progress(done, total)`.
pub fn extract_all(
    db: &Db,
    library_dir: &str,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<BulkResult> {
    let ids: Vec<(i64, i64)> = db.read(|conn| {
        let mut statement =
            conn.prepare("SELECT id, book_id FROM file WHERE path LIKE ?1 ORDER BY id")?;
        let ids = statement
            .query_map([format!("{EMBEDDED_PREFIX}%")], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    })?;
    let mut result = BulkResult::default();
    for (index, (file_id, book_id)) in ids.iter().enumerate() {
        let outcome = db
            .read(|conn| books::load(conn, *book_id))
            .and_then(|book| {
                let book = book.with_context(|| format!("book {book_id} not found"))?;
                extract(db, *file_id, &book, library_dir).map(|_| ())
            });
        result.add(outcome);
        on_progress(index + 1, ids.len());
    }
    if result.done > 0 {
        db.read(|conn| Ok(conn.execute_batch("VACUUM")?))?;
    }
    Ok(result)
}

/// Total size of the stored files, in bytes.
pub fn stored_bytes(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(length(data)), 0) FROM file_data",
        [],
        |row| row.get(0),
    )?)
}

/// Deletes `path`, then its folders as long as they are empty, up to `root` (excluded).
fn remove_with_empty_folders(path: &Path, root: &Path) {
    if let Err(error) = fs::remove_file(path) {
        log::warn!("cannot delete the copy of a stored file: {error}");
        return;
    }
    let mut folder = path.parent();
    while let Some(dir) = folder {
        if dir == root || !dir.starts_with(root) || fs::remove_dir(dir).is_err() {
            break;
        }
        folder = dir.parent();
    }
}
