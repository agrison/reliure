//! The reader's connection, local presence snapshot and single transfer queue.

use std::sync::Arc;

use gpui_kit::*;
use reliure_core::calibre::{DeviceEvent, Server, ServerConfig};
use reliure_core::device::{BookStates, Store};
use reliure_core::device_sync::{self, SendProgress, SendResult};

use crate::app_state::{self, AppData, AppEvent};
use crate::i18n::{plural, tr, tr_args};

#[derive(Default)]
pub struct Reader {
    server: Option<Server>,
    generation: u64,
    inventory_request: u64,
    pub presence_version: u64,
    pub presence: Arc<BookStates>,
    pub device: Option<String>,
    pub address: Option<String>,
    pub busy: bool,
    pub error: Option<SharedString>,
    pub progress: Option<SendProgress>,
    job: u64,
    sending_done: Option<async_channel::Receiver<()>>,
}

impl Global for Reader {}

pub fn state(cx: &App) -> &Reader {
    cx.global::<Reader>()
}

pub fn connected_states(cx: &App) -> Option<Arc<BookStates>> {
    let reader = state(cx);
    reader.device.as_ref().map(|_| reader.presence.clone())
}

pub fn init(cx: &mut App) {
    cx.set_global(Reader::default());
    refresh_presence(cx);
    if app_state::settings(cx).calibre_enabled {
        set_enabled(cx, true);
    }
}

pub fn set_enabled(cx: &mut App, enabled: bool) {
    let reader = cx.global_mut::<Reader>();
    if reader.busy {
        return;
    }
    reader.busy = true;
    reader.error = None;
    reader.address = None;
    let disconnected = reader.device.take().is_some();
    reader.generation += 1;
    let generation = reader.generation;
    let previous = reader.server.take();
    if disconnected {
        app_state::reload(cx);
    }
    let events = app_state::events(cx);
    let transition = cx.background_executor().spawn(async move {
        drop(previous);
        if !enabled {
            return Ok(None);
        }
        let mut server = Server::new(ServerConfig::default(), move |event| {
            let _ = events.send_blocking(AppEvent::ReaderConnection { generation, event });
        });
        server.start()?;
        let address = reliure_core::opds::public_address(server.port()).to_string();
        Ok::<_, anyhow::Error>(Some((server, address)))
    });
    cx.spawn(async move |cx| {
        let result = transition.await;
        cx.update(|cx| {
            let reader = cx.global_mut::<Reader>();
            reader.busy = false;
            match result {
                Ok(Some((server, address))) => {
                    reader.server = Some(server);
                    reader.address = Some(address);
                }
                Ok(None) => {}
                Err(error) => {
                    let error = format!("{error:#}");
                    let message = tr_args("settings.reader.error", &[("error", &error)]);
                    reader.error = Some(message.clone());
                    app_state::notify(cx, message.to_string(), true);
                }
            }
            let enabled = state(cx).server.is_some();
            if app_state::settings(cx).calibre_enabled != enabled {
                app_state::update_settings(cx, |settings| settings.calibre_enabled = enabled);
            }
        });
    })
    .detach();
}

pub fn on_event(cx: &mut App, event: AppEvent) {
    match event {
        AppEvent::ReaderConnection { generation, event } if generation == state(cx).generation => {
            match event {
                DeviceEvent::Connected(device) => {
                    let device = device.trim().to_owned();
                    let changed = app_state::settings(cx).last_device_name != device;
                    let reader = cx.global_mut::<Reader>();
                    reader.device = Some(device.clone());
                    if changed {
                        reader.presence = Arc::default();
                        reader.presence_version += 1;
                        if !device.is_empty() {
                            app_state::update_settings(cx, |settings| {
                                settings.last_device_name = device
                            });
                        }
                    }
                    refresh_presence(cx);
                    schedule_on_connect(cx);
                }
                DeviceEvent::Disconnected => {
                    cx.global_mut::<Reader>().device = None;
                    // The last inventory remains visible, but shelf rules distinguish a live device.
                    app_state::reload(cx);
                }
            }
        }
        AppEvent::ReaderProgress { job, progress }
            if job == state(cx).job && state(cx).progress.is_some() =>
        {
            cx.global_mut::<Reader>().progress = Some(progress);
        }
        _ => {}
    }
}

/// Two seconds after a connection, when asked in the settings: the session settles first.
fn schedule_on_connect(cx: &mut App) {
    let settings = app_state::settings(cx);
    if !settings.koreader_sync_on_connect && !settings.reading_stats_enabled {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_secs(2))
            .await;
        cx.update(crate::koreader::on_connect);
    })
    .detach();
}

