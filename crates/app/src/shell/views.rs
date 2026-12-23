//! The book grid, the book list and the group tiles: the three virtual lists of the main
//! page. Each row is built from the view models `Shell::rebuild` prepared.

use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::reader_ui::ReaderFilter;
use super::{GroupRow, Shell, ViewMode};
use crate::cards::{self, CELL_MIN_WIDTH, CardView, GAP};
use crate::i18n::{tr, tr_args};
use reliure_core::shelves::DevicePresence;

/// Padding of the page around the grid.
const PAGE_PADDING: f32 = 24.;
const BOTTOM_MARGIN: f32 = 20.;
/// Under the cover: title, authors and the space between them.
const CAPTION_HEIGHT: f32 = 48.;
const LIST_ROW_HEIGHT: f32 = 68.;
const TILE_MIN_WIDTH: f32 = 220.;
const TILE_HEIGHT: f32 = 90.;
const SIDEBAR_WIDTH: f32 = super::SIDEBAR_WIDTH;

/// The grid geometry for a window width.
struct GridLayout {
    columns: usize,
    cell_width: f32,
    row_height: f32,
}

fn layout(window: &Window, min_width: f32, cell_height: impl Fn(f32) -> f32) -> GridLayout {
    let available = f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - 2. * PAGE_PADDING;
    let columns = cards::columns_for(available, min_width);
    let cell_width = cards::cell_width(available, columns);
    GridLayout {
        columns,
        cell_width,
        row_height: cell_height(cell_width) + GAP,
    }
}

/// Space under the last row of a grid: its captions are taller than the rows' fixed height, so
/// without it the end of the list is flush with the bottom of the window and cut.
fn with_bottom_margin(list: AnyElement) -> AnyElement {
    v_flex()
        .flex_1()
        .min_h_0()
        .pb(px(BOTTOM_MARGIN))
        .child(list)
        .into_any_element()
}

impl Shell {
    pub(super) fn books_page(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.cards.is_empty() {
            return self.empty_books_message(cx);
        }
        match self.view_mode {
            ViewMode::Grid => with_bottom_margin(self.grid(window, cx)),
            ViewMode::List => self.list(cx),
        }
    }

