//! Writing the database metadata back into the book files (an opt-in preference).

use anyhow::Result;

use crate::formats::{self, Contributor, Metadata};
use crate::models::Book;

/// Writes the metadata of `book` into each of its files whose format can be written. Formats
/// that cannot (PDF) and unknown files are skipped. The first error stops the loop, so earlier
/// files may already have changed. In reference mode this edits the user's own files.
pub fn write_file_metadata(book: &Book) -> Result<()> {
    let metadata = book_metadata(book);
    for file in &book.files {
        if let Some(format) = formats::detect(std::path::Path::new(&file.path)) {
            formats::write_metadata(format, std::path::Path::new(&file.path), &metadata)?;
        }
    }
    Ok(())
}

/// The inverse of the import mapping.
pub fn book_metadata(book: &Book) -> Metadata {
    Metadata {
        title: book.title.clone(),
        title_sort: book.title_sort.clone(),
        language: book.language.clone(),
        description: book.description.clone(),
        isbn: book.isbn.clone(),
        published: book.published_at.clone(),
        series: book
            .series
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_default(),
        series_index: book.series_index,
        contributors: book
            .authors
            .iter()
            .map(|c| Contributor {
                name: c.author.name.clone(),
                sort_name: c.author.sort_name.clone(),
                role: c.role.clone(),
            })
            .collect(),
        tags: book.tags.iter().map(|t| t.name.clone()).collect(),
        ..Metadata::default()
    }
}
