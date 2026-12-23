//! The main window: title bar, sidebar, toolbar and the page area. The shell owns where the
//! user is (route), the search and the lists derived from the library; `render` only draws
//! what `rebuild` precomputed.

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{resizable_panel, v_resizable};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, TitleBar, WindowExt as _,
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::search;
use reliure_core::snapshot::{Library, SortBy, Sorting};

use crate::annotations_page::AnnotationsPage;
use crate::app_state::{self, AppEvent};
use crate::cards::{self, CardView};
use crate::cover_cache::CoverCache;
use crate::dashboard_page::{DashboardPage, Target};
use crate::discover_page::DiscoverPage;
use crate::i18n::{plural, tr, tr_args};
use crate::nav::{
    self, Filter, GroupKind, Label, OpenGroups, ReadingStatus, Route, RowKind, SidebarRow,
};
use crate::quick_edit::QuickEditPage;
use crate::settings_page::SettingsPage;
use crate::shelf_page::ShelfPage;
use crate::{ClearSearch, Find, GoBack, Import, OpenSettings};

mod batch;
mod content;
mod import;
mod reader_ui;
mod views;

/// Width of the sidebar.
const SIDEBAR_WIDTH: f32 = 244.;
const SIDEBAR_ROW_HEIGHT: f32 = 30.;
/// Wait for the end of a burst of typing before searching.
const SEARCH_DELAY: Duration = Duration::from_millis(200);
/// Events that follow each other closer than this become one reload.
const RELOAD_WINDOW: Duration = Duration::from_millis(500);
/// Most results of a search.
const SEARCH_LIMIT: usize = 200;
/// Decoded covers kept in memory: more than any screen shows, so none flickers.
const COVER_CACHE_SIZE: usize = 300;

/// A tile of the grouped view: one author, series or tag.
struct GroupRow {
    id: i64,
    name: SharedString,
    initials: SharedString,
    tint: (Hsla, Hsla),
    /// "12 livres".
    count: SharedString,
    /// "Auteur", "Série" or "Tag".
    kind_label: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Grid,
    List,
}

