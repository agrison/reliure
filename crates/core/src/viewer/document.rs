//! A chapter's XHTML turned into a flat list of blocks the viewer can lay out and paginate.
//!
//! Flat on purpose: a position in the book is (chapter, block, character), and pagination
//! walks blocks one after another. Nesting survives as numbers (`quote`, `list` depth).
//! The reader is tolerant: unclosed tags, unknown elements and HTML entities are fine; a
//! damaged file gives the blocks read before the damage.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::html_unescape;
use super::style::Decl;
use crate::formats::epub::text::decode;

/// Inline styles of a run of text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub sup: bool,
    pub sub: bool,
    pub code: bool,
}

/// A run of text with the same marks and link.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Span {
    /// May contain `\n` for a `<br>`.
    pub text: String,
    pub marks: Marks,
    /// As written in the document: relative to the chapter.
    pub link: Option<String>,
    /// A link to a note (`epub:type="noteref"`).
    pub noteref: bool,
    /// `class` of the innermost inline element, for the publisher's styles.
    pub class: String,
    /// Bold and italic from the publisher's styles (`style::apply`), kept apart so they can
    /// be ignored.
    pub publisher: Marks,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    /// The first block of a list item; following blocks of the same item are paragraphs at
    /// the same `list` depth.
    ListItem {
        marker: String,
    },
    Preformatted,
    Image {
        /// Relative to the chapter.
        src: String,
        alt: String,
    },
    Rule,
    TableRow {
        cells: Vec<Vec<Span>>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub spans: Vec<Span>,
    /// Number of `<blockquote>` around it.
    pub quote: u8,
    /// Number of lists around it.
    pub list: u8,
    /// Inside a footnote (`<aside epub:type="footnote">` and the like).
    pub footnote: bool,
    /// Tag and `class` of the element that made the block, for the publisher's styles.
    pub tag: String,
    pub class: String,
    /// Its `style` attribute.
    pub style: String,
    /// What the publisher's styles say about it, once `style::apply` ran.
    pub publisher: Option<Decl>,
}

impl Block {
    /// The text of the block, marks dropped.
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, Default)]
pub struct Document {
    pub blocks: Vec<Block>,
    /// `id` → index of the block that holds the element, or the next block.
    pub anchors: HashMap<String, usize>,
    /// `<title>`, else the first heading.
    pub title: Option<String>,
    /// `href` of the `<link rel="stylesheet">`, relative to the chapter.
    pub stylesheets: Vec<String>,
    /// Content of the `<style>` elements.
    pub styles: Vec<String>,
}

/// An element still open.
struct Open {
    name: String,
    class: String,
    style: String,
    href: Option<String>,
    noteref: bool,
    footnote: bool,
}

/// Elements whose content is never shown.
const HIDDEN: &[&str] = &[
    "head", "script", "noscript", "template", "svg", "math", "button",
];

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "li"
            | "dt"
            | "dd"
            | "blockquote"
            | "pre"
            | "section"
            | "article"
            | "aside"
            | "header"
            | "footer"
            | "nav"
            | "main"
            | "figure"
            | "figcaption"
            | "center"
            | "address"
            | "ul"
            | "ol"
            | "dl"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "td"
            | "th"
            | "caption"
            | "body"
            | "hgroup"
            | "details"
            | "summary"
    )
}

#[derive(Default)]
struct Parser {
    doc: Document,
    stack: Vec<Open>,
    spans: Vec<Span>,
    /// Ids met since the last block was written.
    pending_ids: Vec<String>,
    /// Ordered lists: the next number, per open list (`None` for `<ul>`).
    lists: Vec<Option<u32>>,
    /// The marker waiting for the first block of the current `<li>`.
    marker: Option<String>,
    /// The table row being read.
    row: Option<Vec<Vec<Span>>>,
    /// Inside `<title>` / `<style>`: their text is collected.
    title: Option<String>,
    style: Option<String>,
    /// Depth inside a hidden element (0 when visible).
    hidden: usize,
}

/// Parses a chapter. Never fails.
pub fn parse(bytes: &[u8]) -> Document {
    let (xml, _) = decode(bytes);
    let mut reader = Reader::from_str(&xml);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.expand_empty_elements = true;
    let mut p = Parser::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => p.start(&e),
            Ok(Event::End(e)) => p.end(&e.local_name().as_ref().to_lowercase()),
            Ok(Event::Text(t)) => p.text(&html_unescape(&t)),
            Ok(Event::CData(t)) => p.text(&t),
            Ok(Event::GeneralRef(r)) => p.text(&super::reference(&r)),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    p.flush();
    if p.doc.title.is_none() {
        p.doc.title = p
            .doc
            .blocks
            .iter()
            .find(|b| matches!(b.kind, BlockKind::Heading(_)))
            .map(|b| collapse(&b.text()));
    }
    p.doc
}

