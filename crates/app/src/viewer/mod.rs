//! The built-in EPUB viewer (VIEWER.md): one window per book, the chapter read and parsed in
//! the background by `reliure_core::viewer`, then cut into pages (or scrolled).

mod annotations;
mod layout;
mod navigation;
mod page;
mod paginate;
mod render;
mod resume;
mod settings_panel;
mod side;
mod spoken;
mod standalone;
mod theme;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use gpui_kit::component::TitleBar;
use std::time::Instant;

use gpui_kit::*;
use reliure_core::viewer::document::Document;
use reliure_core::viewer::{Book, LoadedChapter};

use page::{PageStyle, Picture, Pictures};
use paginate::{Metrics, Page};

actions!(
    viewer,
    [
        NextPage,
        PreviousPage,
        NextChapter,
        PreviousChapter,
        CloseOverlay,
        IncreaseFont,
        DecreaseFont,
        ResetFont,
        CloseWindow,
        FindInBook,
        ToggleBookmark,
        GoBack
    ]
);

/// Where the page keys apply: not while typing in the search field.
const PAGE_KEYS: &str = "Viewer && !Input";

/// Keys of the viewer window, bound once at startup.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("right", NextPage, Some(PAGE_KEYS)),
        KeyBinding::new("left", PreviousPage, Some(PAGE_KEYS)),
        KeyBinding::new("pagedown", NextPage, Some(PAGE_KEYS)),
        KeyBinding::new("pageup", PreviousPage, Some(PAGE_KEYS)),
        KeyBinding::new("space", NextPage, Some(PAGE_KEYS)),
        KeyBinding::new("shift-space", PreviousPage, Some(PAGE_KEYS)),
        KeyBinding::new("escape", CloseOverlay, Some("Viewer")),
        KeyBinding::new("cmd-=", IncreaseFont, Some("Viewer")),
        KeyBinding::new("cmd-+", IncreaseFont, Some("Viewer")),
        KeyBinding::new("cmd--", DecreaseFont, Some("Viewer")),
        KeyBinding::new("cmd-0", ResetFont, Some("Viewer")),
        KeyBinding::new("cmd-w", CloseWindow, Some("Viewer")),
        KeyBinding::new("cmd-f", FindInBook, Some("Viewer")),
        KeyBinding::new("ctrl-f", FindInBook, Some("Viewer")),
        KeyBinding::new("cmd-d", ToggleBookmark, Some(PAGE_KEYS)),
        KeyBinding::new("ctrl-d", ToggleBookmark, Some(PAGE_KEYS)),
        KeyBinding::new("cmd-[", GoBack, Some(PAGE_KEYS)),
        KeyBinding::new("alt-left", GoBack, Some(PAGE_KEYS)),
        KeyBinding::new("backspace", GoBack, Some(PAGE_KEYS)),
        KeyBinding::new("ctrl-=", IncreaseFont, Some("Viewer")),
        KeyBinding::new("ctrl--", DecreaseFont, Some("Viewer")),
        KeyBinding::new("ctrl-0", ResetFont, Some("Viewer")),
    ]);
}

/// The open viewer windows, by book: opening a book twice brings its window to the front.
#[derive(Default)]
struct OpenViewers(HashMap<i64, (AnyWindowHandle, WeakEntity<ViewerWindow>)>);

impl Global for OpenViewers {}

pub use resume::percent as resume_percent;
pub use standalone::open_file;

/// The first EPUB file of a book, if it has one.
pub fn epub_file(book: &reliure_core::models::Book) -> Option<&reliure_core::models::BookFile> {
    book.files
        .iter()
        .find(|f| f.format.eq_ignore_ascii_case("epub"))
}

/// Opens the viewer on a book, or brings its window to the front.
pub fn open(book_id: i64, cx: &mut App) {
    open_at(book_id, None, cx);
}

/// Opens a book at a passage found by the library's text search: `word` is searched in the
/// book and the hit whose surroundings appear in `excerpt` is shown.
pub fn open_at_passage(book_id: i64, word: String, excerpt: String, cx: &mut App) {
    open_at(book_id, Some((word, excerpt)), cx);
}

fn open_at(book_id: i64, passage: Option<(String, String)>, cx: &mut App) {
    let existing = cx
        .try_global::<OpenViewers>()
        .and_then(|open| open.0.get(&book_id).cloned());
    if let Some((handle, viewer)) = existing
        && handle
            .update(cx, |_, window, cx| {
                window.activate_window();
                if let Some((word, excerpt)) = passage.clone() {
                    viewer
                        .update(cx, |viewer, cx| {
                            viewer.find_passage(&word, excerpt, window, cx)
                        })
                        .ok();
                }
            })
            .is_ok()
    {
        return;
    }
    let library = crate::app_state::library(cx);
    let Some(book) = library.book(book_id) else {
        return;
    };
    let Some(file) = epub_file(book) else {
        return;
    };
    let (file, title) = (file.clone(), book.title.clone().into());
    open_window(book_id, file, title, passage, cx);
}

