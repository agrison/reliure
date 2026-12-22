//! Reading progress, ratings and annotations, as mirrored from KOReader (or set by hand).

use anyhow::Result;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};
use sha2::{Digest, Sha256};

use crate::models::parse_timestamp;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadingState {
    pub book_id: i64,
    /// 0..1.
    pub percent: f64,
    /// Total pages of the device rendering; 0 means unknown.
    pub pages: i64,
    /// `reading`, `complete`, `abandoned`, `new` or empty.
    pub status: String,
    pub device: String,
    /// KOReader's `summary.modified`, verbatim.
    pub last_read_at: String,
    /// 1..5, 0 means unrated.
    pub rating: i64,
    /// Rated inside Reliure: protected from device sync.
    pub rating_manual: bool,
    pub synced_at: Timestamp,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Annotation {
    pub id: i64,
    pub book_id: i64,
    pub text: String,
    pub note: String,
    pub chapter: String,
    pub drawer: String,
    /// The device's date, verbatim.
    pub created_at: String,
}

const STATE_COLUMNS: &str =
    "book_id, percent, pages, status, device, last_read_at, rating, rating_manual, synced_at";

fn state_from_row(row: &Row) -> rusqlite::Result<ReadingState> {
    Ok(ReadingState {
        book_id: row.get(0)?,
        percent: row.get(1)?,
        pages: row.get(2)?,
        status: row.get(3)?,
        device: row.get(4)?,
        last_read_at: row.get(5)?,
        rating: row.get(6)?,
        rating_manual: row.get(7)?,
        synced_at: parse_timestamp(&row.get::<_, String>(8)?),
    })
}

/// Inserts or replaces the reading state of a book. An unset `synced_at` means now.
pub fn upsert_state(conn: &Connection, state: &ReadingState) -> Result<()> {
    let synced_at = if state.synced_at == Timestamp::default() {
        Timestamp::now()
    } else {
        state.synced_at
    };
    // The Go version writes whole seconds: keep the same shape.
    let synced_at = Timestamp::from_second(synced_at.as_second())?.to_string();
    conn.execute(
        "INSERT INTO reading_state (book_id, percent, pages, status, device, last_read_at, rating, rating_manual, synced_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (book_id) DO UPDATE SET
            percent = excluded.percent, pages = excluded.pages, status = excluded.status,
            device = excluded.device, last_read_at = excluded.last_read_at,
            rating = excluded.rating, rating_manual = excluded.rating_manual,
            synced_at = excluded.synced_at",
        params![
            state.book_id, state.percent, state.pages, state.status, state.device,
            state.last_read_at, state.rating, state.rating_manual, synced_at
        ],
    )?;
    Ok(())
}

pub fn state(conn: &Connection, book_id: i64) -> Result<Option<ReadingState>> {
    let sql = format!("SELECT {STATE_COLUMNS} FROM reading_state WHERE book_id = ?1");
    Ok(conn.query_row(&sql, [book_id], state_from_row).optional()?)
}

/// Every reading state, in book order.
pub fn all_states(conn: &Connection) -> Result<Vec<ReadingState>> {
    let sql = format!("SELECT {STATE_COLUMNS} FROM reading_state");
    let states = conn
        .prepare(&sql)?
        .query_map([], state_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(states)
}

/// "Mark as unread": forgets the state of a book.
pub fn delete_state(conn: &Connection, book_id: i64) -> Result<()> {
    conn.execute("DELETE FROM reading_state WHERE book_id = ?1", [book_id])?;
    Ok(())
}

/// Orders reading statuses from least to most advanced, so a sync only moves a book forward.
pub fn status_rank(status: &str) -> u8 {
    match status {
        "complete" => 4,
        "abandoned" => 3,
        "reading" => 2,
        "new" => 1,
        _ => 0,
    }
}

/// The most advanced of two statuses (the first one on a tie).
pub fn best_status<'a>(a: &'a str, b: &'a str) -> &'a str {
    if status_rank(b) > status_rank(a) {
        b
    } else {
        a
    }
}

/// A finished book counts as fully read, whatever percentage is stored.
fn effective_percent(state: &ReadingState) -> f64 {
    if state.status == "complete" {
        1.0
    } else {
        state.percent
    }
}

/// What [`merge`] did with a device state, so the sync can say why the database moved or not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MergeOutcome {
    /// No local state existed: the device state was taken as it is.
    pub created: bool,
    /// The stored row changed.
    pub changed: bool,
    pub progress: bool,
    pub status: bool,
    pub rating: bool,
    pub pages: bool,
    /// Why nothing changed, when `changed` is false.
    pub reason: &'static str,
    pub before: Option<ReadingState>,
    /// The state to store.
    pub after: ReadingState,
    pub incoming: ReadingState,
}

/// Merges a state read from a KOReader device into the local one. Per field:
/// - progress: taken only when the device is further along (never rolls back);
/// - status: taken only when more advanced (new < reading < abandoned < complete), whatever the
///   percentage: KOReader keeps `percent_finished` at 1 once a book is finished, so "marked as
///   read" would otherwise never arrive;
/// - pages: learned when unknown;
/// - rating: mirrored unless the user rated the book inside Reliure.
pub fn merge(local: Option<&ReadingState>, incoming: &ReadingState) -> MergeOutcome {
    let Some(local) = local else {
        // Came from the device, not set by hand.
        let after = ReadingState {
            rating_manual: false,
            ..incoming.clone()
        };
        return MergeOutcome {
            created: true,
            changed: true,
            after,
            incoming: incoming.clone(),
            ..MergeOutcome::default()
        };
    };
    let mut out = MergeOutcome {
        before: Some(local.clone()),
        incoming: incoming.clone(),
        ..MergeOutcome::default()
    };
    let mut merged = local.clone();
    if effective_percent(incoming) > effective_percent(local) {
        merged.percent = incoming.percent;
        merged.last_read_at = incoming.last_read_at.clone();
        merged.device = incoming.device.clone();
        out.progress = true;
    }
    if status_rank(&incoming.status) > status_rank(&local.status) {
        merged.status = incoming.status.clone();
        merged.last_read_at = incoming.last_read_at.clone();
        merged.device = incoming.device.clone();
        out.status = true;
    }
    if merged.pages == 0 && incoming.pages > 0 {
        merged.pages = incoming.pages;
        out.pages = true;
    }
    if !local.rating_manual && incoming.rating != local.rating {
        merged.rating = incoming.rating;
        out.rating = true;
    }
    out.changed = out.progress || out.status || out.pages || out.rating;
    out.reason = if out.changed {
        ""
    } else {
        skip_reason(local, incoming)
    };
    out.after = merged;
    out
}

fn skip_reason(local: &ReadingState, incoming: &ReadingState) -> &'static str {
    if effective_percent(incoming) < effective_percent(local) {
        "local progress is further along"
    } else if local.rating_manual && incoming.rating != local.rating {
        "identical progress/status; rating protected (set in Reliure)"
    } else {
        "device state identical to the local one"
    }
}

