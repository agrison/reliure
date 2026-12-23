//! Keeps the pages up to date with the chapter, the window and the reading settings.
//!
//! A chapter is measured on the spot, except a long one: only what is about to be read is
//! measured at once, the rest in the background, and the window never freezes.

use std::sync::{Arc, Weak};

use gpui_kit::*;
use reliure_core::viewer::document::{Block, BlockKind, Document};

use super::page::{self, Frame, PageStyle, Pictures};
use super::paginate::{self, Metrics};
use super::{Landing, Mode, ViewerWindow, spoken};

/// Bytes of text measured on the spot (about 20 ms).
const AT_ONCE: usize = 100_000;
/// Pages measured on the spot in a longer chapter, while the rest is being measured.
const PAGES_AT_ONCE: f32 = 6.;
/// Blocks measured in the background between two looks at whether it is still wanted.
const BATCH: usize = 64;

/// What the current pages were cut for: when any of it changes, cut again.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct LayoutKey {
    doc: usize,
    frame: Frame,
    style: PageStyle,
}

/// The rest of a long chapter being measured. Dropping it stops the work.
pub(super) struct Measuring {
    _wanted: Arc<()>,
    _task: Task<()>,
}

impl ViewerWindow {
    /// Cuts the chapter into pages when the chapter, the size or the style changed. Keeps the
    /// (block, line) that was at the top of the page.
    pub(super) fn ensure_pages(
        &mut self,
        frame: Frame,
        spread: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc.clone() else {
            return;
        };
        let moved = self.find_line(&doc, frame, window);
        if self.mode != Mode::Paged {
            return;
        }
        let key = LayoutKey {
            doc: Arc::as_ptr(&doc) as usize,
            frame,
            style: self.style.clone(),
        };
        let cut = self.layout.as_ref() == Some(&key);
        if cut && self.spread == spread && !moved {
            return;
        }
        self.spread = spread;
        // While a long chapter is being measured, the place may be out of the pages known.
        if !cut || moved && self.measuring.is_some() {
            self.cut(&doc, key, window, cx);
        }
        self.place();
    }

    /// Measures the chapter (or its part being read) and cuts it into pages.
    fn cut(
        &mut self,
        doc: &Arc<Document>,
        key: LayoutKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let frame = key.frame;
        let text = window.text_system();
        let measure = |block: &Block| page::measure(block, &key.style, frame, &self.pictures, text);
        // Only the page height changed: the lines are the same, images may not be.
        let same_lines = self.measuring.is_none()
            && self.layout.as_ref().is_some_and(|old| {
                (old.doc, old.frame.column, &old.style) == (key.doc, frame.column, &key.style)
            });
        if same_lines {
            for (metrics, block) in self.metrics.iter_mut().zip(&doc.blocks) {
                if matches!(block.kind, BlockKind::Image { .. }) {
                    *metrics = measure(block);
                }
            }
            self.pages = paginate::paginate(&self.metrics, frame.page_height);
        } else if text_bytes(doc) <= AT_ONCE {
            self.measuring = None;
            self.metrics = doc.blocks.iter().map(measure).collect();
            self.pages = paginate::paginate(&self.metrics, frame.page_height);
        } else {
            let enough = PAGES_AT_ONCE * frame.page_height;
            let (first, metrics) = part(doc, self.anchor.0, &self.landing, enough, measure);
            self.pages = paginate::paginate(&metrics, frame.page_height);
            for slice in self.pages.iter_mut().flat_map(|page| &mut page.slices) {
                slice.block += first;
            }
            self.measure_the_rest(doc.clone(), key.clone(), cx);
        }
        self.layout = Some(key);
    }

