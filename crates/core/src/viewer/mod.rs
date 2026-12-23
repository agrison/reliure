//! Reading an EPUB inside Reliure (VIEWER.md): the book opened for reading, its chapters in
//! reading order and its table of contents. The content of an EPUB is untrusted: every path is
//! resolved inside the archive and every read is bounded.

pub mod annotations;
pub mod document;
pub mod position;
pub mod search;
pub mod style;
mod toc;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};

use crate::formats::epub::text::{clean_path, resolve_href};
use crate::formats::epub::{Archive, opf};

/// A document of the reading order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    /// Path inside the archive.
    pub path: String,
    /// `false` for the documents the spine marks `linear="no"` (notes, pop-ups): reachable by
    /// links, skipped when turning pages.
    pub linear: bool,
    /// Uncompressed size announced by the archive, to estimate the progress through the book.
    pub size: u64,
}

/// An entry of the table of contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    pub title: String,
    /// 0 for the top level.
    pub level: usize,
    /// Index in `Book::chapters`.
    pub chapter: usize,
    /// The `id` targeted inside the chapter, if any.
    pub anchor: Option<String>,
}

/// An image of a chapter, read from the archive, with its size in pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A chapter ready to lay out: its blocks, styled, and its images by `src` as written.
#[derive(Debug, Default)]
pub struct LoadedChapter {
    pub doc: document::Document,
    pub pictures: HashMap<String, Picture>,
}

/// An image wider or taller than this is not shown (its text alternative is).
const MAX_PICTURE_SIDE: u32 = 12_000;
/// Total bytes of the images kept for one chapter; past it, the next ones show their text.
const MAX_CHAPTER_PICTURES: usize = 192 << 20;
/// A style sheet bigger than this is skipped.
const MAX_STYLESHEET: usize = 2 << 20;

/// An EPUB opened for reading. Keeps the archive open: chapters and images are read on demand.
pub struct Book {
    archive: Archive,
    pub chapters: Vec<Chapter>,
    pub toc: Vec<TocEntry>,
    /// Style sheets already read, by archive path: books share one sheet between chapters.
    sheets: HashMap<String, Arc<Vec<style::Rule>>>,
}

impl Book {
    /// Opens an EPUB. A damaged file still opens as long as one chapter can be found.
    pub fn open(path: &Path) -> Result<Book> {
        let mut archive =
            Archive::open(path).map_err(|error| anyhow!("not a readable EPUB: {error:#}"))?;
        let (package, opf_path) = archive.package().unwrap_or_default();
        let mut chapters = Vec::new();
        for item in package.reading_order() {
            let path = resolve_href(&opf_path, &item.href);
            let Some(index) = archive.find(&path) else {
                continue;
            };
            let path = archive.name(index).to_string();
            if chapters.iter().any(|c: &Chapter| c.path == path) {
                continue;
            }
            let size = archive.announced_size(index);
            chapters.push(Chapter {
                path,
                linear: item.linear,
                size,
            });
        }
        if chapters.is_empty() {
            chapters = documents_in_archive(&mut archive);
        }
        if chapters.is_empty() {
            bail!("no chapter found in this EPUB");
        }
        let mut book = Book {
            archive,
            chapters,
            toc: Vec::new(),
            sheets: HashMap::new(),
        };
        book.toc = book.read_toc(&package, &opf_path);
        Ok(book)
    }

    /// The bytes of a chapter.
    pub fn chapter_bytes(&mut self, index: usize) -> Result<Vec<u8>> {
        let chapter = self
            .chapters
            .get(index)
            .ok_or_else(|| anyhow!("no chapter {index}"))?;
        let path = chapter.path.clone();
        self.archive.read(&path)
    }

