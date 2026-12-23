//! Draws the blocks of a chapter and measures them for pagination. Drawing and measuring
//! share `Spec`: the paddings, widths, fonts and line heights of a block are decided once, so
//! the measured height is the drawn height and pages are cut between two lines.

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use reliure_core::viewer::document::{Block, BlockKind, Span};
use reliure_core::viewer::style::Align;

use super::paginate::Metrics;

pub use super::theme::{Clicked, Frame, OnLink, PageColors, PageStyle, Picture, Pictures};

/// A passage to mark in a block: bytes of `Block::text()`, how it looks, and the note shown
/// when it is clicked.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub range: std::ops::Range<usize>,
    pub look: Look,
    pub note: Option<SharedString>,
}

/// How a marked passage looks: the search hit shown, or a KOReader highlight in its style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    Hit,
    Highlight,
    Underline,
    Strike,
}

impl Look {
    /// The look of a KOReader highlight style (`drawer`): `lighten` and `invert` are coloured.
    pub fn from_drawer(drawer: &str) -> Look {
        match drawer {
            "underscore" => Look::Underline,
            "strikeout" => Look::Strike,
            _ => Look::Highlight,
        }
    }
}

/// Spaces put before the first line of a paragraph for an indent of `em`, to the half em:
/// em spaces, then an en space.
fn indent_prefix(em: f32) -> String {
    let halves = (em.clamp(0., 4.) * 2.).round() as usize;
    let mut prefix = "\u{2003}".repeat(halves / 2);
    if halves % 2 == 1 {
        prefix.push('\u{2002}');
    }
    prefix
}

/// How a block is drawn, in pixels.
pub(super) struct Spec {
    /// Space above and below the text.
    pub top: f32,
    bottom: f32,
    /// Left offset of the block (quotes, nested lists).
    indent: f32,
    /// Padding after the quote rule (0 outside quotes).
    quote_pad: f32,
    /// Width of the list marker (0 outside lists).
    marker: f32,
    pub font_size: f32,
    pub line_height: f32,
    bold: bool,
    mono: bool,
    /// Put before the text: the first-line indent.
    pub prefix: String,
    align: Align,
}

pub(super) fn spec(block: &Block, style: &PageStyle) -> Spec {
    let size = style.font_size;
    let em = |n: f32| (n * size).round();
    let indent = em(1.5) * (block.quote as f32 + block.list.saturating_sub(1) as f32);
    let mut spec = Spec {
        top: 0.,
        bottom: em(style.paragraph_spacing),
        indent,
        quote_pad: if block.quote > 0 { em(0.8) } else { 0. },
        marker: 0.,
        font_size: if block.footnote { size * 0.85 } else { size },
        line_height: style.line(),
        bold: false,
        mono: false,
        prefix: String::new(),
        align: Align::Start,
    };
    match &block.kind {
        BlockKind::Heading(level) => {
            let scale = match level {
                1 => 1.7,
                2 => 1.45,
                3 => 1.25,
                4 => 1.1,
                _ => 1.0,
            };
            spec.top = em(if *level <= 2 { 1.6 } else { 1.0 });
            spec.bottom = em(0.6);
            spec.font_size = size * scale;
            spec.line_height = (size * scale * 1.25).round();
            spec.bold = true;
        }
        BlockKind::Preformatted => {
            spec.mono = true;
            spec.font_size = size * 0.85;
        }
        BlockKind::ListItem { .. } => {
            spec.marker = em(1.6);
            spec.bottom = em(style.paragraph_spacing * 0.5);
        }
        BlockKind::Image { .. } => {
            spec.top = em(0.5);
            spec.bottom = em(0.5);
        }
        BlockKind::Rule => {
            spec.top = em(1.0);
            spec.bottom = em(1.0);
        }
        BlockKind::TableRow { .. } => {
            spec.top = em(0.2);
            spec.bottom = em(0.2) + 1.;
        }
        BlockKind::Paragraph => {
            if style.indent && !block.footnote && block.quote == 0 {
                spec.prefix = indent_prefix(1.5);
            }
        }
    }
    if style.publisher
        && let Some(decl) = &block.publisher
    {
        let paragraph = matches!(block.kind, BlockKind::Paragraph);
        // The reader's indent wins, except where the publisher says none (first paragraphs).
        match decl.indent {
            Some(indent) if indent <= 0. && paragraph => spec.prefix.clear(),
            Some(indent) if paragraph && spec.prefix.is_empty() => {
                spec.prefix = indent_prefix(indent)
            }
            _ => {}
        }
        if let Some(top) = decl.margin_top {
            spec.top = em(top.clamp(0., 4.));
        }
        if let Some(bottom) = decl.margin_bottom {
            spec.bottom = em(bottom.clamp(0., 4.));
        }
        if decl.bold == Some(false) {
            spec.bold = false;
        }
        spec.align = decl.align.unwrap_or_default();
    }
    spec
}