/// Merges a device state into the database (see [`merge`]); writes only when something changed.
pub fn merge_device_state(conn: &Connection, incoming: &ReadingState) -> Result<MergeOutcome> {
    let local = state(conn, incoming.book_id)?;
    let outcome = merge(local.as_ref(), incoming);
    if outcome.changed {
        upsert_state(conn, &outcome.after)?;
    }
    Ok(outcome)
}

/// Records a star rating chosen inside Reliure (0 to 5, 0 clears it). A rating above 0 is
/// protected from device sync; clearing it hands the rating back to the device.
pub fn set_rating(conn: &Connection, book_id: i64, rating: i64) -> Result<()> {
    let rating = rating.clamp(0, 5);
    let mut state = state(conn, book_id)?.unwrap_or(ReadingState {
        book_id,
        ..Default::default()
    });
    state.rating = rating;
    state.rating_manual = rating > 0;
    upsert_state(conn, &state)
}

/// Replaces the annotations of a book by `annotations`, so a re-sync reflects the device
/// exactly. Exact duplicates collapse (same text, note, chapter and date).
pub fn replace_annotations(
    conn: &Connection,
    book_id: i64,
    annotations: &[Annotation],
) -> Result<()> {
    conn.execute("DELETE FROM annotation WHERE book_id = ?1", [book_id])?;
    let mut insert = conn.prepare_cached(
        "INSERT OR IGNORE INTO annotation (book_id, text, note, chapter, drawer, created_at, dedup_key)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for a in annotations {
        insert.execute(params![
            book_id,
            a.text,
            a.note,
            a.chapter,
            a.drawer,
            a.created_at,
            annotation_key(a)
        ])?;
    }
    Ok(())
}

/// The annotations of a book, newest first.
pub fn annotations(conn: &Connection, book_id: i64) -> Result<Vec<Annotation>> {
    let list = conn
        .prepare_cached(
            "SELECT id, book_id, text, note, chapter, drawer, created_at
             FROM annotation WHERE book_id = ?1 ORDER BY created_at DESC, id DESC",
        )?
        .query_map([book_id], |row| {
            Ok(Annotation {
                id: row.get(0)?,
                book_id: row.get(1)?,
                text: row.get(2)?,
                note: row.get(3)?,
                chapter: row.get(4)?,
                drawer: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(list)
}

/// Number of annotations per book, for the badges: `(book id, count)`.
pub fn annotation_counts(conn: &Connection) -> Result<Vec<(i64, usize)>> {
    let counts = conn
        .prepare("SELECT book_id, COUNT(*) FROM annotation GROUP BY book_id")?
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, i64>(1)? as usize)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(counts)
}

/// The first 16 bytes of the SHA-256 of text, note, chapter and date, as hex. Identical to the
/// Go version: changing it would duplicate every annotation when alternating between them.
fn annotation_key(a: &Annotation) -> String {
    let mut hasher = Sha256::new();
    for (index, part) in [&a.text, &a.note, &a.chapter, &a.created_at]
        .into_iter()
        .enumerate()
    {
        if index > 0 {
            hasher.update([0u8]);
        }
        hasher.update(part.as_bytes());
    }
    hasher
        .finalize()
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