pub struct Shell {
    focus: FocusHandle,
    route: Route,
    /// The grouped view this books page was opened from: shows the back button.
    back: Option<GroupKind>,
    /// The sorting picked by the user in this view; none keeps the view's own.
    sorting: Option<Sorting>,
    open_groups: OpenGroups,
    search: Entity<InputState>,
    query: String,
    /// Result of the search for `query`, in relevance order; `None` when not searching.
    found: Option<Vec<i64>>,
    /// Passages found in the text of books for the current search.
    content: content::ContentResults,
    content_context: Option<reliure_core::content::Context>,
    search_seq: u64,
    search_task: Option<Task<()>>,
    /// The version of the library the lists below were computed from.
    version: u64,
    presence_version: u64,
    reader_filter: reader_ui::ReaderFilter,
    rows: Rc<Vec<SidebarRow>>,
    cards: Rc<Vec<CardView>>,
    view_mode: ViewMode,
    /// Selected books (the circle on a cover); emptied when the view changes.
    selection: HashSet<i64>,
    covers: Entity<CoverCache>,
    import: import::ImportState,
    batch: batch::BatchInputs,
    /// The table editor, alive while its page is open.
    quick: Option<Entity<QuickEditPage>>,
    /// The settings page, alive while it is open.
    settings_page: Option<Entity<SettingsPage>>,
    shelf_page: Option<Entity<ShelfPage>>,
    annotations_page: Option<Entity<AnnotationsPage>>,
    discover_page: Option<Entity<DiscoverPage>>,
    dashboard_page: Option<Entity<DashboardPage>>,
    /// A page to go to once the unsaved rows of the table editor are given up.
    leaving: Option<(Route, Option<GroupKind>)>,
    config_dir: PathBuf,
    /// Columns and row height of the grid last drawn, to follow a resize.
    grid_shape: Option<(usize, f32)>,
    groups: Rc<Vec<GroupRow>>,
    title: SharedString,
    sidebar_scroll: UniformListScrollHandle,
    list_scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        events: async_channel::Receiver<AppEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("common.search.placeholder")));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query_changed(cx);
                }
            }),
            cx.observe_global_in::<app_state::AppData>(window, |this, window, cx| {
                this.data_changed(window, cx);
            }),
            cx.observe_global::<crate::opds::OpdsState>(|_, cx| cx.notify()),
            cx.observe_global::<crate::reader::Reader>(|this, cx| {
                if this.presence_version != crate::reader::state(cx).presence_version {
                    this.rebuild(cx);
                } else {
                    cx.notify();
                }
            }),
        ];
        let mut subscriptions = subscriptions;
        // Leaving during an import: stop after the book in progress.
        subscriptions.push(cx.on_app_quit(|this, cx| {
            crate::indexing::cancel(cx);
            crate::opds::shutdown(cx);
            crate::watch::shutdown(cx);
            this.import
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
            crate::reader::shutdown(cx)
        }));
        let route = std::env::var("RELIURE_START_PAGE")
            .ok()
            .and_then(|name| Route::from_name(&name))
            .unwrap_or(Route::START);
        let mut shell = Shell {
            focus: cx.focus_handle(),
            route: Route::START,
            back: None,
            sorting: None,
            open_groups: OpenGroups::default(),
            search,
            query: String::new(),
            found: None,
            content: content::ContentResults::default(),
            content_context: content::search_context(cx),
            search_seq: 0,
            search_task: None,
            version: 0,
            presence_version: 0,
            reader_filter: reader_ui::ReaderFilter::default(),
            rows: Rc::default(),
            cards: Rc::default(),
            // A development aid, like RELIURE_START_PAGE.
            view_mode: if std::env::var("RELIURE_START_VIEW").is_ok_and(|v| v == "list") {
                ViewMode::List
            } else {
                ViewMode::Grid
            },
            selection: HashSet::new(),
            covers: CoverCache::new(COVER_CACHE_SIZE, cx),
            import: import::ImportState::default(),
            batch: batch::BatchInputs::new(window, cx),
            quick: None,
            settings_page: None,
            shelf_page: None,
            annotations_page: None,
            discover_page: None,
            dashboard_page: None,
            leaving: None,
            config_dir: reliure_core::paths::config_dir().unwrap_or_default(),
            grid_shape: None,
            groups: Rc::default(),
            title: SharedString::default(),
            sidebar_scroll: UniformListScrollHandle::new(),
            list_scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        shell.go_now(route, None, window, cx);
        shell.read_events(events, cx);
        crate::indexing::start_missing(cx);
        // A development aid: import the paths of this variable (separated like PATH) at start.
        if let Some(paths) = std::env::var_os("RELIURE_IMPORT") {
            shell.start_import(std::env::split_paths(&paths).collect(), cx);
        }
        // A development aid: open the panel of this book at start.
        if let Some(id) = std::env::var("RELIURE_OPEN_BOOK")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            // The window state does not exist yet while the view is being built.
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                this.update_in(cx, |this, window, cx| this.open_book(id, window, cx))
                    .ok();
            })
            .detach();
        }
        shell
    }

    /// Reads what background work reports. A burst of `LibraryChanged` (an import adds books
    /// one by one) makes a single reload.
    fn read_events(&self, events: async_channel::Receiver<AppEvent>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                let mut batch = vec![first];
                if matches!(batch[0], AppEvent::LibraryChanged) {
                    cx.background_executor().timer(RELOAD_WINDOW).await;
                }
                while let Ok(more) = events.try_recv() {
                    batch.push(more);
                }
                let alive = this.update(cx, |this, cx| {
                    let mut reload = false;
                    for event in batch {
                        match event {
                            AppEvent::LibraryChanged => reload = true,
                            AppEvent::Error(text) => app_state::notify(cx, text, true),
                            AppEvent::Watch(status) => crate::watch::on_status(cx, status),
                            event @ (AppEvent::IndexProgress { .. }
                            | AppEvent::IndexDone { .. }) => crate::indexing::on_event(cx, event),
                            event @ (AppEvent::ReaderConnection { .. }
                            | AppEvent::ReaderProgress { .. }) => {
                                crate::reader::on_event(cx, event)
                            }
                            AppEvent::ImportFiles(files) => {
                                cx.activate(true);
                                this.start_import(files, cx);
                            }
                            AppEvent::ReadFile(file) => {
                                let opened = if crate::desktop::is_epub(&file) {
                                    crate::viewer::open_file(&file, cx)
                                } else {
                                    Err(anyhow::anyhow!(crate::i18n::tr_args(
                                        "system.notEpub",
                                        &[("file", &file.to_string_lossy())]
                                    )))
                                };
                                if let Err(error) = opened {
                                    app_state::notify(cx, format!("{error:#}"), true);
                                }
                            }
                            AppEvent::Activate => cx.activate(true),
                            event => this.import_event(event, cx),
                        }
                    }
                    if reload {
                        app_state::reload(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    // ----- Reacting to changes -----

    /// The global state changed: show queued notices and follow a new library.
    fn data_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for notice in app_state::take_notices(cx) {
            let notification = if notice.error {
                Notification::error(notice.text)
            } else {
                Notification::info(notice.text)
            };
            window.push_notification(notification, cx);
        }
        let library = app_state::library(cx);
        // An emptied page (the last book being read is now complete) or a module switched
        // off in the settings gives way to "all".
        if let Some(route) = nav::fallback(&library, app_state::settings(cx), self.route) {
            self.go_now(route, None, window, cx);
            return;
        }
        let context = content::search_context(cx);
        let context_changed = context != self.content_context;
        if context_changed {
            self.content_context = context;
            self.found = None;
            self.content.clear();
        }
        if (context_changed || app_state::version(cx) != self.version)
            && !self.query.trim().is_empty()
        {
            // The books may be gone or changed: search again, in the new library.
            self.start_search(cx);
        }
        // Texts held by widgets are not translated on the fly.
        let placeholder = tr("common.search.placeholder");
        self.search.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
        self.rebuild(cx);
    }

    /// Recomputes everything `render` draws, from the library and the current view.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let library = app_state::library(cx);
        self.version = app_state::version(cx);
        let reader = crate::reader::state(cx);
        self.presence_version = reader.presence_version;
        self.rows = Rc::new(nav::sidebar_rows(
            &library,
            app_state::settings(cx),
            self.open_groups,
        ));
        self.title = self.title_of(&library);
        self.cards = Rc::default();
        self.groups = Rc::default();
        match self.route {
            Route::Books(filter) => {
                let ids = nav::visible_books(&library, filter, self.sorting, self.found.as_deref());
                let ids: Vec<_> = ids
                    .into_iter()
                    .filter(|id| self.reader_filter.matches(reader.presence.status(*id)))
                    .collect();
                self.selection.retain(|id| ids.contains(id));
                self.cards = Rc::new(
                    ids.iter()
                        .filter_map(|id| cards::card_view(&library, *id, &self.config_dir))
                        .collect(),
                );
            }
            Route::Groups(kind) => {
                let groups = nav::filter_groups(kind.groups(&library), &self.query);
                self.groups = Rc::new(groups.into_iter().map(|g| group_row(kind, g)).collect());
            }
            _ => {}
        }
        cx.notify();
    }

    fn title_of(&self, library: &Library) -> SharedString {
        let named =
            |groups: &[reliure_core::snapshot::Group], kind: GroupKind, id: i64| -> SharedString {
                match groups.iter().find(|g| g.id == id) {
                    Some(group) => nav::group_label(kind, group).text(),
                    None => SharedString::default(),
                }
            };
        match self.route {
            Route::Books(Filter::All) => tr("nav.allBooks"),
            Route::Books(Filter::Book(id)) => library
                .book(id)
                .map(|book| SharedString::from(book.title.clone()))
                .unwrap_or_default(),
            Route::Books(Filter::Status(status)) => tr(status_key(status)),
            Route::Books(Filter::Author(id)) => named(&library.authors, GroupKind::Authors, id),
            Route::Books(Filter::Series(id)) => named(&library.series, GroupKind::Series, id),
            Route::Books(Filter::Tag(id)) => named(&library.tags, GroupKind::Tags, id),
            Route::Books(Filter::Shelf(id)) => library
                .shelves
                .iter()
                .find(|s| s.id == id)
                .map(|s| SharedString::from(s.name.clone()))
                .unwrap_or_default(),
            Route::Groups(GroupKind::Authors) => tr("view.authors"),
            Route::Groups(GroupKind::Series) => tr("view.series"),
            Route::Groups(GroupKind::Tags) => tr("view.tags"),
            Route::Dashboard => tr("nav.dashboard"),
            Route::QuickEdit => tr("nav.quickEdit"),
            Route::Settings => tr("nav.settings"),
            Route::Discover => tr("nav.discover"),
            Route::Annotations => tr("nav.annotations"),
            Route::Shelves => tr("nav.shelves"),
        }
    }

    // ----- Navigation -----

    /// Goes to a page: the search is cleared and the list starts from the top. `back` is the
    /// grouped view to return to, when the page was opened from one.
    fn go_now(
        &mut self,
        route: Route,
        back: Option<GroupKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.route = route;
        self.sorting = None;
        self.reader_filter = reader_ui::ReaderFilter::default();
        self.back = back;
        self.leaving = None;
        self.selection.clear();
        if route == Route::QuickEdit {
            let page = cx.new(|cx| QuickEditPage::new(window, cx));
            let focus = page.read(cx).focus_handle();
            window.focus(&focus, cx);
            self.quick = Some(page);
        } else {
            self.quick = None;
            window.focus(&self.focus, cx);
        }
        self.settings_page = (route == Route::Settings).then(|| {
            let (covers, config_dir) = (self.covers.clone(), self.config_dir.clone());
            cx.new(|cx| SettingsPage::new(covers, config_dir, window, cx))
        });
        self.shelf_page = (route == Route::Shelves).then(|| {
            let shell = cx.weak_entity();
            cx.new(|cx| {
                ShelfPage::new(
                    move |id, window, cx| {
                        shell
                            .update(cx, |this, cx| {
                                this.go(Route::Books(Filter::Shelf(id)), None, window, cx);
                            })
                            .ok();
                    },
                    window,
                    cx,
                )
            })
        });
        self.discover_page = (route == Route::Discover).then(|| {
            let config_dir = self.config_dir.clone();
            cx.new(|cx| DiscoverPage::new(config_dir, window, cx))
        });
        self.annotations_page = (route == Route::Annotations).then(|| {
            let shell = cx.weak_entity();
            let (covers, config_dir) = (self.covers.clone(), self.config_dir.clone());
            cx.new(|cx| {
                AnnotationsPage::new(
                    covers,
                    config_dir,
                    move |id, window, cx| {
                        shell
                            .update(cx, |this, cx| this.open_book(id, window, cx))
                            .ok();
                    },
                    cx,
                )
            })
        });
        self.dashboard_page = (route == Route::Dashboard).then(|| {
            let shell = cx.weak_entity();
            let (covers, config_dir) = (self.covers.clone(), self.config_dir.clone());
            cx.new(|cx| {
                DashboardPage::new(
                    covers,
                    config_dir,
                    move |target, window, cx| {
                        shell
                            .update(cx, |this, cx| match target {
                                Target::Book(id) => this.open_book(id, window, cx),
                                Target::Status(status) => {
                                    this.go(Route::Books(Filter::Status(status)), None, window, cx)
                                }
                            })
                            .ok();
                    },
                    window,
                    cx,
                )
            })
        });
        self.clear_query(window, cx);
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.rebuild(cx);
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(kind) = self.back {
            self.go(Route::Groups(kind), None, window, cx);
        }
    }

    fn clear_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.clear();
        self.found = None;
        self.content.clear();
        self.search_task = None;
        self.search_seq += 1;
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn click_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        match (row.kind, row.route) {
            (RowKind::GroupHead { kind, .. }, _) => {
                self.open_groups.toggle(kind);
                self.rebuild(cx);
            }
            (_, Some(route)) => self.go(route, None, window, cx),
            _ => {}
        }
    }

    // ----- Search -----

    fn query_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().to_string();
        if text == self.query {
            return; // our own `set_value`
        }
        self.query = text;
        if self.query.trim().is_empty() {
            self.found = None;
            self.content.clear();
            self.search_task = None;
            self.search_seq += 1;
            self.rebuild(cx);
        } else if matches!(self.route, Route::Books(_)) {
            let had_results = self.found.take().is_some();
            self.content.clear();
            self.start_search(cx);
            if had_results {
                self.rebuild(cx);
            }
        } else {
            // Grouped view: names are filtered locally, no need to wait.
            self.rebuild(cx);
        }
    }

    /// Searches `query` in the background after a short pause. A newer request cancels the
    /// older one; an answer that arrives after a newer request is dropped.
    fn start_search(&mut self, cx: &mut Context<Self>) {
        let Route::Books(filter) = self.route else {
            return;
        };
        self.search_seq += 1;
        let seq = self.search_seq;
        let (text, scope, db) = (self.query.clone(), filter.scope(), app_state::db(cx));
        let context = self.content_context;
        self.search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let found = cx
                .background_executor()
                .spawn(async move {
                    db.read(|conn| {
                        let mut ids = search::search(conn, &text, scope, SEARCH_LIMIT)?;
                        let mut hits = Vec::new();
                        if let Some(context) = context {
                            // Books found by their text come after the others.
                            let (books, found) = reliure_core::content::find(
                                conn,
                                &text,
                                scope,
                                SEARCH_LIMIT,
                                context,
                            )?;
                            let known: std::collections::HashSet<i64> =
                                ids.iter().copied().collect();
                            ids.extend(books.into_iter().filter(|id| !known.contains(id)));
                            hits = found;
                        }
                        Ok((ids, hits))
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.search_seq != seq {
                    return;
                }
                match found {
                    Ok((ids, hits)) => {
                        this.found = Some(ids);
                        this.content.clear();
                        this.content.excerpts = std::rc::Rc::new(hits);
                        this.rebuild(cx);
                    }
                    Err(error) => {
                        log::error!("search failed: {error:#}");
                        app_state::notify(cx, format!("{error:#}"), true);
                    }
                }
            })
            .ok();
        }));
    }

    fn toggle_select(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.selection.remove(&id) {
            self.selection.insert(id);
        }
        cx.notify();
    }

    /// A click on a card or a row opens the book's panel; a double click opens an EPUB in
    /// the reader as well.
    fn click_book(
        &mut self,
        id: i64,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.click_count() < 2 {
            self.open_book(id, window, cx);
            return;
        }
        let readable = crate::app_state::library(cx)
            .book(id)
            .is_some_and(|book| crate::viewer::epub_file(book).is_some());
        if readable {
            crate::viewer::open(id, cx);
        }
    }

    fn open_book(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        crate::book_detail::open(
            id,
            self.covers.clone(),
            self.config_dir.clone(),
            window,
            cx,
            move |window, cx| {
                shell
                    .update(cx, |this, cx| {
                        this.go(Route::Books(Filter::Book(id)), None, window, cx);
                        this.focus_search(window, cx);
                    })
                    .ok();
            },
        );
    }

    fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        self.view_mode = mode;
        self.grid_shape = None;
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Picking the key in use reverses its direction; another key starts in its usual one.
    fn set_sort(&mut self, filter: nav::Filter, by: SortBy, cx: &mut Context<Self>) {
        let current = nav::effective_sorting(filter, self.sorting);
        self.sorting = Some(if current.by == by {
            current.reversed()
        } else {
            Sorting::natural(by)
        });
        self.rebuild(cx);
    }

    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.route.searchable() {
            return;
        }
        let handle = self.search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    // ----- Drawing -----

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let count = self.rows.len();
        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(
                h_flex()
                    .h(px(52.))
                    .flex_none()
                    .px_4()
                    .gap_2()
                    .items_center()
                    .child(img(crate::assets::LOGO).size(px(24.)))
                    .child(div().font_weight(FontWeight::BOLD).child(tr("app.name"))),
            )
            .child(
                uniform_list(
                    "sidebar",
                    count,
                    cx.processor(|this, range: Range<usize>, _window, cx| {
                        range
                            .map(|index| this.sidebar_row(index, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.sidebar_scroll)
                .flex_1()
                .min_h_0()
                .px_2(),
            )
            .child(
                v_flex()
                    .flex_none()
                    .p_2()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .children(self.opds_footer(cx))
                    .children(self.reader_footer(cx))
                    .child(self.footer_button(cx)),
            )
    }

    fn opds_footer(&self, cx: &App) -> Option<Div> {
        let url = crate::opds::state(cx).url.as_ref()?;
        let address = url.trim_start_matches("http://").trim_end_matches('/');
        Some(
            h_flex()
                .gap_1()
                .px_2()
                .child(dot(cx.theme().success))
                .child(
                    Button::new("sidebar-opds")
                        .small()
                        .ghost()
                        .label(tr_args("nav.opds.status", &[("status", address)]))
                        .tooltip(tr("settings.opds.copy"))
                        .on_click({
                            let url = url.clone();
                            move |_, _, cx| crate::opds::copy(&url, cx)
                        }),
                ),
        )
    }

    fn footer_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Button::new("settings")
            .ghost()
            .w_full()
            .icon(Icon::new(IconName::Settings))
            .label(tr("nav.settings"))
            .selected(self.route == Route::Settings)
            .on_click(cx.listener(|this, _, window, cx| this.go(Route::Settings, None, window, cx)))
    }

    fn sidebar_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.rows[index];
        let theme = cx.theme().clone();
        let active = row.route.is_some_and(|route| route == self.route);
        let (fg, muted) = (theme.sidebar_foreground, theme.muted_foreground);
        let base = h_flex()
            .id(("sidebar-row", index))
            .h(px(SIDEBAR_ROW_HEIGHT))
            .w_full()
            .px_2()
            .gap_2()
            .items_center()
            .rounded(px(6.))
            .text_sm()
            .text_color(fg);
        if row.kind == RowKind::Empty {
            return base
                .text_color(muted)
                .pl_6()
                .child(row.label.text())
                .into_any_element();
        }
        let lead: AnyElement = match row.kind {
            RowKind::Tool => Icon::new(tool_icon(row))
                .size_4()
                .text_color(muted)
                .into_any_element(),
            RowKind::Status(status) => dot(status_color(status, cx)),
            RowKind::Shelf => dot(muted),
            RowKind::GroupHead { open, .. } => Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size_4()
            .text_color(muted)
            .into_any_element(),
            RowKind::Item | RowKind::Empty => div().w(px(16.)).into_any_element(),
        };
        let indent = matches!(
            row.kind,
            RowKind::Status(_) | RowKind::Shelf | RowKind::Item
        );
        let theme = cx.theme().clone();
        base.when(indent, |row| row.pl_6())
            .when(active, |row| {
                row.bg(theme.sidebar_accent)
                    .text_color(theme.sidebar_accent_foreground)
            })
            .when(!active, |row| {
                row.hover(|style| style.bg(theme.sidebar_accent.opacity(0.5)))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.click_row(index, window, cx)))
            .child(lead)
            .child(div().flex_1().min_w_0().truncate().child(row.label.text()))
            .when_some(row.count, |row, count| {
                row.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(muted)
                        .child(count.to_string()),
                )
            })
            .into_any_element()
    }

    /// Two rows: where I am, search and import; then how the list is shown. The second row
    /// only exists on pages that list books.
    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let searchable = self.route.searchable();
        let count = match self.route {
            Route::Books(_) => Some(self.cards.len()),
            Route::Groups(_) => Some(self.groups.len()),
            _ => None,
        };
        let sortable = matches!(self.route, Route::Books(filter) if !nav::sort_keys(filter).is_empty())
            && self.found.is_none();
        let first_row = h_flex()
            .h(px(52.))
            .px_4()
            .gap_3()
            .items_center()
            .when_some(self.back, |bar, _| {
                bar.child(
                    Button::new("back")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::ArrowLeft))
                        .label(tr("common.back"))
                        .on_click(cx.listener(|this, _, window, cx| this.go_back(window, cx))),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(self.title.clone()),
            )
            .when_some(count, |bar, count| {
                bar.child(
                    div()
                        .flex_none()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(count.to_string()),
                )
            })
            .child(div().flex_1())
            .when(searchable, |bar| {
                bar.child(
                    div()
                        .w(px(260.))
                        .flex_none()
                        .child(Input::new(&self.search).cleanable(true)),
                )
            })
            .when(
                matches!(self.route, Route::Books(_) | Route::Groups(_)),
                |bar| {
                    bar.child(
                        Button::new("import")
                            .primary()
                            .small()
                            .label(tr(if self.import.running() {
                                "view.importing"
                            } else {
                                "view.import"
                            }))
                            .on_click(cx.listener(|this, _, window, cx| this.import(window, cx))),
                    )
                    .when(!cx.can_select_mixed_files_and_dirs(), |bar| {
                        bar.child(
                            Button::new("import-folder")
                                .small()
                                .label(tr("view.importFolder"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.import_folder(window, cx)
                                })),
                        )
                    })
                },
            );
        let second_row = h_flex()
            .min_h(px(40.))
            .px_4()
            .py_1()
            .gap_2()
            .flex_wrap()
            .items_center()
            .child(self.mode_buttons(cx))
            .when(sortable, |bar| match self.route {
                Route::Books(filter) => bar.child(self.sort_buttons(filter, cx)),
                _ => bar,
            })
            .child(div().flex_1())
            .children(self.reader_filter_menu(cx))
            .when(matches!(self.route, Route::Books(_)), |bar| {
                bar.child(self.view_mode_buttons(cx))
            });
        v_flex()
            .flex_none()
            .border_b_1()
            .border_color(theme.border)
            .child(first_row)
            .when(searchable, |bar| bar.child(second_row))
    }

    /// Books, authors, series or tags.
    fn mode_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let books = matches!(self.route, Route::Books(_)) && self.back.is_none();
        let mut group = h_flex().gap_1().child(
            Button::new("mode-books")
                .ghost()
                .small()
                .label(tr("view.books"))
                .selected(books)
                .on_click(
                    cx.listener(|this, _, window, cx| this.go(Route::START, None, window, cx)),
                ),
        );
        for (kind, key) in [
            (GroupKind::Authors, "view.authors"),
            (GroupKind::Series, "view.series"),
            (GroupKind::Tags, "view.tags"),
        ] {
            group = group.child(
                Button::new(("mode", kind as usize))
                    .ghost()
                    .small()
                    .label(tr(key))
                    .selected(self.route == Route::Groups(kind))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(Route::Groups(kind), None, window, cx)
                    })),
            );
        }
        group
    }

    /// One button per sort key; the one in use shows its direction and reverses on a click.
    fn sort_buttons(&self, filter: nav::Filter, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::assets::IconName as Icons;
        let current = nav::effective_sorting(filter, self.sorting);
        let mut group = h_flex().gap_1();
        for &by in nav::sort_keys(filter) {
            let key = match by {
                SortBy::Title => "view.title",
                SortBy::Author => "view.author",
                SortBy::Series => "view.series.one",
                SortBy::Added => "view.recentAdded",
                SortBy::LastRead => "view.lastRead",
            };
            let active = current.by == by;
            group = group.child(
                Button::new(("sort", by as usize))
                    .ghost()
                    .small()
                    .label(tr(key))
                    .when(active, |button| {
                        button.icon(Icon::new(if current.descending {
                            Icons::SortDescending
                        } else {
                            Icons::SortAscending
                        }))
                    })
                    .selected(active)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_sort(filter, by, cx))),
            );
        }
        group
    }

    /// Grid or list.
    fn view_mode_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::assets::IconName as Icons;
        let button = |id: &'static str,
                      icon: Icons,
                      mode: ViewMode,
                      label: &'static str,
                      cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(icon))
                .tooltip(tr(label))
                .selected(self.view_mode == mode)
                .on_click(cx.listener(move |this, _, _, cx| this.set_view_mode(mode, cx)))
        };
        h_flex()
            .gap_1()
            .child(button(
                "view-grid",
                Icons::LayoutGrid,
                ViewMode::Grid,
                "view.grid",
                cx,
            ))
            .child(button(
                "view-list",
                Icons::List,
                ViewMode::List,
                "view.list",
                cx,
            ))
    }

    fn page(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.route {
            Route::Books(_) if self.content.showing_occurrences() => self
                .content_panel(cx)
                .unwrap_or_else(|| div().into_any_element()),
            Route::Books(_) => {
                let books = self.books_page(window, cx);
                match self.content_panel(cx) {
                    Some(panel) => div()
                        .flex_1()
                        .min_h_0()
                        .child(
                            v_resizable("content-split")
                                .child(
                                    resizable_panel()
                                        .size_range(px(110.)..Pixels::MAX)
                                        .child(v_flex().size_full().child(books)),
                                )
                                .child(
                                    resizable_panel()
                                        .size(px(240.))
                                        .size_range(px(110.)..px(420.))
                                        .fixed()
                                        .child(v_flex().size_full().child(panel)),
                                ),
                        )
                        .into_any_element(),
                    None => books,
                }
            }
            Route::Groups(_) => self.groups_page(window, cx),
            Route::QuickEdit => fill(self.quick.clone()),
            Route::Settings => fill(self.settings_page.clone()),
            Route::Dashboard => fill(self.dashboard_page.clone()),
            Route::Discover => fill(self.discover_page.clone()),
            Route::Annotations => fill(self.annotations_page.clone()),
            Route::Shelves => fill(self.shelf_page.clone()),
        }
    }
}