impl Spec {
    /// Width taken on the left of the text inside the block: quote rule and padding, marker.
    fn gutter(&self) -> f32 {
        let rule = if self.quote_pad > 0. { 2. } else { 0. };
        self.quote_pad + rule + self.marker
    }

    /// Width left for the text.
    pub fn text_width(&self, frame: Frame) -> f32 {
        frame.column - self.indent - self.gutter()
    }
}

fn font(style: &PageStyle, spec: &Spec, span: Option<&Span>) -> Font {
    let mut marks = span.map(|s| s.marks).unwrap_or_default();
    if style.publisher
        && let Some(span) = span
    {
        marks.bold |= span.publisher.bold;
        marks.italic |= span.publisher.italic;
    }
    Font {
        family: if spec.mono || marks.code {
            style.mono_family.clone()
        } else {
            style.font_family.clone()
        },
        features: FontFeatures::default(),
        fallbacks: None,
        weight: if spec.bold || marks.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
        style: if marks.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
    }
}

/// The text of the spans and one run per span, as both the drawing and the measure use them.
pub(super) fn runs(
    spans: &[Span],
    style: &PageStyle,
    spec: &Spec,
    colors: &PageColors,
) -> (String, Vec<TextRun>) {
    let mut all = String::new();
    let mut runs = Vec::with_capacity(spans.len() + 1);
    if !spec.prefix.is_empty() {
        all.push_str(&spec.prefix);
        runs.push(TextRun {
            len: spec.prefix.len(),
            font: font(style, spec, None),
            color: colors.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    for span in spans {
        all.push_str(&span.text);
        let marks = span.marks;
        let line = |on: bool| {
            on.then_some(UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: false,
            })
        };
        runs.push(TextRun {
            len: span.text.len(),
            font: font(style, spec, Some(span)),
            color: if span.link.is_some() {
                colors.link
            } else if marks.sup || marks.sub {
                colors.muted
            } else {
                colors.text
            },
            background_color: None,
            underline: line(marks.underline || span.link.is_some() && !span.noteref),
            strikethrough: marks.strike.then_some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
        });
    }
    (all, runs)
}

/// Number of lines of a text at this width.
fn line_count(
    text: String,
    runs: &[TextRun],
    font_size: f32,
    width: f32,
    text_system: &WindowTextSystem,
) -> usize {
    if text.is_empty() {
        return 1;
    }
    match text_system.shape_text(
        text.into(),
        px(font_size),
        runs,
        Some(px(width.max(1.))),
        None,
    ) {
        Ok(lines) => lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum(),
        Err(_) => 1,
    }
}

/// The height of a block at this column width, split into what pagination needs.
pub fn measure(
    block: &Block,
    style: &PageStyle,
    frame: Frame,
    pictures: &Pictures,
    text_system: &WindowTextSystem,
) -> Metrics {
    let spec = spec(block, style);
    let colors = PageColors::default();
    let width = spec.text_width(frame);
    let mut extra = 0.;
    let (lines, splittable) = match &block.kind {
        BlockKind::Rule => {
            extra = 1.;
            (0, false)
        }
        BlockKind::Image { src, .. } => match pictures.get(src) {
            Some(picture) => {
                extra = picture_size(picture, &spec, frame).1;
                (0, false)
            }
            None => (1, false),
        },
        BlockKind::TableRow { cells } => {
            let gap = style.font_size;
            let n = cells.len().max(1) as f32;
            let cell_width = (width - gap * (n - 1.)) / n;
            let lines = cells
                .iter()
                .map(|cell| {
                    let (text, runs) = runs(cell, style, &spec, &colors);
                    line_count(text, &runs, spec.font_size, cell_width, text_system)
                })
                .max()
                .unwrap_or(1);
            (lines, false)
        }
        _ => {
            let (text, runs) = runs(&block.spans, style, &spec, &colors);
            (
                line_count(text, &runs, spec.font_size, width, text_system),
                true,
            )
        }
    };
    Metrics {
        top: spec.top,
        bottom: spec.bottom,
        line_height: spec.line_height,
        lines,
        extra,
        splittable,
        keep_with_next: matches!(block.kind, BlockKind::Heading(_)),
    }
}

/// What drawing a block needs besides the block.
#[derive(Clone, Copy)]
pub struct Draw<'a> {
    pub style: &'a PageStyle,
    pub colors: &'a PageColors,
    pub frame: Frame,
    pub pictures: &'a Pictures,
    pub on_link: Option<&'a OnLink>,
}

/// Gives the bytes `range` of the text the look `look`, splitting the runs it crosses.
fn mark(runs: Vec<TextRun>, range: std::ops::Range<usize>, look: Look) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0;
    for run in runs {
        let (start, end) = (at, at + run.len);
        at = end;
        let cuts = [
            start,
            range.start.clamp(start, end),
            range.end.clamp(start, end),
            end,
        ];
        for pair in cuts.windows(2) {
            if pair[1] > pair[0] {
                let mut piece = run.clone();
                piece.len = pair[1] - pair[0];
                if pair[0] >= range.start && pair[1] <= range.end {
                    apply(&mut piece, look);
                }
                out.push(piece);
            }
        }
    }
    out
}

