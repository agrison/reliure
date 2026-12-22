//! Drawing the panel from what `refresh` prepared.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::BookDetailPage;
use super::render::section_title;
use super::view::{DetailView, FileView};
use crate::i18n::{plural, tr, tr_args};

/// What the × of a sort row does.
type ClearAction = Box<dyn Fn(&mut BookDetailPage, &mut Window, &mut Context<BookDetailPage>)>;

impl BookDetailPage {
    pub(super) fn facts(&self, view: &DetailView, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let facts = [
            ("metadata.field.language", &view.language),
            ("metadata.field.published", &view.published),
            ("metadata.field.isbn", &view.isbn),
            ("detail.added", &view.added),
            ("detail.updated", &view.updated),
        ];
        h_flex()
            .flex_wrap()
            .gap_x_5()
            .gap_y_3()
            .py_3()
            .border_t_1()
            .border_b_1()
            .border_color(theme.border)
            .children(
                facts
                    .into_iter()
                    .filter(|(_, value)| !value.is_empty())
                    .map(|(key, value)| {
                        v_flex()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(tr(key).to_uppercase()),
                            )
                            .child(div().text_sm().child(value.clone()))
                    }),
            )
    }

    pub(super) fn sort_section(&self, view: &DetailView, cx: &mut Context<Self>) -> Div {
        let sort_row = |id: ElementId,
                        label: SharedString,
                        input: &Entity<gpui_kit::component::input::InputState>,
                        filled: bool,
                        clear: ClearAction,
                        cx: &mut Context<Self>| {
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .w(px(110.))
                        .flex_none()
                        .truncate()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .child(div().flex_1().child(Input::new(input).small()))
                .child(div().w(px(24.)).flex_none().when(filled, |slot| {
                    slot.child(
                        Button::new(id)
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::Close))
                            .tooltip(tr("detail.clear"))
                            .on_click(
                                cx.listener(move |this, _, window, cx| clear(this, window, cx)),
                            ),
                    )
                }))
        };
        let mut section = v_flex()
            .gap_2()
            .child(section_title(tr("detail.sortSection"), cx))
            .child(sort_row(
                ElementId::from("clear-title-sort"),
                tr("metadata.field.title"),
                &self.title_sort,
                !view.title_sort.is_empty(),
                Box::new(|this, window, cx| this.clear_title_sort(window, cx)),
                cx,
            ));
        for (index, author) in view.authors.iter().enumerate() {
            let Some((_, input)) = self.author_sorts.iter().find(|(id, _)| *id == author.id) else {
                continue;
            };
            let (author_id, book_id) = (author.id, view.id);
            section = section.child(sort_row(
                ElementId::from(("clear-author", index)),
                author.name.clone().into(),
                input,
                !author.sort_name.is_empty(),
                Box::new(move |this, window, cx| {
                    this.run(
                        window,
                        cx,
                        move |c| reliure_core::catalog::set_author_sort(c, book_id, author_id, ""),
                        |_, _, _, _| {},
                    );
                }),
                cx,
            ));
        }
        section
    }

    pub(super) fn reading_section(&self, view: &DetailView, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let status = view.status().to_string();
        let chip = |id: &'static str, key: &str, value: &'static str, cx: &mut Context<Self>| {
            Button::new(id)
                .small()
                .ghost()
                .selected(status == value)
                .label(tr(key))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.set_status(value, window, cx)),
                )
        };
        let progress = view.progress();
        v_flex()
            .gap_3()
            .child(section_title(tr("detail.reading"), cx))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .child(chip("st-unread", "detail.unread", "", cx))
                    .child(chip("st-reading", "nav.reading", "reading", cx))
                    .child(chip("st-complete", "detail.complete", "complete", cx))
                    .child(chip("st-abandoned", "detail.abandoned", "abandoned", cx)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(tr("detail.rating")),
                    )
                    .child(h_flex().children((1..=5_i64).map(|n| {
                        let on = n <= view.rating;
                        div()
                            .id(("star", n as usize))
                            .cursor_pointer()
                            .px(px(1.))
                            .text_lg()
                            .text_color(if on {
                                theme.warning
                            } else {
                                theme.muted_foreground
                            })
                            .child(if on { "★" } else { "☆" })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_rating(n, window, cx)
                            }))
                    })))
                    .when(view.rating > 0, |row| {
                        row.child(
                            Button::new("clear-rating")
                                .ghost()
                                .small()
                                .icon(Icon::new(IconName::Close))
                                .tooltip(tr("detail.clear"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_rating(
                                        this.view.as_ref().map_or(0, |v| v.rating),
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    }),
            )
            .when(progress > 0. || !status.is_empty(), |panel| {
                panel.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .h(px(6.))
                                .rounded_full()
                                .bg(theme.border)
                                .child(div().h_full().rounded_full().w(relative(progress)).bg(
                                    if status == "complete" {
                                        theme.success
                                    } else {
                                        theme.primary
                                    },
                                )),
                        )
                        .child(div().text_xs().text_color(theme.muted_foreground).child(
                            if status == "complete" {
                                tr("detail.complete")
                            } else {
                                SharedString::from(format!(
                                    "{} %",
                                    (progress * 100.).round() as i64
                                ))
                            },
                        )),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(div().w(px(58.)).child(Input::new(&self.percent).small()))
                    .child("%")
                    .child(tr("detail.or"))
                    .child(tr("detail.page"))
                    .child(div().w(px(58.)).child(Input::new(&self.page).small()))
                    .child("/")
                    .child(div().w(px(58.)).child(Input::new(&self.total).small())),
            )
            .child(
                h_flex()
                    .gap_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .when_some(
                        view.reading.as_ref().filter(|s| !s.last_read_at.is_empty()),
                        |row, state| {
                            row.child(tr_args("detail.lastRead", &[("date", &state.last_read_at)]))
                        },
                    ),
            )
    }

    /// The highlights and notes of the book, most recent first.
    pub(super) fn notes_section(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        v_flex()
            .gap_2()
            .children((!self.notes.is_empty()).then(|| {
                section_title(
                    tr_args(
                        "annotations.count",
                        &[
                            ("count", &self.notes.len().to_string()),
                            ("s", plural(self.notes.len())),
                        ],
                    ),
                    cx,
                )
            }))
            .children(self.notes.iter().map(|note| {
                v_flex()
                    .gap_1()
                    .pl_3()
                    .border_l_2()
                    .border_color(theme.border)
                    .when(!note.chapter.is_empty(), |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(note.chapter.clone()),
                        )
                    })
                    .when(!note.text.is_empty(), |card| {
                        card.child(div().text_sm().italic().child(note.text.clone()))
                    })
                    .when(!note.note.is_empty(), |card| {
                        card.child(
                            div()
                                .text_sm()
                                .text_color(theme.primary)
                                .child(format!("✎ {}", note.note)),
                        )
                    })
                    .when(!note.created_at.is_empty(), |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(note.created_at.clone()),
                        )
                    })
            }))
    }

    pub(super) fn koreader_section(&self, view: &DetailView, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        v_flex()
            .gap_1()
            .child(section_title("KOReader".into(), cx))
            .child(div().text_sm().child(format!(
                "{}{}",
                if view.override_enabled { "★ " } else { "" },
                view.remote_path
            )))
            .text_color(theme.foreground)
    }

    pub(super) fn files_section(&self, view: &DetailView, cx: &mut Context<Self>) -> Div {
        v_flex()
            .gap_2()
            .child(section_title(tr("detail.files"), cx))
            .children(view.files.iter().map(|file| self.file_card(file, cx)))
    }

    fn file_card(&self, file: &FileView, cx: &App) -> Div {
        let theme = cx.theme();
        v_flex()
            .gap_1()
            .p_2()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .px_2()
                            .rounded(px(4.))
                            .bg(theme.primary)
                            .text_color(theme.primary_foreground)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child(file.format.to_uppercase()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .child(file.path.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(file.size.clone()),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .when(!file.added.is_empty(), |row| {
                        row.child(format!("{} {}", tr("detail.added"), file.added))
                    })
                    .when(!file.sha.is_empty(), |row| {
                        row.child(format!("SHA-256 {}", file.sha))
                    }),
            )
    }

    pub(super) fn remove_section(&self, view: &DetailView, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let label = if self.removing {
            "detail.removing"
        } else if self.confirm_remove {
            "detail.confirmRemove"
        } else {
            "detail.removeFromLibrary"
        };
        let count = |n: usize| [("count", n.to_string())];
        v_flex()
            .gap_2()
            .pb_4()
            .when(self.confirm_remove, |panel| {
                panel
                    .when(view.managed > 0, |p| {
                        p.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr_args(
                                    "detail.removeTrash",
                                    &[("count", count(view.managed)[0].1.as_str())],
                                )),
                        )
                    })
                    .when(view.external > 0, |p| {
                        p.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(tr_args(
                                    "detail.removeKept",
                                    &[("count", count(view.external)[0].1.as_str())],
                                )),
                        )
                    })
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("remove")
                            .danger()
                            .label(tr(label))
                            .disabled(self.removing)
                            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
                    )
                    .when(self.confirm_remove && !self.removing, |row| {
                        row.child(
                            Button::new("remove-cancel")
                                .label(tr("common.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm_remove = false;
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }
}
