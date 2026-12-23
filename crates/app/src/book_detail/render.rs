//! Drawing the panel from what `refresh` prepared.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::BookDetailPage;
use super::view::{AuthorView, DetailView};
use crate::cover_cache::cover_element;
use crate::i18n::{tr, tr_args};

const COVER_WIDTH: f32 = 190.;

impl Render for BookDetailPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = &self.view else {
            return div().into_any_element();
        };
        let theme = cx.theme().clone();
        v_flex()
            .id("book-detail")
            .role(Role::Region)
            .size_full()
            .overflow_y_scroll()
            .track_focus(&self.focus)
            .px_6()
            .py_5()
            .gap_4()
            .child(self.header(cx))
            .when(self.confirm_discard, |panel| {
                panel.child(self.discard_banner(cx))
            })
            .child(self.hero(view, cx))
            .child(match &self.form {
                Some(_) => self.form_fields(cx),
                None => self.summary(view, cx),
            })
            .child(self.facts(view, cx))
            .child(self.sort_section(view, cx))
            .child(self.reading_section(view, cx))
            .child(self.notes_section(cx))
            .child(self.koreader_section(view, cx))
            .child(self.files_section(view, cx))
            .child(self.remove_section(view, cx))
            .text_color(theme.foreground)
            .into_any_element()
    }
}

pub(super) fn section_title(text: SharedString, cx: &App) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(text.to_uppercase())
}

fn labeled(label: SharedString, field: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap_1()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(field)
}

impl BookDetailPage {
    fn has_epub(&self, cx: &App) -> bool {
        crate::app_state::library(cx)
            .book(self.book_id)
            .is_some_and(|book| crate::viewer::epub_file(book).is_some())
    }