    fn empty_books_message(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.reader_filter != ReaderFilter::All {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .child(tr("view.filterEmpty"))
                .child(
                    Button::new("reset-reader-filter")
                        .small()
                        .ghost()
                        .label(tr("view.filter.all"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_reader_filter(ReaderFilter::All, cx)
                        })),
                )
                .into_any_element();
        }
        let query = self.query.trim();
        if !query.is_empty() {
            return super::message(tr_args("view.noResult", &[("query", query)]), cx);
        }
        if crate::app_state::library(cx).books.is_empty() {
            return super::empty_library(cx);
        }
        super::message(tr("view.noBookHere"), cx)
    }

    // ----- Grid -----

    fn grid(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let GridLayout {
            columns,
            cell_width,
            row_height,
        } = layout(window, CELL_MIN_WIDTH, |width| width * 1.5 + CAPTION_HEIGHT);
        self.keep_first_row_visible(columns, row_height);
        let rows = self.cards.len().div_ceil(columns);
        uniform_list(
            "books-grid",
            rows,
            cx.processor(move |this, range: Range<usize>, _window, cx| {
                range
                    .map(|row| {
                        let books = cards::row_range(row, columns, this.cards.len());
                        h_flex()
                            .h(px(row_height))
                            .px(px(PAGE_PADDING))
                            .pt(px(GAP))
                            .gap(px(GAP))
                            .items_start()
                            .children(books.map(|index| this.grid_cell(index, cell_width, cx)))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.list_scroll)
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    /// When the window is resized the number of columns changes: stay on the book that was at
    /// the top of the screen instead of jumping elsewhere.
    fn keep_first_row_visible(&mut self, columns: usize, row_height: f32) {
        let offset = -f32::from(self.list_scroll.0.borrow().base_handle.offset().y);
        if let Some((old_columns, old_row_height)) = self.grid_shape.replace((columns, row_height))
            && old_columns != columns
        {
            let first_book = (offset / old_row_height).floor().max(0.) as usize * old_columns;
            self.list_scroll
                .scroll_to_item(first_book / columns, ScrollStrategy::Top);
        }
    }

    fn grid_cell(&self, index: usize, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let card = &self.cards[index];
        let id = card.id;
        let selected = self.selection.contains(&id);
        let theme = cx.theme().clone();
        let accent = theme.primary;
        v_flex()
            .id(("cell", index))
            .w(px(width))
            .flex_none()
            .gap_2()
            .p(px(3.))
            .rounded(px(10.))
            .when(selected, |cell| {
                cell.bg(accent.opacity(0.16))
                    .border_1()
                    .border_color(accent.opacity(0.45))
            })
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, event, window, cx| this.click_book(id, event, window, cx)),
            )
            .child(self.cover(card, width, selected, cx))
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(card.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(card.authors.clone()),
                    ),
            )
            .into_any_element()
    }

    /// The cover with its badges: selection circle, rating, notes and reading progress.
    fn cover(&self, card: &CardView, width: f32, selected: bool, cx: &mut Context<Self>) -> Div {
        let id = card.id;
        let presence = crate::reader::state(cx).presence.status(id);
        let theme = cx.theme().clone();
        let pill = |text: SharedString| {
            div()
                .px(px(7.))
                .py(px(2.))
                .rounded_full()
                .bg(hsla(0., 0., 0., 0.62))
                .text_xs()
                .text_color(hsla(0., 0., 1., 0.9))
                .child(text)
        };
        div()
            .relative()
            .w(px(width))
            .h(px(width * 1.5))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(theme.secondary)
            .child(self.cover_image(card, true))
            .child(
                div()
                    .id(("select", id as usize))
                    .absolute()
                    .top(px(7.))
                    .left(px(7.))
                    .child(self.select_circle(id, selected, cx)),
            )
            .when(card.rating > 0, |cover| {
                cover.child(
                    div().absolute().top(px(7.)).right(px(7.)).child(
                        pill(format!("★ {}", card.rating).into())
                            .text_color(hsla(0.12, 0.95, 0.62, 1.)),
                    ),
                )
            })
            .when(card.annotations > 0, |cover| {
                cover.child(
                    div()
                        .absolute()
                        .bottom(px(11.))
                        .left(px(7.))
                        .child(pill(format!("✎ {}", card.annotations).into())),
                )
            })
            .when(card.progress > 0., |cover| {
                let color = if card.complete {
                    theme.success
                } else {
                    theme.primary
                };
                cover.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(5.))
                        .bg(hsla(0., 0., 0., 0.4))
                        .child(div().h_full().w(relative(card.progress)).bg(color)),
                )
            })
            .when(presence != DevicePresence::Unknown, |cover| {
                let present = presence == DevicePresence::Present;
                let label = tr(if present {
                    "book.onReader"
                } else {
                    "book.absent"
                });
                cover.child(div().absolute().bottom(px(11.)).right(px(7.)).child(
                    pill(label).when(present, |pill| {
                        pill.bg(theme.success).text_color(theme.background)
                    }),
                ))
            })
    }

    /// The cover file, or initials on a gradient when there is none or it cannot be read.
    fn cover_image(&self, card: &CardView, large: bool) -> AnyElement {
        crate::cover_cache::cover_element(
            &self.covers,
            card.cover.as_ref(),
            card.tint,
            card.initials.clone(),
            large,
        )
    }

    fn select_circle(&self, id: i64, selected: bool, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        div()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .text_sm()
            .cursor_pointer()
            .when(selected, |c| {
                c.bg(theme.primary)
                    .border_color(theme.primary)
                    .text_color(theme.primary_foreground)
            })
            .when(!selected, |c| {
                c.bg(hsla(0., 0., 0., 0.45))
                    .border_color(hsla(0., 0., 1., 0.7))
            })
            .child(if selected { "✓" } else { "" })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.toggle_select(id, cx)),
            )
    }

    // ----- List -----

    fn list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        uniform_list(
            "books-list",
            self.cards.len(),
            cx.processor(|this, range: Range<usize>, _window, cx| {
                range
                    .map(|index| this.list_row(index, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.list_scroll)
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    fn list_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let card = &self.cards[index];
        let id = card.id;
        let present = crate::reader::state(cx).presence.status(id) == DevicePresence::Present;
        let selected = self.selection.contains(&id);
        let theme = cx.theme().clone();
        let (muted, accent) = (theme.muted_foreground, theme.primary);
        let column = |width: f32, text: SharedString| {
            div()
                .w(px(width))
                .flex_none()
                .truncate()
                .text_sm()
                .text_color(muted)
                .child(text)
        };
        h_flex()
            .id(("row", index))
            .w_full()
            .h(px(LIST_ROW_HEIGHT))
            .px_4()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(theme.border.opacity(0.5))
            .when(selected, |row| row.bg(accent.opacity(0.12)))
            .when(!selected, |row| {
                row.hover(|style| style.bg(theme.list_hover))
            })
            .cursor_pointer()
            .on_click(
                cx.listener(move |this, event, window, cx| this.click_book(id, event, window, cx)),
            )
            .child(self.select_circle(id, selected, cx).flex_none())
            .child(
                div()
                    .w(px(40.))
                    .h(px(58.))
                    .flex_none()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(theme.secondary)
                    .child(self.cover_image(card, false)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(card.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(muted)
                            .child(card.authors.clone()),
                    )
                    .when(present, |row| {
                        row.child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(theme.success)
                                .child(tr("book.onReaderChip")),
                        )
                    }),
            )
            .child(column(180., card.series.clone()))
            .child(column(
                52.,
                if card.rating > 0 {
                    format!("★ {}", card.rating).into()
                } else {
                    SharedString::default()
                },
            ))
            .child(column(56., card.read_label.clone()))
            .child(column(80., card.formats.clone().to_uppercase().into()))
            .into_any_element()
    }

    // ----- Groups -----

    pub(super) fn groups_page(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let super::Route::Groups(kind) = self.route else {
            return div().into_any_element();
        };
        if self.groups.is_empty() {
            let query = self.query.trim();
            return if query.is_empty() {
                super::message(tr("view.noGroup"), cx)
            } else {
                super::message(tr_args("view.noGroupQuery", &[("query", query)]), cx)
            };
        }
        let GridLayout {
            columns,
            cell_width,
            row_height,
        } = layout(window, TILE_MIN_WIDTH, |_| TILE_HEIGHT);
        self.keep_first_row_visible(columns, row_height);
        let rows = self.groups.len().div_ceil(columns);
        with_bottom_margin(
            uniform_list(
                "groups",
                rows,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    range
                        .map(|row| {
                            let tiles = cards::row_range(row, columns, this.groups.len());
                            h_flex()
                                .h(px(row_height))
                                .px(px(PAGE_PADDING))
                                .pt(px(GAP))
                                .gap(px(GAP))
                                .children(
                                    tiles.map(|index| this.group_tile(index, kind, cell_width, cx)),
                                )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.list_scroll)
            .flex_1()
            .min_h_0()
            .into_any_element(),
        )
    }

    fn group_tile(
        &self,
        index: usize,
        kind: super::GroupKind,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let GroupRow {
            id,
            name,
            initials,
            tint,
            count,
            kind_label,
        } = &self.groups[index];
        let (id, theme) = (*id, cx.theme().clone());
        h_flex()
            .id(("tile", index))
            .w(px(width))
            .h(px(TILE_HEIGHT - GAP))
            .flex_none()
            .px_4()
            .py_2()
            .gap_3()
            .items_center()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.5))
            .hover(|style| style.bg(theme.list_hover))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.go(super::Route::Books(kind.filter(id)), Some(kind), window, cx)
            }))
            .child(
                div()
                    .size(px(44.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(linear_gradient(
                        145.,
                        linear_color_stop(tint.0, 0.),
                        linear_color_stop(tint.1, 1.),
                    ))
                    .text_color(hsla(0., 0., 1., 0.9))
                    .font_weight(FontWeight::BOLD)
                    .child(initials.clone()),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(kind_label.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(count.clone()),
                    ),
            )
            .into_any_element()
    }
}