/// Set when a press starts in the title bar strip while a sheet is open.
static STRIP_PRESSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// An open sheet puts its overlay over the title bar, and on macOS the overlay's own drag area
/// does nothing (the application owns the title bar drag): the window could not be moved. This
/// listens to the mouse for the whole window and moves it when the strip is dragged.
fn sheet_drag_strip() -> impl IntoElement {
    use std::sync::atomic::Ordering::Relaxed;
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|event: &MouseDownEvent, phase, window, cx| {
                let in_strip = event.position.y < px(34.);
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    && in_strip
                    && window.has_active_sheet(cx)
                {
                    STRIP_PRESSED.store(true, Relaxed);
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, _, _, _| STRIP_PRESSED.store(false, Relaxed));
            window.on_mouse_event(|event: &MouseMoveEvent, phase, window, _| {
                if phase == DispatchPhase::Capture
                    && event.pressed_button == Some(MouseButton::Left)
                    && STRIP_PRESSED.swap(false, Relaxed)
                {
                    window.start_window_move();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// A page that fills the height left under the toolbar and banners. Pages are `size_full()`:
/// placed straight under the toolbar they would be as tall as the whole area and run past the
/// bottom of the window, hiding the end of what they scroll.
fn fill<V: Render>(page: Option<Entity<V>>) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .children(page)
        .into_any_element()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (background, foreground) = (cx.theme().background, cx.theme().foreground);
        let page = self.page(window, cx);
        let content = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.toolbar(cx))
            .children(self.import_bar(cx))
            .children(self.reader_progress(cx))
            .children(self.leave_banner(cx))
            .children(self.batch_bar(cx))
            .child(page);
        v_flex()
            .id("shell")
            .role(Role::Main)
            .aria_label("Reliure")
            .size_full()
            .key_context("Shell")
            .group("shell")
            .relative()
            .track_focus(&self.focus)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.start_import(paths.paths().to_vec(), cx)
            }))
            .on_action(cx.listener(|this, _: &Find, window, cx| this.focus_search(window, cx)))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go_back(window, cx)))
            .on_action(cx.listener(|this, _: &Import, window, cx| this.import(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.go(Route::Settings, None, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ClearSearch, window, cx| {
                if window.has_active_sheet(cx) {
                    window.close_sheet(cx);
                    return;
                }
                this.clear_query(window, cx);
                this.selection.clear();
                this.rebuild(cx);
                window.focus(&this.focus, cx);
            }))
            .bg(background)
            .text_color(foreground)
            .child(TitleBar::new())
            .child(sheet_drag_strip())
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(cx))
                    .child(content),
            )
            .child(self.drop_veil(cx))
    }
}

