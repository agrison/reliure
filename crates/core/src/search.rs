//! Full-text search over titles, authors, series and tags (`book_fts`, rowid = book id).

use anyhow::Result;
use rusqlite::{Connection, params_from_iter, types::Value};

/// Where a search looks. An id of 0 means "without": no author, no series, no tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Author(i64),
    Series(i64),
    Tag(i64),
    Book(i64),
}

/// Rebuilds the index entry of a book from its current rows. Call inside the write
/// transaction, after the relations have been updated.
pub fn sync_fts(conn: &Connection, book_id: i64) -> Result<()> {
    let (title, series, authors, tags): (String, String, String, String) = conn.query_row(
        "SELECT b.title,
                COALESCE(s.name, ''),
                COALESCE((SELECT group_concat(a.name, ' ')
                          FROM book_author ba JOIN author a ON a.id = ba.author_id
                          WHERE ba.book_id = b.id), ''),
                COALESCE((SELECT group_concat(t.name, ' ')
                          FROM book_tag bt JOIN tag t ON t.id = bt.tag_id
                          WHERE bt.book_id = b.id), '')
         FROM book b LEFT JOIN series s ON s.id = b.series_id
         WHERE b.id = ?1",
        [book_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    conn.execute("DELETE FROM book_fts WHERE rowid = ?1", [book_id])?;
    conn.execute(
        "INSERT INTO book_fts (rowid, title, authors, series, tags) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![book_id, title, authors, series, tags],
    )?;
    Ok(())
}

/// Turns what the user typed into a safe FTS5 expression: every term quoted (so special
/// characters mean nothing) and followed by `*` (prefix match), terms combined with AND.
/// Empty when there is no term.
pub fn fts_query(text: &str) -> String {
    text.split_whitespace()
        // A quote would end the phrase; NUL is a syntax error for FTS5.
        .map(|word| word.replace(['"', '\0'], ""))
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The `AND …` clause restricting `b` (a `book` row) to a scope; an id goes in `params` as
/// `?2`. Shared by the metadata search and the content search.
pub fn scope_filter(scope: Scope, params: &mut Vec<Value>) -> &'static str {
    match scope {
        Scope::All => "",
        Scope::Author(0) => {
            " AND NOT EXISTS (SELECT 1 FROM book_author ba WHERE ba.book_id = b.id)"
        }
        Scope::Series(0) => " AND b.series_id IS NULL",
        Scope::Tag(0) => " AND NOT EXISTS (SELECT 1 FROM book_tag bt WHERE bt.book_id = b.id)",
        Scope::Author(id) => {
            params.push(Value::Integer(id));
            " AND EXISTS (SELECT 1 FROM book_author ba WHERE ba.book_id = b.id AND ba.author_id = ?2)"
        }
        Scope::Series(id) => {
            params.push(Value::Integer(id));
            " AND b.series_id = ?2"
        }
        Scope::Tag(id) => {
            params.push(Value::Integer(id));
            " AND EXISTS (SELECT 1 FROM book_tag bt WHERE bt.book_id = b.id AND bt.tag_id = ?2)"
        }
        Scope::Book(id) => {
            params.push(Value::Integer(id));
            " AND b.id = ?2"
        }
    }
}

/// Ids of the books matching `text` in `scope`, best match first. `limit` 0 means 50.
pub fn search(conn: &Connection, text: &str, scope: Scope, limit: usize) -> Result<Vec<i64>> {
    let query = fts_query(text);
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let limit = if limit == 0 { 50 } else { limit };
    let mut params = vec![Value::Text(query)];
    let filter = scope_filter(scope, &mut params);
    let sql = format!(
        "SELECT b.id FROM book_fts f JOIN book b ON b.id = f.rowid
         WHERE book_fts MATCH ?1{filter} ORDER BY rank LIMIT {limit}"
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let ids = statement
        .query_map(params_from_iter(params), |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(ids)
}