    /// Reads, parses and styles a chapter: its blocks as the viewer numbers them.
    pub fn blocks(&mut self, index: usize) -> Result<document::Document> {
        let bytes = self.chapter_bytes(index)?;
        let path = self.chapters[index].path.clone();
        let mut doc = document::parse(&bytes);
        let mut rules = Vec::new();
        for href in doc.stylesheets.clone() {
            rules.extend(self.sheet(&path, &href).iter().cloned());
        }
        for css in &doc.styles {
            rules.extend(style::parse(css));
        }
        style::apply(&mut doc, &rules);
        Ok(doc)
    }

    /// Reads, parses and styles a chapter, with its images.
    pub fn load(&mut self, index: usize) -> Result<LoadedChapter> {
        let doc = self.blocks(index)?;
        let path = self.chapters[index].path.clone();
        let mut pictures = HashMap::new();
        let mut total = 0;
        for block in &doc.blocks {
            let document::BlockKind::Image { src, .. } = &block.kind else {
                continue;
            };
            if pictures.contains_key(src) || total >= MAX_CHAPTER_PICTURES {
                continue;
            }
            let Ok(bytes) = self.resource(&path, src) else {
                continue;
            };
            if let Some((width, height)) = picture_size(&bytes) {
                total += bytes.len();
                pictures.insert(
                    src.clone(),
                    Picture {
                        bytes,
                        width,
                        height,
                    },
                );
            }
        }
        Ok(LoadedChapter { doc, pictures })
    }

    /// The rules of a linked style sheet, read once per book. An unreadable sheet has none.
    fn sheet(&mut self, document: &str, href: &str) -> Arc<Vec<style::Rule>> {
        let Some(path) = inside_path(document, href) else {
            return Arc::default();
        };
        if let Some(rules) = self.sheets.get(&path) {
            return rules.clone();
        }
        let rules = match self.archive.read(&path) {
            Ok(bytes) if bytes.len() <= MAX_STYLESHEET => {
                Arc::new(style::parse(&String::from_utf8_lossy(&bytes)))
            }
            _ => Arc::default(),
        };
        self.sheets.insert(path, rules.clone());
        rules
    }

    /// A file cited by a document (image, style sheet), `href` being relative to that document.
    /// Anything that would leave the archive is refused.
    pub fn resource(&mut self, document: &str, href: &str) -> Result<Vec<u8>> {
        let path = inside_path(document, href)
            .ok_or_else(|| anyhow!("{href:?} points outside the book"))?;
        self.archive.read(&path)
    }

    /// Where a link of a document leads: (chapter, anchor). `None` for an external link or a
    /// file that is not a chapter.
    pub fn link_target(&self, document: &str, href: &str) -> Option<(usize, Option<String>)> {
        if href.contains("://") || href.starts_with("mailto:") {
            return None;
        }
        let anchor = href
            .split_once('#')
            .map(|(_, a)| a.to_string())
            .filter(|a| !a.is_empty());
        let file = href.split('#').next().unwrap_or_default();
        let path = if file.is_empty() {
            clean_path(document)
        } else {
            inside_path(document, file)?
        };
        let chapter = self.chapter_of(&path)?;
        Some((chapter, anchor))
    }

    /// The chapter stored at this archive path (case ignored, as `Archive::find` does).
    pub fn chapter_of(&self, path: &str) -> Option<usize> {
        let path = clean_path(path);
        self.chapters
            .iter()
            .position(|c| clean_path(&c.path) == path)
            .or_else(|| {
                let lower = path.to_lowercase();
                self.chapters
                    .iter()
                    .position(|c| clean_path(&c.path).to_lowercase() == lower)
            })
    }

