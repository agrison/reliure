//! The dashboard: numbers about the library (fiche 21a). The numbers come from the pure
//! `reliure_core::dashboard`, computed in the background whenever the library changes.

pub mod layout;
mod render;
mod stats;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::*;
use reliure_core::dashboard::{self, Dashboard};
use reliure_core::device::Store;
use reliure_core::koreader_stats::{self, ReadingStats};
use reliure_core::snapshot::Library;

use crate::app_state::{self, AppData};
use crate::cover_cache::CoverCache;
use crate::nav::ReadingStatus;

/// Where a click on the dashboard leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Book(i64),
    Status(ReadingStatus),
}

type Open = Rc<dyn Fn(Target, &mut Window, &mut App)>;

/// The parts of the dashboard, one tab each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Collection,
    /// KOReader's statistics: only when they were fetched.
    Reading,
}

pub struct DashboardPage {
    tab: Tab,
    data: Option<Arc<Dashboard>>,
    /// `None` when the feature is off or nothing was fetched yet.
    stats: Option<Arc<ReadingStats>>,
    selected_day: Option<String>,
    year: Option<String>,
    expanded_month: Option<String>,
    /// The snapshot the numbers come from: titles and covers of the books listed.
    library: Arc<Library>,
    version: u64,
    expanded_rating: Option<i64>,
    covers: Entity<CoverCache>,
    config_dir: PathBuf,
    open: Open,
    _subscriptions: Vec<Subscription>,
}

impl DashboardPage {
    pub fn new(
        covers: Entity<CoverCache>,
        config_dir: PathBuf,
        open: impl Fn(Target, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe_global_in::<AppData>(window, |this, _, cx| {
            if app_state::version(cx) != this.version {
                this.reload(cx);
            }
        });
        let fetched =
            cx.observe_global::<crate::koreader::KoreaderState>(|this, cx| this.reload(cx));
        let mut page = Self {
            tab: Tab::Overview,
            data: None,
            stats: None,
            selected_day: None,
            year: None,
            expanded_month: None,
            library: app_state::library(cx),
            version: 0,
            expanded_rating: None,
            covers,
            config_dir,
            open: Rc::new(open),
            _subscriptions: vec![subscription, fetched],
        };
        page.reload(cx);
        page
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.version = app_state::version(cx);
        let library = app_state::library(cx);
        let db = app_state::db(cx);
        let content = app_state::settings(cx).content_search_enabled;
        let want_stats = app_state::settings(cx).reading_stats_enabled;
        let snapshot = library.clone();
        let work = cx.background_executor().spawn(async move {
            let on_device = reliure_core::paths::devices_dir()
                .and_then(|dir| Store::new(dir).all_book_ids())
                .map_or(0, |ids| ids.len());
            let content = if content {
                reliure_core::content::stats(&db).ok()
            } else {
                None
            };
            let stats = if want_stats {
                koreader_stats::load(&db).ok().flatten()
            } else {
                None
            };
            let data = dashboard::dashboard(&snapshot, on_device, content, jiff::Timestamp::now());
            (data, stats)
        });
        cx.spawn(async move |this, cx| {
            let (data, stats) = work.await;
            this.update(cx, |this, cx| {
                this.library = library;
                this.data = Some(Arc::new(data));
                this.stats = stats.map(Arc::new);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
