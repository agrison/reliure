//! The files of the book in its panel: where each one is, and moving it (a new place on disk,
//! or into the database and back).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::{books, catalog, embedded};

use super::BookDetailPage;
use super::view::FileView;
use crate::app_state;
use crate::i18n::tr;

impl BookDetailPage {
    pub(super) fn file_card(&self, file: &FileView, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let id = file.id;
        v_flex()
            .gap_1()
            .p_2()
            .rounded(px(8.))
            .border_1()
            .border_color(if file.missing {
                theme.danger
            } else {
                theme.border
            })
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
            .when(file.embedded, |card| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tr("detail.file.embedded")),
                )
            })
            .when(file.missing, |card| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(theme.danger)
                        .child(tr("detail.file.missing")),
                )
            })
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
            .child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .when(!file.embedded, |row| {
                        row.child(
                            Button::new(("relocate", id as u64))
                                .xsmall()
                                .ghost()
                                .label(tr("detail.file.relocate"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose_place(id, window, cx)
                                })),
                        )
                    })
                    .when(!file.embedded && !file.missing, |row| {
                        row.child(
                            Button::new(("embed", id as u64))
                                .xsmall()
                                .ghost()
                                .label(tr("detail.file.embed"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.move_file(id, true, window, cx)
                                })),
                        )
                    })
                    .when(file.embedded, |row| {
                        row.child(
                            Button::new(("extract", id as u64))
                                .xsmall()
                                .ghost()
                                .label(tr("detail.file.extract"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.move_file(id, false, window, cx)
                                })),
                        )
                    }),
            )
    }

    /// Stores a file in the database (`into`), or puts it back on disk in the library folder.
    fn move_file(&mut self, file_id: i64, into: bool, window: &mut Window, cx: &mut Context<Self>) {
        let book_id = self.book_id;
        self.run(
            window,
            cx,
            move |c| {
                let library_dir = c.settings.library_dir.clone();
                if into {
                    return embedded::embed(&c.db, file_id, Some(&library_dir));
                }
                let book =
                    c.db.read(|conn| books::load(conn, book_id))?
                        .ok_or_else(|| anyhow::anyhow!("book {book_id} not found"))?;
                embedded::extract(&c.db, file_id, &book, &library_dir).map(|_| ())
            },
            move |_, done, _, cx| {
                if done.is_some() {
                    let key = if into {
                        "detail.file.embedDone"
                    } else {
                        "detail.file.extracted"
                    };
                    app_state::notify(cx, tr(key).to_string(), false);
                }
            },
        );
    }

    /// Asks for the new place of a file the user moved, then points the library at it.
    fn choose_place(&mut self, file_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.run(
                    window,
                    cx,
                    move |c| catalog::relocate(&c.db, file_id, &path),
                    |_, relocated, _, cx| {
                        if let Some(relocated) = relocated {
                            let key = if relocated.changed {
                                "detail.file.relocatedChanged"
                            } else {
                                "detail.file.relocated"
                            };
                            app_state::notify(cx, tr(key).to_string(), false);
                        }
                    },
                );
            })
            .ok();
        })
        .detach();
    }
}
