//! Authors, series and tags: get-or-create by name and sort names.

use anyhow::{Result, bail};
use rusqlite::{Connection, OptionalExtension, params};

use crate::models::{Author, Series, Tag};

/// A "Last, First" key from a full name: the last word is the key. Deliberately simple.
pub fn derive_sort_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{last}, {}", rest.join(" ")),
        _ => name.to_string(),
    }
}

/// The author called `name`, created if needed. Call inside a write transaction.
pub fn author_get_or_create(conn: &Connection, name: &str) -> Result<Author> {
    let name = name.trim();
    if name.is_empty() {
        bail!("empty author name");
    }
    if let Some(author) = author_by_name(conn, name)? {
        return Ok(author);
    }
    let sort_name = derive_sort_name(name);
    conn.execute(
        "INSERT INTO author (name, sort_name) VALUES (?1, ?2)",
        params![name, sort_name],
    )?;
    Ok(Author {
        id: conn.last_insert_rowid(),
        name: name.into(),
        sort_name,
    })
}

pub fn author_by_name(conn: &Connection, name: &str) -> Result<Option<Author>> {
    Ok(conn
        .query_row(
            "SELECT id, name, sort_name FROM author WHERE name = ?1",
            [name],
            author_row,
        )
        .optional()?)
}

pub fn author_by_id(conn: &Connection, id: i64) -> Result<Option<Author>> {
    Ok(conn
        .query_row(
            "SELECT id, name, sort_name FROM author WHERE id = ?1",
            [id],
            author_row,
        )
        .optional()?)
}

fn author_row(row: &rusqlite::Row) -> rusqlite::Result<Author> {
    Ok(Author {
        id: row.get(0)?,
        name: row.get(1)?,
        sort_name: row.get(2)?,
    })
}

/// Sets an author's sort name. Empty is allowed: the display name is used then.
pub fn set_author_sort(conn: &Connection, author_id: i64, sort_name: &str) -> Result<()> {
    let changed = conn.execute(
        "UPDATE author SET sort_name = ?1 WHERE id = ?2",
        params![sort_name.trim(), author_id],
    )?;
    if changed == 0 {
        bail!("author {author_id} not found");
    }
    Ok(())
}

/// The series called `name`, created if needed. A series sorts by its own name.
pub fn series_get_or_create(conn: &Connection, name: &str) -> Result<Series> {
    let name = name.trim();
    if name.is_empty() {
        bail!("empty series name");
    }
    if let Some(series) = series_by_name(conn, name)? {
        return Ok(series);
    }
    conn.execute(
        "INSERT INTO series (name, sort_name) VALUES (?1, ?1)",
        [name],
    )?;
    Ok(Series {
        id: conn.last_insert_rowid(),
        name: name.into(),
        sort_name: name.into(),
    })
}

pub fn series_by_name(conn: &Connection, name: &str) -> Result<Option<Series>> {
    Ok(conn
        .query_row(
            "SELECT id, name, sort_name FROM series WHERE name = ?1",
            [name],
            |row| {
                Ok(Series {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    sort_name: row.get(2)?,
                })
            },
        )
        .optional()?)
}

/// The tag called `name`, created if needed.
pub fn tag_get_or_create(conn: &Connection, name: &str) -> Result<Tag> {
    let name = name.trim();
    if name.is_empty() {
        bail!("empty tag name");
    }
    let existing = conn
        .query_row("SELECT id, name FROM tag WHERE name = ?1", [name], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })
        .optional()?;
    if let Some(tag) = existing {
        return Ok(tag);
    }
    conn.execute("INSERT INTO tag (name) VALUES (?1)", [name])?;
    Ok(Tag {
        id: conn.last_insert_rowid(),
        name: name.into(),
    })
}
