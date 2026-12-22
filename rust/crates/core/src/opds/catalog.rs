use anyhow::Result;
use jiff::Timestamp;
use rusqlite::Connection;

use super::feed::{self, Document};
use crate::db::Db;
use crate::search::{self, Scope};
use crate::snapshot::Library;

const LIMIT: usize = 100;
const TITLE_ORDER: &str =
    "(CASE WHEN b.title_sort = '' THEN b.title ELSE b.title_sort END) COLLATE NOCASE";

#[derive(Clone, Copy)]
pub enum Group {
    Author,
    Series,
}

impl Group {
    fn path(self) -> &'static str {
        match self {
            Self::Author => "/authors",
            Self::Series => "/series",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Author => "Auteurs",
            Self::Series => "Séries",
        }
    }

    fn groups(self, conn: &Connection) -> Result<Vec<(i64, String, i64)>> {
        // OPDS preserves the Go catalog's order and relation counts.
        let query = match self {
            Self::Author => {
                "SELECT a.id, a.name, COUNT(ba.book_id)
                             FROM author a JOIN book_author ba ON ba.author_id = a.id
                             GROUP BY a.id ORDER BY a.sort_name, a.name"
            }
            Self::Series => {
                "SELECT s.id, s.name, COUNT(b.id)
                             FROM series s JOIN book b ON b.series_id = s.id
                             GROUP BY s.id ORDER BY s.sort_name, s.name"
            }
        };
        Ok(conn
            .prepare(query)?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn ids(self, conn: &Connection, id: i64) -> Result<Vec<i64>> {
        let query = match self {
            Self::Author => format!(
                "SELECT b.id FROM book b JOIN book_author ba ON ba.book_id = b.id
                 WHERE ba.author_id = ?1 ORDER BY b.series_id IS NULL, b.series_index, {TITLE_ORDER}"
            ),
            Self::Series => format!(
                "SELECT b.id FROM book b WHERE b.series_id = ?1 ORDER BY b.series_index, {TITLE_ORDER}"
            ),
        };
        Ok(conn
            .prepare(&query)?
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
}

pub enum Page {
    Recent,
    GroupBooks(Group, i64, String),
    Search(String),
}

pub fn groups(db: &Db, base: &str, group: Group, now: Timestamp) -> Result<Document> {
    let groups = db.read(|conn| group.groups(conn))?;
    Ok(feed::groups(
        base,
        group.path(),
        group.name(),
        &groups,
        now,
    )?)
}

pub fn render(db: &Db, base: &str, page: Page, now: Timestamp) -> Result<Document> {
    let (library, ids) = db.read(|conn| {
        // Keep a consistent view of the IDs and their metadata. Writing the XML
        // and sending any response happens after releasing the connection.
        let ids = match &page {
            Page::Recent => conn
                .prepare("SELECT id FROM book ORDER BY added_at DESC, id DESC LIMIT ?1")?
                .query_map([LIMIT as i64], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?,
            Page::GroupBooks(group, id, _) => group.ids(conn, *id)?,
            Page::Search(query) => search::search(conn, query, Scope::All, LIMIT)?,
        };
        Ok((Library::load(conn)?, ids))
    })?;
    let (path, title) = match page {
        Page::Recent => ("/recent".to_owned(), "Ajouts récents".to_owned()),
        Page::Search(query) => (
            format!("/search?q={}", feed::encode(&query)),
            format!("Recherche: {query}"),
        ),
        Page::GroupBooks(group, _, path) => {
            let first = ids.first().and_then(|id| library.book(*id));
            let title = match group {
                Group::Author => first
                    .and_then(|book| book.authors.first())
                    .map_or("Auteur", |author| author.author.name.as_str()),
                Group::Series => first
                    .and_then(|book| book.series.as_ref())
                    .map_or("Série", |series| series.name.as_str()),
            };
            (path, title.to_owned())
        }
    };
    Ok(feed::books(
        base,
        &path,
        &title,
        ids.iter().filter_map(|id| library.book(*id)),
        now,
    )?)
}