    /// Measures a whole long chapter in the background, then cuts all its pages.
    fn measure_the_rest(&mut self, doc: Arc<Document>, key: LayoutKey, cx: &mut Context<Self>) {
        let wanted = Arc::new(());
        let still_wanted = Arc::downgrade(&wanted);
        let (text, pictures) = (cx.text_system().clone(), self.pictures.clone());
        let (style, frame) = (key.style.clone(), key.frame);
        let measuring = cx.background_executor().spawn(async move {
            measure_all(&doc, &style, frame, &pictures, &text, &still_wanted)
        });
        let task = cx.spawn(async move |this, cx| {
            let Some(metrics) = measuring.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.measuring = None;
                this.pages = paginate::paginate(&metrics, key.frame.page_height);
                this.metrics = metrics;
                this.place();
                cx.notify();
            })
            .ok();
        });
        self.measuring = Some(Measuring {
            _wanted: wanted,
            _task: task,
        });
    }

    /// Shows the page of the place being read, or the one the chapter was opened for.
    fn place(&mut self) {
        let anchor = self.anchor;
        match self.landing {
            Landing::End => self.set_page(self.pages.len().saturating_sub(1)),
            Landing::Fraction(f) if self.measuring.is_none() => {
                self.set_page((self.pages.len() as f32 * f) as usize)
            }
            _ => {
                self.set_page(paginate::page_of(&self.pages, anchor.0, anchor.1));
                // Align on the spread without moving the anchor: resizing back finds the
                // same page.
                self.anchor = anchor;
            }
        }
        // The true end of a long chapter is known once all of it is measured.
        if self.measuring.is_none() || self.landing != Landing::End {
            self.landing = Landing::Start;
        }
    }

    /// Going to a passage: finds the line it is on, now that the width of the lines is
    /// known. True when the place changed.
    fn find_line(&mut self, doc: &Document, frame: Frame, window: &Window) -> bool {
        let Landing::Passage(index, byte) = self.landing else {
            return false;
        };
        self.landing = Landing::Start;
        let Some(block) = doc.blocks.get(index) else {
            return false;
        };
        let (line, offset) = spoken::line_of(block, byte, &self.style, frame, window.text_system());
        self.anchor = (index, line);
        self.list.scroll_to(ListOffset {
            item_ix: index,
            offset_in_item: px(if line == 0 { 0. } else { offset }),
        });
        true
    }
}

fn text_bytes(doc: &Document) -> usize {
    let spans = doc.blocks.iter().flat_map(|block| &block.spans);
    spans.map(|span| span.text.len()).sum()
}

/// The blocks to show at once, at least `enough` high when the chapter allows it: from the
/// block `start`, or the last ones when landing at the end. With the index of the first.
fn part(
    doc: &Document,
    start: usize,
    landing: &Landing,
    enough: f32,
    measure: impl Fn(&Block) -> Metrics,
) -> (usize, Vec<Metrics>) {
    let mut height = 0.;
    let mut wanted = |metrics: &Metrics| {
        let more = height < enough;
        height += metrics.height();
        more
    };
    if *landing == Landing::End {
        let last = doc.blocks.iter().rev().map(measure);
        let mut metrics: Vec<Metrics> = last.take_while(&mut wanted).collect();
        metrics.reverse();
        return (doc.blocks.len() - metrics.len(), metrics);
    }
    let start = start.min(doc.blocks.len());
    let next = doc.blocks[start..].iter().map(measure);
    (start, next.take_while(&mut wanted).collect())
}

/// Measures every block, or gives up (`None`) once nobody holds `wanted` any more. On one
/// thread: the system shapes one line at a time, more threads were not faster.
fn measure_all(
    doc: &Document,
    style: &PageStyle,
    frame: Frame,
    pictures: &Pictures,
    text: &Arc<TextSystem>,
    wanted: &Weak<()>,
) -> Option<Vec<Metrics>> {
    let mut metrics = Vec::with_capacity(doc.blocks.len());
    for blocks in doc.blocks.chunks(BATCH) {
        if wanted.strong_count() == 0 {
            return None;
        }
        // It keeps every line it shapes: a new one per batch keeps the memory low.
        let text = WindowTextSystem::new(text.clone());
        let measured = blocks
            .iter()
            .map(|block| page::measure(block, style, frame, pictures, &text));
        metrics.extend(measured);
    }
    Some(metrics)
}

#[cfg(test)]
mod tests {
    use super::{Landing, Metrics, part};
    use reliure_core::viewer::document::{self, Block};

    #[test]
    fn a_long_chapter_starts_with_the_part_being_read() {
        let doc = document::parse("<p>x</p>".repeat(100).as_bytes());
        let measure = |_: &Block| Metrics {
            top: 0.,
            bottom: 0.,
            line_height: 10.,
            lines: 1,
            extra: 0.,
            splittable: true,
            keep_with_next: false,
        };
        let part = |start, landing| {
            let (first, metrics) = part(&doc, start, &landing, 50., measure);
            (first, metrics.len())
        };
        assert_eq!(part(40, Landing::Start), (40, 5));
        assert_eq!(part(98, Landing::Start), (98, 2));
        assert_eq!(part(0, Landing::End), (95, 5));
        // A place past the end (the file changed) is not a crash.
        assert_eq!(part(500, Landing::Start), (100, 0));
    }
}
