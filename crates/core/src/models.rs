//! The domain model. Plain data, no behaviour beyond small helpers.

use jiff::Timestamp;

/// A contributor (author, editor, translator…). The role of a contribution is on the link.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Author {
    pub id: i64,
    pub name: String,
    /// "Last, First" used for sorting; empty means the display name is used.
    pub sort_name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Series {
    pub id: i64,
    pub name: String,
    pub sort_name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tag {
    pub id: i64,
    pub name: String,
}

/// A file backing a book: one book has one file per format.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BookFile {
    pub id: i64,
    pub book_id: i64,
    pub path: String,
    /// `epub`, `pdf`…
    pub format: String,
    pub size: i64,
    pub sha256: String,
    pub added_at: Timestamp,
}

/// Start of `BookFile::path` for a file stored in the database (`file_data`), not on disk:
/// `reliure-db:<short hash>/<file name>`.
pub const EMBEDDED_PREFIX: &str = "reliure-db:";

impl BookFile {
    /// The file is stored in the database rather than on disk.
    pub fn is_embedded(&self) -> bool {
        self.path.starts_with(EMBEDDED_PREFIX)
    }

    /// The file name, for a file on disk as for a stored one.
    pub fn file_name(&self) -> &str {
        self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path)
    }
}

/// An author linked to a book with a role and a display position.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contribution {
    pub author: Author,
    /// MARC relator code: `aut`, `edt`, `trl`…
    pub role: String,
    pub position: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub title_sort: String,
    pub description: String,
    pub language: String,
    pub isbn: String,
    /// Free text, ISO 8601 when known: not always parseable.
    pub published_at: String,
    pub series: Option<Series>,
    pub series_index: Option<f64>,
    /// Cached thumbnail, a file name in the covers folder.
    pub cover_path: String,
    /// Used for KOReader sends only when `remote_path_override_enabled` is set.
    pub remote_path_override_enabled: bool,
    pub remote_path_override: String,
    pub added_at: Timestamp,
    pub updated_at: Timestamp,
    pub authors: Vec<Contribution>,
    pub tags: Vec<Tag>,
    pub files: Vec<BookFile>,
}

impl Book {
    /// Author names in position order.
    pub fn author_names(&self) -> Vec<&str> {
        self.authors
            .iter()
            .map(|c| c.author.name.as_str())
            .collect()
    }
}

/// Parses a stored date. An unreadable one becomes the epoch instead of failing the load.
pub fn parse_timestamp(text: &str) -> Timestamp {
    text.parse().unwrap_or_default()
}
