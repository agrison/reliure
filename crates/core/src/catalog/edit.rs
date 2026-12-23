//! Editing and removing books.

use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result, bail};

use super::Catalog;
use super::files;
use crate::books;
use crate::library::{self, DEFAULT_THUMBNAIL_MAX, write_file_metadata};
use crate::models::{Author, Book, Contribution, Series, Tag};
use crate::relations;
use crate::snapshot::{Library, SortBy};

/// The editable fields of a book. Lists are plain strings so that the quick editor can pass
/// what the user typed; they are cleaned here. Files are not part of it: managed files only
/// move as a consequence of a new title or first author.
#[derive(Debug, Clone, Default)]
pub struct BookUpdate {
    pub id: i64,
    pub title: String,
    pub title_sort: String,
    pub authors: Vec<String>,
    pub series: String,
    /// A number; a comma is accepted as the decimal mark.
    pub series_index: String,
    pub description: String,
    pub language: String,
    pub isbn: String,
    pub published: String,
    pub tags: Vec<String>,
    pub remote_path_override_enabled: bool,
    pub remote_path_override: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemoveResult {
    pub trashed: usize,
    pub kept: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverResult {
    pub scanned: usize,
    pub updated: usize,
    /// Thumbnails written: the interface must forget what it cached for them.
    pub written: Vec<String>,
}

/// Trims, drops empty values and duplicates (ignoring case), keeps the first spelling.
pub fn clean_list(values: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    values
        .iter()
        .map(|v| v.trim())
        .filter(|v| !v.is_empty() && seen.insert(v.to_lowercase()))
        .map(str::to_string)
        .collect()
}

/// A series index typed by the user.
pub fn parse_series_index(text: &str) -> Result<f64> {
    let text = text.trim();
    match text.replace(',', ".").parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(value),
        _ => bail!("invalid series index {text:?}"),
    }
}

/// The book as the update wants it. Authors that were already linked keep their role; new ones
/// are authors (`aut`).
fn book_from_update(update: &BookUpdate, before: &Book) -> Result<Book> {
    let title = update.title.trim();
    if title.is_empty() {
        bail!("empty title");
    }
    let mut book = Book {
        id: update.id,
        title: title.to_string(),
        title_sort: update.title_sort.trim().to_string(),
        description: update.description.trim().to_string(),
        language: update.language.trim().to_string(),
        isbn: update.isbn.trim().to_string(),
        published_at: update.published.trim().to_string(),
        cover_path: before.cover_path.clone(),
        remote_path_override_enabled: update.remote_path_override_enabled,
        remote_path_override: update.remote_path_override.trim().to_string(),
        files: before.files.clone(),
        ..Book::default()
    };
    let series = update.series.trim();
    if !series.is_empty() {
        book.series = Some(Series {
            name: series.to_string(),
            ..Series::default()
        });
        if !update.series_index.trim().is_empty() {
            book.series_index = Some(parse_series_index(&update.series_index)?);
        }
    }
    for (position, name) in (0..).zip(clean_list(&update.authors)) {
        let role = before
            .authors
            .iter()
            .find(|c| c.author.name.to_lowercase() == name.to_lowercase())
            .map_or("aut", |c| c.role.as_str());
        book.authors.push(Contribution {
            author: Author {
                name,
                ..Author::default()
            },
            role: role.to_string(),
            position,
        });
    }
    book.tags = clean_list(&update.tags)
        .into_iter()
        .map(|name| Tag {
            name,
            ..Tag::default()
        })
        .collect();
    Ok(book)
}

fn load(ctx: &Catalog, id: i64) -> Result<Book> {
    ctx.db
        .read(|conn| books::load(conn, id))?
        .with_context(|| format!("book {id} not found"))
}

/// Saves the metadata of a book, then moves its managed files to `Author/Title/` if the title or
/// the first author changed. If anything fails after the save, the files go back and the old
/// metadata are restored; if even that fails, the error says so. Then, if the preference is on,
/// the EPUB files are rewritten (a failure there is only logged).
pub fn update_book(ctx: &Catalog, update: &BookUpdate) -> Result<()> {
    let before = load(ctx, update.id)?;
    let next = book_from_update(update, &before)?;
    ctx.db.write(|tx| books::update(tx, &next))?;

    let library_dir = ctx.settings.library_dir.as_str();
    let moved = match files::move_managed_files(library_dir, &before, &next) {
        Ok(moved) => moved,
        Err((moved, error)) => return Err(roll_back(ctx, &before, &moved, error)),
    };
    // All the new paths in one transaction: all or nothing.
    let stored = ctx.db.write(|tx| {
        for mv in &moved {
            books::update_file_path(tx, mv.file_id, &mv.to.to_string_lossy())?;
        }
        Ok(())
    });
    if let Err(error) = stored {
        return Err(roll_back(ctx, &before, &moved, error));
    }
    for mv in &moved {
        if let Some(folder) = mv.from.parent() {
            files::remove_empty_parents(folder, library_dir);
        }
    }
    write_to_files(ctx, update.id);
    Ok(())
}

/// Undoes a failed update: files back in place, old metadata back in the database.
fn roll_back(
    ctx: &Catalog,
    before: &Book,
    moved: &[files::Move],
    error: anyhow::Error,
) -> anyhow::Error {
    let mut problems = files::undo_moves(moved);
    if let Err(restore) = ctx.db.write(|tx| books::update(tx, before)) {
        problems.push(format!("restoring the metadata: {restore:#}"));
    }
    if problems.is_empty() {
        error
    } else {
        error.context(format!("and the rollback failed ({})", problems.join("; ")))
    }
}

/// The preference "write metadata to files": best effort, the database is already right.
fn write_to_files(ctx: &Catalog, book_id: i64) {
    if !ctx.settings.write_metadata_to_file {
        return;
    }
    match load(ctx, book_id).and_then(|book| write_file_metadata(&ctx.db, &book)) {
        Ok(()) => {}
        Err(error) => log::warn!("cannot write the metadata into the files: {error:#}"),
    }
}

/// Removes a book from the library. Its managed files go to the trash first; files outside the
/// library stay where they are. If the trash fails, the book stays in the database. Returns
/// how many files were trashed and kept.
pub fn remove_book(ctx: &Catalog, id: i64) -> Result<RemoveResult> {
    let book = load(ctx, id)?;
    let library_dir = ctx.settings.library_dir.as_str();
    let mut result = RemoveResult::default();
    for file in &book.files {
        // A file stored in the database would be lost with the book: a copy, under its own
        // name, goes to the trash instead.
        if file.is_embedded() {
            let copy = crate::embedded::local_path(&ctx.db, file)?;
            let named = copy.with_file_name(file.file_name());
            std::fs::rename(&copy, &named)?;
            (ctx.trash)(&named).with_context(|| format!("moving {named:?} to the trash"))?;
            result.trashed += 1;
            continue;
        }
        let path = Path::new(&file.path);
        if !files::is_managed(&file.path, library_dir) {
            result.kept += 1;
            continue;
        }
        match std::fs::metadata(path) {
            // Already gone: nothing to trash.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("looking at {path:?}")),
            Ok(_) => {}
        }
        match (ctx.trash)(path) {
            Ok(()) => result.trashed += 1,
            Err(error) if is_not_found(&error) => {}
            Err(error) => return Err(error.context(format!("moving {path:?} to the trash"))),
        }
    }
    ctx.db.write(|tx| books::delete(tx, id))?;
    if !book.cover_path.is_empty() {
        let _ = std::fs::remove_file(ctx.covers_dir.join(&book.cover_path));
    }
    log::info!(
        "book {id} removed: {} trashed, {} kept",
        result.trashed,
        result.kept
    );
    Ok(result)
}

fn is_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|e| e.kind() == ErrorKind::NotFound)
}

