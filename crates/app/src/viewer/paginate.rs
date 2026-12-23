//! Cuts a chapter into pages from the measured blocks. Pure: heights in, pages out, so it is
//! tested without a window. A paragraph is cut between two lines, keeping at least two lines
//! at the bottom of a page and at the top of the next one; a heading never ends a page.

/// The measure of one block (see `page::measure`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// Space above the first line and below the last one.
    pub top: f32,
    pub bottom: f32,
    pub line_height: f32,
    pub lines: usize,
    /// Fixed height besides the lines (a rule).
    pub extra: f32,
    /// Can be cut between two lines.
    pub splittable: bool,
    /// Should not be the last thing on a page (a heading).
    pub keep_with_next: bool,
}

impl Metrics {
    pub fn height(&self) -> f32 {
        self.top + self.lines as f32 * self.line_height + self.extra + self.bottom
    }
}

/// A block, or a part of it, on a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slice {
    pub block: usize,
    /// First line shown (0 for the start of the block).
    pub first_line: usize,
    /// The line after the last one shown; `None` up to the end of the block.
    pub end_line: Option<usize>,
    /// Height shown on the page.
    pub height: f32,
    /// Height of the block hidden above (the lines shown on the previous page).
    pub skip: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    pub slices: Vec<Slice>,
}

impl Page {
    /// Where the page starts: (block, line).
    pub fn start(&self) -> (usize, usize) {
        self.slices
            .first()
            .map_or((0, 0), |s| (s.block, s.first_line))
    }
}

/// Fewest lines of a cut paragraph on either page.
const MIN_LINES: usize = 2;

pub fn paginate(blocks: &[Metrics], page_height: f32) -> Vec<Page> {
    let page_height = page_height.max(1.);
    let mut pages = vec![Page::default()];
    let mut used = 0.;
    let mut index = 0;
    // The line the current block resumes at, after a cut.
    let mut resume = 0;
    while index < blocks.len() {
        let m = blocks[index];
        let page = pages.last_mut().expect("never empty");
        let room = page_height - used;
        if resume == 0 {
            let height = m.height();
            let fits = height <= room;
            // A heading goes to the next page unless the start of the next block fits under it.
            let orphaned = m.keep_with_next
                && blocks
                    .get(index + 1)
                    .is_some_and(|next| height + head(next) > room)
                && !page.slices.is_empty();
            if fits && !orphaned {
                page.slices.push(Slice {
                    block: index,
                    first_line: 0,
                    end_line: None,
                    height,
                    skip: 0.,
                });
                used += height;
                index += 1;
                continue;
            }
            if m.splittable && !orphaned && m.lines >= 2 * MIN_LINES {
                let shown = ((room - m.top) / m.line_height).floor().max(0.) as usize;
                let shown = shown.min(m.lines - MIN_LINES);
                if shown >= MIN_LINES {
                    let height = m.top + shown as f32 * m.line_height;
                    page.slices.push(Slice {
                        block: index,
                        first_line: 0,
                        end_line: Some(shown),
                        height,
                        skip: 0.,
                    });
                    resume = shown;
                    pages.push(Page::default());
                    used = 0.;
                    continue;
                }
            }
            if page.slices.is_empty() {
                // Taller than a page and cannot be cut: alone, clipped.
                page.slices.push(Slice {
                    block: index,
                    first_line: 0,
                    end_line: None,
                    height: height.min(page_height),
                    skip: 0.,
                });
                index += 1;
            }
            pages.push(Page::default());
            used = 0.;
            continue;
        }
        // The rest of a cut block, at the top of a page.
        let skip = m.top + resume as f32 * m.line_height;
        let left = m.lines - resume;
        let rest = left as f32 * m.line_height + m.bottom;
        if rest <= page_height {
            page.slices.push(Slice {
                block: index,
                first_line: resume,
                end_line: None,
                height: rest,
                skip,
            });
            used = rest;
            resume = 0;
            index += 1;
            continue;
        }
        let shown = ((page_height / m.line_height).floor() as usize)
            .min(left.saturating_sub(MIN_LINES))
            .max(1);
        page.slices.push(Slice {
            block: index,
            first_line: resume,
            end_line: Some(resume + shown),
            height: shown as f32 * m.line_height,
            skip,
        });
        resume += shown;
        pages.push(Page::default());
        used = 0.;
    }
    if pages.len() > 1 && pages.last().is_some_and(|p| p.slices.is_empty()) {
        pages.pop();
    }
    pages
}

/// Height of the beginning of a block that must stay with the heading above it.
fn head(m: &Metrics) -> f32 {
    if m.splittable {
        m.top + m.lines.min(MIN_LINES) as f32 * m.line_height
    } else {
        m.height()
    }
}

/// The page that shows this (block, line).
pub fn page_of(pages: &[Page], block: usize, line: usize) -> usize {
    pages
        .iter()
        .rposition(|page| page.start() <= (block, line))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(lines: usize) -> Metrics {
        Metrics {
            top: 0.,
            bottom: 10.,
            line_height: 20.,
            lines,
            extra: 0.,
            splittable: true,
            keep_with_next: false,
        }
    }

    fn heading() -> Metrics {
        Metrics {
            top: 30.,
            bottom: 10.,
            keep_with_next: true,
            ..para(1)
        }
    }

    #[test]
    fn whole_blocks_fill_pages_in_order() {
        // 3 paragraphs of 2 lines = 50 px each; 120 px pages hold two.
        let pages = paginate(&[para(2), para(2), para(2)], 120.);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].slices.len(), 2);
        assert_eq!(pages[1].start(), (2, 0));
    }

    #[test]
    fn a_long_paragraph_is_cut_between_lines() {
        // 10 lines = 210 px on 100 px pages: 5 lines (100 px), then the rest.
        let pages = paginate(&[para(10)], 100.);
        assert_eq!(pages[0].slices[0].height, 100.);
        assert_eq!(pages[1].slices[0].first_line, 5);
        assert_eq!(pages[1].slices[0].skip, 100.);
        let ends: Vec<_> = pages.iter().map(|p| p.slices[0].end_line).collect();
        assert_eq!(ends, [Some(5), Some(8), None]);
        let lines: usize = pages
            .iter()
            .map(|p| (p.slices[0].height / 20.) as usize)
            .sum();
        assert_eq!(lines, 10);
    }

    #[test]
    fn no_lonely_line_at_either_end() {
        // 60 px left after the first block: a 4-line paragraph gives 2 lines + 2 lines.
        let pages = paginate(&[para(1), para(1), para(4)], 120.);
        assert_eq!(pages[0].slices[2].height, 40.);
        assert_eq!(pages[1].slices[0].first_line, 2);
        // Only 1 line would fit: the paragraph moves to the next page whole.
        let pages = paginate(&[para(4), para(4)], 115.);
        assert_eq!(pages[1].start(), (1, 0));
    }

    #[test]
    fn a_heading_does_not_end_a_page() {
        // The heading (60 px) fits but not the start of the paragraph under it.
        let pages = paginate(&[para(3), heading(), para(3)], 140.);
        assert_eq!(pages[0].slices.len(), 1);
        assert_eq!(pages[1].start(), (1, 0));
    }

    #[test]
    fn a_block_taller_than_a_page_stands_alone() {
        let image = Metrics {
            splittable: false,
            ..para(20)
        };
        let pages = paginate(&[para(1), image, para(1)], 100.);
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[1].slices[0].height, 100.);
        assert_eq!(page_of(&pages, 2, 0), 2);
        assert_eq!(page_of(&pages, 0, 0), 0);
        assert_eq!(paginate(&[], 100.).len(), 1);
    }
}
