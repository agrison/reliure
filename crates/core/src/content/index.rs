//! The content index: what was read from each book, and whether it worked.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

use anyhow::{Context, Result};
use jiff::Timestamp;
use rusqlite::Transaction;

use super::extract::{self, Fragment};
use crate::db::Db;

/// Longest fragment stored, in characters.
const MAX_FRAGMENT_CHARS: usize = 4000;
/// Longest error message stored, in bytes.
const MAX_ERROR_BYTES: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexOutcome {
    Indexed,
    /// The file was read but has no text.
    Empty,
    Failed(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub indexed_books: usize,
    pub empty_books: usize,
    pub failed_books: usize,
    pub indexed_chars: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReindexSummary {
    pub total: usize,
    pub indexed: usize,
    pub empty: usize,
    pub failed: usize,
    pub cancelled: bool,
}

/// What one book gives to the index: read outside of any lock, written afterwards.
struct Extracted {
    book_id: i64,
    file_id: Option<i64>,
    result: Result<Vec<Fragment>, String>,
}

/// (Re)indexes one book: its best file is read, then its fragments replace the old ones in
/// one transaction. A file that cannot be read is recorded as failed, not returned as an error.
pub fn index_book(db: &Db, book_id: i64) -> Result<IndexOutcome> {
    let extracted = extract_book(db, book_id)?;
    store(db, extracted)?.with_context(|| format!("book {book_id} no longer exists"))
}

fn extract_book(db: &Db, book_id: i64) -> Result<Extracted> {
    let files = db.read(|conn| {
        let mut statement = conn
            .prepare_cached("SELECT id, path, format FROM file WHERE book_id = ?1 ORDER BY id")?;
        let rows = statement
            .query_map([book_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    PathBuf::from(row.get::<_, String>(1)?),
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })?;
    let Some((file_id, path, format)) = best_file(files) else {
        return Ok(Extracted {
            book_id,
            file_id: None,
            result: Err("no readable file".into()),
        });
    };
    let result = extract::extract(&path, &format).map_err(|error| format!("{error:#}"));
    Ok(Extracted {
        book_id,
        file_id: Some(file_id),
        result,
    })
}

/// EPUB first, then PDF, then anything that exists.
fn best_file(files: Vec<(i64, PathBuf, String)>) -> Option<(i64, PathBuf, String)> {
    let readable = |(_, path, _): &(i64, PathBuf, String)| path.is_file();
    ["epub", "pdf"]
        .iter()
        .find_map(|wanted| {
            files
                .iter()
                .find(|f| f.2.eq_ignore_ascii_case(wanted) && readable(f))
        })
        .or_else(|| files.iter().find(|f| readable(f)))
        .cloned()
}

fn store(db: &Db, extracted: Extracted) -> Result<Option<IndexOutcome>> {
    let Extracted {
        book_id,
        file_id,
        result,
    } = extracted;
    db.write(|tx| {
        // A book can be deleted while its file is being read.
        let exists = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM book WHERE id = ?1)",
            [book_id],
            |row| row.get::<_, bool>(0),
        )?;
        if !exists {
            return Ok(None);
        }
        let outcome = match result {
            Ok(fragments) => write_fragments(tx, book_id, file_id, fragments)?,
            Err(message) => {
                tx.execute("DELETE FROM content_fts WHERE book_id = ?1", [book_id])?;
                tx.execute(
                    "INSERT INTO content_index (book_id, file_id, status, chars, error, indexed_at)
                 VALUES (?1, ?2, 'failed', 0, ?3, ?4)
                 ON CONFLICT (book_id) DO UPDATE SET file_id = excluded.file_id, status = 'failed',
                     chars = 0, error = excluded.error, indexed_at = excluded.indexed_at",
                    (
                        book_id,
                        file_id,
                        truncate_bytes(&message, MAX_ERROR_BYTES),
                        Timestamp::now().to_string(),
                    ),
                )?;
                IndexOutcome::Failed(message)
            }
        };
        Ok(Some(outcome))
    })
}

fn write_fragments(
    tx: &Transaction,
    book_id: i64,
    file_id: Option<i64>,
    fragments: Vec<Fragment>,
) -> Result<IndexOutcome> {
    tx.execute("DELETE FROM content_fts WHERE book_id = ?1", [book_id])?;
    let mut chars = 0_i64;
    let mut count = 0;
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO content_fts (book_id, ordinal, page, body) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for fragment in fragments {
            let text = fragment.text.trim();
            if text.is_empty() {
                continue;
            }
            let text: String = text.chars().take(MAX_FRAGMENT_CHARS).collect();
            count += 1;
            chars += text.chars().count() as i64;
            let page = if fragment.page > 0 {
                fragment.page
            } else {
                count
            };
            insert.execute((book_id, count, page, text))?;
        }
    }
    let status = if count == 0 { "empty" } else { "indexed" };
    tx.execute(
        "INSERT INTO content_index (book_id, file_id, status, chars, error, indexed_at)
         VALUES (?1, ?2, ?3, ?4, '', ?5)
         ON CONFLICT (book_id) DO UPDATE SET file_id = excluded.file_id, status = excluded.status,
             chars = excluded.chars, error = '', indexed_at = excluded.indexed_at",
        (
            book_id,
            file_id,
            status,
            chars,
            Timestamp::now().to_string(),
        ),
    )?;
    Ok(if count == 0 {
        IndexOutcome::Empty
    } else {
        IndexOutcome::Indexed
    })
}

/// At most `max` bytes, cut on a character boundary.
fn truncate_bytes(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

/// Indexes the books `ids` (all the books when `None`). Several threads read the files, one
/// writes; `cancel` stops after the books in progress. `on_progress(done, total)` is called on
/// the calling thread after each book.
pub fn reindex_all(
    db: &Db,
    ids: Option<Vec<i64>>,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<ReindexSummary> {
    let ids = match ids {
        Some(ids) => ids,
        None => db.read(|conn| {
            let mut statement = conn.prepare("SELECT id FROM book ORDER BY id")?;
            let ids = statement
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()?;
            Ok(ids)
        })?,
    };
    let mut summary = ReindexSummary {
        total: ids.len(),
        ..ReindexSummary::default()
    };
    let workers = (thread::available_parallelism().map_or(2, |n| n.get()) / 2).max(1);
    let next = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::sync_channel::<Result<Extracted>>(workers * 2);
    let mut done = 0;
    thread::scope(|scope| -> Result<()> {
        for _ in 0..workers {
            let (sender, ids, next) = (sender.clone(), &ids, &next);
            scope.spawn(move || {
                while !cancel.load(Ordering::Relaxed) {
                    let Some(&id) = ids.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    if sender.send(extract_book(db, id)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for extracted in receiver {
            match store(db, extracted?)? {
                Some(IndexOutcome::Indexed) => summary.indexed += 1,
                Some(IndexOutcome::Empty) => summary.empty += 1,
                Some(IndexOutcome::Failed(_)) => summary.failed += 1,
                None => {}
            }
            done += 1;
            on_progress(done, summary.total);
        }
        Ok(())
    })?;
    summary.cancelled = cancel.load(Ordering::Relaxed) && done < summary.total;
    Ok(summary)
}

pub fn stats(db: &Db) -> Result<Stats> {
    db.read(|conn| {
        let mut stats = Stats::default();
        let mut statement = conn.prepare(
            "SELECT status, COUNT(*), COALESCE(SUM(chars), 0) FROM content_index GROUP BY status",
        )?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)? as usize,
                    row.get::<_, i64>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (status, count, chars) in rows {
            match status.as_str() {
                "indexed" => {
                    stats.indexed_books = count;
                    stats.indexed_chars = chars;
                }
                "empty" => stats.empty_books = count,
                "failed" => stats.failed_books = count,
                _ => {}
            }
        }
        Ok(stats)
    })
}

/// Forgets the whole index (the setting was turned off).
pub fn clear(db: &Db) -> Result<()> {
    db.write(|tx| {
        tx.execute("DELETE FROM content_fts", [])?;
        tx.execute("DELETE FROM content_index", [])?;
        Ok(())
    })
}

/// Books with no entry in the index yet (just imported, or added while the setting was off).
pub fn unindexed_ids(db: &Db) -> Result<Vec<i64>> {
    db.read(|conn| {
        let mut statement = conn.prepare(
            "SELECT id FROM book WHERE id NOT IN (SELECT book_id FROM content_index) ORDER BY id",
        )?;
        let ids = statement
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(ids)
    })
}
