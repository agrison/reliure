//! KOReader's highlights and notes in the viewer. The library keeps their text and chapter
//! title, not their place: they are looked for in the book in the background (by their text),
//! then marked in the pages (a click shows the note) and listed in the side panel.

use std::collections::HashMap;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::reading::{self, Annotation};
use reliure_core::viewer::Book;
use reliure_core::viewer::annotations::{Placed, Wanted};

use super::page::{Look, Mark, PageColors};
use super::{Landing, ViewerWindow};
use crate::app_state::AppData;
use crate::i18n::tr;

/// Characters of a highlight shown in the list.
const EXCERPT: usize = 220;

impl ViewerWindow {
    /// Reads the book's annotations and looks for them in a copy of the book opened for that,
    /// so that reading on is never kept waiting.
    pub(super) fn place_annotations(&mut self, cx: &mut Context<Self>) {
        let db = cx.global::<AppData>().db.clone();
        let (book_id, path) = (self.resume.book_id, self.path.clone());
        let placing = cx.background_executor().spawn(async move {
            let annotations = db.read(|c| reading::annotations(c, book_id))?;
            if annotations.is_empty() {
                return anyhow::Ok(Vec::new());
            }
            let wanted: Vec<Wanted> = annotations
                .iter()
                .map(|a| Wanted {
                    text: &a.text,
                    chapter: &a.chapter,
                })
                .collect();
            let placed = Book::open(&path)?.place(&wanted);
            let mut found: Vec<(Annotation, Option<Placed>)> =
                annotations.into_iter().zip(placed).collect();
            // In reading order; those not found at the end.
            found.sort_by_key(|(_, placed)| match placed {
                Some(p) => (
                    0,
                    p.chapter,
                    p.spans.first().map_or((0, 0), |s| (s.0, s.1.start)),
                ),
                None => (1, 0, (0, 0)),
            });
            Ok(found)
        });
        cx.spawn(async move |this, cx| match placing.await {
            Ok(found) => {
                let missing = found.iter().filter(|(_, p)| p.is_none()).count();
                log::debug!(
                    "viewer: {} annotations, {missing} not found in the book",
                    found.len()
                );
                this.update(cx, |this, cx| {
                    this.annotations = found;
                    cx.notify();
                })
                .ok();
            }
            Err(error) => log::warn!("viewer: cannot place the annotations: {error:#}"),
        })
        .detach();
    }

    /// The highlights of a chapter, by block.
    pub(super) fn highlight_marks(&self, chapter: usize) -> HashMap<usize, Vec<Mark>> {
        let mut marks: HashMap<usize, Vec<Mark>> = HashMap::new();
        for (annotation, placed) in &self.annotations {
            let Some(placed) = placed.as_ref().filter(|p| p.chapter == chapter) else {
                continue;
            };
            let note = annotation.note.trim();
            for (block, range) in &placed.spans {
                marks.entry(*block).or_default().push(Mark {
                    range: range.clone(),
                    look: Look::from_drawer(&annotation.drawer),
                    note: (!note.is_empty()).then(|| SharedString::from(note.to_string())),
                });
            }
        }
        marks
    }

    /// The list of the side panel: each highlight with its note; a click goes to it.
    pub(super) fn annotation_list(&self, ui: &PageColors, cx: &mut Context<Self>) -> AnyElement {
        if self.annotations.is_empty() {
            return super::side::empty(tr("viewer.noAnnotations"), ui).into_any_element();
        }
        v_flex()
            .id("annotations")
            .size_full()
            .py_2()
            .overflow_y_scrollbar()
            .children(
                self.annotations
                    .iter()
                    .enumerate()
                    .map(|(index, (annotation, placed))| {
                        let place = match placed {
                            Some(p) => self.chapter_title(p.chapter).unwrap_or_default(),
                            None => tr("viewer.annotationNotFound").to_string(),
                        };
                        let target = placed.as_ref().and_then(|p| {
                            let (block, range) = p.spans.first()?;
                            Some((p.chapter, *block, range.start))
                        });
                        let note = annotation.note.trim().to_string();
                        let mut said = format!("{}, {place}", excerpt(&annotation.text));
                        if !note.is_empty() {
                            said = format!("{said}, {note}");
                        }
                        self.row(("annotation", index).into(), false, said, cx)
                            .child(div().text_xs().text_color(ui.muted).truncate().child(place))
                            .child(
                                div()
                                    .line_clamp(4)
                                    .when(placed.is_none(), |d| d.text_color(ui.muted))
                                    .child(excerpt(&annotation.text)),
                            )
                            .when(!note.is_empty(), |row| {
                                row.child(
                                    div()
                                        .mt_1()
                                        .pl_2()
                                        .border_l_2()
                                        .border_color(ui.border)
                                        .italic()
                                        .child(note),
                                )
                            })
                            .when_some(target, |row, (chapter, block, byte)| {
                                row.on_click(cx.listener(move |this, _, _, cx| {
                                    this.jump(chapter, Landing::Passage(block, byte), cx)
                                }))
                            })
                    }),
            )
            .into_any_element()
    }
}

/// The start of a highlight, white space collapsed.
fn excerpt(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= EXCERPT {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(EXCERPT).collect();
    format!("{}…", cut.trim_end())
}