/// Search hit: strong yellow. Highlight: a lighter yellow, under the hit when both meet.
fn apply(run: &mut TextRun, look: Look) {
    match look {
        Look::Hit => run.background_color = Some(hsla(40. / 360., 0.95, 0.55, 0.5)),
        Look::Highlight => {
            if run.background_color.is_none() {
                run.background_color = Some(hsla(52. / 360., 0.95, 0.55, 0.28));
            }
        }
        Look::Underline => {
            run.underline = Some(UnderlineStyle {
                thickness: px(1.5),
                color: None,
                wavy: false,
            })
        }
        Look::Strike => {
            run.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            })
        }
    }
}

/// The drawn size of an image: its own size, made smaller to fit the column and the page.
fn picture_size(picture: &Picture, spec: &Spec, frame: Frame) -> (f32, f32) {
    let width = spec.text_width(frame).max(1.);
    let height = (frame.page_height - spec.top - spec.bottom).max(1.);
    let scale = (width / picture.width).min(height / picture.height).min(1.);
    (
        (picture.width * scale).floor(),
        (picture.height * scale).floor(),
    )
}

/// Whether something in the block answers clicks: a link, a passage with a note.
pub fn clickable(block: &Block, marks: &[Mark]) -> bool {
    block.spans.iter().any(|span| span.link.is_some()) || marks.iter().any(|m| m.note.is_some())
}

