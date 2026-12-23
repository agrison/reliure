//! Finding KOReader's highlights in the book open in the viewer. The library keeps their
//! text and chapter title, not their place, so each one is looked for by its text: first in
//! the chapters whose table of contents title matches, then everywhere. Case, accents and
//! white space are ignored, with the rule of the search in the book.

use std::ops::Range;

use super::Book;
use super::document::Document;
use super::search::folded;

/// Where a highlight was found: its chapter, and the bytes of `Block::text()` it covers in
/// each block it crosses, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub chapter: usize,
    pub spans: Vec<(usize, Range<usize>)>,
}

/// What a highlight is looked for by.
pub struct Wanted<'a> {
    pub text: &'a str,
    /// Title of its chapter on the reader, as KOReader wrote it.
    pub chapter: &'a str,
}

/// Characters looked for when the whole text is not found (cut by the reader, another
/// edition): the start of the highlight, marked to the end of its block.
const PREFIX: usize = 60;

/// A highlight shorter than this (in folded characters) is too common to place.
const SHORTEST: usize = 3;

/// The chapter's text folded and white space collapsed, one character at a time, with the
/// block and bytes it came from (`None` between two blocks).
struct Hay {
    chars: Vec<char>,
    origin: Vec<Option<(usize, usize, usize)>>,
}

impl Hay {
    fn new(doc: &Document) -> Hay {
        let mut hay = Hay {
            chars: Vec::new(),
            origin: Vec::new(),
        };
        for (index, block) in doc.blocks.iter().enumerate() {
            for (c, start, end) in folded(&block.text()) {
                if c.is_whitespace() {
                    hay.space();
                } else {
                    hay.chars.push(c);
                    hay.origin.push(Some((index, start, end)));
                }
            }
            hay.space();
        }
        hay
    }

    /// One space, never two in a row.
    fn space(&mut self) {
        if self.chars.last().is_some_and(|c| *c != ' ') {
            self.chars.push(' ');
            self.origin.push(None);
        }
    }

    fn find(&self, needle: &[char]) -> Option<usize> {
        if needle.is_empty() || needle.len() > self.chars.len() {
            return None;
        }
        self.chars.windows(needle.len()).position(|w| w == needle)
    }

    /// The blocks and bytes of the characters `first..=last`.
    fn spans(&self, first: usize, last: usize) -> Vec<(usize, Range<usize>)> {
        let mut spans: Vec<(usize, Range<usize>)> = Vec::new();
        for (block, start, end) in self.origin[first..=last].iter().flatten() {
            match spans.last_mut() {
                Some((b, range)) if b == block => range.end = *end,
                _ => spans.push((*block, *start..*end)),
            }
        }
        spans
    }

    /// The bytes from character `first` to the end of its block.
    fn to_block_end(&self, first: usize, doc: &Document) -> Vec<(usize, Range<usize>)> {
        let Some(Some((block, start, _))) = self.origin.get(first) else {
            return Vec::new();
        };
        let end = doc.blocks.get(*block).map_or(*start, |b| b.text().len());
        vec![(*block, *start..end)]
    }
}

/// `text` folded, white space collapsed and trimmed.
fn needle(text: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for (c, _, _) in folded(text) {
        if c.is_whitespace() {
            if out.last().is_some_and(|l| *l != ' ') {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    if out.last() == Some(&' ') {
        out.pop();
    }
    out
}

/// Where `needle` is in the chapter: the whole text, else its start.
fn place_in(doc: &Document, hay: &Hay, needle: &[char]) -> Option<Vec<(usize, Range<usize>)>> {
    if let Some(first) = hay.find(needle) {
        return Some(hay.spans(first, first + needle.len() - 1));
    }
    if needle.len() > PREFIX {
        let first = hay.find(&needle[..PREFIX])?;
        return Some(hay.to_block_end(first, doc));
    }
    None
}

impl Book {
    /// Places each wanted highlight, `None` for those not found. Each chapter is read at most
    /// twice: once for the highlights of its title, once for the others; one that cannot be
    /// read is skipped.
    pub fn place(&mut self, wanted: &[Wanted]) -> Vec<Option<Placed>> {
        let needles: Vec<Vec<char>> = wanted.iter().map(|w| needle(w.text)).collect();
        let titles: Vec<Vec<char>> = wanted.iter().map(|w| needle(w.chapter)).collect();
        let mut placed: Vec<Option<Placed>> = vec![None; wanted.len()];
        let chapter_titles: Vec<Vec<Vec<char>>> = (0..self.chapters.len())
            .map(|chapter| {
                self.toc
                    .iter()
                    .filter(|entry| entry.chapter == chapter)
                    .map(|entry| needle(&entry.title))
                    .collect()
            })
            .collect();
        for by_title in [true, false] {
            for (chapter, chapter_titles) in chapter_titles.iter().enumerate() {
                let todo: Vec<usize> = (0..wanted.len())
                    .filter(|i| placed[*i].is_none() && needles[*i].len() >= SHORTEST)
                    .filter(|i| !by_title || chapter_titles.contains(&titles[*i]))
                    .collect();
                if todo.is_empty() {
                    continue;
                }
                let Ok(doc) = self.blocks(chapter) else {
                    continue;
                };
                let hay = Hay::new(&doc);
                for i in todo {
                    if let Some(spans) = place_in(&doc, &hay, &needles[i]) {
                        placed[i] = Some(Placed { chapter, spans });
                    }
                }
            }
        }
        placed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::document::parse;

    fn place(html: &str, text: &str) -> Option<Vec<(usize, Range<usize>)>> {
        let doc = parse(html.as_bytes());
        place_in(&doc, &Hay::new(&doc), &needle(text))
    }

    #[test]
    fn a_highlight_is_found_whatever_its_case_accents_and_spaces() {
        let html = "<p>Il était une fois, dans un royaume lointain.</p>";
        let spans = place(html, "ETAIT  une\nfois").unwrap();
        let doc = parse(html.as_bytes());
        let text = doc.blocks[0].text();
        assert_eq!(spans.len(), 1);
        assert_eq!(&text[spans[0].1.clone()], "était une fois");
        assert!(place(html, "un château").is_none());
    }

    #[test]
    fn a_highlight_across_paragraphs_marks_each_of_them() {
        let html = "<p>Fin du premier.</p><p>Début du second, puis la suite.</p>";
        let spans = place(html, "premier.\nDébut du second").unwrap();
        assert_eq!(spans, vec![(0, 7..15), (1, 0..16)]);
    }

    #[test]
    fn a_highlight_cut_short_is_found_by_its_start() {
        let long = "a".repeat(10) + &" mot".repeat(40);
        let html = format!("<p>{long}</p><p>autre</p>");
        let mut text = long.clone();
        text.push_str(" et une fin qui n'est pas dans ce livre");
        let spans = place(&html, &text).unwrap();
        assert_eq!(spans, vec![(0, 0..long.len())]);
    }
}
