//! The watched folder in the application: the thread of `reliure_core::watch_folder` and the
//! status the settings page shows. The thread reads the settings by itself at every pass.

use gpui_kit::*;
use reliure_core::watch_folder::{Event, Status, Watcher};

use crate::app_state::{self, AppEvent};

#[derive(Default)]
pub struct WatchState {
    watcher: Option<Watcher>,
    pub status: Status,
}

impl Global for WatchState {}

pub fn state(cx: &App) -> &WatchState {
    cx.global::<WatchState>()
}

/// Starts the thread; it does nothing while the option is off.
pub fn init(cx: &mut App) {
    let events = app_state::events(cx);
    let watcher = reliure_core::paths::covers_dir().ok().map(|covers| {
        Watcher::start(app_state::db(cx), covers, move |event| {
            let event = match event {
                Event::Status(status) => AppEvent::Watch(status),
                Event::Imported => AppEvent::LibraryChanged,
            };
            let _ = events.send_blocking(event);
        })
    });
    cx.set_global(WatchState {
        watcher,
        status: Status::default(),
    });
}

pub fn on_status(cx: &mut App, status: Status) {
    cx.global_mut::<WatchState>().status = status;
}

pub fn shutdown(cx: &mut App) {
    cx.global_mut::<WatchState>().watcher = None;
}
