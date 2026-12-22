use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::select::Select;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{RuleEditor, ShelfPage, blank_rule, choices, count_label};
use crate::app_state;
use crate::i18n::tr;

impl Render for ShelfPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("shelf-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .items_start()
                    .gap_4()
                    .p_4()
                    .child(self.list(cx))
                    .child(self.editor(cx)),
            )
    }
}

impl ShelfPage {
    fn list(&self, cx: &mut Context<Self>) -> Div {
        let library = app_state::library(cx);
        let theme = cx.theme().clone();
        panel(cx)
            .w(px(224.))
            .flex_none()
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(heading(tr("nav.shelves")))
                    .child(
                        Button::new("new-shelf")
                            .small()
                            .disabled(self.saving)
                            .label(tr("shelves.newShort"))
                            .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
                    ),
            )
            .when(library.shelves.is_empty(), |list| {
                list.child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(tr("shelves.empty")),
                )
            })
            .children(library.shelves.iter().map(|shelf| {
                let id = shelf.id;
                let name: SharedString = shelf.name.clone().into();
                let count = count_label(library.by_shelf(id).len());
                v_flex()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(if id == self.id {
                        theme.primary
                    } else {
                        theme.border
                    })
                    .child(
                        v_flex()
                            .id(("open-shelf", id as usize))
                            .px_1()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.list_hover))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(count),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                (this.open_shelf)(id, window, cx)
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new(("edit-shelf", id as usize))
                                    .small()
                                    .ghost()
                                    .label(tr("common.edit"))
                                    .disabled(self.saving)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let library = app_state::library(cx);
                                        if let Some(shelf) =
                                            library.shelves.iter().find(|shelf| shelf.id == id)
                                        {
                                            this.edit(shelf.clone(), window, cx);
                                        }
                                    })),
                            )
                            .child(
                                Button::new(("delete-shelf", id as usize))
                                    .small()
                                    .ghost()
                                    .label(tr("common.delete"))
                                    .disabled(self.saving)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.confirm_delete(id, window, cx)
                                    })),
                            ),
                    )
            }))
    }

    fn editor(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        panel(cx)
            .flex_1()
            .min_w_0()
            .child(heading(tr(if self.id == 0 {
                "shelves.new"
            } else {
                "shelves.edit"
            })))
            .child(labeled(
                tr("shelves.name"),
                Input::new(&self.name).small().disabled(self.saving),
                cx,
            ))
            .child(labeled(
                tr("shelves.match"),
                Select::new(&self.mode).small().disabled(self.saving),
                cx,
            ))
            .children(self.rules.iter().map(|rule| self.rule_row(rule, cx)))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_between()
                    .child(
                        Button::new("add-rule")
                            .small()
                            .disabled(self.saving)
                            .label(tr("shelves.addRule"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.push_rule(blank_rule(), window, cx);
                                this.refresh_preview(cx);
                            })),
                    )
                    .child(
                        div().text_sm().text_color(theme.muted_foreground).child(
                            self.preview
                                .map(count_label)
                                .unwrap_or_else(|| tr("shelves.loading")),
                        ),
                    ),
            )
            .when_some(self.error.clone(), |editor, error| {
                editor.child(div().text_sm().text_color(theme.danger).child(error))
            })
            .child(
                Button::new("save-shelf")
                    .primary()
                    .disabled(self.saving)
                    .label(tr(if self.saving {
                        "common.saving"
                    } else {
                        "common.save"
                    }))
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
    }

    fn rule_row(&self, rule: &RuleEditor, cx: &mut Context<Self>) -> Stateful<Div> {
        let field = choices::selected(&rule.field, cx);
        let operator = choices::selected(&rule.operator, cx);
        let needs_value = choices::takes_value(field, operator);
        let no_operator = field == "added_within_days";
        let value = if choices::guided(field, operator) {
            Select::new(&rule.guided_value)
                .small()
                .placeholder(tr("shelves.value"))
                .disabled(self.saving)
                .into_any_element()
        } else {
            Input::new(&rule.text)
                .small()
                .disabled(self.saving)
                .into_any_element()
        };
        let id = rule.id;
        v_flex()
            .id(("shelf-rule", id))
            .gap_2()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Select::new(&rule.field).small().disabled(self.saving)),
                    )
                    .when(!no_operator, |row| {
                        row.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Select::new(&rule.operator).small().disabled(self.saving)),
                        )
                    })
                    .child(
                        Button::new(("remove-rule", id))
                            .small()
                            .ghost()
                            .icon(Icon::new(IconName::Close))
                            .tooltip(tr("shelves.removeRule"))
                            .disabled(self.saving)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rules.retain(|rule| rule.id != id);
                                this.refresh_preview(cx);
                            })),
                    ),
            )
            .when(needs_value, |row| row.child(value))
    }
}

fn panel(cx: &App) -> Div {
    v_flex()
        .gap_3()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
}

fn heading(label: SharedString) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(label)
}

fn labeled(label: SharedString, input: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(input)
}
