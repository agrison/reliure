//! The table editor: every book as one row of plain text, saved row by row.

use jiff::Timestamp;

use super::Catalog;
use super::edit::{BookUpdate, update_book};
use crate::books;
use crate::models::Book;
use crate::snapshot::{Library, SortBy};

/// One book as the table shows it. Lists are text (`a, b`), a series index is text too: what
/// the user types is checked when the row is saved.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuickRow {
    pub id: i64,
    /// The book's `updated_at` when the row was read, to the second: a different value at
    /// save time means someone else changed the book.
    pub updated_at: String,
    pub title: String,
    pub title_sort: String,
    pub authors: String,
    pub series: String,
    pub series_index: String,
    pub tags: String,
    pub language: String,
    pub published: String,
    pub isbn: String,
    pub remote_path_override_enabled: bool,
    pub remote_path_override: String,
}

impl QuickRow {
    /// The row without its timestamp, to know whether the user changed anything.
    pub fn same_content(&self, other: &QuickRow) -> bool {
        QuickRow {
            updated_at: String::new(),
            ..self.clone()
        } == QuickRow {
            updated_at: String::new(),
            ..other.clone()
        }
    }
}

/// Why a row was not saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowFailure {
    /// The book changed after the table was loaded.
    Conflict,
    Other(String),
}

#[derive(Debug, Clone, Default)]
pub struct QuickSaveResult {
    pub updated: usize,
    pub failed: usize,
    pub errors: Vec<(i64, RowFailure)>,
    /// The new `updated_at` of each row saved, to save the same row again.
    pub rows: Vec<(i64, String)>,
}

/// A date to the second, as RFC 3339.
pub fn format_updated(timestamp: Timestamp) -> String {
    Timestamp::from_second(timestamp.as_second())
        .map_or_else(|_| timestamp.to_string(), |t| t.to_string())
}

/// One row per book, sorted by title.
pub fn rows(library: &Library) -> Vec<QuickRow> {
    library
        .all(SortBy::Title)
        .into_iter()
        .filter_map(|id| library.book(id))
        .map(row_of)
        .collect()
}

fn row_of(book: &Book) -> QuickRow {
    QuickRow {
        id: book.id,
        updated_at: format_updated(book.updated_at),
        title: book.title.clone(),
        title_sort: book.title_sort.clone(),
        authors: book.author_names().join(", "),
        series: book
            .series
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        series_index: book.series_index.map(|i| i.to_string()).unwrap_or_default(),
        tags: book
            .tags
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        language: book.language.clone(),
        published: book.published_at.clone(),
        isbn: book.isbn.clone(),
        remote_path_override_enabled: book.remote_path_override_enabled,
        remote_path_override: book.remote_path_override.clone(),
    }
}

/// Lists typed in a cell: separated by commas, semicolons or line breaks.
pub fn split_list(text: &str) -> Vec<String> {
    text.split([',', ';', '\n'])
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

/// Saves each row on its own: an error is reported for that row and the others go on. The
/// description is not in the table and is kept.
pub fn save(ctx: &Catalog, rows: &[QuickRow]) -> QuickSaveResult {
    let mut result = QuickSaveResult::default();
    for row in rows {
        match save_row(ctx, row) {
            Ok(updated_at) => {
                result.updated += 1;
                result.rows.push((row.id, updated_at));
            }
            Err(failure) => {
                result.failed += 1;
                result.errors.push((row.id, failure));
            }
        }
    }
    result
}

fn save_row(ctx: &Catalog, row: &QuickRow) -> Result<String, RowFailure> {
    let other = |error: anyhow::Error| RowFailure::Other(format!("{error:#}"));
    let before = ctx
        .db
        .read(|conn| books::load(conn, row.id))
        .map_err(other)?
        .ok_or_else(|| RowFailure::Other(format!("book {} not found", row.id)))?;
    if !row.updated_at.is_empty() && format_updated(before.updated_at) != row.updated_at {
        return Err(RowFailure::Conflict);
    }
    update_book(
        ctx,
        &BookUpdate {
            id: row.id,
            title: row.title.clone(),
            title_sort: row.title_sort.clone(),
            authors: split_list(&row.authors),
            series: row.series.clone(),
            series_index: row.series_index.clone(),
            description: before.description.clone(),
            language: row.language.clone(),
            isbn: row.isbn.clone(),
            published: row.published.clone(),
            tags: split_list(&row.tags),
            remote_path_override_enabled: row.remote_path_override_enabled,
            remote_path_override: row.remote_path_override.clone(),
        },
    )
    .map_err(other)?;
    let fresh = ctx
        .db
        .read(|conn| books::load(conn, row.id))
        .map_err(other)?
        .ok_or_else(|| RowFailure::Other(format!("book {} not found", row.id)))?;
    Ok(format_updated(fresh.updated_at))
}
