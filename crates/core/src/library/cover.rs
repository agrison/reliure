//! Cover thumbnails made outside an import.

use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::db::Db;
use crate::embedded;
use crate::formats::{self, thumbnail};
use crate::models::Book;

/// Extracts a cover from the first file of `book` that has one, writes the thumbnail as
/// `<id>.jpg` in `covers_dir` and returns that name; `None` when no file yields an image (a
/// text-only PDF, say). The database is not touched: the caller stores the name.
pub fn generate_cover(
    db: &Db,
    covers_dir: &Path,
    max_side: u32,
    book: &Book,
) -> Result<Option<String>> {
    for file in &book.files {
        let Some(format) = formats::detect(Path::new(file.file_name())) else {
            continue;
        };
        let Ok(path) = embedded::local_path(db, file) else {
            continue;
        };
        let Ok(Some(raw)) = formats::cover(format, &path) else {
            continue;
        };
        let Ok(thumb) = thumbnail::thumbnail(&raw, max_side) else {
            continue;
        };
        fs::create_dir_all(covers_dir)?;
        let name = format!("{}.jpg", book.id);
        fs::write(covers_dir.join(&name), thumb)?;
        return Ok(Some(name));
    }
    Ok(None)
}
