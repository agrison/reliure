//! Content indexing in the background: read the text of the books so the search can look in it.
//! The state is a global of its own: its progress must not make every page recompute.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{App, Global};
use reliure_core::content::{self, ReindexSummary};

use crate::app_state::{self, AppEvent};
use crate::i18n::{plural, tr_args};

/// Time between two progress reports.
const REPORT_EVERY: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct IndexState {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Raised to stop after the books in progress.
    cancel: Arc<AtomicBool>,
    /// Books were imported while indexing: look again when it ends.
    again: bool,
}

impl Global for IndexState {}

pub fn init(cx: &mut App) {
    cx.set_global(IndexState::default());
}

pub fn state(cx: &App) -> &IndexState {
    cx.global::<IndexState>()
}

/// Indexes `ids` (every book when `None`), unless a run is going on.
pub fn start(cx: &mut App, ids: Option<Vec<i64>>) {
    let index = cx.global_mut::<IndexState>();
    if index.running {
        index.again = true;
        return;
    }
    index.running = true;
    index.done = 0;
    index.total = 0;
    index.again = false;
    index.cancel = Arc::new(AtomicBool::new(false));
    let (cancel, db, events) = (
        index.cancel.clone(),
        app_state::db(cx),
        app_state::events(cx),
    );
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let outcome = content::reindex_all(&db, ids, &cancel, |done, total| {
            if done == total || last.elapsed() >= REPORT_EVERY {
                last = Instant::now();
                let _ = events.send_blocking(AppEvent::IndexProgress { done, total });
            }
        });
        let (summary, error) = match outcome {
            Ok(summary) => (summary, None),
            Err(error) => (ReindexSummary::default(), Some(format!("{error:#}"))),
        };
        let _ = events.send_blocking(AppEvent::IndexDone { summary, error });
    });
}

/// Indexes the books that have no entry yet, if the setting is on. Called after an import.
pub fn start_missing(cx: &mut App) {
    if !app_state::settings(cx).content_search_enabled {
        return;
    }
    match content::unindexed_ids(&app_state::db(cx)) {
        Ok(ids) if !ids.is_empty() => start(cx, Some(ids)),
        Ok(_) => {}
        Err(error) => log::warn!("cannot list the books to index: {error:#}"),
    }
}

/// Stops the run in progress (the application is leaving, or the setting was turned off).
pub fn cancel(cx: &App) {
    state(cx).cancel.store(true, Ordering::Relaxed);
}

/// The setting was turned off: stop, and forget what was read.
pub fn disable(cx: &mut App) {
    cancel(cx);
    let db = app_state::db(cx);
    cx.background_executor()
        .spawn(async move {
            if let Err(error) = content::clear(&db) {
                log::warn!("cannot clear the content index: {error:#}");
            }
        })
        .detach();
}

/// Turns the setting on or off, with what follows.
pub fn set_enabled(cx: &mut App, enabled: bool) {
    app_state::update_settings(cx, |settings| settings.content_search_enabled = enabled);
    if enabled {
        app_state::notify(
            cx,
            crate::i18n::tr("toast.contentIndexStarted").to_string(),
            false,
        );
        start(cx, None);
    } else {
        disable(cx);
    }
}

pub fn on_event(cx: &mut App, event: AppEvent) {
    match event {
        AppEvent::IndexProgress { done, total } => {
            let index = cx.global_mut::<IndexState>();
            (index.done, index.total) = (done, total);
        }
        AppEvent::IndexDone { summary, error } => {
            let again = {
                let index = cx.global_mut::<IndexState>();
                index.running = false;
                std::mem::take(&mut index.again)
            };
            if let Some(error) = error {
                app_state::notify(cx, error, true);
            } else if !summary.cancelled {
                let count = summary.indexed.to_string();
                let text = tr_args(
                    "toast.contentIndexed",
                    &[("count", &count), ("s", plural(summary.indexed))],
                );
                app_state::notify(cx, text.to_string(), false);
            }
            // Books read after the setting was turned off must not stay in the index.
            if !app_state::settings(cx).content_search_enabled {
                disable(cx);
            }
            // The books come and go in the meantime: nothing to reload, but the search results
            // may have changed.
            app_state::reload(cx);
            if again {
                start_missing(cx);
            }
        }
        _ => {}
    }
}
