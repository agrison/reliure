//! The detail panel of a book: a sheet on the right, in reading mode and in edit mode. The page
//! reads the book from the shared `Library` each time a new version is published and never
//! computes anything while drawing.

mod files;
mod form;
mod online;
mod render;
mod sections;
mod view;

pub use view::human_size;

use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Result;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use reliure_core::catalog::{self, Catalog, ReadingInput};

use crate::app_state;
use crate::cover_cache::CoverCache;
use crate::i18n::tr;
use form::EditForm;
use view::{DetailView, detail_view, parse_number, parse_percent, progress_texts};

const PANEL_WIDTH: f32 = 420.;
type SearchBook = Rc<dyn Fn(&mut Window, &mut App)>;

/// Opens the panel of a book.
pub fn open(
    book_id: i64,
    covers: Entity<CoverCache>,
    config_dir: PathBuf,
    window: &mut Window,
    cx: &mut App,
    search_book: impl Fn(&mut Window, &mut App) + 'static,
) {
    let search_book = Rc::new(search_book);
    let page =
        cx.new(|cx| BookDetailPage::new(book_id, covers, config_dir, search_book, window, cx));
    let focus = page.read(cx).focus.clone();
    window.open_sheet(cx, move |sheet, _, _| {
        sheet
            .size(px(PANEL_WIDTH))
            .resizable(false)
            // No veil over the library: another click on a book shows that book, a double
            // click opens it in the reader, and the window can still be dragged.
            .overlay(false)
            .child(page.clone())
    });
    // The sheet focuses its own frame, which has no accessible role: move the
    // focus onto the panel so assistive technology announces the book panel.
    window.focus(&focus, cx);
}

pub struct BookDetailPage {
    book_id: i64,
    search_book: SearchBook,
    covers: Entity<CoverCache>,
    config_dir: PathBuf,
    /// The library version `view` comes from.
    version: u64,
    /// `None` once the book is gone.
    view: Option<DetailView>,
    /// The highlights and notes, read in the background when their number changes.
    notes: Vec<reliure_core::reading::Annotation>,
    focus: FocusHandle,
    form: Option<EditForm>,
    saving: bool,
    confirm_discard: bool,
    confirm_remove: bool,
    removing: bool,
    title_sort: Entity<InputState>,
    author_sorts: Vec<(i64, Entity<InputState>)>,
    percent: Entity<InputState>,
    page: Entity<InputState>,
    total: Entity<InputState>,
    /// Subscriptions of the inputs that save when left; replaced when the authors change.
    author_subs: Vec<Subscription>,
    _subs: Vec<Subscription>,
}

