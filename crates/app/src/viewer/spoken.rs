//! The lines of a block, for what needs to know the text of a line: going to a passage in
//! the middle of a long paragraph, and telling screen readers what is on the page.

use gpui_kit::*;
use reliure_core::viewer::document::{Block, BlockKind};

use super::page::{self, Frame, PageColors, PageStyle};
use super::paginate::Slice;

/// The text of a block as drawn (indent included) and the byte each line starts at.
fn lines(
    block: &Block,
    style: &PageStyle,
    frame: Frame,
    text_system: &WindowTextSystem,
) -> (String, Vec<usize>) {
    let spec = page::spec(block, style);
    let (text, runs) = page::runs(&block.spans, style, &spec, &PageColors::default());
    let mut starts = vec![0];
    let width = px(spec.text_width(frame).max(1.));
    let shaped = text_system.shape_text(
        text.clone().into(),
        px(spec.font_size),
        &runs,
        Some(width),
        None,
    );
    // A forced line break ends each shaped line but the last.
    let mut at = 0;
    for line in shaped.unwrap_or_default() {
        if at > 0 {
            starts.push(at);
        }
        let glyphs = line.wrap_boundaries().iter();
        starts.extend(glyphs.map(|b| at + line.runs()[b.run_ix].glyphs[b.glyph_ix].index));
        at += line.len() + 1;
    }
    (text, starts)
}

/// The line that shows this byte of `Block::text()`, and its distance from the block's top.
pub fn line_of(
    block: &Block,
    byte: usize,
    style: &PageStyle,
    frame: Frame,
    text_system: &WindowTextSystem,
) -> (usize, f32) {
    let spec = page::spec(block, style);
    let (_, starts) = lines(block, style, frame, text_system);
    let line = starts.partition_point(|start| *start <= byte + spec.prefix.len()) - 1;
    (line, spec.top + line as f32 * spec.line_height)
}

/// The text of the part of a block that is on a page.
pub fn on_page(
    block: &Block,
    slice: &Slice,
    style: &PageStyle,
    frame: Frame,
    text_system: &WindowTextSystem,
) -> String {
    if slice.first_line == 0 && slice.end_line.is_none() {
        return whole(block);
    }
    let (text, starts) = lines(block, style, frame, text_system);
    let byte = |line: usize| starts.get(line).copied().unwrap_or(text.len());
    let end = slice.end_line.map_or(text.len(), byte);
    text[byte(slice.first_line).min(end)..end].trim().into()
}

/// What is said of a whole block.
pub fn whole(block: &Block) -> String {
    match &block.kind {
        BlockKind::Image { alt, .. } => alt.clone(),
        BlockKind::ListItem { marker } => format!("{marker} {}", block.text()),
        BlockKind::TableRow { cells } => {
            let cells = cells
                .iter()
                .map(|cell| cell.iter().map(|span| span.text.as_str()).collect());
            cells.collect::<Vec<String>>().join(" | ")
        }
        _ => block.text(),
    }
}

/// Exposes a drawn block to screen readers. `id` as in `page::block`.
/// `clickable`: it has links or notes, and GPUI already exposes the text of those.
pub fn exposed(
    element: Div,
    id: usize,
    block: &Block,
    text: String,
    clickable: bool,
) -> Stateful<Div> {
    let element = element.id(("block", id));
    if let BlockKind::Image { .. } = &block.kind {
        return element.role(Role::Image).aria_label(text);
    }
    if text.trim().is_empty() || matches!(block.kind, BlockKind::Rule) {
        return element;
    }
    match &block.kind {
        BlockKind::Heading(level) => element
            .role(Role::Heading)
            .aria_level(usize::from(*level))
            .aria_label(text),
        BlockKind::TableRow { .. } => element.role(Role::Label).aria_value(text),
        _ if clickable => element,
        _ => element.role(Role::Label).aria_value(text),
    }
}

#[cfg(test)]
mod tests {
    use super::whole;
    use reliure_core::viewer::document;

    #[test]
    fn every_kind_of_block_can_be_said() {
        let doc = document::parse(
            br#"<h2>Titre</h2><p>Un <b>mot</b>.</p><ol><li>premier</li></ol>
            <table><tr><td>A</td><td>B</td></tr></table><img src="i.png" alt="Une image"/>"#,
        );
        let said: Vec<String> = doc.blocks.iter().map(whole).collect();
        assert_eq!(
            said,
            ["Titre", "Un mot.", "1. premier", "A | B", "Une image"]
        );
    }
}