fn attribute(e: &BytesStart, name: &str) -> String {
    for attr in e.attributes().with_checks(false).flatten() {
        if attr.key.local_name().as_ref() == name {
            return html_unescape(&attr.value);
        }
    }
    String::new()
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Parser {
    fn start(&mut self, e: &BytesStart) {
        let name = e.local_name().as_ref().to_lowercase();
        if self.hidden > 0 {
            if name == "image" {
                // A cover is often an <svg> holding an <image>.
                self.image(&attribute(e, "href"), "");
            }
            self.hidden += 1;
            return;
        }
        match name.as_str() {
            "title" if self.title.is_none() && self.doc.title.is_none() => {
                self.title = Some(String::new());
            }
            "style" => self.style = Some(String::new()),
            "link" if attribute(e, "rel").to_lowercase().contains("stylesheet") => {
                let href = attribute(e, "href");
                if !href.is_empty() {
                    self.doc.stylesheets.push(href);
                }
            }
            _ => {}
        }
        if name == "head" {
            // <title>, <style> and <link> are read from inside it: not hidden.
            self.stack.push(self.open(&name, e));
            return;
        }
        if HIDDEN.contains(&name.as_str()) {
            self.hidden = 1;
            return;
        }
        let id = attribute(e, "id");
        if is_block(&name) {
            self.flush();
        }
        if !id.is_empty() {
            self.pending_ids.push(id);
        }
        match name.as_str() {
            "ul" => self.lists.push(None),
            "ol" => {
                let start = attribute(e, "start").trim().parse().unwrap_or(1);
                self.lists.push(Some(start));
            }
            "li" => {
                self.marker = Some(match self.lists.last_mut() {
                    Some(Some(next)) => {
                        let marker = format!("{next}.");
                        *next += 1;
                        marker
                    }
                    _ => "•".to_string(),
                });
            }
            "tr" => self.row = Some(Vec::new()),
            "td" | "th" => {
                if let Some(row) = self.row.as_mut() {
                    row.push(Vec::new());
                }
            }
            "br" => self.push_text("\n"),
            "hr" => self.push_block(BlockKind::Rule, Vec::new()),
            "img" => self.image(&attribute(e, "src"), &attribute(e, "alt")),
            _ => {}
        }
        let open = self.open(&name, e);
        self.stack.push(open);
    }

    fn open(&self, name: &str, e: &BytesStart) -> Open {
        let types = attribute(e, "type").to_lowercase();
        let href = (name == "a")
            .then(|| attribute(e, "href"))
            .filter(|h| !h.is_empty());
        Open {
            name: name.to_string(),
            class: attribute(e, "class"),
            style: if is_block(name) {
                attribute(e, "style")
            } else {
                String::new()
            },
            noteref: href.is_some() && types.contains("noteref"),
            href,
            footnote: ["footnote", "endnote", "rearnote", "note"]
                .iter()
                .any(|t| types.split_whitespace().any(|x| x == *t)),
        }
    }

    fn end(&mut self, name: &str) {
        if self.hidden > 0 {
            self.hidden -= 1;
            return;
        }
        match name {
            "title" => {
                if let Some(title) = self.title.take() {
                    let title = collapse(&title);
                    if !title.is_empty() {
                        self.doc.title = Some(title);
                    }
                }
            }
            "style" => {
                if let Some(style) = self.style.take() {
                    self.doc.styles.push(style);
                }
            }
            _ => {}
        }
        if is_block(name) {
            self.flush();
        }
        match name {
            "ul" | "ol" => {
                self.lists.pop();
            }
            "tr" => {
                if let Some(cells) = self.row.take()
                    && cells.iter().any(|cell| !cell.is_empty())
                {
                    self.push_block(BlockKind::TableRow { cells }, Vec::new());
                }
            }
            _ => {}
        }
        // Close up to the matching element (tolerates a missing end tag in between).
        if let Some(index) = self.stack.iter().rposition(|o| o.name == name) {
            self.stack.truncate(index);
        }
    }

    fn text(&mut self, text: &str) {
        if let Some(title) = self.title.as_mut() {
            title.push_str(text);
            return;
        }
        if let Some(style) = self.style.as_mut() {
            style.push_str(text);
            return;
        }
        if self.hidden > 0 || self.stack.iter().any(|o| o.name == "head") {
            return;
        }
        if self.in_tag("pre") {
            self.push_text(text);
            return;
        }
        // White space collapsed as a browser does; the block is trimmed when written.
        let mut collapsed = String::with_capacity(text.len());
        let mut space = self
            .spans
            .last()
            .is_none_or(|s| s.text.ends_with([' ', '\n']));
        for c in text.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                if !space {
                    collapsed.push(' ');
                    space = true;
                }
            } else {
                collapsed.push(c);
                space = false;
            }
        }
        if !collapsed.is_empty() {
            self.push_text(&collapsed);
        }
    }

    fn in_tag(&self, name: &str) -> bool {
        self.stack.iter().any(|o| o.name == name)
    }

    /// Adds text with the marks and link of the open elements, merged into the last span when
    /// they are the same.
    fn push_text(&mut self, text: &str) {
        let mut marks = Marks::default();
        let (mut link, mut noteref, mut class) = (None, false, String::new());
        for open in &self.stack {
            match open.name.as_str() {
                "b" | "strong" | "th" => marks.bold = true,
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {}
                "i" | "em" | "cite" | "dfn" | "var" => marks.italic = true,
                "u" | "ins" => marks.underline = true,
                "s" | "strike" | "del" => marks.strike = true,
                "sup" => marks.sup = true,
                "sub" => marks.sub = true,
                "code" | "kbd" | "samp" | "tt" => marks.code = true,
                _ => {}
            }
            if let Some(href) = &open.href {
                link = Some(href.clone());
                noteref = open.noteref;
            }
            if !is_block(&open.name) && !open.class.is_empty() {
                class = open.class.clone();
            }
        }
        if let Some(last) = self.spans.last_mut()
            && last.marks == marks
            && last.link == link
            && last.class == class
        {
            last.text.push_str(text);
            return;
        }
        self.spans.push(Span {
            text: text.to_string(),
            marks,
            link,
            noteref,
            class,
            publisher: Marks::default(),
        });
    }

    fn image(&mut self, src: &str, alt: &str) {
        if src.is_empty() {
            return;
        }
        self.flush();
        self.push_block(
            BlockKind::Image {
                src: src.to_string(),
                alt: alt.to_string(),
            },
            Vec::new(),
        );
    }

    /// Writes the text read so far as a block (or into the current table cell).
    fn flush(&mut self) {
        let mut spans = std::mem::take(&mut self.spans);
        let pre = self.in_tag("pre");
        if !pre {
            trim(&mut spans);
        }
        if spans.is_empty() {
            return;
        }
        if let Some(cell) = self.row.as_mut().and_then(|row| row.last_mut()) {
            if !cell.is_empty() {
                cell.push(Span {
                    text: " ".into(),
                    ..Span::default()
                });
            }
            cell.extend(spans);
            return;
        }
        let heading = self.stack.iter().rev().find_map(|o| match o.name.as_str() {
            "h1" => Some(1),
            "h2" => Some(2),
            "h3" => Some(3),
            "h4" => Some(4),
            "h5" => Some(5),
            "h6" => Some(6),
            _ => None,
        });
        let kind = if pre {
            BlockKind::Preformatted
        } else if let Some(level) = heading {
            BlockKind::Heading(level)
        } else if let Some(marker) = self.marker.take() {
            BlockKind::ListItem { marker }
        } else {
            BlockKind::Paragraph
        };
        self.push_block(kind, spans);
    }

    fn push_block(&mut self, kind: BlockKind, spans: Vec<Span>) {
        let index = self.doc.blocks.len();
        for id in self.pending_ids.drain(..) {
            self.doc.anchors.entry(id).or_insert(index);
        }
        let element = self.stack.iter().rev().find(|o| is_block(&o.name));
        let count = |names: &[&str]| {
            self.stack
                .iter()
                .filter(|o| names.contains(&o.name.as_str()))
                .count()
                .min(u8::MAX as usize) as u8
        };
        self.doc.blocks.push(Block {
            kind,
            spans,
            quote: count(&["blockquote"]),
            list: count(&["ul", "ol"]),
            footnote: self.stack.iter().any(|o| o.footnote),
            tag: element.map(|o| o.name.clone()).unwrap_or_default(),
            class: element.map(|o| o.class.clone()).unwrap_or_default(),
            style: element.map(|o| o.style.clone()).unwrap_or_default(),
            publisher: None,
        });
    }
}

/// Removes the spaces at both ends of a block, and the spans left empty.
fn trim(spans: &mut Vec<Span>) {
    while let Some(first) = spans.first_mut() {
        let trimmed = first.text.trim_start_matches([' ', '\n']).len();
        first.text.replace_range(..first.text.len() - trimmed, "");
        if first.text.is_empty() {
            spans.remove(0);
        } else {
            break;
        }
    }
    while let Some(last) = spans.last_mut() {
        let len = last.text.trim_end_matches([' ', '\n']).len();
        last.text.truncate(len);
        if last.text.is_empty() {
            spans.pop();
        } else {
            break;
        }
    }
}
