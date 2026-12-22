//! KOReader's Statistics plugin database (`statistics.sqlite3`): reading time per day, weekday,
//! hour, book and month. The file is fetched from the reader over the Calibre connection, read
//! once, and the result is kept in the library database (table `reading_stats`).
//!
//! All the bucketing is done by SQLite in the computer's local time zone, so "read on Mondays"
//! means the user's own Mondays. The JSON field names are those of the Go version.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use crate::db::Db;

/// Where the database may be, relative to the Calibre inbox of the reader.
pub const CANDIDATES: [&str; 7] = [
    "settings/statistics.sqlite3",
    "../settings/statistics.sqlite3",
    "../../settings/statistics.sqlite3",
    "koreader/settings/statistics.sqlite3",
    "../koreader/settings/statistics.sqlite3",
    "../../koreader/settings/statistics.sqlite3",
    "../../../koreader/settings/statistics.sqlite3",
];

/// The books of the calendar days go back this far.
const DAY_BOOKS_WINDOW_SECONDS: i64 = 200 * 24 * 3600;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DayCount {
    /// `YYYY-MM-DD`, local time.
    pub date: String,
    pub seconds: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BookTime {
    pub title: String,
    pub authors: String,
    pub seconds: i64,
    /// `YYYY-MM-DD`, local time (only for the most read books).
    pub last_read: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReadingStats {
    pub total_seconds: i64,
    pub total_pages: i64,
    pub days_read: i64,
    pub books: i64,
    pub longest_day: DayCount,
    /// Seven values, Monday first.
    pub by_weekday: Vec<i64>,
    /// 24 values, local hour of the day.
    pub by_hour: Vec<i64>,
    /// Chronological.
    pub by_day: Vec<DayCount>,
    /// The most read books, at most 12.
    pub top_books: Vec<BookTime>,
    /// Day → books read that day, most read first; the last 200 days only.
    pub day_books: BTreeMap<String, Vec<BookTime>>,
    /// Month (`YYYY-MM`) → books read, in the order they were first opened; all the history.
    pub month_books: BTreeMap<String, Vec<BookTime>>,
    pub fetched_at: String,
}

impl Default for ReadingStats {
    fn default() -> Self {
        Self {
            total_seconds: 0,
            total_pages: 0,
            days_read: 0,
            books: 0,
            longest_day: DayCount::default(),
            by_weekday: vec![0; 7],
            by_hour: vec![0; 24],
            by_day: Vec::new(),
            top_books: Vec::new(),
            day_books: BTreeMap::new(),
            month_books: BTreeMap::new(),
            fetched_at: String::new(),
        }
    }
}

/// The 16 first bytes of every SQLite file.
pub fn looks_like_sqlite(data: &[u8]) -> bool {
    data.starts_with(b"SQLite format 3\0")
}

/// Tries each candidate path with `fetch` (the reader, by relative path) and returns the first
/// file found with the path that answered. An oversized file is an error with a clear message.
pub fn find(
    mut fetch: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<Option<(String, Vec<u8>)>> {
    for path in CANDIDATES {
        match fetch(path) {
            Ok(Some(data)) => return Ok(Some((path.to_owned(), data))),
            Ok(None) => {}
            Err(error) if error.to_string().contains("exceeds") => {
                return Err(error.context("the statistics database is too large to be fetched"));
            }
            Err(error) => log::warn!("reading stats: {path}: {error:#}"),
        }
    }
    Ok(None)
}

/// Reads the statistics of a database held in memory (written to a temporary file first:
/// SQLite opens files).
pub fn read_bytes(data: &[u8]) -> Result<ReadingStats> {
    if !looks_like_sqlite(data) {
        bail!("the fetched file is not an SQLite database");
    }
    let mut file = tempfile::Builder::new().suffix(".sqlite3").tempfile()?;
    file.write_all(data)?;
    file.flush()?;
    read(file.path())
}

/// Computes the aggregates of a copy of `statistics.sqlite3` (opened read-only).
pub fn read(path: &Path) -> Result<ReadingStats> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stats = ReadingStats::default();
    (stats.total_seconds, stats.days_read) = conn
        .query_row(
            "SELECT COALESCE(SUM(duration), 0),
                    COUNT(DISTINCT strftime('%Y-%m-%d', start_time, 'unixepoch', 'localtime'))
             FROM page_stat_data",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .context("totals")?;
    // The `book` table may be missing on very old versions.
    if let Ok((books, pages)) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(total_read_pages), 0) FROM book",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ) {
        (stats.books, stats.total_pages) = (books, pages);
    }
    // strftime('%w') is 0 = Sunday: remap to Monday first.
    for (weekday, seconds) in pairs(
        &conn,
        "SELECT CAST(strftime('%w', start_time, 'unixepoch', 'localtime') AS INTEGER), SUM(duration)
         FROM page_stat_data GROUP BY 1",
    )
    .context("weekday")?
    {
        if (0..=6).contains(&weekday) {
            stats.by_weekday[((weekday + 6) % 7) as usize] += seconds;
        }
    }
    for (hour, seconds) in pairs(
        &conn,
        "SELECT CAST(strftime('%H', start_time, 'unixepoch', 'localtime') AS INTEGER), SUM(duration)
         FROM page_stat_data GROUP BY 1",
    )
    .context("hour")?
    {
        if (0..=23).contains(&hour) {
            stats.by_hour[hour as usize] += seconds;
        }
    }
    let mut days = conn.prepare(
        "SELECT strftime('%Y-%m-%d', start_time, 'unixepoch', 'localtime') AS d, SUM(duration)
         FROM page_stat_data GROUP BY d ORDER BY d",
    )?;
    for day in days.query_map([], |row| {
        Ok(DayCount {
            date: row.get(0)?,
            seconds: row.get(1)?,
        })
    })? {
        let day = day?;
        if day.seconds > stats.longest_day.seconds {
            stats.longest_day = day.clone();
        }
        stats.by_day.push(day);
    }
    // The next three need the `book` table: best effort on old schemas.
    stats.top_books = top_books(&conn).unwrap_or_default();
    let cutoff = Timestamp::now().as_second() - DAY_BOOKS_WINDOW_SECONDS;
    stats.day_books = grouped_books(
        &conn,
        "SELECT strftime('%Y-%m-%d', p.start_time, 'unixepoch', 'localtime') AS d,
                COALESCE(b.title, ''), COALESCE(b.authors, ''), COALESCE(SUM(p.duration), 0) AS secs
         FROM page_stat_data p JOIN book b ON b.id = p.id_book
         WHERE p.start_time >= ?1
         GROUP BY d, p.id_book HAVING secs > 0 ORDER BY d, secs DESC",
        cutoff,
    )
    .unwrap_or_default();
    stats.month_books = grouped_books(
        &conn,
        "SELECT strftime('%Y-%m', p.start_time, 'unixepoch', 'localtime') AS ym,
                COALESCE(b.title, ''), COALESCE(b.authors, ''), COALESCE(SUM(p.duration), 0) AS secs
         FROM page_stat_data p JOIN book b ON b.id = p.id_book
         WHERE p.start_time >= ?1
         GROUP BY ym, p.id_book HAVING secs > 0 ORDER BY ym, MIN(p.start_time)",
        0,
    )
    .unwrap_or_default();
    Ok(stats)
}

fn pairs(conn: &Connection, sql: &str) -> Result<Vec<(i64, i64)>> {
    let rows = conn
        .prepare(sql)?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn top_books(conn: &Connection) -> Result<Vec<BookTime>> {
    let books = conn
        .prepare(
            "SELECT COALESCE(b.title, ''), COALESCE(b.authors, ''),
                    COALESCE(SUM(p.duration), 0) AS secs,
                    strftime('%Y-%m-%d', MAX(p.start_time), 'unixepoch', 'localtime')
             FROM page_stat_data p JOIN book b ON b.id = p.id_book
             GROUP BY p.id_book HAVING secs > 0 ORDER BY secs DESC LIMIT 12",
        )?
        .query_map([], |row| {
            Ok(BookTime {
                title: row.get(0)?,
                authors: row.get(1)?,
                seconds: row.get(2)?,
                last_read: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(books)
}

/// Rows `(key, title, authors, seconds)` grouped by key, in query order.
fn grouped_books(
    conn: &Connection,
    sql: &str,
    cutoff: i64,
) -> Result<BTreeMap<String, Vec<BookTime>>> {
    let mut out: BTreeMap<String, Vec<BookTime>> = BTreeMap::new();
    let mut statement = conn.prepare(sql)?;
    let rows = statement.query_map([cutoff], |row| {
        Ok((
            row.get::<_, String>(0)?,
            BookTime {
                title: row.get(1)?,
                authors: row.get(2)?,
                seconds: row.get(3)?,
                last_read: String::new(),
            },
        ))
    })?;
    for row in rows {
        let (key, book) = row?;
        out.entry(key).or_default().push(book);
    }
    Ok(out)
}

/// Keeps `stats` (replacing the previous ones), stamped with the time of the fetch.
pub fn save(db: &Db, stats: &mut ReadingStats) -> Result<()> {
    stats.fetched_at = Timestamp::now().to_string();
    let json = serde_json::to_string(stats)?;
    db.write(|tx| {
        tx.execute(
            "INSERT INTO reading_stats (id, fetched_at, data) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET fetched_at = excluded.fetched_at, data = excluded.data",
            (&stats.fetched_at, json),
        )?;
        Ok(())
    })
}

/// The last statistics fetched, or `None`. An unreadable row counts as none.
pub fn load(db: &Db) -> Result<Option<ReadingStats>> {
    db.read(|conn| {
        let json: Option<String> = rusqlite::OptionalExtension::optional(conn.query_row(
            "SELECT data FROM reading_stats WHERE id = 1",
            [],
            |row| row.get(0),
        ))?;
        Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
    })
}

/// The heatmap and the other charts need nothing more than this: seconds of one day.
impl ReadingStats {
    pub fn seconds_on(&self, day: &str) -> i64 {
        self.by_day
            .binary_search_by(|d| d.date.as_str().cmp(day))
            .map_or(0, |at| self.by_day[at].seconds)
    }
}
