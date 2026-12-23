//! Finding a text in the book open in the viewer: case and accents ignored, with the rule of
//! sorting (`collate`). Works on the blocks as the viewer shows them, so a hit is a place the
//! viewer can go to.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use super::Book;
use super::document::Document;
use crate::collate::fold_into;

/// A place where the text was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub chapter: usize,
    pub block: usize,
    /// Byte range of the match in `Block::text()`.
    pub start: usize,
    pub end: usize,
    /// Some text around it, white space collapsed.
    pub before: String,
    pub matched: String,
    pub after: String,
}

/// Characters of context on each side of a hit.
const CONTEXT: usize = 40;

/// `text` folded, each folded character with the byte range of the character it came from.
pub(super) fn folded(text: &str) -> Vec<(char, usize, usize)> {
    let mut out = Vec::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        for d in c.nfd().filter(|d| !is_combining_mark(*d)) {
            fold_into(d, &mut |f| out.push((f, at, end)));
        }
    }
    out
}

/// The hits of `query` in one chapter, at most `limit`.
pub fn find(doc: &Document, chapter: usize, query: &str, limit: usize) -> Vec<Hit> {
    let needle: Vec<char> = folded(query.trim())
        .into_iter()
        .map(|(c, _, _)| c)
        .collect();
    let mut hits = Vec::new();
    if needle.is_empty() {
        return hits;
    }
    for (index, block) in doc.blocks.iter().enumerate() {
        let text = block.text();
        let hay = folded(&text);
        let mut from = 0;
        while from + needle.len() <= hay.len() && hits.len() < limit {
            let Some(found) = hay[from..]
                .windows(needle.len())
                .position(|w| w.iter().map(|(c, _, _)| *c).eq(needle.iter().copied()))
            else {
                break;
            };
            let first = from + found;
            let last = first + needle.len() - 1;
            let (start, end) = (hay[first].1, hay[last].2);
            hits.push(Hit {
                chapter,
                block: index,
                start,
                end,
                before: context(&text[..start], true),
                matched: collapse(&text[start..end]),
                after: context(&text[end..], false),
            });
            from = last + 1;
        }
        if hits.len() >= limit {
            break;
        }
    }
    hits
}

/// The hit an excerpt of the library's text search shows: the one whose surroundings appear
/// in the excerpt, else the first.
pub fn closest(hits: &[Hit], excerpt: &str) -> Option<usize> {
    let fold = |text: &str| -> String { folded(text).into_iter().map(|(c, _, _)| c).collect() };
    let excerpt = fold(&collapse(excerpt));
    let edge = |text: &str, tail: bool| -> String {
        let text = text.trim_matches(|c: char| c == '…' || c.is_whitespace());
        let count = text.chars().count();
        if tail {
            text.chars().skip(count.saturating_sub(12)).collect()
        } else {
            text.chars().take(12).collect()
        }
    };
    let keys = |hit: &Hit| {
        let (before, after) = (edge(&hit.before, true), edge(&hit.after, false));
        let sep = |side: &str, text: &str| {
            if side.ends_with(' ') || text.starts_with(' ') {
                " "
            } else {
                ""
            }
        };
        [
            format!(
                "{before}{}{}{}{after}",
                sep(&hit.before, ""),
                hit.matched,
                sep("", &hit.after)
            ),
            format!("{}{}{after}", hit.matched, sep("", &hit.after)),
            format!("{before}{}{}", sep(&hit.before, ""), hit.matched),
        ]
    };
    for strength in 0..3 {
        if let Some(index) = hits
            .iter()
            .position(|hit| excerpt.contains(&fold(&collapse(&keys(hit)[strength]))))
        {
            return Some(index);
        }
    }
    (!hits.is_empty()).then_some(0)
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The end (or the start) of `text`, about `CONTEXT` characters, white space collapsed;
/// the space that separates it from the match is kept.
fn context(text: &str, before: bool) -> String {
    let collapsed = collapse(text);
    let count = collapsed.chars().count();
    let mut cut = if count <= CONTEXT {
        collapsed
    } else if before {
        let end: String = collapsed.chars().skip(count - CONTEXT).collect();
        format!("…{end}")
    } else {
        let start: String = collapsed.chars().take(CONTEXT).collect();
        format!("{start}…")
    };
    if cut.is_empty() {
        return cut;
    }
    if before && text.ends_with(char::is_whitespace) {
        cut.push(' ');
    } else if !before && text.starts_with(char::is_whitespace) {
        cut.insert(0, ' ');
    }
    cut
}

impl Book {
    /// The hits of `query` in every chapter of the reading order, at most `limit`.
    /// A chapter that cannot be read is skipped.
    pub fn search(&mut self, query: &str, limit: usize) -> Vec<Hit> {
        let mut hits = Vec::new();
        for chapter in 0..self.chapters.len() {
            if hits.len() >= limit {
                break;
            }
            if let Ok(doc) = self.blocks(chapter) {
                hits.extend(find(&doc, chapter, query, limit - hits.len()));
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::document::parse;

    #[test]
    fn case_accents_and_ligatures_are_ignored() {
        let doc = parse(
            "<p>L'ŒUVRE de l'été : une œuvre, puis encore une Oeuvre.</p><p>Rien ici.</p>"
                .as_bytes(),
        );
        let hits = find(&doc, 2, "oeuvre", 10);
        let matched: Vec<&str> = hits.iter().map(|h| h.matched.as_str()).collect();
        assert_eq!(matched, ["ŒUVRE", "œuvre", "Oeuvre"]);
        let text = doc.blocks[0].text();
        assert_eq!(&text[hits[1].start..hits[1].end], "œuvre");
        assert_eq!((hits[0].chapter, hits[0].block), (2, 0));
        assert_eq!(find(&doc, 0, "ETE", 10)[0].matched, "été");
        assert_eq!(find(&doc, 0, "oeuvre", 2).len(), 2);
        assert!(find(&doc, 0, "  ", 10).is_empty());
    }

    #[test]
    fn the_hit_of_an_excerpt_is_found_by_its_surroundings() {
        let doc = parse(
            "<p>Le relieur cousait. Plus tard, le relieur allumait sa lampe.</p>\
             <p>Enfin le relieur dormait.</p>"
                .as_bytes(),
        );
        let hits = find(&doc, 0, "relieur", 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(closest(&hits, "…tard, le RELIEUR allumait sa…"), Some(1));
        assert_eq!(closest(&hits, "Enfin le relieur dormait."), Some(2));
        assert_eq!(closest(&hits, "nothing alike"), Some(0));
        assert_eq!(closest(&[], "x"), None);
    }

    #[test]
    fn the_context_is_cut_around_the_hit() {
        let long = "mot ".repeat(30);
        let doc = parse(format!("<p>{long}cible {long}</p>").as_bytes());
        let hit = &find(&doc, 0, "cible", 10)[0];
        assert!(hit.before.starts_with('…') && hit.after.ends_with('…'));
        assert_eq!(hit.before.chars().count(), CONTEXT + 2);
        assert!(hit.before.ends_with(' ') && hit.after.starts_with(' '));
        // Inside a word, nothing is added.
        let doc = parse(b"<p>Nonbreaking</p>");
        let hit = &find(&doc, 0, "break", 10)[0];
        assert_eq!((hit.before.as_str(), hit.after.as_str()), ("Non", "ing"));
    }
}
