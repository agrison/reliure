//! Reading state coming from KOReader: from the connected reader or from a folder of sidecars.
//! One reader job at a time (sending, synchronising): the connection is shared.

use std::path::PathBuf;

use gpui_kit::*;
use reliure_core::device::Store;
use reliure_core::koreader_stats;
use reliure_core::koreader_sync::{self, SyncResult};

use crate::app_state;
use crate::dashboard_page::layout;
use crate::i18n::{plural, tr, tr_args};
use crate::reader;

#[derive(Default)]
pub struct KoreaderState {
    pub running: bool,
    /// The summary of the last run of this session.
    pub last: Option<SyncResult>,
    /// The statistics are being fetched.
    pub fetching: bool,
    /// What the last fetch said, for the settings.
    pub stats_line: Option<SharedString>,
}

impl Global for KoreaderState {}

pub fn init(cx: &mut App) {
    cx.set_global(KoreaderState::default());
}

pub fn state(cx: &App) -> &KoreaderState {
    cx.global::<KoreaderState>()
}

/// What the settings ask for when a reader connects: the progress and annotations, then the
/// statistics. Quiet unless something fails or something was read.
pub fn on_connect(cx: &mut App) {
    let settings = app_state::settings(cx);
    let (sync, stats) = (
        settings.koreader_sync_on_connect,
        settings.reading_stats_enabled,
    );
    if sync {
        read_sidecars(cx, Trigger::Connection { then_stats: stats });
    } else if stats {
        fetch_stats(cx, false);
    }
}

/// Why the sidecars are read.
#[derive(Clone, Copy)]
enum Trigger {
    /// The button of the settings: always says what it did.
    Button,
    /// A connection: says nothing when no sent book has a sidecar yet; the statistics follow.
    Connection { then_stats: bool },
}

/// Reads the sidecars of the books Reliure sent, over the Calibre connection.
pub fn sync_from_reader(cx: &mut App) {
    read_sidecars(cx, Trigger::Button);
}

fn read_sidecars(cx: &mut App, trigger: Trigger) {
    if state(cx).running || state(cx).fetching || reader::state(cx).progress.is_some() {
        return;
    }
    let Some((session, device)) = reader::session(cx) else {
        if matches!(trigger, Trigger::Button) {
            app_state::notify(cx, tr("settings.reader.disconnected").to_string(), true);
        }
        return;
    };
    let db = app_state::db(cx);
    let work = cx.background_executor().spawn(async move {
        let inventory = Store::new(reliure_core::paths::devices_dir()?).load(&device)?;
        koreader_sync::sync_device(&db, &inventory.entries, &device, |lpath| {
            session.get_file(lpath)
        })
    });
    run(cx, work, Some(trigger));
}

/// Reads every sidecar under `dir` (a mounted reader, or a synchronised copy).
pub fn sync_folder(cx: &mut App, dir: PathBuf) {
    if state(cx).running {
        return;
    }
    let (db, library) = (app_state::db(cx), app_state::library(cx));
    let work = cx
        .background_executor()
        .spawn(async move { koreader_sync::sync_folder(&db, &library, &dir) });
    run(cx, work, None);
}

/// `trigger` is `None` for a folder: the statistics only come from the reader.
fn run(cx: &mut App, work: Task<anyhow::Result<SyncResult>>, trigger: Option<Trigger>) {
    cx.global_mut::<KoreaderState>().running = true;
    cx.spawn(async move |cx| {
        let result = work.await;
        cx.update(|cx| {
            cx.global_mut::<KoreaderState>().running = false;
            match result {
                Ok(result) => {
                    let quiet =
                        matches!(trigger, Some(Trigger::Connection { .. })) && result.scanned == 0;
                    if !quiet {
                        let (text, error) = report(&result, trigger.is_some());
                        app_state::notify(cx, text, error);
                    }
                    cx.global_mut::<KoreaderState>().last = Some(result);
                    // Progress, ratings and annotations changed: the cards and shelves follow.
                    app_state::reload(cx);
                }
                Err(error) => {
                    let details = format!("{error:#}");
                    let text = tr_args("toast.syncFailed", &[("error", &details)]);
                    app_state::notify(cx, text.to_string(), true);
                }
            }
            if let Some(Trigger::Connection { then_stats: true }) = trigger {
                fetch_stats(cx, false);
            }
        });
    })
    .detach();
}

/// The notification of a run: what was synchronised, then what could not be matched.
fn report(result: &SyncResult, from_reader: bool) -> (String, bool) {
    if result.scanned == 0 {
        return (tr("toast.koreader.noSidecar").to_string(), false);
    }
    let key = if from_reader {
        "toast.koreader.syncedFromReader"
    } else {
        "toast.koreader.synced"
    };
    let count = |n: usize| [("count", n.to_string()), ("s", plural(n).to_owned())];
    let with = |key: &str, n: usize| {
        let args = count(n);
        tr_args(key, &[("count", &args[0].1), ("s", &args[1].1)]).to_string()
    };
    let mut text = with(key, result.matched);
    if result.annotations > 0 {
        text.push_str(" · ");
        text.push_str(&with("toast.koreader.annotations", result.annotations));
    }
    if result.unmatched > 0 {
        text.push_str(" · ");
        text.push_str(&with("toast.koreader.unmatched", result.unmatched));
    }
    (text, false)
}

/// Fetches KOReader's statistics database over the Calibre connection, reads it and keeps the
/// result in the library database. `manual` runs say what they found; the automatic one after
/// a connection stays quiet unless it fails.
pub fn fetch_stats(cx: &mut App, manual: bool) {
    if state(cx).running || state(cx).fetching || reader::state(cx).progress.is_some() {
        return;
    }
    let Some((session, _)) = reader::session(cx) else {
        if manual {
            app_state::notify(cx, tr("settings.reader.disconnected").to_string(), true);
        }
        return;
    };
    let db = app_state::db(cx);
    let koreader = cx.global_mut::<KoreaderState>();
    koreader.fetching = true;
    koreader.stats_line = None;
    let work = cx.background_executor().spawn(async move {
        let Some((path, data)) = koreader_stats::find(|lpath| session.get_file_above_inbox(lpath))?
        else {
            return Ok(None);
        };
        let mut stats = koreader_stats::read_bytes(&data)?;
        koreader_stats::save(&db, &mut stats)?;
        Ok::<_, anyhow::Error>(Some((path, stats)))
    });
    cx.spawn(async move |cx| {
        let result = work.await;
        cx.update(|cx| {
            let line = match &result {
                Ok(Some((path, stats))) => Some(tr_args(
                    "settings.stats.fetched",
                    &[
                        ("path", path),
                        ("time", &layout::duration(stats.total_seconds)),
                        ("days", &stats.days_read.to_string()),
                    ],
                )),
                Ok(None) => Some(tr_args(
                    "settings.stats.notFound",
                    &[("tried", &koreader_stats::CANDIDATES.len().to_string())],
                )),
                Err(error) => {
                    let details = format!("{error:#}");
                    Some(tr_args("toast.syncFailed", &[("error", &details)]))
                }
            };
            if let Some(line) = &line
                && (manual || result.is_err())
            {
                app_state::notify(cx, line.to_string(), result.is_err());
            }
            let koreader = cx.global_mut::<KoreaderState>();
            koreader.fetching = false;
            koreader.stats_line = line;
        });
    })
    .detach();
}