/// One block as an element, full height. `id` must be unique in the window (the same block
/// can be on two pages side by side); links answer through `on_link`.
/// `marks`: passages of `Block::text()` to mark (search hit, highlights).
pub fn block(id: usize, block: &Block, draw: Draw, marks: &[Mark]) -> AnyElement {
    let Draw {
        style,
        colors,
        frame,
        pictures,
        on_link,
    } = draw;
    let spec = spec(block, style);
    let mut part = 0usize;
    let mut text = |spans: &[Span]| {
        let (text, mut runs) = runs(spans, style, &spec, colors);
        // Only the block's own text (not table cells) is searched and marked.
        let own = std::ptr::eq(spans, block.spans.as_slice());
        let shift = spec.prefix.len();
        let shifted = |range: &std::ops::Range<usize>| range.start + shift..range.end + shift;
        // The hit last, so that it shows over a highlight.
        let mut ordered: Vec<&Mark> = if own {
            marks.iter().collect()
        } else {
            Vec::new()
        };
        ordered.sort_by_key(|m| m.look == Look::Hit);
        for m in &ordered {
            runs = mark(runs, shifted(&m.range), m.look);
        }
        let styled = StyledText::new(text).with_runs(runs);
        part += 1;
        let container = div()
            .text_size(px(spec.font_size))
            .line_height(px(spec.line_height))
            .when(spec.align == Align::Center, |d| d.text_center())
            .when(spec.align == Align::End, |d| d.text_right());
        // Byte ranges of the linked spans, then of the passages that carry a note.
        let mut ranges = Vec::new();
        let mut targets: Vec<Clicked> = Vec::new();
        let mut at = spec.prefix.len();
        for span in spans {
            if let Some(link) = &span.link {
                ranges.push(at..at + span.text.len());
                targets.push(Clicked::Link {
                    href: link.clone(),
                    noteref: span.noteref,
                });
            }
            at += span.text.len();
        }
        for m in &ordered {
            if let Some(note) = &m.note {
                ranges.push(shifted(&m.range));
                targets.push(Clicked::Note(note.clone()));
            }
        }
        match on_link {
            Some(on_link) if !ranges.is_empty() => {
                let on_link = on_link.clone();
                let element_id = ElementId::NamedInteger("link".into(), (id * 64 + part) as u64);
                container.child(InteractiveText::new(element_id, styled).on_click(
                    ranges,
                    move |index, window, cx| {
                        if let Some(clicked) = targets.get(index) {
                            on_link(clicked.clone(), window, cx);
                        }
                    },
                ))
            }
            _ => container.child(styled),
        }
    };
    let body = match &block.kind {
        BlockKind::Heading(_) | BlockKind::Paragraph | BlockKind::Preformatted => {
            text(&block.spans).into_any_element()
        }
        BlockKind::ListItem { marker } => h_flex()
            .items_start()
            .child(
                div()
                    .w(px(spec.marker))
                    .flex_none()
                    .line_height(px(spec.line_height))
                    .text_color(colors.muted)
                    .child(marker.clone()),
            )
            .child(div().flex_1().min_w_0().child(text(&block.spans)))
            .into_any_element(),
        BlockKind::Image { src, .. } if pictures.contains_key(src) => {
            let picture = &pictures[src];
            let (width, height) = picture_size(picture, &spec, frame);
            div()
                .w_full()
                .flex()
                .justify_center()
                .child(
                    img(picture.image.clone())
                        .w(px(width))
                        .h(px(height))
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element()
        }
        BlockKind::Image { alt, .. } => div()
            .w_full()
            .h(px(spec.line_height))
            .line_height(px(spec.line_height))
            .flex()
            .justify_center()
            .text_color(colors.muted)
            .italic()
            .child(if alt.is_empty() {
                "[image]".to_string()
            } else {
                format!("[{alt}]")
            })
            .into_any_element(),
        BlockKind::Rule => div()
            .flex()
            .justify_center()
            .child(div().w(relative(0.3)).h(px(1.)).bg(colors.border))
            .into_any_element(),
        BlockKind::TableRow { cells } => h_flex()
            .items_start()
            .gap(px(style.font_size))
            .children(
                cells
                    .iter()
                    .map(|cell| div().flex_1().min_w_0().child(text(cell))),
            )
            .into_any_element(),
    };
    div()
        .w_full()
        .pt(px(spec.top))
        .pb(px(spec.bottom))
        .pl(px(spec.indent))
        .when(matches!(block.kind, BlockKind::TableRow { .. }), |d| {
            d.border_b_1()
                .border_color(colors.border)
                .pb(px(spec.bottom - 1.))
        })
        .child(
            div()
                .when(block.quote > 0, |d| {
                    d.border_l_2()
                        .border_color(colors.border)
                        .pl(px(spec.quote_pad))
                })
                .when(block.footnote, |d| d.text_color(colors.muted))
                .child(body),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Look, TextRun, mark};
    use gpui_kit::{Hsla, font};

    fn run(len: usize) -> TextRun {
        TextRun {
            len,
            font: font("x"),
            color: Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    #[test]
    fn a_mark_splits_the_runs_it_crosses() {
        let marked = mark(vec![run(5), run(5), run(5)], 3..12, Look::Hit);
        let pieces: Vec<(usize, bool)> = marked
            .iter()
            .map(|r| (r.len, r.background_color.is_some()))
            .collect();
        assert_eq!(
            pieces,
            [(3, false), (2, true), (5, true), (2, true), (3, false)]
        );
    }
}