fn refresh_presence(cx: &mut App) {
    let device = state(cx)
        .device
        .clone()
        .unwrap_or_else(|| app_state::settings(cx).last_device_name.clone());
    if device.trim().is_empty() {
        return;
    }
    let reader = cx.global_mut::<Reader>();
    reader.inventory_request += 1;
    let request = reader.inventory_request;
    let task = cx.background_executor().spawn(async move {
        let inventory = Store::new(reliure_core::paths::devices_dir()?).load(&device)?;
        Ok::<_, anyhow::Error>(BookStates::from_inventory(&inventory))
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            if state(cx).inventory_request != request {
                return;
            }
            let states = match result {
                Ok(states) => states,
                Err(error) => {
                    let details = format!("{error:#}");
                    let text = tr_args("settings.reader.inventoryError", &[("error", &details)]);
                    app_state::notify(cx, text.to_string(), true);
                    BookStates::default()
                }
            };
            let reader = cx.global_mut::<Reader>();
            reader.presence = Arc::new(states);
            reader.presence_version += 1;
            if reader.device.is_some() {
                app_state::reload(cx);
            }
        });
    })
    .detach();
}

/// The live connection and the reader's name, when a reader is connected.
pub fn session(cx: &App) -> Option<(Arc<reliure_core::calibre::Session>, String)> {
    let reader = state(cx);
    let session = reader.server.as_ref().and_then(Server::session)?;
    Some((session, reader.device.clone()?))
}

pub fn send(cx: &mut App, ids: Vec<i64>) -> bool {
    let reader = state(cx);
    if reader.progress.is_some() || ids.is_empty() || crate::koreader::state(cx).running {
        return false;
    }
    let Some(session) = reader.server.as_ref().and_then(Server::session) else {
        app_state::notify(cx, tr("settings.reader.disconnected").to_string(), true);
        return false;
    };
    let (done_sender, done_receiver) = async_channel::bounded::<()>(1);
    let reader = cx.global_mut::<Reader>();
    reader.sending_done = Some(done_receiver);
    reader.progress = Some(SendProgress {
        total: ids.len(),
        ..SendProgress::default()
    });
    reader.job += 1;
    let job = reader.job;
    let events = app_state::events(cx);
    let template = app_state::settings(cx).remote_path_template.clone();
    let library = app_state::library(cx);
    let db = cx.global::<AppData>().db.clone();
    let work = cx.background_executor().spawn(async move {
        let result = reliure_core::paths::devices_dir().map(|path| {
            device_sync::send_books(
                &session,
                &db,
                &Store::new(path),
                &library,
                &template,
                &ids,
                |progress| {
                    let _ = events.send_blocking(AppEvent::ReaderProgress { job, progress });
                },
            )
        });
        drop(done_sender);
        result
    });
    cx.spawn(async move |cx| {
        let result = work.await;
        cx.update(|cx| {
            let reader = cx.global_mut::<Reader>();
            reader.progress = None;
            reader.sending_done = None;
            match result {
                Ok(result) => {
                    report(cx, &result);
                    if result.sent > 0 {
                        refresh_presence(cx);
                    }
                }
                Err(error) => {
                    let details = format!("{error:#}");
                    let message = tr_args("toast.sendFailed", &[("error", &details)]);
                    app_state::notify(cx, message.to_string(), true);
                }
            }
        });
    })
    .detach();
    true
}

fn report(cx: &mut App, result: &SendResult) {
    let mut message = tr_args(
        "toast.sentToReader",
        &[
            ("count", &result.sent.to_string()),
            ("s", plural(result.sent)),
        ],
    )
    .to_string();
    if result.failed > 0 {
        message.push_str(" · ");
        message.push_str(&tr_args(
            "toast.failures",
            &[
                ("count", &result.failed.to_string()),
                ("s", plural(result.failed)),
            ],
        ));
    }
    if let Some(error) = &result.first_error {
        message.push_str(&format!(" · {error}"));
    }
    if let Some(error) = &result.inventory_error {
        message.push_str(&format!(" · {} ({error})", tr("toast.inventoryNotUpdated")));
    }
    app_state::notify(
        cx,
        message,
        result.failed > 0 || !result.inventory_sent && result.sent > 0,
    );
}

pub fn shutdown(cx: &mut App) -> impl Future<Output = ()> + use<> {
    let reader = cx.global_mut::<Reader>();
    let server = reader.server.take();
    let done = reader.sending_done.take();
    // Interrupt a live exchange immediately so the send worker can save its successful entries.
    if let Some(session) = server.as_ref().and_then(Server::session) {
        session.close();
    }
    let stop = cx.background_executor().spawn(async move { drop(server) });
    async move {
        if let Some(done) = done {
            let _ = done.recv().await;
        }
        stop.await;
    }
}
