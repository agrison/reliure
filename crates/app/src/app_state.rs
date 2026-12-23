//! The state shared by every page: the database, the settings and the library loaded in
//! memory (00-architecture §4). Nothing here blocks the interface: reads and writes of the
//! database run on the background executor, and a new `Library` is published when done.

use std::sync::Arc;

use anyhow::Result;
use gpui_kit::{App, Global};
use reliure_core::catalog::Catalog;
use reliure_core::db::Db;
use reliure_core::settings::Settings;
use reliure_core::snapshot::Library;

use crate::{i18n, themes};

/// What background work tells the interface. Variants are added with their fiche (import
/// progress, device status…).
#[derive(Debug)]
pub enum AppEvent {
    /// The database changed: reload the library (several in a row become one reload).
    LibraryChanged,
    /// Something failed in the background: show it.
    #[allow(dead_code)] // sent from fiche 11
    Error(String),
    /// The watched folder: what it is doing now.
    Watch(reliure_core::watch_folder::Status),
    /// One more file of the import is done.
    ImportProgress {
        done: usize,
        total: usize,
        title: String,
    },
    /// Content indexing: one more book done.
    IndexProgress { done: usize, total: usize },
    /// Content indexing ended; `error` is why it stopped, if it did.
    IndexDone {
        summary: reliure_core::content::ReindexSummary,
        error: Option<String>,
    },
    ReaderConnection {
        generation: u64,
        event: reliure_core::calibre::DeviceEvent,
    },
    ReaderProgress {
        job: u64,
        progress: reliure_core::device_sync::SendProgress,
    },
    /// Files to import, from another launch or the file manager's menu.
    ImportFiles(Vec<std::path::PathBuf>),
    /// A file to read in the viewer, from the file manager's menu.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ReadFile(std::path::PathBuf),
    /// Another launch of Reliure: come to the front.
    Activate,
    /// The import ended (or was cancelled). `first_error` is the message of the first failure.
    ImportDone {
        summary: reliure_core::library::Summary,
        first_error: Option<String>,
    },
}

/// A message waiting to be shown in a notification.
#[derive(Debug, Clone)]
pub struct Notice {
    pub text: String,
    pub error: bool,
}

pub struct AppData {
    pub db: Arc<Db>,
    pub library: Arc<Library>,
    pub settings: Settings,
    /// +1 each time a new `Library` is published: pages recompute their view when it moves.
    pub version: u64,
    /// Numbers the reload requests: only the last one is published.
    reload_seq: u64,
    notices: Vec<Notice>,
    events: async_channel::Sender<AppEvent>,
}

impl Global for AppData {}

/// Opens the database and reads the settings in it.
pub fn open() -> Result<(Db, Settings)> {
    use anyhow::Context as _;
    let db = Db::open(&reliure_core::paths::db_path()?).context("cannot open the library")?;
    // Copies of the books stored in the database, made when needed: none is kept between runs.
    reliure_core::embedded::clear_cache(&db);
    let library_dir = reliure_core::paths::default_library_dir()?;
    let settings = Settings::load(
        &db,
        &reliure_core::paths::settings_path()?,
        &library_dir.to_string_lossy(),
    )?;
    Ok((db, settings))
}

/// Installs the global state, loads the library and applies the language and theme of the
/// settings. Returns the receiver of the event channel, to read once (in the main window).
pub fn init(db: Db, settings: Settings, cx: &mut App) -> Result<async_channel::Receiver<AppEvent>> {
    crate::indexing::init(cx);
    let library = load_library(&db, None)?;
    let receiver = install(db, settings, library, cx);
    crate::opds::init(cx);
    crate::koreader::init(cx);
    crate::reader::init(cx);
    crate::watch::init(cx);
    Ok(receiver)
}

/// Only what a viewer opened alone needs (`reliure viewer <file>`): the database and the
/// settings. No library is loaded, and no server, device or watched folder is started.
pub fn init_viewer(db: Db, settings: Settings, cx: &mut App) {
    install(db, settings, Library::default(), cx);
}

