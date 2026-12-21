//! Reading state and rating set by hand.

use anyhow::Result;
use jiff::Timestamp;

use super::Catalog;
use crate::reading::{self, ReadingState};

/// A manual edit. Progress is a percentage or a page (with an optional total).
#[derive(Debug, Clone, Default)]
pub struct ReadingInput {
    /// `reading`, `complete`, `abandoned` or empty.
    pub status: String,
    /// 0..1.
    pub percent: f64,
    pub page: i64,
    pub total_pages: i64,
    /// "Mark as unread": delete the state.
    pub clear: bool,
}

/// Records progress set by hand. It always wins over the stored value (unlike the device
/// sync, which only moves forward). The rating is kept.
pub fn set_reading_state(ctx: &Catalog, book_id: i64, input: &ReadingInput) -> Result<()> {
    if input.clear {
        return ctx.db.write(|tx| reading::delete_state(tx, book_id));
    }
    ctx.db.write(|tx| {
        let existing = reading::state(tx, book_id)?.unwrap_or_default();
        let pages = if input.total_pages > 0 {
            input.total_pages
        } else {
            existing.pages
        };
        let mut percent = input.percent;
        if input.page > 0 && pages > 0 {
            percent = input.page as f64 / pages as f64;
        }
        let mut status = input.status.trim().to_string();
        if status == "complete" {
            percent = 1.0;
        }
        if status.is_empty() && percent > 0.0 {
            status = "reading".into();
        }
        let percent = if percent.is_nan() {
            0.0
        } else {
            percent.clamp(0.0, 1.0)
        };
        reading::upsert_state(
            tx,
            &ReadingState {
                book_id,
                percent,
                pages,
                status,
                last_read_at: Timestamp::now()
                    .to_string()
                    .chars()
                    .take(10)
                    .collect::<String>(),
                rating: existing.rating,
                rating_manual: existing.rating_manual,
                ..ReadingState::default()
            },
        )
    })
}

/// A star rating from 1 to 5 (0 clears it). Protected from the device sync.
pub fn set_rating(ctx: &Catalog, book_id: i64, rating: i64) -> Result<()> {
    ctx.db.write(|tx| reading::set_rating(tx, book_id, rating))
}
