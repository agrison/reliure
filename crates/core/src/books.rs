//! Writing and loading single books. Functions take a connection; run the writing ones inside
//! `Db::write` so that a failure rolls everything back, index included.

use anyhow::{Result, bail};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::models::{Author, Book, BookFile, Contribution, Series, Tag, parse_timestamp};
use crate::relations::{author_get_or_create, series_get_or_create, tag_get_or_create};
use crate::search::sync_fts;

/// Columns and join shared by every query that builds a [`Book`] row: the book, then its series.
pub(crate) const BOOK_SELECT: &str =
    "SELECT b.id, b.title, b.title_sort, b.description, b.language,
    b.isbn, b.published_at, b.series_index, b.added_at, b.updated_at, b.cover_path,
    b.remote_path_override_enabled, b.remote_path_override, s.id, s.name, s.sort_name
    FROM book b LEFT JOIN series s ON s.id = b.series_id";

/// A [`Book`] without authors, tags and files, from a row of [`BOOK_SELECT`].
pub(crate) fn book_from_row(row: &Row) -> rusqlite::Result<Book> {
    let series = match row.get::<_, Option<i64>>(13)? {
        Some(id) => Some(Series {
            id,
            name: row.get(14)?,
            sort_name: row.get(15)?,
        }),
        None => None,
    };
    Ok(Book {
        id: row.get(0)?,
        title: row.get(1)?,
        title_sort: row.get(2)?,
        description: row.get(3)?,
        language: row.get(4)?,
        isbn: row.get(5)?,
        published_at: row.get(6)?,
        series,
        series_index: row.get(7)?,
        added_at: parse_timestamp(&row.get::<_, String>(8)?),
        updated_at: parse_timestamp(&row.get::<_, String>(9)?),
        cover_path: row.get(10)?,
        remote_path_override_enabled: row.get::<_, i64>(11)? != 0,
        remote_path_override: row.get(12)?,
        ..Book::default()
    })
}

/// Inserts a book with its series, authors, tags and files. Returns the new id.
/// `added_at` and `updated_at` are set to now; relations are created by name.
pub fn create(conn: &Connection, book: &Book) -> Result<i64> {
    if book.title.trim().is_empty() {
        bail!("empty title");
    }
    let now = Timestamp::now().to_string();
    let series_id = series_id_of(conn, book)?;
    conn.execute(
        "INSERT INTO book (title, title_sort, description, language, isbn, published_at,
            series_id, series_index, added_at, updated_at, cover_path,
            remote_path_override_enabled, remote_path_override)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10, ?11, ?12)",
        params![
            book.title,
            book.title_sort,
            book.description,
            book.language,
            book.isbn,
            book.published_at,
            series_id,
            book.series_index,
            now,
            book.cover_path,
            book.remote_path_override_enabled,
            book.remote_path_override
        ],
    )?;
    let id = conn.last_insert_rowid();
    write_authors(conn, id, book)?;
    write_tags(conn, id, book)?;
    for file in &book.files {
        insert_file(conn, id, file)?;
    }
    sync_fts(conn, id)?;
    Ok(id)
}

/// Rewrites the metadata, series, authors and tags of a book and refreshes `updated_at`.
/// Files are not touched: see [`add_file`] and [`update_file_path`].
pub fn update(conn: &Connection, book: &Book) -> Result<()> {
    if book.id == 0 {
        bail!("book without id");
    }
    if book.title.trim().is_empty() {
        bail!("empty title");
    }
    let series_id = series_id_of(conn, book)?;
    let changed = conn.execute(
        "UPDATE book SET title = ?1, title_sort = ?2, description = ?3, language = ?4, isbn = ?5,
            published_at = ?6, series_id = ?7, series_index = ?8, updated_at = ?9, cover_path = ?10,
            remote_path_override_enabled = ?11, remote_path_override = ?12
         WHERE id = ?13",
        params![
            book.title,
            book.title_sort,
            book.description,
            book.language,
            book.isbn,
            book.published_at,
            series_id,
            book.series_index,
            Timestamp::now().to_string(),
            book.cover_path,
            book.remote_path_override_enabled,
            book.remote_path_override,
            book.id
        ],
    )?;
    if changed == 0 {
        bail!("book {} not found", book.id);
    }
    conn.execute("DELETE FROM book_author WHERE book_id = ?1", [book.id])?;
    conn.execute("DELETE FROM book_tag WHERE book_id = ?1", [book.id])?;
    write_authors(conn, book.id, book)?;
    write_tags(conn, book.id, book)?;
    sync_fts(conn, book.id)
}