/// Applies the language and theme of the settings and installs the global state.
fn install(
    db: Db,
    settings: Settings,
    library: Library,
    cx: &mut App,
) -> async_channel::Receiver<AppEvent> {
    i18n::set_language(&settings.language);
    themes::apply(themes::ThemePreference::from_code(&settings.theme), cx);
    let (events, receiver) = async_channel::unbounded();
    cx.set_global(AppData {
        db: Arc::new(db),
        library: Arc::new(library),
        settings,
        version: 1,
        reload_seq: 0,
        notices: Vec::new(),
        events,
    });
    receiver
}

pub fn settings(cx: &App) -> &Settings {
    &cx.global::<AppData>().settings
}

pub fn library(cx: &App) -> Arc<Library> {
    cx.global::<AppData>().library.clone()
}

pub fn version(cx: &App) -> u64 {
    cx.global::<AppData>().version
}

fn load_library(db: &Db, states: Option<&reliure_core::device::BookStates>) -> Result<Library> {
    let mut library = db.read(Library::load)?;
    let device = states.and_then(|states| states.snapshot(&library));
    library.evaluate_shelves(device.as_ref(), jiff::Timestamp::now());
    Ok(library)
}

pub fn db(cx: &App) -> Arc<Db> {
    cx.global::<AppData>().db.clone()
}

/// A sender for threads that work in the background (import, servers…).
pub fn events(cx: &App) -> async_channel::Sender<AppEvent> {
    cx.global::<AppData>().events.clone()
}

/// Queues a message for the notification area; the main window shows it.
pub fn notify(cx: &mut App, text: String, error: bool) {
    cx.global_mut::<AppData>()
        .notices
        .push(Notice { text, error });
}

/// The queued messages, once.
pub fn take_notices(cx: &mut App) -> Vec<Notice> {
    // Do not touch the global when nothing is waiting: observers would run again for nothing.
    if cx.global::<AppData>().notices.is_empty() {
        return Vec::new();
    }
    std::mem::take(&mut cx.global_mut::<AppData>().notices)
}

/// Changes the settings, saves them and applies the language and theme. A failed save is
/// logged and shown; the change stays in memory.
pub fn update_settings(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut next = settings(cx).clone();
    change(&mut next);
    let data = cx.global_mut::<AppData>();
    let saved = next.save(&data.db);
    let (language, theme) = (next.language.clone(), next.theme.clone());
    data.settings = next;
    i18n::set_language(&language);
    themes::apply(themes::ThemePreference::from_code(&theme), cx);
    if let Err(error) = saved {
        log::error!("cannot save the settings: {error:#}");
        notify(cx, format!("{error:#}"), true);
    }
}

/// Reloads the library from the database in the background. If another reload starts before
/// this one ends, only the last result is published.
pub fn reload(cx: &mut App) {
    let states = crate::reader::connected_states(cx);
    let data = cx.global_mut::<AppData>();
    data.reload_seq += 1;
    let (seq, db) = (data.reload_seq, data.db.clone());
    let loading = cx
        .background_executor()
        .spawn(async move { load_library(&db, states.as_deref()) });
    cx.spawn(async move |cx| {
        let loaded = loading.await;
        cx.update(|cx| {
            if cx.global::<AppData>().reload_seq != seq {
                return;
            }
            match loaded {
                Ok(library) => {
                    let data = cx.global_mut::<AppData>();
                    data.library = Arc::new(library);
                    data.version += 1;
                }
                Err(error) => {
                    log::error!("cannot reload the library: {error:#}");
                    notify(cx, format!("{error:#}"), true);
                }
            }
        });
    })
    .detach();
}

/// What the catalog operations need, as of now.
pub fn catalog(cx: &App) -> Catalog {
    let data = cx.global::<AppData>();
    let covers_dir = reliure_core::paths::covers_dir().unwrap_or_default();
    Catalog::new(data.db.clone(), data.settings.clone(), covers_dir)
}