    fn read_toc(&mut self, package: &opf::Package, opf_path: &str) -> Vec<TocEntry> {
        let sources = [
            package.nav_href().map(|href| (href, true)),
            package.ncx_href().map(|href| (href, false)),
        ];
        for (href, is_nav) in sources.into_iter().flatten() {
            let path = resolve_href(opf_path, &href);
            let Ok(bytes) = self.archive.read(&path) else {
                continue;
            };
            let links = if is_nav {
                toc::parse_nav(&bytes)
            } else {
                toc::parse_ncx(&bytes)
            };
            let entries: Vec<TocEntry> = links
                .into_iter()
                .filter_map(|link| {
                    let (chapter, anchor) = self.link_target(&path, &link.href)?;
                    Some(TocEntry {
                        title: link.title,
                        level: link.level,
                        chapter,
                        anchor,
                    })
                })
                .collect();
            if !entries.is_empty() {
                return entries;
            }
        }
        // No usable table: one entry per chapter of the reading order, named after its file.
        self.chapters
            .iter()
            .enumerate()
            .filter(|(_, c)| c.linear)
            .map(|(index, c)| TocEntry {
                title: file_title(&c.path),
                level: 0,
                chapter: index,
                anchor: None,
            })
            .collect()
    }
}

/// The text of an entity reference written in a chapter (`&eacute;`, `&#233;`, `&nbsp;`):
/// every HTML5 named entity, or the reference unchanged.
/// Width and height of an image the viewer can draw (PNG, JPEG, GIF, WebP), read from its
/// header only. `None` for another format, a damaged header or an outsized image.
fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    (width > 0 && height > 0 && width <= MAX_PICTURE_SIDE && height <= MAX_PICTURE_SIDE)
        .then_some((width, height))
}

pub(crate) fn reference(name: &str) -> String {
    if let Some(c) = crate::formats::epub::text::entity(name) {
        return c.to_string();
    }
    match quick_xml::escape::resolve_html5_entity(name) {
        Some(text) => text.to_string(),
        None => format!("&{name};"),
    }
}

/// `text` with its entity references replaced (see `reference`).
pub(crate) fn html_unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.char_indices().take(34).find(|(_, c)| *c == ';');
        match end {
            Some((end, _)) if end > 1 => {
                let name = &rest[1..end];
                let replaced = reference(name);
                if replaced.starts_with('&') && replaced.len() > 1 {
                    out.push('&');
                    rest = &rest[1..];
                } else {
                    out.push_str(&replaced);
                    rest = &rest[end + 1..];
                }
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `href` resolved against the folder of `document`, or `None` if it leaves the archive.
fn inside_path(document: &str, href: &str) -> Option<String> {
    let path = resolve_href(document, href);
    (!path.starts_with("..") && !path.starts_with('/') && path != ".").then_some(path)
}

/// Last resort: the (X)HTML entries of the archive, by name.
fn documents_in_archive(archive: &mut Archive) -> Vec<Chapter> {
    let mut names: Vec<(usize, String)> = (0..archive.len())
        .map(|index| (index, archive.name(index).to_string()))
        .filter(|(_, name)| {
            let lower = name.to_lowercase();
            [".xhtml", ".html", ".htm"]
                .iter()
                .any(|ext| lower.ends_with(ext))
        })
        .collect();
    names.sort_by(|a, b| a.1.cmp(&b.1));
    names
        .into_iter()
        .map(|(index, path)| Chapter {
            size: archive.announced_size(index),
            path,
            linear: true,
        })
        .collect()
}

/// "Text/chapter_03.xhtml" → "chapter 03".
fn file_title(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    stem.replace(['_', '-'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_archive() {
        assert_eq!(
            inside_path("OEBPS/Text/ch1.xhtml", "../Images/a.png").as_deref(),
            Some("OEBPS/Images/a.png")
        );
        assert_eq!(inside_path("OEBPS/ch1.xhtml", "../../etc/passwd"), None);
        assert_eq!(inside_path("ch1.xhtml", "../x.png"), None);
        assert_eq!(file_title("Text/chapter_03.xhtml"), "chapter 03");
    }

    #[test]
    fn every_html_entity_is_decoded() {
        assert_eq!(
            html_unescape("caf&eacute; &laquo;x&raquo; &#233; &amp;amp; &unknown; a & b"),
            "café «x» é &amp; &unknown; a & b"
        );
    }
}
