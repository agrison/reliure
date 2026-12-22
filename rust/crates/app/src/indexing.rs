//! Content indexing in the background: read the text of the books so the search can look in it.
//! The state is a global of its own: its progress must not make every page recompute.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::{App, Global};
use reliure_core::content::{self, ReindexSummary};

use crate::app_state::{self, AppEvent};
use crate::i18n::{plural, tr, tr_args};

/// Time between two progress reports.
const REPORT_EVERY: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct IndexState {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Raised to stop after the books in progress.
    cancel: Arc<AtomicBool>,
    pending: Option<Request>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Request {
    Missing,
    All,
}

impl Global for IndexState {}

pub fn init(cx: &mut App) {
    cx.set_global(IndexState::default());
}

pub fn state(cx: &App) -> &IndexState {
    cx.global::<IndexState>()
}

pub fn start(cx: &mut App) {
    run(cx, Request::All);
}

fn run(cx: &mut App, request: Request) {
    if !app_state::settings(cx).content_search_enabled {
        return;
    }
    let index = cx.global_mut::<IndexState>();
    if index.running {
        if index.pending != Some(Request::All) {
            index.pending = Some(request);
        }
        return;
    }
    index.running = true;
    index.done = 0;
    index.total = 0;
    index.cancel = Arc::new(AtomicBool::new(false));
    let (cancel, db, events) = (
        index.cancel.clone(),
        app_state::db(cx),
        app_state::events(cx),
    );
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let outcome = (|| {
            let ids = match request {
                Request::All => None,
                Request::Missing => Some(content::unindexed_ids(&db)?),
            };
            content::reindex_all(&db, ids, &cancel, |done, total| {
                if done == 1 || done == total || last.elapsed() >= REPORT_EVERY {
                    last = Instant::now();
                    let _ = events.send_blocking(AppEvent::IndexProgress { done, total });
                }
            })
        })();
        let (summary, error) = match outcome {
            Ok(summary) => (summary, None),
            Err(error) => (ReindexSummary::default(), Some(format!("{error:#}"))),
        };
        let _ = events.send_blocking(AppEvent::IndexDone { summary, error });
    });
}

/// Indexes the books that have no entry yet, at startup and after an import.
pub fn start_missing(cx: &mut App) {
    run(cx, Request::Missing);
}

/// Stops the run in progress (the application is leaving, or the setting was turned off).
pub fn cancel(cx: &App) {
    state(cx).cancel.store(true, Ordering::Relaxed);
}

/// Turns the setting on or off, with what follows.
pub fn set_enabled(cx: &mut App, enabled: bool) {
    app_state::update_settings(cx, |settings| settings.content_search_enabled = enabled);
    if enabled {
        app_state::notify(cx, tr("toast.contentIndexStarted").to_string(), false);
        start(cx);
    } else {
        cancel(cx);
        cx.global_mut::<IndexState>().pending = None;
    }
}

pub fn on_event(cx: &mut App, event: AppEvent) {
    match event {
        AppEvent::IndexProgress { done, total } => {
            let index = cx.global_mut::<IndexState>();
            (index.done, index.total) = (done, total);
        }
        AppEvent::IndexDone { summary, error } => {
            let pending = {
                let index = cx.global_mut::<IndexState>();
                index.running = false;
                index.pending.take()
            };
            if let Some(error) = error {
                app_state::notify(cx, error, true);
            } else if !summary.cancelled
                && summary.total > 0
                && app_state::settings(cx).content_search_enabled
            {
                let mut text = index_count("toast.contentIndexed", summary.indexed);
                for (key, count) in [
                    ("toast.contentEmpty", summary.empty),
                    ("toast.failures", summary.failed),
                ] {
                    if count > 0 {
                        text.push_str(" · ");
                        text.push_str(&index_count(key, count));
                    }
                }
                app_state::notify(cx, text, false);
            }
            if summary.total > 0 {
                // Refresh searches that ran before indexing completed.
                app_state::reload(cx);
            }
            if let Some(request) = pending {
                run(cx, request);
            }
        }
        _ => {}
    }
}

fn index_count(key: &str, count: usize) -> String {
    tr_args(key, &[("count", &count.to_string()), ("s", plural(count))]).to_string()
}