/// Deletes a book. Links, files, reading state and annotations go with it by cascade; the
/// search indexes are cleaned here (`content_fts` is keyed by `book_id`).
pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    if conn.execute("DELETE FROM book WHERE id = ?1", [id])? == 0 {
        bail!("book {id} not found");
    }
    conn.execute("DELETE FROM book_fts WHERE rowid = ?1", [id])?;
    conn.execute("DELETE FROM content_fts WHERE book_id = ?1", [id])?;
    conn.execute("DELETE FROM content_index WHERE book_id = ?1", [id])?;
    Ok(())
}

/// A complete book, or `None` if there is none with this id.
pub fn load(conn: &Connection, id: i64) -> Result<Option<Book>> {
    let sql = format!("{BOOK_SELECT} WHERE b.id = ?1");
    let Some(mut book) = conn.query_row(&sql, [id], book_from_row).optional()? else {
        return Ok(None);
    };
    book.authors = conn
        .prepare_cached(
            "SELECT a.id, a.name, a.sort_name, ba.role, ba.position
             FROM book_author ba JOIN author a ON a.id = ba.author_id
             WHERE ba.book_id = ?1 ORDER BY ba.position, a.sort_name",
        )?
        .query_map([id], |row| {
            Ok(Contribution {
                author: Author {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    sort_name: row.get(2)?,
                },
                role: row.get(3)?,
                position: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    book.tags = conn
        .prepare_cached(
            "SELECT t.id, t.name FROM book_tag bt JOIN tag t ON t.id = bt.tag_id
             WHERE bt.book_id = ?1 ORDER BY t.name",
        )?
        .query_map([id], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    book.files = conn
        .prepare_cached(&format!(
            "SELECT {FILE_COLUMNS} FROM file WHERE book_id = ?1 ORDER BY id"
        ))?
        .query_map([id], file_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(book))
}

const FILE_COLUMNS: &str = "id, book_id, path, format, size, sha256, added_at";

fn file_row(row: &rusqlite::Row) -> rusqlite::Result<BookFile> {
    Ok(BookFile {
        id: row.get(0)?,
        book_id: row.get(1)?,
        path: row.get(2)?,
        format: row.get(3)?,
        size: row.get(4)?,
        sha256: row.get(5)?,
        added_at: parse_timestamp(&row.get::<_, String>(6)?),
    })
}

/// One file, by its id.
pub fn file(conn: &Connection, file_id: i64) -> Result<Option<BookFile>> {
    Ok(conn
        .query_row(
            &format!("SELECT {FILE_COLUMNS} FROM file WHERE id = ?1"),
            [file_id],
            file_row,
        )
        .optional()?)
}

/// The file with this stored path, if any.
pub fn file_at(conn: &Connection, path: &str) -> Result<Option<BookFile>> {
    Ok(conn
        .query_row(
            &format!("SELECT {FILE_COLUMNS} FROM file WHERE path = ?1"),
            [path],
            file_row,
        )
        .optional()?)
}

/// A file of the library with these bytes (the oldest one), if any.
pub fn file_by_sha(conn: &Connection, sha: &str) -> Result<Option<BookFile>> {
    if sha.trim().is_empty() {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            &format!("SELECT {FILE_COLUMNS} FROM file WHERE sha256 = ?1 ORDER BY id LIMIT 1"),
            [sha],
            file_row,
        )
        .optional()?)
}

/// Changes where a file is and what it holds (another place, or its bytes rewritten).
pub fn update_file(
    conn: &Connection,
    file_id: i64,
    path: &str,
    size: i64,
    sha: &str,
) -> Result<()> {
    if conn.execute(
        "UPDATE file SET path = ?1, size = ?2, sha256 = ?3 WHERE id = ?4",
        params![path, size, sha, file_id],
    )? == 0
    {
        bail!("file {file_id} not found");
    }
    Ok(())
}

/// Attaches a file to an existing book (a second format). Returns the file id.
pub fn add_file(conn: &Connection, book_id: i64, file: &BookFile) -> Result<i64> {
    insert_file(conn, book_id, file)
}

/// Changes the stored path of one file (after the file was moved).
pub fn update_file_path(conn: &Connection, file_id: i64, path: &str) -> Result<()> {
    if conn.execute(
        "UPDATE file SET path = ?1 WHERE id = ?2",
        params![path, file_id],
    )? == 0
    {
        bail!("file {file_id} not found");
    }
    Ok(())
}

/// The book owning a file with this SHA-256: exact-duplicate detection on import.
pub fn find_by_sha(conn: &Connection, sha: &str) -> Result<Option<i64>> {
    if sha.trim().is_empty() {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT book_id FROM file WHERE sha256 = ?1 LIMIT 1",
            [sha],
            |row| row.get(0),
        )
        .optional()?)
}

/// A book with this title and primary author, ignoring case: the heuristic half of import
/// deduplication. An empty author matches a book that has no author.
pub fn find_by_title_author(conn: &Connection, title: &str, author: &str) -> Result<Option<i64>> {
    let (title, author) = (title.trim(), author.trim());
    if title.is_empty() {
        return Ok(None);
    }
    let found = if author.is_empty() {
        conn.query_row(
            "SELECT b.id FROM book b
             WHERE b.title = ?1 COLLATE NOCASE
               AND NOT EXISTS (SELECT 1 FROM book_author ba WHERE ba.book_id = b.id)
             LIMIT 1",
            [title],
            |row| row.get(0),
        )
    } else {
        conn.query_row(
            "SELECT b.id FROM book b
             JOIN book_author ba ON ba.book_id = b.id
             JOIN author a ON a.id = ba.author_id
             WHERE b.title = ?1 COLLATE NOCASE AND a.name = ?2 COLLATE NOCASE
             LIMIT 1",
            params![title, author],
            |row| row.get(0),
        )
    };
    Ok(found.optional()?)
}

/// Sets the sort title (empty is allowed: the title is used then). Not part of the search
/// index, so no re-index.
pub fn set_title_sort(conn: &Connection, id: i64, title_sort: &str) -> Result<()> {
    touch(
        conn,
        "UPDATE book SET title_sort = ?1, updated_at = ?2 WHERE id = ?3",
        id,
        title_sort.trim(),
    )
}

/// Sets the cached cover file name.
pub fn set_cover(conn: &Connection, id: i64, cover_path: &str) -> Result<()> {
    touch(
        conn,
        "UPDATE book SET cover_path = ?1, updated_at = ?2 WHERE id = ?3",
        id,
        cover_path,
    )
}

fn touch(conn: &Connection, sql: &str, id: i64, value: &str) -> Result<()> {
    let now = Timestamp::now().to_string();
    if conn.execute(sql, params![value, now, id])? == 0 {
        bail!("book {id} not found");
    }
    Ok(())
}

fn series_id_of(conn: &Connection, book: &Book) -> Result<Option<i64>> {
    match &book.series {
        Some(series) if !series.name.trim().is_empty() => {
            Ok(Some(series_get_or_create(conn, &series.name)?.id))
        }
        _ => Ok(None),
    }
}

fn write_authors(conn: &Connection, book_id: i64, book: &Book) -> Result<()> {
    for contribution in &book.authors {
        let author = author_get_or_create(conn, &contribution.author.name)?;
        let role = if contribution.role.is_empty() {
            "aut"
        } else {
            contribution.role.as_str()
        };
        conn.execute(
            "INSERT INTO book_author (book_id, author_id, role, position) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (book_id, author_id, role) DO UPDATE SET position = excluded.position",
            params![book_id, author.id, role, contribution.position],
        )?;
    }
    Ok(())
}

fn write_tags(conn: &Connection, book_id: i64, book: &Book) -> Result<()> {
    for tag in &book.tags {
        let tag = tag_get_or_create(conn, &tag.name)?;
        conn.execute(
            "INSERT OR IGNORE INTO book_tag (book_id, tag_id) VALUES (?1, ?2)",
            params![book_id, tag.id],
        )?;
    }
    Ok(())
}

fn insert_file(conn: &Connection, book_id: i64, file: &BookFile) -> Result<i64> {
    // A file without a date is new: now.
    let added_at = if file.added_at == Timestamp::default() {
        Timestamp::now()
    } else {
        file.added_at
    };
    conn.execute(
        "INSERT INTO file (book_id, path, format, size, sha256, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            book_id,
            file.path,
            file.format,
            file.size,
            file.sha256,
            added_at.to_string()
        ],
    )?;
    Ok(conn.last_insert_rowid())
}
