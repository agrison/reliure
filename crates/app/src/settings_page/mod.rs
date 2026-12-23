//! The settings page: four tabs, every change saved as soon as it is made. Controls that
//! belong to a later fiche are drawn disabled (`// port: fiche NN`).

mod sections;
mod storage;
mod themes;

use std::path::PathBuf;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use reliure_core::catalog;
use reliure_core::library::remote_path;
use reliure_core::models::Book;
use reliure_core::settings::{DEFAULT_REMOTE_PATH_TEMPLATE, ImportMode};
use reliure_core::snapshot::SortBy;

use crate::app_state::{self, AppData};
use crate::cover_cache::CoverCache;
use crate::i18n::{plural, tr, tr_args};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Network,
    Library,
    Koreader,
    Features,
    Appearance,
}

pub struct SettingsPage {
    tab: Tab,
    template: Entity<InputState>,
    opds_port: Entity<InputState>,
    invalid_opds_port: bool,
    watch_delay: Entity<InputState>,
    invalid_watch_delay: bool,
    /// The template applied to `sample`, as typed so far.
    preview: SharedString,
    /// A book of the library, to show what the template makes of it.
    sample: Book,
    covers: Entity<CoverCache>,
    config_dir: PathBuf,
    generating: bool,
    storage: storage::Storage,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPage {
    pub fn new(
        covers: Entity<CoverCache>,
        config_dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let template_text = app_state::settings(cx).remote_path_template.clone();
        let template = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(template_text, window, cx);
            state
        });
        let port = app_state::settings(cx).opds_port.to_string();
        let opds_port = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(port, window, cx);
            input
        });
        let delay = app_state::settings(cx)
            .watch_folder_delay_seconds
            .to_string();
        let watch_delay = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(delay, window, cx);
            input
        });
        let library = app_state::library(cx);
        let sample = library
            .all(SortBy::Title)
            .first()
            .and_then(|id| library.book(*id))
            .cloned()
            .unwrap_or_else(sample_book);
        let subscriptions = vec![
            cx.subscribe_in(
                &template,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.update_preview(cx),
                    InputEvent::Blur | InputEvent::PressEnter { .. } => this.save_template(cx),
                    _ => {}
                },
            ),
            cx.observe_global_in::<AppData>(window, |_, _, cx| cx.notify()),
            cx.observe_global::<crate::opds::OpdsState>(|_, cx| cx.notify()),
            cx.observe_global::<crate::reader::Reader>(|_, cx| cx.notify()),
            cx.observe_global::<crate::koreader::KoreaderState>(|_, cx| cx.notify()),
            cx.subscribe_in(
                &opds_port,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } | InputEvent::Blur => this.save_opds_port(cx),
                    InputEvent::Change if this.invalid_opds_port => {
                        this.invalid_opds_port = false;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.observe_global_in::<crate::indexing::IndexState>(window, |_, _, cx| cx.notify()),
            cx.observe_global::<crate::watch::WatchState>(|_, cx| cx.notify()),
            cx.subscribe_in(
                &watch_delay,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } | InputEvent::Blur => this.save_watch_delay(cx),
                    InputEvent::Change if this.invalid_watch_delay => {
                        this.invalid_watch_delay = false;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
        ];
        let mut page = SettingsPage {
            tab: Tab::Library,
            template,
            opds_port,
            invalid_opds_port: false,
            watch_delay,
            invalid_watch_delay: false,
            preview: SharedString::default(),
            sample,
            covers,
            config_dir,
            generating: false,
            storage: storage::Storage::default(),
            _subscriptions: subscriptions,
        };
        page.update_preview(cx);
        page
    }

    fn save_opds_port(&mut self, cx: &mut Context<Self>) {
        let value = self.opds_port.read(cx).value();
        match value.trim().parse::<u16>().ok().filter(|port| *port > 0) {
            Some(port) => crate::opds::set_port(cx, port),
            None => {
                self.invalid_opds_port = true;
                cx.notify();
            }
        }
    }

    fn save_watch_delay(&mut self, cx: &mut Context<Self>) {
        let value = self.watch_delay.read(cx).value();
        match value
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|s| (1..=3600).contains(s))
        {
            Some(seconds) => app_state::update_settings(cx, |settings| {
                settings.watch_folder_delay_seconds = seconds
            }),
            None => {
                self.invalid_watch_delay = true;
                cx.notify();
            }
        }
    }

    fn choose_watch_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(dir) = paths.into_iter().next()
            {
                this.update(cx, |_, cx| {
                    let text = dir.to_string_lossy().into_owned();
                    app_state::update_settings(cx, |settings| {
                        settings.watch_folder_dir = text;
                        settings.watch_folder_enabled = true;
                    });
                })
                .ok();
            }
        })
        .detach();
    }

    fn update_preview(&mut self, cx: &mut Context<Self>) {
        let text = self.template.read(cx).value().to_string();
        self.preview = remote_path::render(&text, &self.sample).into();
        cx.notify();
    }

    fn save_template(&mut self, cx: &mut Context<Self>) {
        let text = self.template.read(cx).value().trim().to_string();
        let text = if text.is_empty() {
            DEFAULT_REMOTE_PATH_TEMPLATE.to_string()
        } else {
            text
        };
        if text != app_state::settings(cx).remote_path_template {
            app_state::update_settings(cx, |settings| settings.remote_path_template = text);
        }
    }

    fn set_mode(&mut self, mode: ImportMode, cx: &mut Context<Self>) {
        app_state::update_settings(cx, |settings| settings.import_mode = mode);
    }

    /// Changing the folder moves no book: it is only where the next imports go.
    fn choose_library_dir(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(dir) = paths.into_iter().next()
            {
                this.update(cx, |_, cx| {
                    let dir = dir.to_string_lossy().into_owned();
                    app_state::update_settings(cx, |settings| settings.library_dir = dir);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Remembers the folder of the sidecars and reads it at once.
    fn choose_koreader_dir(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(dir) = paths.into_iter().next()
            {
                this.update(cx, |_, cx| {
                    let text = dir.to_string_lossy().into_owned();
                    app_state::update_settings(cx, |settings| settings.koreader_sync_dir = text);
                    crate::koreader::sync_folder(cx, dir);
                })
                .ok();
            }
        })
        .detach();
    }

    fn set_theme(&mut self, code: &str, cx: &mut Context<Self>) {
        app_state::update_settings(cx, |settings| settings.theme = code.into());
    }

    /// The language applies at once; the shell redraws its own texts when the settings change.
    fn set_language(&mut self, code: &str, cx: &mut Context<Self>) {
        app_state::update_settings(cx, |settings| settings.language = code.into());
    }

    fn regenerate_covers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.generating {
            return;
        }
        self.generating = true;
        let catalog = app_state::catalog(cx);
        let running = cx
            .background_executor()
            .spawn(async move { catalog::regenerate_covers(&catalog, |_, _| {}) });
        cx.spawn_in(window, async move |this, cx| {
            let result = running.await;
            this.update_in(cx, |this, window, cx| {
                this.generating = false;
                let notification = match result {
                    Ok(done) => {
                        for name in &done.written {
                            let path = this.config_dir.join("covers").join(name);
                            this.covers
                                .update(cx, |covers, cx| covers.remove(&path, cx));
                        }
                        if done.updated == 0 {
                            Notification::info(tr("toast.noCoverGenerated"))
                        } else {
                            let count = done.updated.to_string();
                            Notification::info(tr_args(
                                "toast.coversGenerated",
                                &[("count", &count), ("s", plural(done.updated))],
                            ))
                        }
                    }
                    Err(error) => Notification::error(tr_args(
                        "toast.coverFailed",
                        &[("error", &format!("{error:#}"))],
                    )),
                };
                window.push_notification(notification, cx);
                app_state::reload(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// What the preview shows in an empty library.
fn sample_book() -> Book {
    use reliure_core::models::{Author, Contribution, Series};
    Book {
        title: "Dune".into(),
        language: "fr".into(),
        series: Some(Series {
            name: "Dune".into(),
            ..Series::default()
        }),
        series_index: Some(1.0),
        authors: vec![Contribution {
            author: Author {
                name: "Frank Herbert".into(),
                ..Author::default()
            },
            ..Contribution::default()
        }],
        ..Book::default()
    }
}
