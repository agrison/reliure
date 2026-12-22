//! The GPUI controls for the local OPDS server. Socket work stays off the UI thread.

use gpui_kit::*;
use reliure_core::opds::{self, OpdsServer};

use crate::app_state;
use crate::i18n::tr_args;

#[derive(Default)]
pub struct OpdsState {
    server: Option<OpdsServer>,
    pub busy: bool,
    pub url: Option<String>,
    pub error: Option<SharedString>,
}

impl Global for OpdsState {}

pub fn state(cx: &App) -> &OpdsState {
    cx.global::<OpdsState>()
}

pub fn init(cx: &mut App) {
    cx.set_global(OpdsState::default());
    if app_state::settings(cx).opds_enabled {
        set_enabled(cx, true);
    }
}

pub fn set_enabled(cx: &mut App, enabled: bool) {
    let port = app_state::settings(cx).opds_port;
    configure(cx, enabled, port);
}

pub fn set_port(cx: &mut App, port: u16) {
    let settings = app_state::settings(cx);
    if port == settings.opds_port || state(cx).busy {
        return;
    }
    if settings.opds_enabled {
        configure(cx, true, port);
    } else {
        cx.global_mut::<OpdsState>().error = None;
        app_state::update_settings(cx, |settings| settings.opds_port = port);
    }
}

fn configure(cx: &mut App, enabled: bool, port: u16) {
    let state = cx.global_mut::<OpdsState>();
    if state.busy {
        return;
    }
    state.busy = true;
    state.error = None;
    state.url = None;
    let previous = state.server.take();
    let db = app_state::db(cx);
    let server = cx.background_executor().spawn(async move {
        if let Some(server) = previous {
            server.stop();
        }
        if !enabled {
            return Ok(None);
        }
        let server = OpdsServer::start(db, reliure_core::paths::covers_dir()?, port)?;
        let url = opds::public_url(server.port());
        Ok::<_, anyhow::Error>(Some((server, url)))
    });
    cx.spawn(async move |cx| {
        let result = server.await;
        cx.update(|cx| {
            let state = cx.global_mut::<OpdsState>();
            state.busy = false;
            match result {
                Ok(Some((server, url))) => {
                    state.server = Some(server);
                    state.url = Some(url);
                }
                Ok(None) => {}
                Err(error) => {
                    log::warn!("cannot start OPDS: {error:#}");
                    let details = format!("{error:#}");
                    let message = tr_args("settings.opds.error", &[("error", &details)]);
                    state.error = Some(message.clone());
                    app_state::notify(cx, message.to_string(), true);
                }
            }
            let running = self::state(cx).server.is_some();
            if app_state::settings(cx).opds_enabled != running
                || app_state::settings(cx).opds_port != port
            {
                app_state::update_settings(cx, |settings| {
                    settings.opds_enabled = running;
                    settings.opds_port = port;
                });
            }
        });
    })
    .detach();
}

pub fn copy(url: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(url.to_owned()));
}

pub fn shutdown(cx: &mut App) {
    // Drop signals the listener without making window teardown wait for a reader.
    cx.global_mut::<OpdsState>().server = None;
}