    /// Icon buttons with a tooltip: the panel is narrow, labels were cut.
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let editing = self.form.is_some();
        h_flex()
            .justify_end()
            .gap_2()
            .when(
                !editing && crate::app_state::settings(cx).content_search_enabled,
                |header| {
                    header.child(
                        Button::new("search-book")
                            .small()
                            .icon(Icon::new(IconName::Search))
                            .tooltip(tr("content.searchBook"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                window.close_sheet(cx);
                                (this.search_book)(window, cx);
                            })),
                    )
                },
            )
            .when(!editing && self.has_epub(cx), |header| {
                header.child(
                    Button::new("read")
                        .small()
                        .icon(Icon::new(IconName::BookOpen))
                        .tooltip(match crate::viewer::resume_percent(self.book_id, cx) {
                            Some(percent) => tr_args(
                                "detail.resume",
                                &[("percent", &format!("{}", (percent * 100.).round() as u32))],
                            ),
                            None => tr("detail.read"),
                        })
                        .on_click(
                            cx.listener(|this, _, _, cx| crate::viewer::open(this.book_id, cx)),
                        ),
                )
            })
            .when(!editing, |header| {
                header.child(
                    Button::new("online")
                        .small()
                        .icon(Icon::new(IconName::Globe))
                        .tooltip(tr("metadata.online.title"))
                        .on_click(cx.listener(|this, _, window, cx| this.open_online(window, cx))),
                )
            })
            .child(
                Button::new("edit")
                    .small()
                    .disabled(self.saving)
                    .map(|button| {
                        if editing {
                            button.label(tr("common.cancel"))
                        } else {
                            button
                                .icon(Icon::new(gpui_kit::assets::IconName::Pencil))
                                .tooltip(tr("detail.edit"))
                        }
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_edit(window, cx))),
            )
    }

    fn discard_banner(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        h_flex()
            .gap_2()
            .items_center()
            .p_2()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.warning)
            .child(div().flex_1().text_sm().child(tr("detail.discardAsk")))
            .child(
                Button::new("keep-editing")
                    .small()
                    .label(tr("detail.keepEditing"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_discard = false;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("discard")
                    .small()
                    .danger()
                    .label(tr("detail.discard"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.form = None;
                        this.confirm_discard = false;
                        cx.notify();
                    })),
            )
    }

    fn hero(&self, view: &DetailView, cx: &mut Context<Self>) -> Div {
        div().flex().justify_center().child(
            div()
                .w(px(COVER_WIDTH))
                .h(px(COVER_WIDTH * 1.5))
                .rounded(px(10.))
                .overflow_hidden()
                .bg(cx.theme().secondary)
                .shadow_lg()
                .child(cover_element(
                    &self.covers,
                    view.cover.as_ref(),
                    view.tint,
                    view.initials.clone().into(),
                    true,
                )),
        )
    }

    /// Title, authors, series, tags and description, in reading mode.
    fn summary(&self, view: &DetailView, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let authors = view
            .authors
            .iter()
            .map(author_text)
            .collect::<Vec<_>>()
            .join(", ");
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child(view.title.clone()),
            )
            .when(!authors.is_empty(), |panel| {
                panel.child(div().text_color(theme.muted_foreground).child(authors))
            })
            .when(!view.series.is_empty(), |panel| {
                let label = series_text(view);
                panel.child(div().text_sm().text_color(theme.primary).child(label))
            })
            .when(!view.tags.is_empty(), |panel| {
                panel.child(
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .children(view.tags.iter().map(|tag| {
                            div()
                                .px_2()
                                .py(px(2.))
                                .rounded_full()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.secondary)
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tag.clone())
                        })),
                )
            })
            .when(!view.description.is_empty(), |panel| {
                panel.child(
                    div()
                        .mt_2()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(view.description.clone()),
                )
            })
            .into_any_element()
    }

    fn form_fields(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.form else {
            return div().into_any_element();
        };
        let field = |key: &str, state: &Entity<gpui_kit::component::input::InputState>| {
            labeled(tr(key), Input::new(state), cx)
        };
        v_flex()
            .gap_3()
            .child(field("metadata.field.title", &form.title))
            .child(field("detail.sortTitle", &form.title_sort))
            .child(labeled(
                tr("metadata.field.authors"),
                Input::new(&form.authors),
                cx,
            ))
            .child(
                h_flex()
                    .gap_3()
                    .child(field("metadata.field.series", &form.series))
                    .child(field("quick.seriesIndex", &form.series_index)),
            )
            .child(field("metadata.field.tags", &form.tags))
            .child(
                h_flex()
                    .gap_3()
                    .child(field("metadata.field.language", &form.language))
                    .child(field("metadata.field.published", &form.published)),
            )
            .child(field("metadata.field.isbn", &form.isbn))
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        Checkbox::new("override")
                            .label(tr("detail.koreaderCustomPath"))
                            .checked(form.override_enabled)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(form) = &mut this.form {
                                    form.override_enabled = *checked;
                                }
                                cx.notify();
                            })),
                    )
                    .child(Input::new(&form.override_path).disabled(!form.override_enabled)),
            )
            .child(labeled(
                tr("metadata.field.description"),
                Textarea::new(&form.description).h(px(150.)),
                cx,
            ))
            .child(
                Button::new("save")
                    .primary()
                    .label(tr(if self.saving {
                        "common.saving"
                    } else {
                        "common.save"
                    }))
                    .disabled(self.saving)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
            .into_any_element()
    }
}

/// "Name (trad.)" for a contributor that is not a plain author.
fn author_text(author: &AuthorView) -> String {
    match author.role.as_str() {
        "" => author.name.clone(),
        role => {
            let key = format!("detail.role.{role}");
            let label = tr(&key);
            // An unknown role has no translation: the code itself is shown.
            let label = if label.as_ref() == key {
                role.to_string()
            } else {
                label.to_string()
            };
            format!("{} ({label})", author.name)
        }
    }
}

/// "Series #2", or just the series name.
fn series_text(view: &DetailView) -> String {
    match view.series_index {
        Some(index) if index != 0. => format!("{} #{index}", view.series),
        _ => view.series.clone(),
    }
}
