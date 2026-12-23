//! The panel on the left of the viewer: table of contents, bookmarks, search in the book and
//! KOReader's annotations.

use std::sync::PoisonError;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::viewer::position::{self, Bookmark};
use reliure_core::viewer::search::{self, Hit};

use gpui_kit::assets::IconName;

use super::page::PageColors;
use super::paginate::Page;
use super::{FindInBook, Landing, Mode, ToggleBookmark, ViewerWindow};
use crate::app_state::AppData;
use crate::i18n::{tr, tr_args};

/// Width of the panel.
pub const WIDTH: f32 = 300.;
/// Most hits listed for one search.
const MAX_HITS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Toc,
    Bookmarks,
    Search,
    Annotations,
}

/// The search field: Enter searches the whole book.
/// `text` fills it already (opening the book at a passage).
pub(super) fn new_query(
    text: &str,
    window: &mut Window,
    cx: &mut Context<ViewerWindow>,
) -> Entity<InputState> {
    let query = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(tr("viewer.searchPlaceholder"))
            .default_value(text.to_string())
    });
    cx.subscribe_in(&query, window, |this, _, event: &InputEvent, window, cx| {
        if matches!(event, InputEvent::PressEnter { .. }) {
            this.run_search(window, cx);
        }
    })
    .detach();
    query
}

/// The bookmarks of a book, read when its window opens.
pub(super) fn load_bookmarks(book_id: i64, cx: &App) -> Vec<Bookmark> {
    let db = cx.global::<AppData>().db.clone();
    db.read(|c| position::bookmarks(c, book_id))
        .unwrap_or_else(|error| {
            log::warn!("viewer: cannot read the bookmarks of book {book_id}: {error:#}");
            Vec::new()
        })
}

impl ViewerWindow {
    /// Opens the panel on a tab, or closes it when that tab is already shown.
    pub(super) fn toggle_side(&mut self, side: Side, cx: &mut Context<Self>) {
        self.side = if self.side == Some(side) {
            None
        } else {
            Some(side)
        };
        cx.notify();
    }

    /// Shows the passage of an excerpt of the library's text search: searches `word` and
    /// goes to the hit whose surroundings are in `excerpt`.
    pub(super) fn find_passage(
        &mut self,
        word: &str,
        excerpt: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.side = Some(Side::Search);
        self.passage = Some(excerpt);
        self.query.update(cx, |query, cx| {
            query.set_value(word.to_string(), window, cx)
        });
        if self.book.is_some() {
            self.run_search(window, cx);
        }
    }