impl Label {
    fn text(&self) -> SharedString {
        match self {
            Label::Key(key) => tr(key),
            Label::Text(text) => SharedString::from(text.clone()),
        }
    }
}

fn status_key(status: ReadingStatus) -> &'static str {
    match status {
        ReadingStatus::Reading => "nav.reading",
        ReadingStatus::Complete => "nav.complete",
        ReadingStatus::Abandoned => "nav.abandoned",
    }
}

fn status_color(status: ReadingStatus, cx: &App) -> Hsla {
    let theme = cx.theme().clone();
    match status {
        ReadingStatus::Reading => theme.primary,
        ReadingStatus::Complete => theme.success,
        ReadingStatus::Abandoned => theme.muted_foreground,
    }
}

fn tool_icon(row: &SidebarRow) -> gpui_kit::assets::IconName {
    use gpui_kit::assets::IconName as Icons;
    match row.route {
        Some(Route::Dashboard) => Icons::LayoutDashboard,
        Some(Route::QuickEdit) => Icons::Zap,
        Some(Route::Shelves) => Icons::Rows3,
        Some(Route::Discover) => Icons::Compass,
        Some(Route::Annotations) => Icons::StickyNote,
        _ => Icons::LibraryBig,
    }
}

fn dot(color: Hsla) -> AnyElement {
    div()
        .size(px(8.))
        .mx(px(4.))
        .rounded_full()
        .bg(color)
        .into_any_element()
}

fn group_row(kind: GroupKind, group: &reliure_core::snapshot::Group) -> GroupRow {
    let name = nav::group_label(kind, group).text();
    let kind_label = tr(match kind {
        GroupKind::Authors => "view.author",
        GroupKind::Series => "view.series",
        GroupKind::Tags => "shelves.field.tag",
    });
    GroupRow {
        id: group.id,
        initials: cards::initials(&name).into(),
        tint: cards::tint(&name),
        count: tr_args(
            "discover.total",
            &[
                ("count", &group.count.to_string()),
                ("s", plural(group.count)),
            ],
        ),
        kind_label,
        name,
    }
}

/// A centered grey text, for empty states.
fn message(text: impl Into<SharedString>, cx: &App) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
        .into_any_element()
}

fn empty_library(cx: &App) -> AnyElement {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("view.libraryEmpty")),
        )
        .child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child(tr("view.libraryEmptyHint")),
        )
        .into_any_element()
}
