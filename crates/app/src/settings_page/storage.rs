//! Settings, Library tab: where the book files are. Finding again the files the user moved
//! (another disk, another folder); storing every file in the database, or putting them all
//! back on disk.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex};
use gpui_kit::*;
use reliure_core::catalog;
use reliure_core::embedded::{self, BulkResult};
use reliure_core::models::BookFile;

use super::SettingsPage;
use super::sections::{card, hint};
use crate::app_state;
use crate::i18n::{tr, tr_args};

/// What the storage tools are doing.
#[derive(Default)]
pub struct Storage {
    busy: bool,
    /// Files done and to do, while storing or putting back every file.
    progress: Arc<Mutex<(usize, usize)>>,
    /// The outcome of the last run, shown under the buttons.
    result: Option<SharedString>,
}

impl SettingsPage {
    pub(super) fn storage_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let library = app_state::library(cx);
        let files = library.books.iter().flat_map(|b| b.files.iter());
        let (stored, bytes) = files
            .filter(|f| f.is_embedded())
            .fold((0usize, 0i64), |(n, size), f| (n + 1, size + f.size));
        let language = app_state::settings(cx).language.clone();
        let busy = self.storage.busy;
        let mut controls = vec![
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    Button::new("find-moved")
                        .small()
                        .disabled(busy)
                        .label(tr("settings.storage.findMoved"))
                        .on_click(cx.listener(|this, _, window, cx| this.find_moved(window, cx))),
                )
                .child(
                    Button::new("embed-all")
                        .small()
                        .disabled(busy)
                        .label(tr("settings.storage.embedAll"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.move_all(true, window, cx)),
                        ),
                )
                .child(
                    Button::new("extract-all")
                        .small()
                        .disabled(busy || stored == 0)
                        .label(tr("settings.storage.extractAll"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.move_all(false, window, cx)),
                        ),
                )
                .into_any_element(),
            hint(
                cx,
                tr_args(
                    "settings.storage.stored",
                    &[
                        ("count", &stored.to_string()),
                        ("size", &crate::book_detail::human_size(bytes, &language)),
                    ],
                ),
            ),
        ];
        if busy {
            let (done, total) = *self
                .storage
                .progress
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if total > 0 {
                controls.push(hint(cx, format!("{done} / {total}")));
            }
        }
        if let Some(result) = &self.storage.result {
            controls.push(hint(cx, result.clone()));
        }
        card(
            cx,
            "settings.storage.title",
            "settings.storage.description",
            controls,
        )
    }

    /// Asks for a folder, then looks there for every missing file of the library.
    fn find_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let db = cx.global::<app_state::AppData>().db.clone();
        let files: Vec<BookFile> = app_state::library(cx)
            .books
            .iter()
            .flat_map(|b| b.files.iter().cloned())
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let running = this.update(cx, |this, cx| {
                this.storage.busy = true;
                this.storage.result = Some(tr("settings.storage.searching"));
                cx.notify();
                cx.background_executor().spawn(async move {
                    let found = catalog::find_moved(&files, &folder)?;
                    let updated = catalog::apply_moved(&db, &found.matches)?;
                    anyhow::Ok((updated, found.still_missing))
                })
            });
            let Ok(running) = running else {
                return;
            };
            let result = running.await;
            this.update(cx, |this, cx| {
                this.storage.busy = false;
                this.storage.result = Some(match result {
                    Ok((0, 0)) => tr("settings.storage.noneMissing"),
                    Ok((found, missing)) => tr_args(
                        "settings.storage.found",
                        &[
                            ("found", &found.to_string()),
                            ("missing", &missing.to_string()),
                        ],
                    ),
                    Err(error) => {
                        log::warn!("finding moved files failed: {error:#}");
                        format!("{error:#}").into()
                    }
                });
                app_state::reload(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stores every file on disk in the database (`into`), or puts every stored file back in
    /// the library folder. Progress is shown as it goes.
    fn move_all(&mut self, into: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.storage.busy {
            return;
        }
        let db = cx.global::<app_state::AppData>().db.clone();
        let library_dir = app_state::settings(cx).library_dir.clone();
        let progress = Arc::new(Mutex::new((0, 0)));
        self.storage.progress = progress.clone();
        self.storage.busy = true;
        self.storage.result = None;
        cx.notify();
        let running = cx.background_executor().spawn(async move {
            let report = |done, total| {
                *progress.lock().unwrap_or_else(PoisonError::into_inner) = (done, total);
            };
            if into {
                embedded::embed_all(&db, &library_dir, report)
            } else {
                embedded::extract_all(&db, &library_dir, report)
            }
        });
        // Redraws the progress while it runs.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let busy = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.storage.busy
                    })
                    .unwrap_or(false);
                if !busy {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let result = running.await;
            this.update(cx, |this, cx| {
                this.storage.busy = false;
                this.storage.result = Some(bulk_text(into, result));
                app_state::reload(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn bulk_text(into: bool, result: anyhow::Result<BulkResult>) -> SharedString {
    match result {
        Ok(result) => {
            let done = result.done.to_string();
            let mut text = tr_args(
                if into {
                    "settings.storage.embedDone"
                } else {
                    "settings.storage.extractDone"
                },
                &[("count", &done)],
            )
            .to_string();
            if let Some(error) = result.first_error {
                text.push(' ');
                text.push_str(&tr_args(
                    "settings.storage.someFailed",
                    &[("count", &result.failed.to_string()), ("error", &error)],
                ));
            }
            text.into()
        }
        Err(error) => {
            log::warn!("moving every book file failed: {error:#}");
            format!("{error:#}").into()
        }
    }
}
