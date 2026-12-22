//! The files of the managed library: which ones Reliure owns, and moving them with their book.

use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};

use crate::library::dest_path;
use crate::models::Book;

/// A file moved on disk, to undo it if the rest fails.
#[derive(Debug, Clone)]
pub struct Move {
    pub file_id: i64,
    pub from: PathBuf,
    pub to: PathBuf,
}

/// A path without `.` and `..`, made absolute. No file system access: the path need not exist.
fn normalize(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// True for a file inside `library_dir` (the folder itself is not a file of it). Compared by
/// path components: `/Livres2/a.epub` is not in `/Livres`.
pub fn is_managed(path: &str, library_dir: &str) -> bool {
    if path.is_empty() || library_dir.is_empty() {
        return false;
    }
    let (path, root) = (
        normalize(Path::new(path)),
        normalize(Path::new(library_dir)),
    );
    path != root && path.starts_with(root)
}

/// Both paths are the same file on disk, whatever their spelling: a rename that only changes
/// the case on a case-insensitive disk targets the file itself.
pub fn same_file(a: &Path, b: &Path) -> bool {
    if normalize(a) == normalize(b) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        match (fs::metadata(a), fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        match (fs::canonicalize(a), fs::canonicalize(b)) {
            (Ok(a), Ok(b)) => {
                a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
            }
            _ => false,
        }
    }
}

/// `wanted` if it is free or is `current` itself, else `name (2).ext`, `name (3).ext`…
fn unique_path(wanted: &Path, current: &Path) -> PathBuf {
    if !wanted.exists() || same_file(wanted, current) {
        return wanted.to_path_buf();
    }
    let stem = wanted
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let extension = wanted
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| wanted.with_file_name(format!("{stem} ({n}){extension}")))
        .find(|candidate| !candidate.exists() || same_file(candidate, current))
        .expect("an unbounded range always ends")
}

/// Moves the managed files of `before` to where `after` (title, first author) wants them.
/// Files outside the library are left alone. On an error, returns what was moved so far so the
/// caller can undo it.
pub fn move_managed_files(
    library_dir: &str,
    before: &Book,
    after: &Book,
) -> Result<Vec<Move>, (Vec<Move>, anyhow::Error)> {
    let author = after
        .author_names()
        .first()
        .copied()
        .unwrap_or("")
        .to_string();
    let mut moved = Vec::new();
    for file in before
        .files
        .iter()
        .filter(|f| is_managed(&f.path, library_dir))
    {
        let current = Path::new(&file.path);
        let wanted = dest_path(
            Path::new(library_dir),
            &author,
            &after.title,
            current,
            &file.format,
        );
        let target = unique_path(&wanted, current);
        if normalize(&target) == normalize(current) {
            continue;
        }
        if let Err(error) = relocate(current, &target) {
            return Err((moved, error));
        }
        moved.push(Move {
            file_id: file.id,
            from: current.to_path_buf(),
            to: target,
        });
    }
    Ok(moved)
}

fn relocate(from: &Path, to: &Path) -> Result<()> {
    let folder = to.parent().context("destination without folder")?;
    fs::create_dir_all(folder).with_context(|| format!("creating {folder:?}"))?;
    fs::rename(from, to).with_context(|| format!("moving {from:?} to {to:?}"))
}

/// Puts moved files back, newest first. Returns the problems met: an empty list means all is
/// as before.
pub fn undo_moves(moved: &[Move]) -> Vec<String> {
    let mut problems = Vec::new();
    for mv in moved.iter().rev() {
        let back = mv
            .from
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::rename(&mv.to, &mv.from));
        if let Err(error) = back {
            problems.push(format!("{:?}: {error}", mv.from));
        }
    }
    problems
}

/// Removes the empty folders above `dir`, up to but never including `library_dir`.
pub fn remove_empty_parents(dir: &Path, library_dir: &str) {
    let mut dir = dir.to_path_buf();
    while is_managed(&dir.to_string_lossy(), library_dir) && fs::remove_dir(&dir).is_ok() {
        if !dir.pop() {
            break;
        }
    }
}
