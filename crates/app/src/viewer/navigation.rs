//! Moving through the book: table of contents, links and notes, going back, the progress
//! through the whole book and its slider.

use std::sync::PoisonError;
use std::time::{Duration, Instant};

use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use reliure_core::viewer::document::{self, Document};

use super::{
    GoBack, Landing, Mode, NextChapter, NextPage, Popup, PreviousChapter, PreviousPage,
    ViewerWindow, paginate,
};

/// Places kept to go back to: far more than anyone retraces.
const MAX_HISTORY: usize = 100;

/// The progress slider, from 0 to 1. Releasing it moves to that place in the book.
pub(super) fn new_slider(
    window: &mut Window,
    cx: &mut Context<ViewerWindow>,
) -> Entity<SliderState> {
    let slider = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
    cx.subscribe_in(
        &slider,
        window,
        |this, _, event: &SliderEvent, _, cx| match event {
            SliderEvent::Change(_) => this.slider_held = true,
            SliderEvent::Release(SliderValue::Single(value)) => {
                this.slider_held = false;
                this.remember_place();
                this.go_to_fraction(*value, cx);
            }
            SliderEvent::Release(_) => this.slider_held = false,
        },
    )
    .detach();
    slider
}

impl ViewerWindow {
    /// Shows a page, aligned on the first page of its spread.
    pub(super) fn set_page(&mut self, page: usize) {
        let page = page.min(self.pages.len().saturating_sub(1));
        self.page = page - page % self.spread.max(1);
        if let Some(page) = self.pages.get(self.page) {
            self.anchor = page.start();
        }
    }