/// Gives the same series to several books, numbered from `start` in the order of `ids` when it
/// is given. An empty series removes it. One transaction: all the books or none.
pub fn batch_set_series(
    ctx: &Catalog,
    ids: &[i64],
    series: &str,
    start: Option<f64>,
) -> Result<()> {
    if ids.is_empty() {
        bail!("no selected books");
    }
    let series = series.trim();
    ctx.db.write(|tx| {
        for (offset, id) in (0..).zip(ids) {
            let mut book = books::load(tx, *id)?.with_context(|| format!("book {id} not found"))?;
            if series.is_empty() {
                book.series = None;
                book.series_index = None;
            } else {
                book.series = Some(Series {
                    name: series.to_string(),
                    ..Series::default()
                });
                if let Some(start) = start {
                    book.series_index = Some(start + f64::from(offset));
                }
            }
            books::update(tx, &book)?;
        }
        Ok(())
    })
}

/// Sets the sort title (empty clears it) and mirrors it into the files if enabled.
pub fn set_title_sort(ctx: &Catalog, book_id: i64, sort: &str) -> Result<()> {
    ctx.db
        .write(|tx| books::set_title_sort(tx, book_id, sort))?;
    write_to_files(ctx, book_id);
    Ok(())
}

/// Sets the sort name of an author, shared by all their books (empty clears it), and mirrors
/// it into the files of `book_id` if enabled.
pub fn set_author_sort(ctx: &Catalog, book_id: i64, author_id: i64, sort: &str) -> Result<()> {
    ctx.db
        .write(|tx| relations::set_author_sort(tx, author_id, sort))?;
    write_to_files(ctx, book_id);
    Ok(())
}

/// Makes a thumbnail for every book that has none (PDF imported before covers existed, say).
/// `on_progress(done, total)` is called after each book looked at.
pub fn regenerate_covers(
    ctx: &Catalog,
    mut on_progress: impl FnMut(usize, usize),
) -> Result<CoverResult> {
    let snapshot = ctx.db.read(Library::load)?;
    let missing: Vec<&Book> = snapshot
        .all(SortBy::default())
        .into_iter()
        .filter_map(|id| snapshot.book(id))
        .filter(|book| book.cover_path.is_empty())
        .collect();
    let mut result = CoverResult::default();
    for (done, book) in missing.iter().enumerate() {
        result.scanned += 1;
        match library::generate_cover(&ctx.db, &ctx.covers_dir, DEFAULT_THUMBNAIL_MAX, book) {
            Ok(Some(name)) => {
                if ctx
                    .db
                    .write(|tx| books::set_cover(tx, book.id, &name))
                    .is_ok()
                {
                    result.updated += 1;
                    result.written.push(name);
                }
            }
            Ok(None) => {}
            Err(error) => log::warn!("cover of book {} not regenerated: {error:#}", book.id),
        }
        on_progress(done + 1, missing.len());
    }
    Ok(result)
}
