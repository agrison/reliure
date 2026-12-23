//! The import pipeline. Files are analysed in parallel (metadata, SHA-256, cover thumbnail,
//! nothing shared), then committed one by one on the calling thread: SQLite has a single
//! writer and deduplication stays race-free. Copying a file happens outside the database lock.

mod cover;
mod metadata_write;
mod organize;
pub mod remote_path;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

use anyhow::{Result, anyhow};

pub use cover::generate_cover;
pub use metadata_write::{book_metadata, write_file_metadata};
pub use organize::{dest_path, hash_file, place_file, sanitize};

use crate::books;
use crate::db::Db;
use crate::formats::{self, Format, Metadata, thumbnail};
use crate::models::{Author, Book, BookFile, Contribution, Series, Tag};
pub use crate::settings::ImportMode;

pub const DEFAULT_THUMBNAIL_MAX: u32 = 400;

#[derive(Debug, Clone)]
pub struct ImportConfig {
    pub mode: ImportMode,
    /// Where files are copied in `Copy` mode (`Author/Title/`). Unused in `Reference` mode.
    pub library_dir: PathBuf,
    /// Cached thumbnails, `<book id>.jpg`. Reliure owns this folder in both modes.
    pub covers_dir: PathBuf,
    pub thumbnail_max: u32,
    pub workers: usize,
    /// Attach a file to the existing book with the same title and author.
    pub merge: bool,
}

