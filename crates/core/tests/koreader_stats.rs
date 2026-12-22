mod common;

use reliure_core::koreader_stats::{self, ReadingStats, find, looks_like_sqlite, read_bytes};
use rusqlite::Connection;

/// A fabricated statistics database: two books, three days.
fn database() -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("statistics.sqlite3");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE book (id INTEGER PRIMARY KEY, title TEXT, authors TEXT, total_read_pages INTEGER);
         CREATE TABLE page_stat_data (id_book INTEGER, page INTEGER, start_time INTEGER, duration INTEGER);
         INSERT INTO book VALUES (1, 'Livre un', 'Ada', 40), (2, 'Livre deux', 'Bob', 10);",
    )
    .unwrap();
    // Noon UTC, so the local day is the same in any time zone from -11 to +11.
    let day = |n: i64| 1_700_000_000 + n * 86_400;
    for (book, at, seconds) in [
        (1, day(0), 600),
        (1, day(0) + 60, 300),
        (2, day(1), 1200),
        (1, day(2), 100),
    ] {
        conn.execute(
            "INSERT INTO page_stat_data VALUES (?1, 1, ?2, ?3)",
            (book, at, seconds),
        )
        .unwrap();
    }
    drop(conn);
    std::fs::read(path).unwrap()
}

#[test]
fn computes_the_aggregates() {
    let stats = read_bytes(&database()).unwrap();
    assert_eq!(
        (
            stats.total_seconds,
            stats.days_read,
            stats.books,
            stats.total_pages
        ),
        (2200, 3, 2, 50)
    );
    assert_eq!(stats.by_weekday.iter().sum::<i64>(), 2200);
    assert_eq!(stats.by_hour.iter().sum::<i64>(), 2200);
    assert_eq!(stats.by_day.len(), 3);
    assert_eq!(stats.longest_day.seconds, 1200);
    assert_eq!(stats.top_books[0].title, "Livre deux");
    assert_eq!(stats.top_books[1].seconds, 1000);
    assert!(stats.month_books.values().flatten().count() >= 2);
    assert_eq!(stats.seconds_on(&stats.by_day[0].date), 900);
    assert_eq!(stats.seconds_on("1999-01-01"), 0);
}

#[test]
fn a_missing_book_table_is_tolerated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.sqlite3");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE page_stat_data (id_book INTEGER, page INTEGER, start_time INTEGER, duration INTEGER);
         INSERT INTO page_stat_data VALUES (1, 1, 1700000000, 60);",
    )
    .unwrap();
    drop(conn);
    let stats = read_bytes(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!((stats.total_seconds, stats.books), (60, 0));
    assert!(stats.top_books.is_empty() && stats.day_books.is_empty());
}

#[test]
fn rejects_what_is_not_a_database() {
    assert!(!looks_like_sqlite(b"hello"));
    assert!(read_bytes(b"not a database at all, really").is_err());
}

#[test]
fn find_tries_the_candidates_in_order() {
    let mut asked = Vec::new();
    let found = find(|path| {
        asked.push(path.to_owned());
        Ok((path == "../settings/statistics.sqlite3").then(|| vec![1, 2, 3]))
    })
    .unwrap();
    assert_eq!(found.unwrap().0, "../settings/statistics.sqlite3");
    assert_eq!(asked.len(), 2);
    assert!(find(|_| Ok(None)).unwrap().is_none());
    let error =
        find(|_| anyhow::bail!("Calibre file exceeds the 16 MiB limit (20 bytes)")).unwrap_err();
    assert!(format!("{error:#}").contains("too large"));
}

#[test]
fn saved_stats_come_back_and_an_old_json_without_new_fields_loads() {
    let db = common::db();
    assert!(koreader_stats::load(&db).unwrap().is_none());
    let mut stats = read_bytes(&database()).unwrap();
    koreader_stats::save(&db, &mut stats).unwrap();
    assert_eq!(koreader_stats::load(&db).unwrap().unwrap(), stats);
    let old: ReadingStats = serde_json::from_str(r#"{"totalSeconds": 5, "daysRead": 1}"#).unwrap();
    assert_eq!(
        (old.total_seconds, old.by_weekday.len(), old.by_hour.len()),
        (5, 7, 24)
    );
}