/// Opens a viewer window on `file`. `book_id` 0: a file that is not in the library (its
/// place and bookmarks are kept only while the window is open).
fn open_window(
    book_id: i64,
    file: reliure_core::models::BookFile,
    title: SharedString,
    passage: Option<(String, String)>,
    cx: &mut App,
) {
    let start = resume::start(book_id, &file, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(900.), px(1000.)),
            cx,
        ))),
        window_min_size: Some(size(px(480.), px(400.))),
        ..TitleBar::window_options()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        window.set_window_title(&title);
        cx.new(|cx| ViewerWindow::new(file, title, start, passage, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Ok((handle, viewer)) = opened.await {
            cx.update(|cx| {
                cx.activate(true);
                cx.default_global::<OpenViewers>()
                    .0
                    .insert(book_id, (handle, viewer.downgrade()));
            });
        }
    })
    .detach();
}

/// Pages turned like a book, or one long scroll per chapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Paged,
    Scroll,
}

impl Mode {
    /// From `ViewerSettings::mode`.
    fn from_code(code: &str) -> Mode {
        if code == "scroll" {
            Mode::Scroll
        } else {
            Mode::Paged
        }
    }

    fn code(self) -> &'static str {
        match self {
            Mode::Paged => "paged",
            Mode::Scroll => "scroll",
        }
    }
}

/// Where to land once a chapter is loaded.
#[derive(Debug, Clone, PartialEq)]
enum Landing {
    Start,
    End,
    /// An `id` of the chapter (table of contents, link).
    Anchor(String),
    /// A (block, line) (going back after a link).
    At((usize, usize)),
    /// A byte of the text of a block (search hit, highlight).
    Passage(usize, usize),
    /// A fraction of the chapter (progress slider).
    Fraction(f32),
}

/// A message over the page.
#[derive(Debug, Clone, PartialEq)]
enum Popup {
    /// The text of a note.
    Note(SharedString),
    /// An external link, opened in the browser only once confirmed.
    External(String),
}

pub struct ViewerWindow {
    title: SharedString,
    /// `None` until opened in the background.
    book: Option<Arc<Mutex<Book>>>,
    /// Linear flag of each chapter, to skip the others when going forward or back.
    linear: Vec<bool>,
    /// Archive path and announced size of each chapter (links, progress).
    paths: Vec<String>,
    sizes: Vec<u64>,
    toc: Vec<reliure_core::viewer::TocEntry>,
    /// The panel on the left, and its tab.
    side: Option<side::Side>,
    /// Search in the book: the field, the hits of the last search, the hit shown.
    query: Entity<gpui_kit::component::input::InputState>,
    hits: Vec<reliure_core::viewer::search::Hit>,
    searching: bool,
    searched: Option<String>,
    highlight: Option<(usize, usize, std::ops::Range<usize>)>,
    search_task: Option<Task<()>>,
    /// The excerpt to show once the book is open and searched.
    passage: Option<String>,
    bookmarks: Vec<reliure_core::viewer::position::Bookmark>,
    show_settings: bool,
    /// Reading fonts installed on this computer, for the settings panel.
    fonts: Vec<SharedString>,
    /// Where links jumped from, latest last: "Back" returns there.
    history: Vec<(usize, (usize, usize))>,
    popup: Option<Popup>,
    slider: Entity<gpui_kit::component::slider::SliderState>,
    /// The slider is being moved: leave it where the user puts it.
    slider_held: bool,
    chapter: usize,
    doc: Option<Arc<Document>>,
    /// The images of the chapter, decoded on draw by GPUI.
    pictures: Pictures,
    list: ListState,
    error: Option<SharedString>,
    loading: bool,
    style: PageStyle,
    mode: Mode,
    pages: Vec<Page>,
    /// First page shown (the left one of a spread).
    page: usize,
    /// Pages shown side by side: 1 or 2, decided by the width.
    spread: usize,
    layout: Option<layout::LayoutKey>,
    /// The measures of the whole chapter, unless `measuring`.
    metrics: Vec<Metrics>,
    /// A long chapter is still being measured: `pages` holds only the part being read.
    measuring: Option<layout::Measuring>,
    /// The (block, line) at the top of the page shown: kept when the pages are cut again.
    anchor: (usize, usize),
    landing: Landing,
    /// Wheel movement not yet turned into a page turn, and when the last page was turned.
    wheel: f32,
    turned_at: Instant,
    focus: FocusHandle,
    /// The book, its file and the last place written in `viewer_position`.
    resume: resume::Resume,
    _task: Option<Task<()>>,
    /// The EPUB read on disk (for a book stored in the database, its extracted copy).
    path: PathBuf,
    /// KOReader's highlights and notes, with where they were found in the book.
    annotations: Vec<(
        reliure_core::reading::Annotation,
        Option<reliure_core::viewer::annotations::Placed>,
    )>,
}

