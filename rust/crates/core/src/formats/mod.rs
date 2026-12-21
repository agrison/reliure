//! Ebook formats. Each format is a module with the same three operations; the functions
//! here dispatch with a `match`, so adding PDF (fiche 09) means one variant and one module.

pub mod epub;
pub mod pdf;
pub mod thumbnail;

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Epub,
    Pdf,
}

impl Format {
    /// The short name stored on files (`file.format`).
    pub fn code(self) -> &'static str {
        match self {
            Format::Epub => "epub",
            Format::Pdf => "pdf",
        }
    }
}

/// A person involved in a work. `role` is a MARC relator code: `aut`, `trl`, `edt`…
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contributor {
    pub name: String,
    /// "Last, First" when the file says so.
    pub sort_name: String,
    pub role: String,
}

/// What a file says about its book. Best effort: what cannot be read stays empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    pub title: String,
    pub title_sort: String,
    pub contributors: Vec<Contributor>,
    pub series: String,
    pub series_index: Option<f64>,
    pub description: String,
    pub language: String,
    pub publisher: String,
    /// Free-form date, ISO 8601 when known.
    pub published: String,
    pub isbn: String,
    /// Scheme → value: `isbn`, `uuid`, `calibre`…
    pub identifiers: HashMap<String, String>,
    pub tags: Vec<String>,
    /// Set when the file was damaged: what could be read is kept, and this says what went
    /// wrong (to log). A degraded book is still imported.
    pub degraded: Option<String>,
}

/// File name suffixes recognised as EPUB (kepub files end in `.kepub.epub` or `.kepub`).
const EPUB_SUFFIXES: [&str; 7] = [
    ".epub",
    ".epub.images",
    ".epub.noimages",
    ".epub3",
    ".epub3.images",
    ".kepub",
    ".kepub.epub",
];

/// The format of a file, by its name: cheap, the content is not looked at.
pub fn detect(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if EPUB_SUFFIXES.iter().any(|suffix| name.ends_with(suffix)) {
        Some(Format::Epub)
    } else if name.ends_with(".pdf") {
        Some(Format::Pdf)
    } else {
        None
    }
}

/// The metadata of a file. Never fails: an unreadable file gives its name as the title and
/// `degraded` tells why.
pub fn metadata(format: Format, path: &Path) -> Metadata {
    match format {
        Format::Epub => epub::metadata(path),
        Format::Pdf => pdf::metadata(path),
    }
}

/// The cover image bytes, `None` when the book has none.
pub fn cover(format: Format, path: &Path) -> Result<Option<Vec<u8>>> {
    match format {
        Format::Epub => epub::cover(path),
        Format::Pdf => pdf::cover(path),
    }
}

/// Writes `metadata` into the file itself. `Ok(false)` when the format cannot be written.
pub fn write_metadata(format: Format, path: &Path, metadata: &Metadata) -> Result<bool> {
    match format {
        Format::Epub => epub::write_metadata(path, metadata).map(|()| true),
        // A PDF is never rewritten.
        Format::Pdf => Ok(false),
    }
}

/// The file name without its extension: the title of a book that has none.
pub(crate) fn fallback_title(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}
