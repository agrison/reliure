//! Passages found in the text of books, shown under the grid while searching: the first ones
//! by book, then every occurrence page by page.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::content::{self, Context as ExcerptContext, Hit};

use super::Shell;
use crate::app_state;
use crate::i18n::{plural, tr, tr_args};

/// Occurrences on a page of the full list.
const PER_PAGE: usize = 12;
#[derive(Default)]
pub struct ContentResults {
    /// The first passages of the books found, grouped by book.
    pub excerpts: Rc<Vec<Hit>>,
    /// The page of the full list, when it is open.
    all: Option<AllHits>,
    loading: Option<Task<()>>,
}

struct AllHits {
    page: usize,
    total: usize,
    hits: Rc<Vec<Hit>>,
}

impl ContentResults {
    pub fn clear(&mut self) {
        *self = ContentResults::default();
    }

    pub fn showing_occurrences(&self) -> bool {
        self.all.is_some()
    }
}

pub fn search_context(cx: &App) -> Option<ExcerptContext> {
    let settings = app_state::settings(cx);
    settings
        .content_search_enabled
        .then(|| ExcerptContext::from_code(&settings.content_search_context))
}

impl Shell {
    /// The panel under the grid, when the search found passages.
    pub(super) fn content_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let (title, rows, footer) = if let Some(all) = &self.content.all {
            let pages = all.total.div_ceil(PER_PAGE).max(1);
            (
                tr_args(
                    "content.occurrences.count",
                    &[("count", &all.total.to_string()), ("s", plural(all.total))],
                ),
                all.hits.clone(),
                Some((all.page, pages)),
            )
        } else if !self.content.excerpts.is_empty() {
            (
                tr("content.results.title"),
                self.content.excerpts.clone(),
                None,
            )
        } else {
            return None;
        };
        let list = v_flex().children(rows.iter().enumerate().map(|(i, hit)| {
            let first = i == 0 || rows[i - 1].book_id != hit.book_id;
            let last = rows
                .get(i + 1)
                .is_none_or(|next| next.book_id != hit.book_id);
            self.hit_row(hit, first, last, i, cx)
        }));
        Some(
            v_flex()
                .flex_1()
                .min_h_0()
                .border_t_1()
                .border_color(theme.border)
                .child(self.content_header(title, footer, cx))
                .child(
                    div()
                        .id(("content-hits", footer.map_or(0, |(page, _)| page)))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(list),
                )
                .into_any_element(),
        )
    }

    fn content_header(
        &self,
        title: SharedString,
        pages: Option<(usize, usize)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let bar = h_flex()
            .flex_none()
            .h(px(36.))
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().flex_1());
        match pages {
            None => bar.child(
                Button::new("all-hits")
                    .ghost()
                    .small()
                    .label(tr("content.occurrences.title"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show_occurrences(1, window, cx)),
                    ),
            ),
            Some((page, count)) => {
                let go = |id: &'static str,
                          key: &str,
                          target: usize,
                          off: bool,
                          cx: &mut Context<Self>| {
                    Button::new(id)
                        .ghost()
                        .small()
                        .disabled(off)
                        .label(tr(key))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.show_occurrences(target, window, cx)
                        }))
                };
                bar.child(go("first", "content.occurrences.first", 1, page == 1, cx))
                    .child(go(
                        "prev",
                        "content.occurrences.previous",
                        page.saturating_sub(1),
                        page == 1,
                        cx,
                    ))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(format!("{page} / {count}")),
                    )
                    .child(go(
                        "next",
                        "content.occurrences.next",
                        page + 1,
                        page >= count,
                        cx,
                    ))
                    .child(go(
                        "last",
                        "content.occurrences.last",
                        count,
                        page >= count,
                        cx,
                    ))
                    .child(
                        Button::new("close-hits")
                            .ghost()
                            .small()
                            .label(tr("common.close"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.content.all = None;
                                this.content.loading = None;
                                cx.notify();
                            })),
                    )
            }
        }
    }

    /// One passage: the book (when it starts a group), the page, and the text with the words
    /// found in bold.
    fn hit_row(
        &self,
        hit: &Hit,
        first: bool,
        last: bool,
        row_index: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let id = hit.book_id;
        let style = HighlightStyle {
            color: Some(theme.primary),
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        let highlights: Vec<_> = hit
            .excerpt
            .highlights
            .iter()
            .map(|r| (r.clone(), style))
            .collect();
        let mut series = hit.series.clone();
        if !series.is_empty() && hit.series_index > 0. {
            series = format!(
                "{series}, {}",
                tr_args(
                    "content.results.volume",
                    &[("index", &hit.series_index.to_string())]
                )
            );
        }
        v_flex()
            .px_4()
            .py_1()
            .gap_1()
            .when(first, |row| {
                row.pt_2().child(
                    h_flex()
                        .gap_2()
                        .items_baseline()
                        .child(
                            div()
                                .id(("hit-book", row_index))
                                .cursor_pointer()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(hit.title.clone())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_book(id, window, cx)
                                })),
                        )
                        .child(div().text_xs().text_color(theme.muted_foreground).child(
                            if series.is_empty() {
                                hit.authors.clone()
                            } else {
                                format!("{} · {series}", hit.authors)
                            },
                        )),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .flex_none()
                            .w(px(40.))
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tr_args("content.page", &[("page", &hit.page.to_string())])),
                    )
                    .child(
                        div()
                            .id(("hit-text", row_index))
                            .flex_1()
                            .text_sm()
                            .child(
                                StyledText::new(hit.excerpt.text.clone())
                                    .with_highlights(highlights),
                            )
                            // An EPUB opens in the viewer at this passage.
                            .when_some(passage(hit, cx), |text, (word, excerpt)| {
                                text.cursor_pointer()
                                    .hover(|d| d.text_color(theme.foreground))
                                    .on_click(move |_, _, cx| {
                                        crate::viewer::open_at_passage(
                                            id,
                                            word.clone(),
                                            excerpt.clone(),
                                            cx,
                                        )
                                    })
                            }),
                    ),
            )
            .when(last && hit.more > 0, |row| {
                row.child(
                    div()
                        .id(("more-hits", row_index))
                        .pl(px(48.))
                        .text_xs()
                        .text_color(theme.primary)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_occurrences(1, window, cx);
                        }))
                        .child(tr_args(
                            "content.results.more",
                            &[("count", &hit.more.to_string()), ("s", plural(hit.more))],
                        )),
                )
            })
    }

    /// Opens (or turns) the page of the full list.
    fn show_occurrences(&mut self, page: usize, _window: &mut Window, cx: &mut Context<Self>) {
        let Route::Books(filter) = self.route else {
            return;
        };
        let (text, scope, db) = (self.query.clone(), filter.scope(), app_state::db(cx));
        let Some(context) = self.content_context else {
            return;
        };
        let seq = self.search_seq;
        self.content.loading = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    db.read(|conn| {
                        content::occurrences(conn, &text, scope, page, PER_PAGE, context)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.search_seq != seq {
                    return;
                }
                match found {
                    Ok(result) => {
                        this.content.all = Some(AllHits {
                            page: result.page,
                            total: result.total,
                            hits: Rc::new(result.hits),
                        });
                        cx.notify();
                    }
                    Err(error) => app_state::notify(cx, format!("{error:#}"), true),
                }
            })
            .ok();
        }));
    }
}

use super::Route;

/// The word to search and the excerpt, when the book of a hit can be read in the viewer.
fn passage(hit: &Hit, cx: &App) -> Option<(String, String)> {
    let library = app_state::library(cx);
    crate::viewer::epub_file(library.book(hit.book_id)?)?;
    let range = hit.excerpt.highlights.first()?;
    let word = hit.excerpt.text.get(range.clone())?.to_string();
    Some((word, hit.excerpt.text.clone()))
}
