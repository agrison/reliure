//! Drawing of the table. Nothing is computed here but what the visible lines need.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::{FluentBuilder as _, StatefulInteractiveElement as _};
use gpui_kit::*;

use super::QuickEditPage;
use super::cells::{self, COLS, Col, Move};
use crate::i18n::{plural, tr, tr_args};
use crate::{QuickCancel, QuickNext, QuickPrevious, QuickSave};

const ROW_HEIGHT: f32 = 32.;

impl Render for QuickEditPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut rows = uniform_list(
            "quick-rows",
            self.visible.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.map(|line| this.line(line, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1();
        rows.style().restrict_scroll_to_axis = Some(true);
        let table = v_flex()
            .w(px(cells::row_width()))
            .h_full()
            .child(self.header(cx))
            .child(rows);
        v_flex()
            .id("quick-edit")
            .role(Role::Table)
            .size_full()
            .track_focus(&self.focus)
            .key_context("QuickEdit")
            .on_action(
                cx.listener(|this, _: &QuickNext, window, cx| this.go(Move::Next, window, cx)),
            )
            .on_action(cx.listener(|this, _: &QuickPrevious, window, cx| {
                this.go(Move::Previous, window, cx)
            }))
            .on_action(cx.listener(|this, _: &QuickCancel, window, cx| this.on_cancel(window, cx)))
            .on_action(cx.listener(|this, _: &QuickSave, window, cx| this.save(window, cx)))
            .on_key_down(cx.listener(|this, event, window, cx| this.on_key(event, window, cx)))
            .child(self.toolbar(cx))
            .child(
                div()
                    .id("quick-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_x_scroll()
                    // A gesture scrolls one axis only, not both at once.
                    .restrict_scroll_to_axis()
                    .child(table),
            )
            .child(self.status(cx))
            .bg(theme.background)
    }
}

impl QuickEditPage {
    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let dirty = self.edits.len();
        let count = self.visible.len().to_string();
        let changed = dirty.to_string();
        h_flex()
            .flex_none()
            .h(px(48.))
            .px_4()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(div().w(px(260.)).child(Input::new(&self.filter).small()))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr_args(
                        "quick.rows",
                        &[("count", &count), ("s", plural(self.visible.len()))],
                    )),
            )
            .when(dirty > 0, |bar| {
                bar.child(div().text_sm().text_color(theme.primary).child(tr_args(
                    "quick.dirty",
                    &[("count", &changed), ("s", plural(dirty))],
                )))
            })
            .child(div().flex_1())
            .when(self.confirm_reload, |bar| {
                bar.child(div().text_sm().child(tr("detail.discardAsk")))
                    .child(
                        Button::new("keep")
                            .small()
                            .label(tr("detail.keepEditing"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_reload = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("discard")
                            .small()
                            .danger()
                            .label(tr("detail.discard"))
                            .on_click(cx.listener(|this, _, window, cx| this.reload(window, cx))),
                    )
            })
            .when(!self.confirm_reload, |bar| {
                bar.child(
                    Button::new("reload")
                        .small()
                        .label(tr("quick.reload"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.edits.is_empty() {
                                this.reload(window, cx);
                            } else {
                                this.confirm_reload = true;
                                cx.notify();
                            }
                        })),
                )
            })
            .child(
                Button::new("save")
                    .small()
                    .primary()
                    .label(if self.saving {
                        tr("quick.saving")
                    } else {
                        tr("quick.save")
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        h_flex()
            .flex_none()
            .h(px(ROW_HEIGHT))
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .children(COLS.iter().map(|col| {
                div()
                    .w(px(col.width()))
                    .flex_none()
                    .px_2()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(tr(col.label_key()))
                    .flex()
                    .items_center()
            }))
    }

    fn line(&self, line: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let index = self.visible[line];
        let row = self.row(index);
        let loaded = &self.rows[index];
        let failed = self.errors.contains_key(&row.id);
        h_flex()
            .id(("quick-line", line))
            .h(px(ROW_HEIGHT))
            .border_b_1()
            .border_color(theme.border.opacity(0.5))
            .when(failed, |line| line.bg(theme.danger.opacity(0.12)))
            .children(COLS.iter().enumerate().map(|(c, &col)| {
                let selected = self.cursor == (line, c);
                let text = cells::text(row, col);
                let changed = cells::text(loaded, col) != text;
                let invalid = cells::error(row, col).is_some();
                let cell = div()
                    .id(("quick-cell", line * COLS.len() + c))
                    .w(px(col.width()))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .px_2()
                    .overflow_hidden()
                    .text_sm()
                    .when(changed, |cell| cell.bg(theme.primary.opacity(0.14)))
                    .when(invalid, |cell| cell.text_color(theme.danger))
                    .when(col == Col::Id, |cell| {
                        cell.text_color(theme.muted_foreground)
                    })
                    .when(selected, |cell| cell.border_1().border_color(theme.primary))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.select((line, c), event.click_count() >= 2, window, cx)
                    }));
                if selected && self.editing {
                    cell.p_0().child(Input::new(&self.input).small().w_full())
                } else {
                    cell.child(div().truncate().child(text))
                }
            }))
    }

    /// The message of the row under the cursor, if it was not saved or has an invalid cell.
    fn status(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let message = self.cursor_row().and_then(|index| {
            let row = self.row(index);
            self.errors.get(&row.id).cloned().or_else(|| {
                COLS.iter()
                    .find_map(|&col| cells::error(row, col))
                    .map(|key| tr(key).to_string())
            })
        });
        h_flex()
            .flex_none()
            .h(px(28.))
            .px_4()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.danger)
            .children(message)
    }
}
