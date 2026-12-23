//! The watched folder: new ebooks dropped in it are imported by themselves.
//!
//! One thread looks at the folder every two seconds. There is no file-notification crate: a
//! regular pass also works on network drives. A file is imported once it has kept the same
//! size and date for the configured delay (it is probably done being copied), and the settings
//! are read again at every pass, so a change takes effect without restarting anything.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};

use crate::books;
use crate::db::Db;
use crate::library::{self, ImportConfig, ImportMode, Outcome};
use crate::settings::Settings;

const PASS_EVERY: Duration = Duration::from_secs(2);

/// What the watcher is doing, for the settings page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// Looking at the folder.
    pub running: bool,
    /// The last thing that went wrong; cleared by the next pass that works.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Status(Status),
    /// A file was imported: the library changed.
    Imported,
}

/// A file of the folder, as the last pass saw it.
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

/// What is known about a file between two passes.
#[derive(Debug, Clone)]
pub struct Seen {
    size: u64,
    modified: SystemTime,
    /// Since when it has not changed.
    since: Instant,
    /// Already imported: not again until it changes.
    done: bool,
}

/// The files that are ready to import: unchanged for `delay`. They are marked as done in `seen`,
/// and imported again only if they change later. Files that disappeared are forgotten. Pure: it
/// does not touch the disk.
pub fn ready(
    seen: &mut HashMap<PathBuf, Seen>,
    files: &[FileInfo],
    delay: Duration,
    now: Instant,
) -> Vec<PathBuf> {
    seen.retain(|path, _| files.iter().any(|file| &file.path == path));
    let mut ready = Vec::new();
    for file in files {
        match seen.get_mut(&file.path) {
            Some(known) if known.size == file.size && known.modified == file.modified => {
                if !known.done && now.duration_since(known.since) >= delay {
                    known.done = true;
                    ready.push(file.path.clone());
                }
            }
            _ => {
                seen.insert(
                    file.path.clone(),
                    Seen {
                        size: file.size,
                        modified: file.modified,
                        since: now,
                        done: false,
                    },
                );
            }
        }
    }
    ready
}

/// The importable files of `dir`. In copy mode what is under the library folder is left out,
/// or the application would import itself.
pub fn list(dir: &Path, settings: &Settings) -> Result<Vec<FileInfo>> {
    let meta = fs::metadata(dir).with_context(|| format!("watched folder {}", dir.display()))?;
    if !meta.is_dir() {
        bail!("{} is not a folder", dir.display());
    }
    let library_dir = Path::new(&settings.library_dir);
    Ok(library::scan(dir)?
        .into_iter()
        .filter(|path| !(settings.import_mode == ImportMode::Copy && path.starts_with(library_dir)))
        .filter_map(|path| {
            let meta = fs::metadata(&path).ok().filter(|m| m.is_file())?;
            Some(FileInfo {
                size: meta.len(),
                modified: meta.modified().ok()?,
                path,
            })
        })
        .collect())
}

/// Imports one file. In copy mode, with the option on, the source is deleted once the library
/// is known to hold a complete copy; a duplicate counts, its content is already there.
pub fn import_file(
    db: &Db,
    settings: &Settings,
    covers_dir: &Path,
    path: &Path,
) -> Result<Outcome> {
    let size = fs::metadata(path)?.len();
    let config = ImportConfig::new(
        settings.import_mode,
        PathBuf::from(&settings.library_dir),
        covers_dir.to_owned(),
    );
    let (mut outcome, mut book_id, mut error) = (Outcome::Failed, 0, None);
    library::import(
        db,
        &config,
        vec![path.to_owned()],
        &AtomicBool::new(false),
        |p| {
            (outcome, book_id, error) = (p.outcome, p.book_id, p.error);
        },
    );
    if outcome == Outcome::Failed {
        bail!(
            "{}: {}",
            path.display(),
            error.unwrap_or_else(|| "import failed".into())
        );
    }
    if settings.import_mode == ImportMode::Copy
        && settings.watch_folder_delete_source
        && library_holds_a_copy(db, book_id, size)
    {
        match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("deleting {}", path.display()));
            }
            _ => {}
        }
    }
    Ok(outcome)
}

/// The book has a file of that size that exists (on disk, or stored in the database).
fn library_holds_a_copy(db: &Db, book_id: i64, size: u64) -> bool {
    db.read(|conn| books::load(conn, book_id))
        .ok()
        .flatten()
        .is_some_and(|book| {
            book.files
                .iter()
                .any(|f| f.size as u64 == size && (f.is_embedded() || Path::new(&f.path).is_file()))
        })
}

