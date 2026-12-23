//! Reopening a book where the viewer left it: the position is read when the window opens,
//! written at most once a second while reading and once more when the window closes.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::*;
use reliure_core::models::BookFile;
use reliure_core::viewer::position::{self, Position};

use super::ViewerWindow;
use crate::app_state::AppData;

/// What a viewer window needs to remember its place.
pub struct Resume {
    pub book_id: i64,
    file_id: i64,
    file_size: i64,
    /// The last position read or written.
    pub saved: Option<Position>,
    /// A write is waiting for its second to pass.
    pending: bool,
}

/// Percent read in the viewer, by book: read once from the database, kept up to date by
/// the viewer windows. `None` = never opened in the viewer.
#[derive(Default)]
struct Percents(HashMap<i64, Option<f64>>);

impl Global for Percents {}

/// How far the book was read in the viewer, for the "Resume" button.
pub fn percent(book_id: i64, cx: &mut App) -> Option<f64> {
    if let Some(known) = cx.try_global::<Percents>().and_then(|p| p.0.get(&book_id)) {
        return *known;
    }
    let db = cx.global::<AppData>().db.clone();
    let percent = match db.read(|c| position::load(c, book_id)) {
        Ok(found) => found.map(|p| p.percent),
        Err(error) => {
            log::warn!("viewer: cannot read the position of book {book_id}: {error:#}");
            None
        }
    };
    cx.default_global::<Percents>().0.insert(book_id, percent);
    percent
}

/// The place to reopen a book at, for this file.
pub fn start(book_id: i64, file: &BookFile, cx: &App) -> Resume {
    let db = cx.global::<AppData>().db.clone();
    let saved = match db.read(|c| position::load(c, book_id)) {
        Ok(found) => found.map(|p| p.for_file(file.id, file.size)),
        Err(error) => {
            log::warn!("viewer: cannot read the position of book {book_id}: {error:#}");
            None
        }
    };
    Resume {
        book_id,
        file_id: file.id,
        file_size: file.size,
        saved,
        pending: false,
    }
}

impl ViewerWindow {
    /// Where the reader is now, as stored.
    fn position(&self) -> Option<Position> {
        self.doc.as_ref()?;
        let (chapter, (block, line)) = self.here();
        Some(Position {
            file_id: self.resume.file_id,
            file_size: self.resume.file_size,
            chapter,
            block,
            line,
            percent: f64::from(self.progress()),
        })
    }

    /// After a move: write the position within a second (moves in between are grouped).
    pub(super) fn remember(&mut self, cx: &mut Context<Self>) {
        if self.resume.pending
            || self.loading
            || self.measuring.is_some()
            || self.position() == self.resume.saved
        {
            return;
        }
        self.resume.pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            this.update(cx, |this, cx| {
                this.resume.pending = false;
                this.save_position(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Writes the position now if it moved. Never touches `reading_state`.
    pub(super) fn save_position(&mut self, cx: &mut App) {
        let Some(position) = self.position() else {
            return;
        };
        if Some(position) == self.resume.saved {
            return;
        }
        self.resume.saved = Some(position);
        let book_id = self.resume.book_id;
        if book_id == 0 {
            return; // not in the library: nothing to remember it by
        }
        cx.default_global::<Percents>()
            .0
            .insert(book_id, Some(position.percent));
        let db = cx.global::<AppData>().db.clone();
        if let Err(error) = db.write(|tx| position::save(tx, book_id, &position)) {
            log::warn!("viewer: cannot save the position of book {book_id}: {error:#}");
        }
    }
}
