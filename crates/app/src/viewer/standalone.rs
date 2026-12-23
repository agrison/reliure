//! The viewer opened alone on a file (`reliure viewer <file.epub>`), without the library
//! window. A file of the library (same path, or same bytes elsewhere) reopens where it was
//! left, with its bookmarks and KOReader's highlights; any other EPUB opens as it is.

use std::path::Path;

use gpui_kit::*;
use reliure_core::books;
use reliure_core::db::Db;
use reliure_core::formats::{self, Format};
use reliure_core::library::hash_file;
use reliure_core::models::BookFile;

/// Opens the viewer on an EPUB file on disk.
pub fn open_file(path: &Path, cx: &mut App) -> anyhow::Result<()> {
    let db = crate::app_state::db(cx);
    let (book_id, file) = library_file(&db, path)?;
    let title = match book_title(&db, book_id) {
        Some(title) => title,
        None => {
            let title = formats::metadata(Format::Epub, path).title;
            if title.trim().is_empty() {
                file_stem(path)
            } else {
                title
            }
        }
    };
    super::open_window(book_id, file, title.into(), None, cx);
    Ok(())
}

/// The library's file for `path` with the book it belongs to, or `(0, a file of its own)`.
/// The file is always read at `path`.
fn library_file(db: &Db, path: &Path) -> anyhow::Result<(i64, BookFile)> {
    let text = path.to_string_lossy().into_owned();
    let found = match db.read(|c| books::file_at(c, &text))? {
        Some(file) => Some(file),
        None => {
            let (sha, _) = hash_file(path)?;
            db.read(|c| books::file_by_sha(c, &sha))?
        }
    };
    if let Some(file) = found.filter(|f| f.format.eq_ignore_ascii_case("epub")) {
        return Ok((file.book_id, BookFile { path: text, ..file }));
    }
    let size = std::fs::metadata(path)?.len() as i64;
    Ok((
        0,
        BookFile {
            path: text,
            format: "epub".into(),
            size,
            ..BookFile::default()
        },
    ))
}

fn book_title(db: &Db, book_id: i64) -> Option<String> {
    if book_id == 0 {
        return None;
    }
    db.read(|c| books::load(c, book_id))
        .ok()
        .flatten()
        .map(|book| book.title)
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}
