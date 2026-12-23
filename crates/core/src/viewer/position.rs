//! Where the built-in viewer was in each book (`viewer_position`, migration 0011) and its
//! bookmarks (`viewer_bookmark`, 0012). Never mixed with `reading_state` or the
//! annotations, which belong to KOReader.

use anyhow::Result;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

/// A place in a book, for the file it was read in.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Position {
    pub file_id: i64,
    pub file_size: i64,
    /// Index in the reading order.
    pub chapter: usize,
    /// Block of the chapter, and line of that block, at the top of the page.
    pub block: usize,
    pub line: usize,
    /// 0..1 through the whole book.
    pub percent: f64,
}

impl Position {
    /// The place to reopen in this file: the same, or the start of the same chapter when the
    /// file changed since (its blocks may have moved).
    pub fn for_file(&self, file_id: i64, file_size: i64) -> Position {
        if self.file_id == file_id && self.file_size == file_size {
            *self
        } else {
            Position {
                file_id,
                file_size,
                block: 0,
                line: 0,
                ..*self
            }
        }
    }
}

pub fn load(conn: &Connection, book_id: i64) -> Result<Option<Position>> {
    Ok(conn
        .query_row(
            "SELECT file_id, file_size, chapter, block, line, percent
             FROM viewer_position WHERE book_id = ?1",
            [book_id],
            |row| {
                let index = |i: usize| row.get::<_, i64>(i).map(|v| v.max(0) as usize);
                Ok(Position {
                    file_id: row.get(0)?,
                    file_size: row.get(1)?,
                    chapter: index(2)?,
                    block: index(3)?,
                    line: index(4)?,
                    percent: row.get::<_, f64>(5)?.clamp(0., 1.),
                })
            },
        )
        .optional()?)
}

pub fn save(conn: &Connection, book_id: i64, position: &Position) -> Result<()> {
    let now = Timestamp::from_second(Timestamp::now().as_second())?.to_string();
    conn.execute(
        "INSERT INTO viewer_position (book_id, file_id, file_size, chapter, block, line, percent, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (book_id) DO UPDATE SET
            file_id = excluded.file_id, file_size = excluded.file_size,
            chapter = excluded.chapter, block = excluded.block, line = excluded.line,
            percent = excluded.percent, updated_at = excluded.updated_at",
        params![
            book_id,
            position.file_id,
            position.file_size,
            position.chapter as i64,
            position.block as i64,
            position.line as i64,
            position.percent.clamp(0., 1.),
            now
        ],
    )?;
    Ok(())
}

/// A bookmarked page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bookmark {
    pub id: i64,
    pub chapter: usize,
    pub block: usize,
    pub line: usize,
    /// The first words of the page.
    pub label: String,
    pub percent: f64,
}

/// The bookmarks of a book, in reading order.
pub fn bookmarks(conn: &Connection, book_id: i64) -> Result<Vec<Bookmark>> {
    let mut statement = conn.prepare(
        "SELECT id, chapter, block, line, label, percent FROM viewer_bookmark
         WHERE book_id = ?1 ORDER BY chapter, block, line",
    )?;
    let rows = statement.query_map([book_id], |row| {
        let index = |i: usize| row.get::<_, i64>(i).map(|v| v.max(0) as usize);
        Ok(Bookmark {
            id: row.get(0)?,
            chapter: index(1)?,
            block: index(2)?,
            line: index(3)?,
            label: row.get(4)?,
            percent: row.get::<_, f64>(5)?.clamp(0., 1.),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Adds a bookmark (the same place twice keeps one). Returns its id.
pub fn add_bookmark(conn: &Connection, book_id: i64, bookmark: &Bookmark) -> Result<i64> {
    let now = Timestamp::from_second(Timestamp::now().as_second())?.to_string();
    conn.execute(
        "INSERT INTO viewer_bookmark (book_id, chapter, block, line, label, percent, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (book_id, chapter, block, line) DO UPDATE SET label = excluded.label",
        params![
            book_id,
            bookmark.chapter as i64,
            bookmark.block as i64,
            bookmark.line as i64,
            bookmark.label,
            bookmark.percent.clamp(0., 1.),
            now
        ],
    )?;
    Ok(conn.query_row(
        "SELECT id FROM viewer_bookmark WHERE book_id = ?1 AND chapter = ?2 AND block = ?3 AND line = ?4",
        params![
            book_id,
            bookmark.chapter as i64,
            bookmark.block as i64,
            bookmark.line as i64
        ],
        |row| row.get(0),
    )?)
}

pub fn delete_bookmark(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM viewer_bookmark WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::models::Book;

    #[test]
    fn a_position_is_saved_replaced_and_dropped_with_its_book() {
        let db = Db::open_in_memory().unwrap();
        let book_id = db
            .write(|tx| {
                crate::books::create(
                    tx,
                    &Book {
                        title: "T".into(),
                        ..Book::default()
                    },
                )
            })
            .unwrap();
        assert_eq!(db.read(|c| load(c, book_id)).unwrap(), None);
        let mut position = Position {
            file_id: 7,
            file_size: 1000,
            chapter: 3,
            block: 42,
            line: 2,
            percent: 0.37,
        };
        db.write(|tx| save(tx, book_id, &position)).unwrap();
        position.block = 50;
        db.write(|tx| save(tx, book_id, &position)).unwrap();
        assert_eq!(db.read(|c| load(c, book_id)).unwrap(), Some(position));
        // Another file: same chapter, from its start.
        let moved = position.for_file(8, 1000);
        assert_eq!((moved.chapter, moved.block, moved.line), (3, 0, 0));
        assert_eq!(position.for_file(7, 1000), position);
        db.write(|tx| {
            tx.execute("DELETE FROM book WHERE id = ?1", [book_id])?;
            Ok(())
        })
        .unwrap();
        assert_eq!(db.read(|c| load(c, book_id)).unwrap(), None);
    }

    #[test]
    fn bookmarks_are_kept_in_reading_order_without_duplicates() {
        let db = Db::open_in_memory().unwrap();
        let book_id = db
            .write(|tx| {
                crate::books::create(
                    tx,
                    &Book {
                        title: "T".into(),
                        ..Book::default()
                    },
                )
            })
            .unwrap();
        let mark = |chapter, block, label: &str| Bookmark {
            chapter,
            block,
            label: label.into(),
            percent: 0.5,
            ..Bookmark::default()
        };
        let late = db
            .write(|tx| add_bookmark(tx, book_id, &mark(4, 2, "late")))
            .unwrap();
        let early = db
            .write(|tx| add_bookmark(tx, book_id, &mark(1, 9, "early")))
            .unwrap();
        let again = db
            .write(|tx| add_bookmark(tx, book_id, &mark(4, 2, "late, renamed")))
            .unwrap();
        assert_eq!(again, late);
        let labels: Vec<String> = db
            .read(|c| bookmarks(c, book_id))
            .unwrap()
            .into_iter()
            .map(|b| b.label)
            .collect();
        assert_eq!(labels, ["early", "late, renamed"]);
        db.write(|tx| delete_bookmark(tx, early)).unwrap();
        assert_eq!(db.read(|c| bookmarks(c, book_id)).unwrap().len(), 1);
    }
}
