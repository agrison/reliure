//! The "Annotations" page: every book with its highlights and notes. The texts are read in the
//! background (they are not part of the `Library`), and drawn as one flat list of rows so that a
//! book with thousands of annotations stays cheap: the list measures only what is on screen.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::reading::{self, Annotation};
use reliure_core::snapshot::SortBy;

use crate::app_state;
use crate::cards;
use crate::cover_cache::{CoverCache, cover_element};
use crate::i18n::{plural, tr, tr_args};

type OpenBook = Rc<dyn Fn(i64, &mut Window, &mut App)>;

enum Row {
    Book {
        id: i64,
        title: SharedString,
        authors: SharedString,
        count: usize,
        cover: Option<PathBuf>,
        initials: SharedString,
        tint: (Hsla, Hsla),
    },
    Note(Annotation),
}

pub struct AnnotationsPage {
    rows: Option<Rc<Vec<Row>>>,
    list: ListState,
    covers: Entity<CoverCache>,
    open: OpenBook,
}

impl AnnotationsPage {
    pub fn new(
        covers: Entity<CoverCache>,
        config_dir: PathBuf,
        open: impl Fn(i64, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let library = app_state::library(cx);
        let db = app_state::db(cx);
        let load = cx.background_executor().spawn(async move {
            let ids: Vec<i64> = library
                .all(SortBy::Title)
                .into_iter()
                .filter(|id| library.annotation_counts.get(id).is_some_and(|n| *n > 0))
                .collect();
            let mut rows = Vec::new();
            for id in ids {
                let (Some(card), Ok(notes)) = (
                    cards::card_view(&library, id, &config_dir),
                    db.read(|conn| reading::annotations(conn, id)),
                ) else {
                    continue; // the book was removed since the last reload
                };
                if notes.is_empty() {
                    continue;
                }
                rows.push(Row::Book {
                    id,
                    title: card.title,
                    authors: card.authors,
                    count: notes.len(),
                    cover: card.cover,
                    initials: card.initials,
                    tint: card.tint,
                });
                rows.extend(notes.into_iter().map(Row::Note));
            }
            rows
        });
        cx.spawn(async move |this, cx| {
            let rows = load.await;
            this.update(cx, |this, cx| {
                this.list.reset(rows.len());
                this.rows = Some(Rc::new(rows));
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self {
            rows: None,
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            covers,
            open: Rc::new(open),
        }
    }

    fn row(
        rows: &[Row],
        index: usize,
        covers: &Entity<CoverCache>,
        open: &OpenBook,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        match &rows[index] {
            Row::Book {
                id,
                title,
                authors,
                count,
                cover,
                initials,
                tint,
            } => {
                let (id, open) = (*id, open.clone());
                // Spacing is padding of a full-width wrapper: the list ignores margins.
                let head = h_flex()
                    .id(("annotated-book", index))
                    .w_full()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .cursor_pointer()
                    .border_b_1()
                    .border_color(theme.border)
                    .hover(|row| row.bg(theme.muted))
                    .on_click(move |_, window, cx| open(id, window, cx))
                    .child(
                        div()
                            .w(px(42.))
                            .h(px(62.))
                            .flex_none()
                            .rounded(px(5.))
                            .overflow_hidden()
                            .child(cover_element(
                                covers,
                                cover.as_ref(),
                                *tint,
                                initials.clone(),
                                false,
                            )),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .justify_center()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(authors.clone()),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                tr_args(
                                    "annotations.count",
                                    &[("count", &count.to_string()), ("s", plural(*count))],
                                ),
                            )),
                    );
                div().w_full().pt_4().child(head).into_any_element()
            }
            Row::Note(note) => {
                let card = v_flex()
                    .gap_1()
                    .w_full()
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
                    });
                div().w_full().px_4().py_2().child(card).into_any_element()
            }
        }
    }
}

impl Render for AnnotationsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(rows) = self.rows.clone() else {
            return message(tr("annotations.loading"), cx);
        };
        if rows.is_empty() {
            return message(tr("annotations.empty"), cx);
        }
        let (covers, open) = (self.covers.clone(), self.open.clone());
        div()
            .size_full()
            .child(
                list(self.list.clone(), move |index, _, cx| {
                    Self::row(&rows, index, &covers, &open, cx)
                })
                .size_full(),
            )
            .into_any_element()
    }
}

fn message(text: SharedString, cx: &App) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(cx.theme().muted_foreground)
        .child(text)
        .into_any_element()
}