/// The thread. Dropping it stops it.
pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    /// `on_event` is called from the watcher thread.
    pub fn start(
        db: Arc<Db>,
        covers_dir: PathBuf,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Watcher {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("watch-folder".into())
            .spawn(move || run(&db, &covers_dir, &flag, &on_event))
            .ok();
        Watcher { stop, thread }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(db: &Db, covers_dir: &Path, stop: &AtomicBool, on_event: &impl Fn(Event)) {
    let default_dir = crate::paths::default_library_dir()
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut seen = HashMap::new();
    let mut last = Status::default();
    let mut report = |status: Status| {
        if status != last {
            last = status.clone();
            on_event(Event::Status(status));
        }
    };
    while !stop.load(Ordering::Relaxed) {
        let status = match Settings::read(db, &default_dir) {
            Ok(settings)
                if settings.watch_folder_enabled && !settings.watch_folder_dir.is_empty() =>
            {
                pass(db, &settings, covers_dir, &mut seen, stop, on_event)
            }
            Ok(_) => {
                seen.clear();
                Status::default()
            }
            Err(error) => Status {
                running: false,
                error: Some(format!("{error:#}")),
            },
        };
        report(status);
        // In small steps, to stop quickly.
        for _ in 0..(PASS_EVERY.as_millis() / 100) {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// One look at the folder: imports what is ready. A folder that cannot be read (unplugged
/// drive) is an error shown until a later pass works.
fn pass(
    db: &Db,
    settings: &Settings,
    covers_dir: &Path,
    seen: &mut HashMap<PathBuf, Seen>,
    stop: &AtomicBool,
    on_event: &impl Fn(Event),
) -> Status {
    let files = match list(Path::new(&settings.watch_folder_dir), settings) {
        Ok(files) => files,
        Err(error) => {
            seen.clear();
            return Status {
                running: true,
                error: Some(format!("{error:#}")),
            };
        }
    };
    let delay = Duration::from_secs(u64::from(settings.watch_folder_delay_seconds));
    let mut error = None;
    for path in ready(seen, &files, delay, Instant::now()) {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match import_file(db, settings, covers_dir, &path) {
            Ok(Outcome::Imported | Outcome::Attached) => on_event(Event::Imported),
            Ok(_) => {}
            Err(e) => {
                log::warn!("watched folder: {e:#}");
                error = Some(format!("{e:#}"));
            }
        }
    }
    Status {
        running: true,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64, second: u64) -> FileInfo {
        FileInfo {
            path: name.into(),
            size,
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(second),
        }
    }

    const DELAY: Duration = Duration::from_secs(10);

    #[test]
    fn a_stable_file_is_ready_after_the_delay_once() {
        let mut seen = HashMap::new();
        let start = Instant::now();
        let files = [file("a.epub", 100, 1)];
        assert!(
            ready(&mut seen, &files, DELAY, start).is_empty(),
            "first sight"
        );
        assert!(ready(&mut seen, &files, DELAY, start + Duration::from_secs(5)).is_empty());
        assert_eq!(
            ready(&mut seen, &files, DELAY, start + DELAY),
            [PathBuf::from("a.epub")]
        );
        assert!(
            ready(&mut seen, &files, DELAY, start + DELAY * 3).is_empty(),
            "already done"
        );
    }

    #[test]
    fn a_growing_file_keeps_waiting() {
        let mut seen = HashMap::new();
        let start = Instant::now();
        ready(&mut seen, &[file("a.epub", 100, 1)], DELAY, start);
        let later = start + Duration::from_secs(9);
        assert!(ready(&mut seen, &[file("a.epub", 200, 2)], DELAY, later).is_empty());
        // The delay counts from the last change.
        assert!(
            ready(
                &mut seen,
                &[file("a.epub", 200, 2)],
                DELAY,
                later + Duration::from_secs(9)
            )
            .is_empty()
        );
        assert_eq!(
            ready(&mut seen, &[file("a.epub", 200, 2)], DELAY, later + DELAY).len(),
            1
        );
    }

    #[test]
    fn a_file_changed_after_its_import_is_imported_again() {
        let mut seen = HashMap::new();
        let start = Instant::now();
        let original = [file("a.epub", 100, 1)];
        ready(&mut seen, &original, DELAY, start);
        assert_eq!(ready(&mut seen, &original, DELAY, start + DELAY).len(), 1);
        let changed = [file("a.epub", 150, 9)];
        let t = start + DELAY * 2;
        assert!(ready(&mut seen, &changed, DELAY, t).is_empty());
        assert_eq!(ready(&mut seen, &changed, DELAY, t + DELAY).len(), 1);
    }

    #[test]
    fn deleted_files_are_forgotten() {
        let mut seen = HashMap::new();
        let start = Instant::now();
        ready(&mut seen, &[file("a.epub", 1, 1)], DELAY, start);
        ready(&mut seen, &[], DELAY, start);
        assert!(seen.is_empty());
    }

    #[test]
    fn a_zero_delay_still_waits_for_a_second_look() {
        let mut seen = HashMap::new();
        let now = Instant::now();
        let files = [file("a.epub", 1, 1)];
        assert!(ready(&mut seen, &files, Duration::ZERO, now).is_empty());
        assert_eq!(ready(&mut seen, &files, Duration::ZERO, now).len(), 1);
    }
}
