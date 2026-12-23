//! What the detail panel shows, computed once per library version. Pure: no GPUI in the
//! logic, so it is tested without a window.

use std::path::{Path, PathBuf};

use gpui_kit::Hsla;
use reliure_core::catalog::{BookUpdate, is_managed};
use reliure_core::library::remote_path;
use reliure_core::models::{Book, BookFile};
use reliure_core::reading::ReadingState;
use reliure_core::settings::Settings;
use reliure_core::snapshot::Library;

use crate::cards;

pub struct AuthorView {
    pub id: i64,
    pub name: String,
    pub sort_name: String,
    /// `trl`, `edt`… for anything but a plain author.
    pub role: String,
}

pub struct FileView {
    pub id: i64,
    pub format: String,
    /// Not where the library says (moved, or its disk is not connected).
    pub missing: bool,
    /// Stored in the database (`path` is then only its name).
    pub embedded: bool,
    pub path: String,
    pub size: String,
    pub added: String,
    /// The 12 first characters, followed by an ellipsis.
    pub sha: String,
}

pub struct DetailView {
    pub id: i64,
    pub title: String,
    pub title_sort: String,
    pub authors: Vec<AuthorView>,
    pub series: String,
    pub series_index: Option<f64>,
    pub tags: Vec<String>,
    pub description: String,
    pub language: String,
    pub published: String,
    pub isbn: String,
    pub added: String,
    pub updated: String,
    pub cover: Option<PathBuf>,
    pub initials: String,
    pub tint: (Hsla, Hsla),
    pub reading: Option<ReadingState>,
    pub rating: i64,
    pub annotations: usize,
    /// The path used on the device: the override or the one computed from the template.
    pub remote_path: String,
    pub override_enabled: bool,
    pub override_path: String,
    pub files: Vec<FileView>,
    /// Files that Reliure owns (trashed on removal) and files it only indexes.
    pub managed: usize,
    pub external: usize,
}

impl DetailView {
    /// A finished book reads as full.
    pub fn progress(&self) -> f32 {
        cards::progress(self.reading.as_ref())
    }

    pub fn status(&self) -> &str {
        self.reading.as_ref().map_or("", |s| s.status.as_str())
    }
}

pub fn detail_view(
    library: &Library,
    id: i64,
    settings: &Settings,
    config_dir: &Path,
) -> Option<DetailView> {
    let book = library.book(id)?;
    let reading = library.reading.get(&id).cloned();
    let language = settings.language.as_str();
    let remote = remote_path::for_book(&settings.remote_path_template, book);
    let (managed, external) = count_files(book, &settings.library_dir);
    Some(DetailView {
        id,
        title: book.title.clone(),
        title_sort: book.title_sort.clone(),
        authors: book
            .authors
            .iter()
            .map(|c| AuthorView {
                id: c.author.id,
                name: c.author.name.clone(),
                sort_name: c.author.sort_name.clone(),
                role: if c.role == "aut" {
                    String::new()
                } else {
                    c.role.clone()
                },
            })
            .collect(),
        series: book
            .series
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        series_index: book.series_index,
        tags: book.tags.iter().map(|t| t.name.clone()).collect(),
        description: book.description.clone(),
        language: book.language.clone(),
        published: book.published_at.clone(),
        isbn: book.isbn.clone(),
        added: format_date(&book.added_at.to_string()),
        updated: format_date(&book.updated_at.to_string()),
        cover: (!book.cover_path.is_empty())
            .then(|| config_dir.join("covers").join(&book.cover_path)),
        initials: cards::initials(&book.title),
        tint: cards::tint(&book.title),
        rating: reading.as_ref().map_or(0, |s| s.rating),
        reading,
        annotations: library.annotation_counts.get(&id).copied().unwrap_or(0),
        remote_path: remote,
        override_enabled: book.remote_path_override_enabled,
        override_path: book.remote_path_override.clone(),
        files: book.files.iter().map(|f| file_view(f, language)).collect(),
        managed,
        external,
    })
}

fn count_files(book: &Book, library_dir: &str) -> (usize, usize) {
    let managed = book
        .files
        .iter()
        .filter(|f| f.is_embedded() || is_managed(&f.path, library_dir))
        .count();
    (managed, book.files.len() - managed)
}

fn file_view(file: &BookFile, language: &str) -> FileView {
    FileView {
        id: file.id,
        format: file.format.clone(),
        missing: !reliure_core::catalog::missing([file]).is_empty(),
        embedded: file.is_embedded(),
        path: if file.is_embedded() {
            file.file_name().to_string()
        } else {
            file.path.clone()
        },
        size: human_size(file.size, language),
        added: format_date(&file.added_at.to_string()),
        sha: short_hash(&file.sha256),
    }
}

/// "2026-12-21T17:57:32Z" → "2026-12-21 17:57" (UTC). An epoch date means unknown.
pub fn format_date(rfc3339: &str) -> String {
    if rfc3339.starts_with("1970-01-01") || rfc3339.len() < 16 {
        return String::new();
    }
    rfc3339[..16].replace('T', " ")
}

/// "1.2 MB" in English, "1,2 Mo" elsewhere.
pub fn human_size(bytes: i64, language: &str) -> String {
    if bytes <= 0 {
        return String::new();
    }
    let units = if language == "en" {
        ["B", "KB", "MB", "GB"]
    } else {
        ["o", "Ko", "Mo", "Go"]
    };
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 1024. && unit < units.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    let text = if unit == 0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    let text = if language == "en" {
        text
    } else {
        text.replace('.', ",")
    };
    format!("{text} {}", units[unit])
}

