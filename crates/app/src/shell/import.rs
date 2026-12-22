//! Importing from the interface: the picker, the drop of files, the progress bar and the
//! notice at the end. The work itself is `reliure_core::library::import`, run on its own thread.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;
use reliure_core::db::Db;
use reliure_core::formats;
use reliure_core::library::{self, ImportConfig, Outcome, Summary};

use super::Shell;
use crate::app_state::{self, AppEvent};
use crate::i18n::{plural, tr, tr_args};

/// Where the shell is in an import. Only one runs at a time: the next ones wait in `queue`.
#[derive(Default)]
pub struct ImportState {
    running: bool,
    queue: VecDeque<Vec<PathBuf>>,
    /// Files done, files in total, title of the last one.
    progress: Option<(usize, usize, String)>,
    /// Raised when the application quits.
    pub cancel: Arc<AtomicBool>,
}

impl ImportState {
    pub fn running(&self) -> bool {
        self.running
    }
}

impl Shell {
    /// Asks for files (and folders, where the system picker can mix them).
    pub fn import(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: cx.can_select_mixed_files_and_dirs(),
            multiple: true,
            prompt: None,
        };
        self.pick(options, cx);
    }

    /// Asks for a folder: the way to import one where the picker cannot mix files and folders.
    pub fn import_folder(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: None,
        };
        self.pick(options, cx);
    }

    fn pick(&mut self, options: PathPromptOptions, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| match answer.await {
            Ok(Ok(Some(paths))) => {
                this.update(cx, |this, cx| this.start_import(paths, cx))
                    .ok();
            }
            Ok(Err(error)) => log::warn!("cannot open the file picker: {error:#}"),
            _ => {}
        })
        .detach();
    }

    /// Imports now, or after the import in progress.
    pub fn start_import(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.import.running {
            self.import.queue.push_back(paths);
        } else {
            self.run_import(paths, cx);
        }
    }

    fn run_import(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let covers_dir = match reliure_core::paths::covers_dir() {
            Ok(dir) => dir,
            Err(error) => {
                app_state::notify(cx, format!("{error:#}"), true);
                return;
            }
        };
        let settings = app_state::settings(cx);
        let config = ImportConfig::new(
            settings.import_mode,
            PathBuf::from(&settings.library_dir),
            covers_dir,
        );
        let (db, events) = (app_state::db(cx), app_state::events(cx));
        self.import.running = true;
        self.import.progress = None;
        let cancel = self.import.cancel.clone();
        std::thread::spawn(move || import_thread(&db, &config, paths, &cancel, &events));
        cx.notify();
    }

    /// What the import thread reports.
    pub fn import_event(&mut self, event: AppEvent, cx: &mut Context<Self>) {
        match event {
            AppEvent::ImportProgress { done, total, title } => {
                self.import.progress = Some((done, total, title));
                cx.notify();
            }
            AppEvent::ImportDone {
                summary,
                first_error,
            } => {
                self.import.running = false;
                self.import.progress = None;
                let (text, error) = summary_text(&summary, first_error);
                app_state::notify(cx, text, error);
                app_state::reload(cx);
                crate::indexing::start_missing(cx);
                if let Some(next) = self.import.queue.pop_front() {
                    self.run_import(next, cx);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// The thin progress bar under the toolbar, only while importing.
    pub fn import_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (done, total, title) = self.import.progress.as_ref()?;
        let theme = cx.theme();
        let fraction = *done as f32 / (*total).max(1) as f32;
        Some(
            v_flex()
                .flex_none()
                .child(
                    div()
                        .h(px(3.))
                        .w_full()
                        .bg(theme.border)
                        .child(div().h_full().w(relative(fraction)).bg(theme.primary)),
                )
                .child(
                    h_flex()
                        .px_4()
                        .py_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(div().truncate().child(format!("{done}/{total} · {title}"))),
                )
                .into_any_element(),
        )
    }

    /// The veil shown over the window while files are dragged over it. It is always there but
    /// invisible: the drag state of the group makes it visible, and it goes away by itself when
    /// the drag leaves the window.
    pub fn drop_veil(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        div()
            .absolute()
            .inset_0()
            .invisible()
            .group_drag_over::<ExternalPaths>("shell", |style| style.visible())
            .items_center()
            .justify_center()
            .flex()
            .bg(theme.background.opacity(0.88))
            .border_2()
            .border_color(theme.primary)
            .text_xl()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.primary)
            .child(tr("view.dropBooks"))
    }
}

/// Folders become the importable files in them; other paths must be a known format.
fn expand(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            files.extend(library::scan(&path).unwrap_or_default());
        } else if formats::detect(&path).is_some() {
            files.push(path);
        }
    }
    files.sort();
    files.dedup();
    files
}

fn import_thread(
    db: &Db,
    config: &ImportConfig,
    paths: Vec<PathBuf>,
    cancel: &AtomicBool,
    events: &async_channel::Sender<AppEvent>,
) {
    let files = expand(paths);
    let mut first_error: Option<String> = None;
    let summary = if files.is_empty() {
        Summary::default()
    } else {
        library::import(db, config, files, cancel, |progress| {
            match progress.outcome {
                Outcome::Imported | Outcome::Attached => {
                    let _ = events.send_blocking(AppEvent::LibraryChanged);
                }
                Outcome::Failed => {
                    let error = progress.error.unwrap_or_default();
                    log::warn!("import failed: {error}");
                    first_error.get_or_insert(error);
                }
                Outcome::Duplicate => {}
            }
            let _ = events.send_blocking(AppEvent::ImportProgress {
                done: progress.done,
                total: progress.total,
                title: progress.title,
            });
        })
    };
    let _ = events.send_blocking(AppEvent::ImportDone {
        summary,
        first_error,
    });
}

/// "3 imported, 1 duplicate", the first error added when something failed. The second value
/// is true for an error notice.
fn summary_text(summary: &Summary, first_error: Option<String>) -> (String, bool) {
    if summary.total == 0 && !summary.cancelled {
        return (tr("import.nothing").to_string(), false);
    }
    let count = |key: &str, n: usize| {
        (n > 0).then(|| tr_args(key, &[("count", &n.to_string()), ("s", plural(n))]).to_string())
    };
    let parts: Vec<String> = [
        count("toast.imported", summary.imported),
        count("toast.formatAttached", summary.attached),
        count("toast.duplicates", summary.duplicates),
        count("import.failures", summary.failed),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut text = parts.join(", ");
    match first_error {
        Some(error) => {
            text = format!("{text}: {error}");
            (text, true)
        }
        None => (text, false),
    }
}