    pub(super) fn turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.mode == Mode::Scroll || self.pages.is_empty() {
            let chapter = self.neighbour(forward);
            if let Some(chapter) = chapter {
                let landing = if forward {
                    Landing::Start
                } else {
                    Landing::End
                };
                self.go_to_chapter(chapter, landing, cx);
            }
            return;
        }
        let leaving = if forward {
            self.page + self.spread >= self.pages.len()
        } else {
            self.page == 0
        };
        if leaving && self.measuring.is_some() {
            return; // the pages before and after are known in a moment
        }
        self.landing = Landing::Start;
        if forward {
            if self.page + self.spread < self.pages.len() {
                self.set_page(self.page + self.spread);
            } else if let Some(chapter) = self.neighbour(true) {
                self.go_to_chapter(chapter, Landing::Start, cx);
            }
        } else if self.page > 0 {
            self.set_page(self.page.saturating_sub(self.spread));
        } else if let Some(chapter) = self.neighbour(false) {
            self.go_to_chapter(chapter, Landing::End, cx);
        }
        self.turned_at = Instant::now();
        cx.notify();
    }

    pub(super) fn next_page(&mut self, _: &NextPage, _: &mut Window, cx: &mut Context<Self>) {
        self.turn(true, cx);
    }

    pub(super) fn previous_page(
        &mut self,
        _: &PreviousPage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.turn(false, cx);
    }

    pub(super) fn next_chapter(&mut self, _: &NextChapter, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(chapter) = self.neighbour(true) {
            self.go_to_chapter(chapter, Landing::Start, cx);
        }
    }

    pub(super) fn previous_chapter(
        &mut self,
        _: &PreviousChapter,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(chapter) = self.neighbour(false) {
            self.go_to_chapter(chapter, Landing::Start, cx);
        }
    }

    /// The trackpad or the wheel turns a page once it moved far enough, then waits a little so
    /// that one swipe turns one page.
    pub(super) fn on_wheel(&mut self, delta: f32, cx: &mut Context<Self>) {
        if self.mode != Mode::Paged {
            return;
        }
        if self.turned_at.elapsed() < Duration::from_millis(350) {
            self.wheel = 0.;
            return;
        }
        self.wheel += delta;
        if self.wheel.abs() > 60. {
            let forward = self.wheel < 0.;
            self.wheel = 0.;
            self.turn(forward, cx);
        }
    }

    /// Goes to a chapter and a place in it; in the current chapter, without reloading.
    pub(super) fn go_to(&mut self, chapter: usize, landing: Landing, cx: &mut Context<Self>) {
        if chapter != self.chapter || self.doc.is_none() {
            self.go_to_chapter(chapter, landing, cx);
            return;
        }
        let Some(doc) = self.doc.clone() else {
            return;
        };
        self.anchor = match &landing {
            Landing::Anchor(id) => (doc.anchors.get(id).copied().unwrap_or(0), 0),
            Landing::At(at) => *at,
            Landing::Passage(block, _) => (*block, 0),
            _ => (0, 0),
        };
        self.list.scroll_to(ListOffset {
            item_ix: self.anchor.0,
            offset_in_item: px(0.),
        });
        if let Landing::Passage(..) = landing {
            self.landing = landing; // its line is found when drawing
        } else if self.measuring.is_some() {
            self.layout = None; // the place may be out of the pages known so far
        } else if !self.pages.is_empty() {
            let page = paginate::page_of(&self.pages, self.anchor.0, self.anchor.1);
            let anchor = self.anchor;
            self.set_page(page);
            self.anchor = anchor;
        }
        cx.notify();
    }

    /// Where the reader is now: (chapter, (block, line)).
    pub(super) fn here(&self) -> (usize, (usize, usize)) {
        let anchor = match self.mode {
            Mode::Paged => self.anchor,
            Mode::Scroll => (self.list.logical_scroll_top().item_ix, 0),
        };
        (self.chapter, anchor)
    }

    /// A click on a link of the page.
    pub(super) fn follow(&mut self, href: String, noteref: bool, cx: &mut Context<Self>) {
        let Some(book) = self.book.clone() else {
            return;
        };
        let Some(path) = self.paths.get(self.chapter).cloned() else {
            return;
        };
        let target = book
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .link_target(&path, &href);
        let Some((chapter, anchor)) = target else {
            if href.contains("://") || href.starts_with("mailto:") {
                self.popup = Some(Popup::External(href));
                cx.notify();
            }
            return;
        };
        if noteref && let Some(anchor) = &anchor {
            self.show_note(chapter, anchor.clone(), cx);
            return;
        }
        let landing = anchor.map_or(Landing::Start, Landing::Anchor);
        self.jump(chapter, landing, cx);
    }

    /// Goes somewhere that is not the next or previous page (link, note, table of
    /// contents, search hit, bookmark, slider), remembering where the reader was.
    pub(super) fn jump(&mut self, chapter: usize, landing: Landing, cx: &mut Context<Self>) {
        self.remember_place();
        self.go_to(chapter, landing, cx);
    }

    /// Adds the current place to the way back, once, keeping the last `MAX_HISTORY`.
    fn remember_place(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let here = self.here();
        if self.history.last() != Some(&here) {
            if self.history.len() == MAX_HISTORY {
                self.history.remove(0);
            }
            self.history.push(here);
        }
    }

    /// Returns to the place before the last jump; again and again, like an undo.
    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some((chapter, at)) = self.history.pop() {
            self.popup = None;
            self.go_to(chapter, Landing::At(at), cx);
        }
    }

    pub(super) fn go_back_action(&mut self, _: &GoBack, _: &mut Window, cx: &mut Context<Self>) {
        self.go_back(cx);
    }

    /// Shows a note over the page; it may live in another chapter, read in the background.
    fn show_note(&mut self, chapter: usize, anchor: String, cx: &mut Context<Self>) {
        if chapter == self.chapter
            && let Some(doc) = &self.doc
        {
            match note_text(doc, &anchor) {
                Some(text) => self.popup = Some(Popup::Note(text.into())),
                None => self.jump(chapter, Landing::Anchor(anchor), cx),
            }
            cx.notify();
            return;
        }
        let Some(book) = self.book.clone() else {
            return;
        };
        let reading = cx.background_executor().spawn(async move {
            let bytes = book
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .chapter_bytes(chapter)?;
            anyhow::Ok(note_text(&document::parse(&bytes), &anchor))
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(text)) = reading.await {
                this.update(cx, |this, cx| {
                    this.popup = Some(Popup::Note(text.into()));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Fraction of the book read so far, from the announced chapter sizes.
    pub(super) fn progress(&self) -> f32 {
        let linear_size = |range: std::ops::Range<usize>| -> u64 {
            range
                .filter(|i| self.linear.get(*i).copied().unwrap_or(false))
                .map(|i| self.sizes.get(i).copied().unwrap_or(0))
                .sum()
        };
        let total = linear_size(0..self.sizes.len()).max(1);
        let before = linear_size(0..self.chapter);
        let within = match self.mode {
            Mode::Paged if !self.pages.is_empty() && self.measuring.is_none() => {
                self.page as f32 / self.pages.len() as f32
            }
            _ => {
                let blocks = self.doc.as_ref().map_or(1, |d| d.blocks.len().max(1));
                self.here().1.0 as f32 / blocks as f32
            }
        };
        let current = self.sizes.get(self.chapter).copied().unwrap_or(0) as f32;
        ((before as f32 + within * current) / total as f32).clamp(0., 1.)
    }

    /// Moves to a fraction of the whole book.
    pub(super) fn go_to_fraction(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let linear: Vec<usize> = (0..self.sizes.len())
            .filter(|i| self.linear.get(*i).copied().unwrap_or(false))
            .collect();
        let total: u64 = linear.iter().map(|i| self.sizes[*i]).sum();
        let target = fraction.clamp(0., 1.) * total as f32;
        let mut seen = 0.;
        for &chapter in &linear {
            let size = self.sizes[chapter] as f32;
            if seen + size >= target || Some(&chapter) == linear.last() {
                let within = ((target - seen) / size.max(1.)).clamp(0., 0.999);
                if chapter == self.chapter && self.measuring.is_some() {
                    let blocks = self.doc.as_ref().map_or(0, |d| d.blocks.len());
                    let block = (blocks as f32 * within) as usize;
                    self.go_to(chapter, Landing::At((block, 0)), cx);
                } else if chapter == self.chapter && !self.pages.is_empty() {
                    let page = ((self.pages.len() as f32) * within) as usize;
                    self.set_page(page);
                    cx.notify();
                } else {
                    self.go_to_chapter(chapter, Landing::Fraction(within), cx);
                }
                return;
            }
            seen += size;
        }
    }

    /// Puts the slider where the reader is, unless the user is moving it.
    pub(super) fn sync_slider(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.slider_held || self.loading {
            return;
        }
        let progress = self.progress();
        self.slider.update(cx, |slider, cx| {
            let SliderValue::Single(current) = slider.value() else {
                return;
            };
            if (current - progress).abs() > 0.0005 {
                slider.set_value(progress, window, cx);
            }
        });
    }

    /// The table of contents entry of the current place: the last one starting at or before
    /// the end of what is shown.
    pub(super) fn current_toc_entry(&self) -> Option<usize> {
        let block = match self.mode {
            Mode::Paged => (self.page..self.page + self.spread)
                .filter_map(|i| self.pages.get(i))
                .filter_map(|page| page.slices.last())
                .map(|slice| slice.block)
                .max()
                .unwrap_or(self.anchor.0),
            Mode::Scroll => self.here().1.0,
        };
        let doc = self.doc.as_ref();
        self.toc.iter().rposition(|entry| {
            entry.chapter < self.chapter
                || entry.chapter == self.chapter
                    && entry
                        .anchor
                        .as_ref()
                        .and_then(|a| doc.and_then(|d| d.anchors.get(a)))
                        .is_none_or(|at| *at <= block)
        })
    }

    pub(super) fn open_toc_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.toc.get(index).cloned() else {
            return;
        };
        let landing = entry.anchor.map_or(Landing::Start, Landing::Anchor);
        self.jump(entry.chapter, landing, cx);
    }
}

/// The text of a note: the block its anchor points at and the note blocks right after it.
fn note_text(doc: &Document, anchor: &str) -> Option<String> {
    let start = *doc.anchors.get(anchor)?;
    let starts: std::collections::HashSet<usize> = doc.anchors.values().copied().collect();
    let mut text = doc.blocks.get(start)?.text();
    for (index, block) in doc.blocks.iter().enumerate().skip(start + 1).take(5) {
        if !block.footnote || starts.contains(&index) {
            break;
        }
        text.push('\n');
        text.push_str(&block.text());
    }
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{document, note_text};

    #[test]
    fn a_note_is_read_up_to_the_next_anchor() {
        let doc = document::parse(
            br#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body>
            <aside epub:type="footnote" id="n1"><p>First note.</p><p>Still the first.</p></aside>
            <aside epub:type="footnote" id="n2"><p>Second note.</p></aside>
            <p id="plain">A plain paragraph.</p>
            </body></html>"#,
        );
        assert_eq!(
            note_text(&doc, "n1").as_deref(),
            Some("First note.\nStill the first.")
        );
        assert_eq!(note_text(&doc, "n2").as_deref(), Some("Second note."));
        assert_eq!(
            note_text(&doc, "plain").as_deref(),
            Some("A plain paragraph.")
        );
        assert_eq!(note_text(&doc, "missing"), None);
    }
}