impl ImportConfig {
    pub fn new(mode: ImportMode, library_dir: PathBuf, covers_dir: PathBuf) -> ImportConfig {
        ImportConfig {
            mode,
            library_dir,
            covers_dir,
            thumbnail_max: DEFAULT_THUMBNAIL_MAX,
            workers: thread::available_parallelism().map_or(4, |n| n.get()),
            merge: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// A new book.
    Imported,
    /// Another format of an existing book (same title and author).
    Attached,
    /// The same file (SHA-256) is already in the library.
    Duplicate,
    Failed,
}

/// Reported once per file, on the calling thread.
#[derive(Debug, Clone)]
pub struct Progress {
    pub total: usize,
    pub done: usize,
    pub path: PathBuf,
    pub outcome: Outcome,
    /// The new or target book, 0 on failure.
    pub book_id: i64,
    pub title: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    pub total: usize,
    pub imported: usize,
    pub attached: usize,
    pub duplicates: usize,
    pub failed: usize,
    /// Files that were not looked at because the import was cancelled.
    pub cancelled: bool,
}

impl Summary {
    fn add(&mut self, outcome: Outcome) {
        self.total += 1;
        match outcome {
            Outcome::Imported => self.imported += 1,
            Outcome::Attached => self.attached += 1,
            Outcome::Duplicate => self.duplicates += 1,
            Outcome::Failed => self.failed += 1,
        }
    }
}

/// What the parallel stage learned about one file.
struct Prepared {
    path: PathBuf,
    result: Result<Analysis>,
}

struct Analysis {
    format: Format,
    metadata: Metadata,
    sha256: String,
    size: i64,
    /// A ready JPEG thumbnail, if the file has a readable cover.
    thumbnail: Option<Vec<u8>>,
}

/// Imports `paths`. `cancel` is looked at before each file: once set, the files not started are
/// skipped and `Summary::cancelled` is true. `on_progress` runs on this thread.
pub fn import(
    db: &Db,
    config: &ImportConfig,
    paths: Vec<PathBuf>,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(Progress),
) -> Summary {
    let mut summary = Summary::default();
    let total = paths.len();
    let next = AtomicUsize::new(0);
    let workers = config.workers.clamp(1, total.max(1));
    thread::scope(|scope| {
        let (sender, receiver) = mpsc::sync_channel::<Prepared>(workers);
        for _ in 0..workers {
            let sender = sender.clone();
            let (paths, next) = (&paths, &next);
            scope.spawn(move || {
                while !cancel.load(Ordering::Relaxed) {
                    let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    let result = analyse(path, config.thumbnail_max);
                    if sender
                        .send(Prepared {
                            path: path.clone(),
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for prepared in receiver {
            let mut progress = commit(db, config, prepared);
            summary.add(progress.outcome);
            progress.total = total;
            progress.done = summary.total;
            on_progress(progress);
        }
    });
    summary.cancelled = summary.total < total;
    summary
}

/// The importable files under `root`, recursively and sorted. Hidden folders are skipped and
/// what cannot be read is ignored rather than stopping the walk.
pub fn scan(root: &Path) -> Result<Vec<PathBuf>> {
    fs::metadata(root)?;
    let mut found = Vec::new();
    walk(root, &mut found);
    found.sort();
    Ok(found)
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if !entry.file_name().to_string_lossy().starts_with('.') {
                walk(&path, found);
            }
        } else if formats::detect(&path).is_some() {
            found.push(path);
        }
    }
}

/// The read-only half of an import. Never touches the database.
fn analyse(path: &Path, thumbnail_max: u32) -> Result<Analysis> {
    let format = formats::detect(path).ok_or_else(|| {
        anyhow!(
            "unsupported format {:?}",
            path.extension().unwrap_or_default()
        )
    })?;
    let metadata = formats::metadata(format, path);
    if let Some(reason) = &metadata.degraded {
        log::warn!("degraded import: {reason}");
    }
    let (sha256, size) = hash_file(path)
        .map_err(|e| anyhow!("hashing {:?}: {e}", path.file_name().unwrap_or_default()))?;
    // An unreadable cover is not an import error.
    let thumbnail = formats::cover(format, path)
        .ok()
        .flatten()
        .and_then(|raw| thumbnail::thumbnail(&raw, thumbnail_max).ok());
    Ok(Analysis {
        format,
        metadata,
        sha256,
        size,
        thumbnail,
    })
}

fn commit(db: &Db, config: &ImportConfig, prepared: Prepared) -> Progress {
    let mut progress = Progress {
        total: 0,
        done: 0,
        path: prepared.path.clone(),
        outcome: Outcome::Failed,
        book_id: 0,
        title: String::new(),
        error: None,
    };
    let analysis = match prepared.result {
        Ok(analysis) => analysis,
        Err(error) => return failed(progress, error),
    };
    progress.title = analysis.metadata.title.clone();
    match commit_analysis(db, config, &prepared.path, &analysis) {
        Ok((outcome, book_id)) => {
            progress.outcome = outcome;
            progress.book_id = book_id;
            progress
        }
        Err(error) => failed(progress, error),
    }
}

fn failed(mut progress: Progress, error: anyhow::Error) -> Progress {
    progress.outcome = Outcome::Failed;
    progress.error = Some(format!("{error:#}"));
    progress
}

fn commit_analysis(
    db: &Db,
    config: &ImportConfig,
    source: &Path,
    analysis: &Analysis,
) -> Result<(Outcome, i64)> {
    // 1. The same file is already there.
    if let Some(id) = db.read(|conn| books::find_by_sha(conn, &analysis.sha256))? {
        return Ok((Outcome::Duplicate, id));
    }
    let author = analysis
        .metadata
        .contributors
        .first()
        .map_or("", |c| c.name.as_str());
    // 2. Same title and author: another format of the same book.
    if config.merge {
        let title = &analysis.metadata.title;
        if let Some(id) = db.read(|conn| books::find_by_title_author(conn, title, author))? {
            let (stored, copied) = place(config, source, analysis, author)?;
            let file = book_file(&stored, analysis);
            let file_id = match db.write(|tx| books::add_file(tx, id, &file)) {
                Ok(file_id) => file_id,
                Err(error) => {
                    discard(&stored, copied);
                    return Err(error);
                }
            };
            if let Err(error) = embed_new(db, config, file_id) {
                db.write(|tx| Ok(tx.execute("DELETE FROM file WHERE id = ?1", [file_id])?))?;
                return Err(error);
            }
            let has_cover = db.read(|conn| {
                Ok(books::load(conn, id)?.is_some_and(|b| !b.cover_path.is_empty()))
            })?;
            if !has_cover {
                store_cover(db, config, id, analysis);
            }
            return Ok((Outcome::Attached, id));
        }
    }
    // 3. A new book.
    let (stored, copied) = place(config, source, analysis, author)?;
    let mut book = metadata_to_book(&analysis.metadata);
    book.files = vec![book_file(&stored, analysis)];
    match db.write(|tx| books::create(tx, &book)) {
        Ok(id) => {
            let file_id =
                db.read(|conn| Ok(books::file_at(conn, &book.files[0].path)?.map_or(0, |f| f.id)))?;
            if let Err(error) = embed_new(db, config, file_id) {
                db.write(|tx| books::delete(tx, id))?;
                return Err(error);
            }
            store_cover(db, config, id, analysis);
            Ok((Outcome::Imported, id))
        }
        Err(error) => {
            discard(&stored, copied);
            Err(error)
        }
    }
}

/// Makes the file part of the library and gives its stored path. `copied` is true when Reliure
/// made that file, false when it is the user's own.
fn place(
    config: &ImportConfig,
    source: &Path,
    analysis: &Analysis,
    author: &str,
) -> Result<(PathBuf, bool)> {
    match config.mode {
        // Stored in the database right after the book is written (`embed_new`).
        ImportMode::Reference | ImportMode::Embed => Ok((source.to_path_buf(), false)),
        ImportMode::Copy => {
            let wanted = dest_path(
                &config.library_dir,
                author,
                &analysis.metadata.title,
                source,
                analysis.format.code(),
            );
            Ok((place_file(source, &wanted)?, true))
        }
    }
}

/// In the "in the database" mode, stores the file just written; the user's original stays,
/// wherever it is.
fn embed_new(db: &Db, config: &ImportConfig, file_id: i64) -> Result<()> {
    if config.mode != ImportMode::Embed {
        return Ok(());
    }
    crate::embedded::embed(db, file_id, None)
}

/// Removes a file we created. The user's original is never deleted.
fn discard(path: &Path, copied: bool) {
    if copied {
        let _ = fs::remove_file(path);
    }
}

fn book_file(path: &Path, analysis: &Analysis) -> BookFile {
    BookFile {
        path: path.to_string_lossy().into_owned(),
        format: analysis.format.code().to_string(),
        size: analysis.size,
        sha256: analysis.sha256.clone(),
        ..BookFile::default()
    }
}

/// Best effort: a missing thumbnail is not an import failure.
fn store_cover(db: &Db, config: &ImportConfig, book_id: i64, analysis: &Analysis) {
    let Some(thumbnail) = &analysis.thumbnail else {
        return;
    };
    let name = format!("{book_id}.jpg");
    let written = fs::create_dir_all(&config.covers_dir)
        .and_then(|()| fs::write(config.covers_dir.join(&name), thumbnail));
    if written.is_ok() {
        let _ = db.write(|tx| books::set_cover(tx, book_id, &name));
    }
}

fn metadata_to_book(metadata: &Metadata) -> Book {
    Book {
        title: metadata.title.clone(),
        title_sort: metadata.title_sort.clone(),
        description: metadata.description.clone(),
        language: metadata.language.clone(),
        isbn: metadata.isbn.clone(),
        published_at: metadata.published.clone(),
        series_index: metadata.series_index,
        series: (!metadata.series.is_empty()).then(|| Series {
            name: metadata.series.clone(),
            ..Series::default()
        }),
        authors: metadata
            .contributors
            .iter()
            .zip(0..)
            .map(|(c, position)| Contribution {
                author: Author {
                    name: c.name.clone(),
                    sort_name: c.sort_name.clone(),
                    ..Author::default()
                },
                role: c.role.clone(),
                position,
            })
            .collect(),
        tags: metadata
            .tags
            .iter()
            .map(|name| Tag {
                name: name.clone(),
                ..Tag::default()
            })
            .collect(),
        ..Book::default()
    }
}
