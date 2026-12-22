//! The bar shown while books are selected (assign a series to all of them), and the question
//! asked when leaving the table editor with unsaved changes.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::*;
use reliure_core::catalog::{self, parse_series_index};

use super::Shell;
use crate::app_state;
use crate::i18n::{plural, tr, tr_args};
use crate::nav::{GroupKind, Route};

/// The fields of the batch bar.
pub struct BatchInputs {
    series: Entity<InputState>,
    start: Entity<InputState>,
}

impl BatchInputs {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        BatchInputs {
            series: cx.new(|cx| InputState::new(window, cx).placeholder(tr("view.series"))),
            start: cx.new(|cx| InputState::new(window, cx).placeholder(tr("view.seriesStart"))),
        }
    }
}

impl Shell {
    pub(super) fn batch_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.selection.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let count = self.selection.len();
        Some(
            h_flex()
                .flex_none()
                .min_h(px(44.))
                .py_1()
                .flex_wrap()
                .px_4()
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.primary.opacity(0.08))
                .child(div().text_sm().text_color(theme.primary).child(tr_args(
                    "view.selected",
                    &[("count", &count.to_string()), ("s", plural(count))],
                )))
                .child(
                    div()
                        .w(px(200.))
                        .child(Input::new(&self.batch.series).small()),
                )
                .child(
                    div()
                        .w(px(110.))
                        .child(Input::new(&self.batch.start).small()),
                )
                .child(
                    Button::new("batch-assign")
                        .small()
                        .primary()
                        .label(tr("view.assign"))
                        .on_click(cx.listener(|this, _, window, cx| this.apply_batch(window, cx))),
                )
                .children(self.send_button(cx))
                .child(
                    Button::new("batch-cancel")
                        .small()
                        .ghost()
                        .label(tr("common.cancel"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.selection.clear();
                            cx.notify();
                        })),
                ),
        )
    }

    /// The selected books in the order they are shown, not the order they were clicked: the
    /// series numbers follow it.
    pub(super) fn selected_in_order(&self) -> Vec<i64> {
        self.cards
            .iter()
            .map(|card| card.id)
            .filter(|id| self.selection.contains(id))
            .collect()
    }

    fn apply_batch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.selected_in_order();
        let series = self.batch.series.read(cx).value().trim().to_string();
        let start_text = self.batch.start.read(cx).value().trim().to_string();
        let start = if start_text.is_empty() {
            None
        } else {
            match parse_series_index(&start_text) {
                Ok(start) => Some(start),
                Err(error) => {
                    app_state::notify(cx, format!("{error:#}"), true);
                    app_state::reload(cx);
                    return;
                }
            }
        };
        let count = ids.len();
        let catalog = app_state::catalog(cx);
        let running = cx
            .background_executor()
            .spawn(async move { catalog::batch_set_series(&catalog, &ids, &series, start) });
        cx.spawn_in(window, async move |this, cx| {
            let result = running.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => {
                        let text = tr_args(
                            "toast.batchUpdated",
                            &[("count", &count.to_string()), ("s", plural(count))],
                        );
                        app_state::notify(cx, text.to_string(), false);
                        this.selection.clear();
                        for input in [&this.batch.series, &this.batch.start] {
                            input.update(cx, |input, cx| input.set_value("", window, cx));
                        }
                    }
                    Err(error) => {
                        let text =
                            tr_args("toast.batchFailed", &[("error", &format!("{error:#}"))]);
                        app_state::notify(cx, text.to_string(), true);
                    }
                }
                app_state::reload(cx);
            })
            .ok();
        })
        .detach();
    }

    // ----- Leaving the table editor -----

    /// Unsaved rows in the table editor, 0 when it is not open.
    fn unsaved_rows(&self, cx: &App) -> usize {
        self.quick.as_ref().map_or(0, |page| page.read(cx).dirty())
    }

    /// Goes to a page, after asking when the table editor holds changes.
    pub(super) fn go(
        &mut self,
        route: Route,
        back: Option<GroupKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route == Route::QuickEdit && route != Route::QuickEdit && self.unsaved_rows(cx) > 0
        {
            self.leaving = Some((route, back));
            cx.notify();
            return;
        }
        self.go_now(route, back, window, cx);
    }

    pub(super) fn leave_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.leaving?;
        let theme = cx.theme().clone();
        Some(
            h_flex()
                .flex_none()
                .gap_2()
                .items_center()
                .px_4()
                .py_2()
                .border_b_1()
                .border_color(theme.warning)
                .child(div().flex_1().text_sm().child(tr("detail.discardAsk")))
                .child(
                    Button::new("leave-keep")
                        .small()
                        .label(tr("detail.keepEditing"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.leaving = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("leave-discard")
                        .small()
                        .danger()
                        .label(tr("detail.discard"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some((route, back)) = this.leaving.take() {
                                this.go_now(route, back, window, cx);
                            }
                        })),
                ),
        )
    }
}