    /// `Cmd F`: the search tab, its field focused.
    pub(super) fn find_in_book(
        &mut self,
        _: &FindInBook,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.side = Some(Side::Search);
        let focus = self.query.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Searches the whole book in the background. When the book was opened at a passage,
    /// goes to the hit that passage shows.
    pub(super) fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().trim().to_string();
        let Some(book) = self.book.clone() else {
            return;
        };
        self.highlight = None;
        if query.is_empty() {
            self.hits.clear();
            self.searched = None;
            cx.notify();
            return;
        }
        self.searching = true;
        cx.notify();
        let searching = {
            let query = query.clone();
            cx.background_executor().spawn(async move {
                book.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .search(&query, MAX_HITS)
            })
        };
        self.search_task = Some(cx.spawn_in(window, async move |this, cx| {
            let hits = searching.await;
            this.update_in(cx, |this, window, cx| {
                this.hits = hits;
                this.searched = Some(query);
                this.searching = false;
                if let Some(excerpt) = this.passage.take()
                    && let Some(index) = search::closest(&this.hits, &excerpt)
                {
                    this.open_hit(index, window, cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Goes to a hit and gives the keys back to the page.
    fn open_hit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(hit) = self.hits.get(index).cloned() else {
            return;
        };
        self.highlight = Some((hit.chapter, hit.block, hit.start..hit.end));
        self.jump(hit.chapter, Landing::Passage(hit.block, hit.start), cx);
    }

    /// The bookmark on the page shown, if any.
    fn bookmark_here(&self) -> Option<usize> {
        let (chapter, (top, _)) = self.here();
        self.bookmarks.iter().position(|b| {
            b.chapter == chapter
                && match self.mode {
                    Mode::Paged if !self.pages.is_empty() => {
                        let start = |page: usize| self.pages.get(page).map(Page::start);
                        let at = (b.block, b.line);
                        start(self.page).is_some_and(|start| start <= at)
                            && start(self.page + self.spread).is_none_or(|next| at < next)
                    }
                    _ => b.block == top,
                }
        })
    }

    pub(super) fn has_bookmark_here(&self) -> bool {
        self.bookmark_here().is_some()
    }

    /// `Cmd D`: bookmarks the page, or removes its bookmark.
    pub(super) fn toggle_bookmark(
        &mut self,
        _: &ToggleBookmark,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc.clone() else {
            return;
        };
        let db = cx.global::<AppData>().db.clone();
        let book_id = self.resume.book_id;
        if let Some(index) = self.bookmark_here() {
            let removed = self.bookmarks.remove(index);
            if removed.id > 0
                && let Err(error) = db.write(|tx| position::delete_bookmark(tx, removed.id))
            {
                log::warn!("viewer: cannot remove a bookmark: {error:#}");
            }
        } else {
            let (chapter, (block, line)) = self.here();
            let text = doc.blocks.get(block).map(|b| b.text()).unwrap_or_default();
            let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut label: String = words.chars().take(80).collect();
            if words.chars().count() > 80 {
                label.push('…');
            }
            let mut bookmark = Bookmark {
                id: 0,
                chapter,
                block,
                line,
                label,
                percent: f64::from(self.progress()),
            };
            let added = if book_id == 0 {
                // Not in the library: kept while the window is open, under ids of its own.
                Ok(self
                    .bookmarks
                    .iter()
                    .map(|b| b.id)
                    .min()
                    .unwrap_or(0)
                    .min(0)
                    - 1)
            } else {
                db.write(|tx| position::add_bookmark(tx, book_id, &bookmark))
            };
            match added {
                Ok(id) => {
                    bookmark.id = id;
                    self.bookmarks.push(bookmark);
                    self.bookmarks.sort_by_key(|b| (b.chapter, b.block, b.line));
                }
                Err(error) => log::warn!("viewer: cannot add a bookmark: {error:#}"),
            }
        }
        cx.notify();
    }

    fn remove_bookmark(&mut self, id: i64, cx: &mut Context<Self>) {
        self.bookmarks.retain(|b| b.id != id);
        let db = cx.global::<AppData>().db.clone();
        if id > 0
            && let Err(error) = db.write(|tx| position::delete_bookmark(tx, id))
        {
            log::warn!("viewer: cannot remove a bookmark: {error:#}");
        }
        cx.notify();
    }

    /// The title of the table of contents entry a place belongs to.
    pub(super) fn chapter_title(&self, chapter: usize) -> Option<String> {
        self.toc
            .iter()
            .rfind(|entry| entry.chapter <= chapter)
            .map(|entry| entry.title.clone())
    }

    pub(super) fn side_panel(
        &self,
        side: Side,
        ui: &PageColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let body = match side {
            Side::Toc => self.toc_list(ui, cx).into_any_element(),
            Side::Bookmarks => self.bookmark_list(ui, cx).into_any_element(),
            Side::Search => self.search_list(ui, cx).into_any_element(),
            Side::Annotations => self.annotation_list(ui, cx),
        };
        // Icons with a tooltip: four labels do not fit the panel in every language.
        let tab = |id: &'static str, which: Side, icon: IconName, label: &'static str| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(icon))
                .tooltip(tr(label))
                .selected(side == which)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.side = Some(which);
                    cx.notify();
                }))
        };
        v_flex()
            .w(px(WIDTH))
            .h_full()
            .flex_none()
            .border_r_1()
            .border_color(ui.border)
            .bg(theme.sidebar)
            .text_sm()
            .child(
                h_flex()
                    .flex_none()
                    .gap_0p5()
                    .px_1()
                    .py_2()
                    .border_b_1()
                    .border_color(ui.border)
                    .child(tab("tab-toc", Side::Toc, IconName::List, "viewer.toc"))
                    .child(tab(
                        "tab-bookmarks",
                        Side::Bookmarks,
                        IconName::Bookmark,
                        "viewer.bookmarks",
                    ))
                    .child(tab(
                        "tab-search",
                        Side::Search,
                        IconName::Search,
                        "viewer.search",
                    ))
                    .child(tab(
                        "tab-annotations",
                        Side::Annotations,
                        IconName::Highlighter,
                        "viewer.annotations",
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl_1()
                            .truncate()
                            .text_color(ui.muted)
                            .child(tr(match side {
                                Side::Toc => "viewer.toc",
                                Side::Bookmarks => "viewer.bookmarks",
                                Side::Search => "viewer.search",
                                Side::Annotations => "viewer.annotations",
                            })),
                    ),
            )
            .child(div().flex_1().min_h_0().child(body))
    }

    /// A row of a list in the panel.
    /// `said`: what screen readers say of it.
    pub(super) fn row(
        &self,
        id: ElementId,
        active: bool,
        said: impl Into<SharedString>,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(said)
            .aria_selected(active)
            .mx_2()
            .px_2()
            .py_1()
            .rounded(px(6.))
            .cursor_pointer()
            .line_height(px(20.))
            .when(active, |d| {
                d.bg(theme.sidebar_accent).font_weight(FontWeight::SEMIBOLD)
            })
            .hover(|d| d.bg(theme.sidebar_accent))
    }

    fn toc_list(&self, ui: &PageColors, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.current_toc_entry();
        v_flex()
            .id("toc-list")
            .size_full()
            .py_2()
            .overflow_y_scrollbar()
            .children(self.toc.iter().enumerate().map(|(index, entry)| {
                self.row(
                    ("toc-entry", index).into(),
                    current == Some(index),
                    entry.title.clone(),
                    cx,
                )
                .pl(px(8. + 16. * entry.level as f32))
                .child(entry.title.clone())
                .on_click(cx.listener(move |this, _, _, cx| this.open_toc_entry(index, cx)))
            }))
            .when(self.toc.is_empty(), |d| {
                d.child(empty(tr("viewer.tocEmpty"), ui))
            })
    }

    fn bookmark_list(&self, ui: &PageColors, cx: &mut Context<Self>) -> impl IntoElement {
        let here = self.bookmark_here();
        v_flex()
            .id("bookmarks")
            .size_full()
            .py_2()
            .overflow_y_scrollbar()
            .children(self.bookmarks.iter().enumerate().map(|(index, bookmark)| {
                let (id, chapter, at) = (
                    bookmark.id,
                    bookmark.chapter,
                    (bookmark.block, bookmark.line),
                );
                let place = format!(
                    "{} · {} %",
                    self.chapter_title(chapter).unwrap_or_default(),
                    (bookmark.percent * 100.).round() as u32
                );
                let said = format!("{}, {place}", bookmark.label);
                self.row(("bookmark", index).into(), here == Some(index), said, cx)
                    .child(
                        h_flex()
                            .items_start()
                            .gap_1()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(ui.muted)
                                            .truncate()
                                            .child(place),
                                    )
                                    .child(div().line_clamp(2).child(bookmark.label.clone())),
                            )
                            .child(
                                Button::new(("remove-bookmark", index))
                                    .ghost()
                                    .xsmall()
                                    .icon(Icon::new(gpui_kit::assets::IconName::X))
                                    .tooltip(tr("viewer.removeBookmark"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.remove_bookmark(id, cx)
                                    })),
                            ),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.jump(chapter, Landing::At(at), cx)),
                    )
            }))
            .when(self.bookmarks.is_empty(), |d| {
                d.child(empty(tr("viewer.noBookmarks"), ui))
            })
    }

    fn search_list(&self, ui: &PageColors, cx: &mut Context<Self>) -> impl IntoElement {
        let status = if self.searching {
            Some(tr("viewer.searching"))
        } else {
            self.searched.as_ref().map(|_| match self.hits.len() {
                0 => tr("viewer.noHits"),
                n if n >= MAX_HITS => tr_args("viewer.manyHits", &[("n", &n.to_string())]),
                n => tr_args("viewer.hits", &[("n", &n.to_string())]),
            })
        };
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .child(Input::new(&self.query).small().cleanable(true)),
            )
            .children(status.map(|s| {
                let s = Text::new("search-status".into(), s);
                div().px_4().pb_1().text_xs().text_color(ui.muted).child(s)
            }))
            .child(
                v_flex()
                    .id("hits")
                    .flex_1()
                    .min_h_0()
                    .pb_2()
                    .overflow_y_scrollbar()
                    .children(self.hits.iter().enumerate().map(|(index, hit)| {
                        let active = self.highlight.as_ref().is_some_and(|(c, b, r)| {
                            (*c, *b, r.start) == (hit.chapter, hit.block, hit.start)
                        });
                        let place = self.chapter_title(hit.chapter).unwrap_or_default();
                        let said = format!("{}{}{}, {place}", hit.before, hit.matched, hit.after);
                        self.row(("hit", index).into(), active, said, cx)
                            .font_weight(FontWeight::NORMAL)
                            .child(div().text_xs().text_color(ui.muted).truncate().child(place))
                            .child(hit_text(hit, theme.warning.opacity(0.35)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_hit(index, window, cx)
                            }))
                    })),
            )
    }
}

/// The context of a hit with the match highlighted.
fn hit_text(hit: &Hit, mark: Hsla) -> impl IntoElement {
    let text = format!("{}{}{}", hit.before, hit.matched, hit.after);
    let start = hit.before.len();
    let end = start + hit.matched.len();
    div()
        .line_clamp(3)
        .child(StyledText::new(text).with_highlights(vec![(
            start..end,
            HighlightStyle {
                background_color: Some(mark),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..HighlightStyle::default()
            },
        )]))
}

pub(super) fn empty(text: SharedString, ui: &PageColors) -> impl IntoElement {
    div()
        .px_4()
        .py_2()
        .text_color(ui.muted)
        .child(Text::new("empty".into(), text))
}