fn short_hash(sha: &str) -> String {
    if sha.is_empty() {
        String::new()
    } else {
        format!("{}…", sha.chars().take(12).collect::<String>())
    }
}

/// A percentage typed by the user (0 to 100, a comma is accepted) as 0..1.
pub fn parse_percent(text: &str) -> Option<f64> {
    parse_number(text).map(|n| (n / 100.).clamp(0., 1.))
}

/// A number typed by the user; empty or unreadable is `None`.
pub fn parse_number(text: &str) -> Option<f64> {
    let value = text.trim().replace(',', ".").parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

/// The progress inputs for a book: percent, current page, total pages.
pub fn progress_texts(reading: Option<&ReadingState>) -> (String, String, String) {
    let Some(state) = reading else {
        return Default::default();
    };
    let percent = if state.percent > 0. {
        ((state.percent * 100.).round() as i64).to_string()
    } else {
        String::new()
    };
    let total = if state.pages > 0 {
        state.pages.to_string()
    } else {
        String::new()
    };
    let page = if state.pages > 0 && state.percent > 0. {
        ((state.percent * state.pages as f64).round() as i64)
            .max(1)
            .to_string()
    } else {
        String::new()
    };
    (percent, page, total)
}

/// Splits what was typed in the authors and tags fields: separated by commas, so "Nom, Prénom" becomes two entries.
pub fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

/// The text of every field of the edit form. The form holds one input per field; this is what
/// they contain, to compare with what the book says and to build the update.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormTexts {
    pub title: String,
    pub title_sort: String,
    pub authors: String,
    pub series: String,
    pub series_index: String,
    pub tags: String,
    pub language: String,
    pub published: String,
    pub isbn: String,
    pub override_enabled: bool,
    pub override_path: String,
    pub description: String,
}

impl FormTexts {
    pub fn from_view(view: &DetailView) -> FormTexts {
        FormTexts {
            title: view.title.clone(),
            title_sort: view.title_sort.clone(),
            authors: view
                .authors
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            series: view.series.clone(),
            series_index: view.series_index.map(|i| i.to_string()).unwrap_or_default(),
            tags: view.tags.join(", "),
            language: view.language.clone(),
            published: view.published.clone(),
            isbn: view.isbn.clone(),
            override_enabled: view.override_enabled,
            override_path: view.override_path.clone(),
            description: view.description.clone(),
        }
    }

    pub fn to_update(&self, id: i64) -> BookUpdate {
        BookUpdate {
            id,
            title: self.title.clone(),
            title_sort: self.title_sort.clone(),
            authors: split_list(&self.authors),
            series: self.series.clone(),
            series_index: self.series_index.clone(),
            description: self.description.clone(),
            language: self.language.clone(),
            isbn: self.isbn.clone(),
            published: self.published.clone(),
            tags: split_list(&self.tags),
            remote_path_override_enabled: self.override_enabled,
            remote_path_override: self.override_path.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_dates_are_short() {
        assert_eq!(human_size(1_258_291, "fr"), "1,2 Mo");
        assert_eq!(human_size(1_258_291, "en"), "1.2 MB");
        assert_eq!(human_size(900, "fr"), "900 o");
        assert_eq!(human_size(0, "fr"), "");
        assert_eq!(format_date("2026-12-21T17:57:32Z"), "2026-12-21 17:57");
        assert_eq!(format_date("1970-01-01T00:00:00Z"), "");
        assert_eq!(format_date(""), "");
    }

    #[test]
    fn typed_numbers_are_read_leniently() {
        assert_eq!(parse_percent("62"), Some(0.62));
        assert_eq!(parse_percent("250"), Some(1.0));
        assert_eq!(parse_percent("12,5"), Some(0.125));
        assert_eq!(parse_percent(""), None);
        assert_eq!(parse_percent("abc"), None);
        assert_eq!(parse_number("NaN"), None);
    }

    #[test]
    fn progress_inputs_follow_the_state() {
        let state = ReadingState {
            percent: 0.5,
            pages: 240,
            ..ReadingState::default()
        };
        assert_eq!(
            progress_texts(Some(&state)),
            ("50".into(), "120".into(), "240".into())
        );
        assert_eq!(progress_texts(None), Default::default());
        let started = ReadingState {
            percent: 0.001,
            pages: 240,
            ..ReadingState::default()
        };
        assert_eq!(progress_texts(Some(&started)).1, "1", "at least page 1");
    }

    #[test]
    fn form_texts_make_the_update() {
        let texts = FormTexts {
            title: " T ".into(),
            authors: "A, B,, a".into(),
            tags: "x".into(),
            series: "S".into(),
            series_index: "2,5".into(),
            ..FormTexts::default()
        };
        let update = texts.to_update(7);
        assert_eq!(
            (update.id, update.authors.len(), update.tags.len()),
            (7, 3, 1)
        );
        assert_eq!(
            update.series_index, "2,5",
            "parsed by the catalog, which accepts the comma"
        );
        assert_ne!(texts, FormTexts::default());
    }

    #[test]
    fn lists_are_cut_on_commas() {
        assert_eq!(split_list("Le Guin, Ursula K., "), ["Le Guin", "Ursula K."]);
        assert!(split_list(" , ").is_empty());
    }
}