impl BookDetailPage {
    fn new(
        book_id: i64,
        covers: Entity<CoverCache>,
        config_dir: PathBuf,
        search_book: SearchBook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input =
            |window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx));
        let (title_sort, percent, page, total) = (
            input(window, cx),
            input(window, cx),
            input(window, cx),
            input(window, cx),
        );
        let subs = vec![
            cx.observe_global_in::<app_state::AppData>(window, |this, window, cx| {
                this.refresh(window, cx)
            }),
            cx.subscribe_in(
                &title_sort,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    this.left(event, window, cx, Self::commit_title_sort)
                },
            ),
            cx.subscribe_in(
                &percent,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    this.left(event, window, cx, Self::commit_percent)
                },
            ),
            cx.subscribe_in(&page, window, |this, _, event: &InputEvent, window, cx| {
                this.left(event, window, cx, Self::commit_page)
            }),
            cx.subscribe_in(&total, window, |this, _, event: &InputEvent, window, cx| {
                this.left(event, window, cx, Self::commit_page)
            }),
        ];
        let mut page = BookDetailPage {
            book_id,
            search_book,
            covers,
            config_dir,
            version: 0,
            view: None,
            notes: Vec::new(),
            focus: cx.focus_handle(),
            form: None,
            saving: false,
            confirm_discard: false,
            confirm_remove: false,
            removing: false,
            title_sort,
            author_sorts: Vec::new(),
            percent,
            page,
            total,
            author_subs: Vec::new(),
            _subs: subs,
        };
        page.refresh(window, cx);
        page
    }

    fn load_notes(&mut self, cx: &mut Context<Self>) {
        let (db, id) = (app_state::db(cx), self.book_id);
        let task = cx
            .background_executor()
            .spawn(async move { db.read(|conn| reliure_core::reading::annotations(conn, id)) });
        cx.spawn(async move |this, cx| {
            let notes = task.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.notes = notes;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// An input that saves when it is left or on Enter (Enter only leaves it).
    fn left(
        &mut self,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
        save: fn(&mut Self, &mut Window, &mut Context<Self>),
    ) {
        match event {
            InputEvent::Blur => save(self, window, cx),
            InputEvent::PressEnter { .. } => window.focus(&self.focus, cx),
            _ => {}
        }
    }

    /// Follows the library: a new version of the book, or its disappearance. What the user is
    /// typing is never overwritten: only inputs without focus are seeded again.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let version = app_state::version(cx);
        if version == self.version && self.view.is_some() {
            return;
        }
        self.version = version;
        let library = app_state::library(cx);
        let view = detail_view(
            &library,
            self.book_id,
            app_state::settings(cx),
            &self.config_dir,
        );
        let Some(view) = view else {
            window.close_sheet(cx);
            return;
        };
        if view.annotations != self.notes.len() {
            self.load_notes(cx);
        }
        let (percent, page, total) = progress_texts(view.reading.as_ref());
        seed(&self.title_sort, &view.title_sort, window, cx);
        seed(&self.percent, &percent, window, cx);
        seed(&self.page, &page, window, cx);
        seed(&self.total, &total, window, cx);
        let ids: Vec<i64> = view.authors.iter().map(|a| a.id).collect();
        if ids
            != self
                .author_sorts
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        {
            self.author_sorts.clear();
            self.author_subs.clear();
            for author in &view.authors {
                let state = cx.new(|cx| InputState::new(window, cx));
                let id = author.id;
                self.author_subs.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this, state, event: &InputEvent, window, cx| match event {
                        InputEvent::Blur => this.commit_author_sort(
                            id,
                            state.read(cx).value().to_string(),
                            cx,
                            window,
                        ),
                        InputEvent::PressEnter { .. } => window.focus(&this.focus, cx),
                        _ => {}
                    },
                ));
                self.author_sorts.push((id, state));
            }
        }
        for (id, state) in &self.author_sorts {
            if let Some(author) = view.authors.iter().find(|a| a.id == *id) {
                seed(state, &author.sort_name, window, cx);
            }
        }
        self.view = Some(view);
        cx.notify();
    }

    // ----- Running operations -----

    /// Runs a catalog operation in the background. An error becomes a notification; the library
    /// is reloaded either way. `done` runs on the page with the outcome.
    fn run<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce(&Catalog) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, Option<T>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let catalog = app_state::catalog(cx);
        let running = cx.background_executor().spawn(async move { job(&catalog) });
        cx.spawn_in(window, async move |this, cx| {
            let result = running.await;
            this.update_in(cx, |this, window, cx| {
                let value = match result {
                    Ok(value) => Some(value),
                    Err(error) => {
                        log::warn!("operation failed: {error:#}");
                        app_state::notify(cx, format!("{error:#}"), true);
                        None
                    }
                };
                app_state::reload(cx);
                done(this, value, window, cx);
            })
            .ok();
        })
        .detach();
    }

    // ----- Sort names -----

    fn commit_title_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.title_sort.read(cx).value().trim().to_string();
        if self.view.as_ref().is_none_or(|v| v.title_sort == text) {
            return;
        }
        let id = self.book_id;
        self.run(
            window,
            cx,
            move |c| catalog::set_title_sort(c, id, &text),
            |_, _, _, _| {},
        );
    }

    fn clear_title_sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.book_id;
        self.run(
            window,
            cx,
            move |c| catalog::set_title_sort(c, id, ""),
            |_, _, _, _| {},
        );
    }

    fn commit_author_sort(
        &mut self,
        author_id: i64,
        text: String,
        cx: &mut Context<Self>,
        window: &mut Window,
    ) {
        let text = text.trim().to_string();
        let current = self
            .view
            .as_ref()
            .and_then(|v| v.authors.iter().find(|a| a.id == author_id));
        if current.is_none_or(|a| a.sort_name == text) {
            return;
        }
        let id = self.book_id;
        self.run(
            window,
            cx,
            move |c| catalog::set_author_sort(c, id, author_id, &text),
            |_, _, _, _| {},
        );
    }

    // ----- Reading -----

    fn set_status(&mut self, status: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.view else { return };
        let input = if status.is_empty() {
            ReadingInput {
                clear: true,
                ..ReadingInput::default()
            }
        } else {
            ReadingInput {
                status: status.into(),
                percent: f64::from(view.progress()),
                total_pages: view.reading.as_ref().map_or(0, |s| s.pages),
                ..ReadingInput::default()
            }
        };
        self.send_reading(input, window, cx);
    }

    fn send_reading(&mut self, input: ReadingInput, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.book_id;
        self.run(
            window,
            cx,
            move |c| catalog::set_reading_state(c, id, &input),
            |_, _, _, _| {},
        );
    }

    /// Editing the progress keeps a deliberate "abandoned", otherwise it means "reading".
    fn progress_status(&self) -> String {
        if self
            .view
            .as_ref()
            .is_some_and(|v| v.status() == "abandoned")
        {
            "abandoned"
        } else {
            "reading"
        }
        .into()
    }

    fn commit_percent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(percent) = parse_percent(self.percent.read(cx).value().as_ref()) else {
            return;
        };
        let Some(view) = &self.view else { return };
        if (percent - f64::from(view.progress())).abs() < 0.001 && !view.status().is_empty() {
            return;
        }
        let pages = parse_number(self.total.read(cx).value().as_ref())
            .map_or(view.reading.as_ref().map_or(0, |s| s.pages), |n| n as i64);
        let input = ReadingInput {
            status: self.progress_status(),
            percent,
            total_pages: pages,
            ..ReadingInput::default()
        };
        self.send_reading(input, window, cx);
    }

    fn commit_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = parse_number(self.page.read(cx).value().as_ref());
        let total = parse_number(self.total.read(cx).value().as_ref())
            .map(|n| n as i64)
            .or_else(|| {
                self.view
                    .as_ref()
                    .and_then(|v| v.reading.as_ref())
                    .map(|s| s.pages)
            })
            .unwrap_or(0);
        let Some(page) = page else { return };
        if total <= 0 {
            return;
        }
        let input = ReadingInput {
            status: self.progress_status(),
            page: page.round() as i64,
            total_pages: total,
            ..ReadingInput::default()
        };
        self.send_reading(input, window, cx);
    }

    /// Clicking the current rating clears it.
    fn set_rating(&mut self, stars: i64, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.view.as_ref().map_or(0, |v| v.rating);
        let stars = if stars == current { 0 } else { stars };
        let id = self.book_id;
        self.run(
            window,
            cx,
            move |c| catalog::set_rating(c, id, stars),
            |_, _, _, _| {},
        );
    }

    // ----- Online metadata -----

    fn open_online(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = &self.view {
            online::open(view, self.covers.clone(), window, cx);
        }
    }

    // ----- Editing -----

    /// Enters edit mode, or leaves it: asking first when the form holds changes.
    fn toggle_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.is_some() {
            if self.form_is_dirty(cx) && !self.confirm_discard {
                self.confirm_discard = true;
                cx.notify();
                return;
            }
            self.confirm_discard = false;
            self.form = None;
        } else if let Some(view) = &self.view {
            self.confirm_discard = false;
            let form = EditForm::new(view, window, cx);
            self.form = Some(form);
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(form), true) = (&self.form, !self.saving) else {
            return;
        };
        let update = form.texts(cx).to_update(self.book_id);
        self.saving = true;
        cx.notify();
        self.run(
            window,
            cx,
            move |c| catalog::update_book(c, &update),
            |this, saved, _, cx| {
                this.saving = false;
                if saved.is_some() {
                    this.form = None;
                    app_state::notify(cx, tr("toast.metadataSaved").to_string(), false);
                }
                cx.notify();
            },
        );
    }

    fn form_is_dirty(&self, cx: &App) -> bool {
        match (&self.form, &self.view) {
            (Some(form), Some(view)) => form.texts(cx) != view::FormTexts::from_view(view),
            _ => false,
        }
    }

    // ----- Removing -----

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.removing {
            return;
        }
        if !self.confirm_remove {
            self.confirm_remove = true;
            cx.notify();
            return;
        }
        self.removing = true;
        cx.notify();
        let id = self.book_id;
        let cover = self.view.as_ref().and_then(|v| v.cover.clone());
        self.run(
            window,
            cx,
            move |c| catalog::remove_book(c, id),
            move |this, removed, window, cx| {
                this.removing = false;
                if removed.is_some() {
                    if let Some(path) = &cover {
                        this.covers.update(cx, |covers, cx| covers.remove(path, cx));
                    }
                    window.close_sheet(cx);
                }
                cx.notify();
            },
        );
    }
}

/// Puts `text` in an input unless the user is typing in it.
fn seed(
    input: &Entity<InputState>,
    text: &str,
    window: &mut Window,
    cx: &mut Context<BookDetailPage>,
) {
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    if !focused && input.read(cx).value().as_ref() != text {
        input.update(cx, |state, cx| state.set_value(text, window, cx));
    }
}