impl ViewerWindow {
    fn new(
        file: reliure_core::models::BookFile,
        title: SharedString,
        start: resume::Resume,
        passage: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let position = start.saved;
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Reading settings changed in another viewer window, or the interface theme.
        cx.observe_global::<crate::app_state::AppData>(|_, cx| cx.notify())
            .detach();
        let mut viewer = ViewerWindow {
            path: PathBuf::new(),
            annotations: Vec::new(),
            title,
            book: None,
            linear: Vec::new(),
            paths: Vec::new(),
            sizes: Vec::new(),
            toc: Vec::new(),
            side: passage.as_ref().map(|_| side::Side::Search),
            query: side::new_query(passage.as_ref().map_or("", |p| p.0.as_str()), window, cx),
            passage: passage.map(|p| p.1),
            hits: Vec::new(),
            searching: false,
            searched: None,
            highlight: None,
            search_task: None,
            bookmarks: side::load_bookmarks(start.book_id, cx),
            show_settings: false,
            fonts: settings_panel::reading_fonts(cx),
            history: Vec::new(),
            popup: None,
            slider: navigation::new_slider(window, cx),
            slider_held: false,
            chapter: 0,
            doc: None,
            pictures: Pictures::default(),
            list: ListState::new(0, ListAlignment::Top, px(1200.)),
            error: None,
            loading: true,
            style: PageStyle::new(&crate::app_state::settings(cx).viewer, cx),
            mode: Mode::from_code(&crate::app_state::settings(cx).viewer.mode),
            pages: Vec::new(),
            page: 0,
            spread: 1,
            layout: None,
            metrics: Vec::new(),
            measuring: None,
            anchor: (0, 0),
            landing: Landing::Start,
            wheel: 0.,
            turned_at: Instant::now(),
            focus,
            resume: start,
            _task: None,
        };
        cx.on_release(|this: &mut ViewerWindow, cx| this.save_position(cx))
            .detach();
        // Closed by its title bar button, AppKit still sends a last "active status
        // change" to the window GPUI has already dropped, which logs an error. Closing
        // it the way Cmd W does avoids that.
        window.on_window_should_close(cx, |window, _| {
            window.remove_window();
            false
        });
        let db = cx.global::<crate::app_state::AppData>().db.clone();
        let opening = cx.background_executor().spawn(async move {
            let path = reliure_core::embedded::local_path(&db, &file)?;
            let mut book = Book::open(&path)?;
            let first = book.chapters.iter().position(|c| c.linear).unwrap_or(0);
            // Reopen where the reader was; a chapter that no longer exists means the start.
            let (first, landing) = match position {
                Some(p) if p.chapter < book.chapters.len() => {
                    (p.chapter, Landing::At((p.block, p.line)))
                }
                _ => (first, Landing::Start),
            };
            let chapter = ready(book.load(first)?);
            anyhow::Ok((book, path, first, chapter, landing))
        });
        viewer._task = Some(cx.spawn_in(window, async move |this, cx| {
            let opened = opening.await;
            this.update_in(cx, |this, window, cx| {
                match opened {
                    Ok((book, path, first, (doc, pictures), landing)) => {
                        this.path = path;
                        this.linear = book.chapters.iter().map(|c| c.linear).collect();
                        this.paths = book.chapters.iter().map(|c| c.path.clone()).collect();
                        this.sizes = book.chapters.iter().map(|c| c.size.max(1)).collect();
                        this.toc = book.toc.clone();
                        this.book = Some(Arc::new(Mutex::new(book)));
                        this.show(first, doc, pictures, landing);
                        this.place_annotations(cx);
                    }
                    Err(error) => {
                        log::warn!("viewer: cannot open the book: {error:#}");
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                this.loading = false;
                if this.passage.is_some() && this.book.is_some() {
                    this.run_search(window, cx);
                }
                cx.notify();
            })
            .ok();
        }));
        viewer
    }

    fn show(&mut self, chapter: usize, doc: Document, pictures: Pictures, landing: Landing) {
        let blocks = doc.blocks.len();
        self.chapter = chapter;
        self.list.reset(blocks);
        self.anchor = match &landing {
            Landing::Anchor(id) => (doc.anchors.get(id).copied().unwrap_or(0), 0),
            Landing::At(at) => *at,
            Landing::Passage(block, _) => (*block, 0),
            Landing::Fraction(f) => (((blocks as f32) * f) as usize, 0),
            Landing::Start | Landing::End => (0, 0),
        };
        if landing == Landing::End {
            self.list.scroll_to_end();
        } else {
            self.list.scroll_to(ListOffset {
                item_ix: self.anchor.0,
                offset_in_item: px(0.),
            });
        }
        self.landing = match landing {
            Landing::End | Landing::Fraction(_) | Landing::Passage(..) => landing,
            _ => Landing::Start,
        };
        self.doc = Some(Arc::new(doc));
        self.pictures = pictures;
        self.layout = None;
        self.measuring = None;
    }

    /// Reads and parses another chapter in the background.
    fn go_to_chapter(&mut self, chapter: usize, landing: Landing, cx: &mut Context<Self>) {
        let Some(book) = self.book.clone() else {
            return;
        };
        if chapter >= self.linear.len() || self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let reading = cx.background_executor().spawn(async move {
            let loaded = book
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .load(chapter)?;
            anyhow::Ok(ready(loaded))
        });
        self._task = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |this, cx| {
                match read {
                    Ok((doc, pictures)) => this.show(chapter, doc, pictures, landing),
                    Err(error) => {
                        log::warn!("viewer: cannot read chapter {chapter}: {error:#}");
                        this.error = Some(format!("{error:#}").into());
                    }
                }
                this.loading = false;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The next (or previous) chapter of the reading order, skipping the non-linear ones.
    fn neighbour(&self, forward: bool) -> Option<usize> {
        let linear = |i: &usize| self.linear.get(*i).copied().unwrap_or(false);
        if forward {
            (self.chapter + 1..self.linear.len()).find(linear)
        } else {
            (0..self.chapter).rev().find(linear)
        }
    }

    /// Escape closes the note or link message, then the table of contents.
    fn close_overlay(&mut self, _: &CloseOverlay, _: &mut Window, cx: &mut Context<Self>) {
        if self.popup.take().is_none() {
            if self.show_settings {
                self.show_settings = false;
            } else {
                self.side = None;
            }
        }
        cx.notify();
    }

    /// Chooses paged or scrolled reading, for every viewer window.
    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        crate::app_state::update_settings(cx, |s| s.viewer.mode = mode.code().into());
        self.switch_mode(mode);
        cx.notify();
    }

    /// Moves to another mode keeping the place.
    fn switch_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        if mode == Mode::Scroll {
            self.list.scroll_to(ListOffset {
                item_ix: self.anchor.0,
                offset_in_item: px(0.),
            });
        } else {
            let top = self.list.logical_scroll_top();
            self.anchor = (top.item_ix, 0);
            self.layout = None;
        }
    }

    /// The position is written by the release of the window.
    fn close_window(&mut self, _: &CloseWindow, window: &mut Window, _: &mut Context<Self>) {
        window.remove_window();
    }

    fn increase_font(&mut self, _: &IncreaseFont, _: &mut Window, cx: &mut Context<Self>) {
        settings_panel::step_font(1., cx);
    }

    fn decrease_font(&mut self, _: &DecreaseFont, _: &mut Window, cx: &mut Context<Self>) {
        settings_panel::step_font(-1., cx);
    }

    fn reset_font(&mut self, _: &ResetFont, _: &mut Window, cx: &mut Context<Self>) {
        crate::app_state::update_settings(cx, |s| {
            s.viewer.font_size = reliure_core::settings::ViewerSettings::default().font_size
        });
    }
}

/// A loaded chapter made ready to draw: its images as GPUI images (formats GPUI cannot read
/// are dropped: their text alternative is shown).
fn ready(loaded: LoadedChapter) -> (Document, Pictures) {
    let pictures = loaded
        .pictures
        .into_iter()
        .filter_map(|(src, picture)| {
            let image = crate::cover_cache::image_from_bytes(picture.bytes)?;
            let (width, height) = (picture.width as f32, picture.height as f32);
            Some((
                src,
                Picture {
                    image,
                    width,
                    height,
                },
            ))
        })
        .collect();
    (loaded.doc, Arc::new(pictures))
}

impl Focusable for ViewerWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
