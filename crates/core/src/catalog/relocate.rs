//! Giving a file its new place after the user moved it (another disk, another folder): one
//! file chosen by hand, or every missing file found again in a folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::books;
use crate::db::Db;
use crate::formats;
use crate::library::{hash_file, scan};
use crate::models::BookFile;

/// A file given its new place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relocated {
    /// The content is not the one known (rewritten by another program, or another file).
    pub changed: bool,
}

/// Points the file `file_id` at `new_path`: same format, a place no other file of the library
/// has. Its fingerprint and size are read again.
pub fn relocate(db: &Db, file_id: i64, new_path: &Path) -> Result<Relocated> {
    let Some(file) = db.read(|c| books::file(c, file_id))? else {
        bail!("file {file_id} not found");
    };
    if !new_path.is_file() {
        bail!("{} is not a file", new_path.display());
    }
    let format = formats::detect(new_path).map(|f| f.code());
    if format.map(str::to_lowercase) != Some(file.format.to_lowercase()) {
        bail!(
            "{} is not a {} file",
            new_path.display(),
            file.format.to_uppercase()
        );
    }
    let path = new_path.to_string_lossy().into_owned();
    if let Some(other) = db.read(|c| books::file_at(c, &path))?
        && other.id != file_id
    {
        bail!("{} is already the file of another book", new_path.display());
    }
    let (sha, size) = hash_file(new_path)?;
    db.write(|tx| books::update_file(tx, file_id, &path, size, &sha))?;
    log::info!("file {file_id} relocated");
    Ok(Relocated {
        changed: sha != file.sha256,
    })
}

/// The files that should be on disk and are not there (a file stored in the database never
/// is missing).
pub fn missing<'a>(files: impl IntoIterator<Item = &'a BookFile>) -> Vec<&'a BookFile> {
    files
        .into_iter()
        .filter(|f| !f.is_embedded() && !Path::new(&f.path).is_file())
        .collect()
}

/// What `find_moved` found: the new place of each missing file found, and how many are still
/// missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub matches: Vec<(i64, PathBuf)>,
    pub still_missing: usize,
}

/// Looks under `folder` for the missing files among `files`: a file of the same name and size;
/// when several are, the one with the same fingerprint. Writes nothing.
pub fn find_moved(files: &[BookFile], folder: &Path) -> Result<Found> {
    let missing = missing(files);
    let mut found = Found::default();
    if missing.is_empty() {
        return Ok(found);
    }
    // Candidates by (lowercase name, size).
    let mut candidates: HashMap<(String, u64), Vec<PathBuf>> = HashMap::new();
    for path in scan(folder)? {
        let Ok(metadata) = path.metadata() else {
            continue;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        candidates
            .entry((name, metadata.len()))
            .or_default()
            .push(path);
    }
    for file in missing {
        let key = (
            file.file_name().to_lowercase(),
            u64::try_from(file.size).unwrap_or(0),
        );
        let chosen = match candidates.get(&key).map(Vec::as_slice) {
            Some([one]) => Some(one.clone()),
            Some(several) => several
                .iter()
                .find(|p| hash_file(p).is_ok_and(|(sha, _)| sha == file.sha256))
                .cloned(),
            None => None,
        };
        match chosen {
            Some(path) => found.matches.push((file.id, path)),
            None => found.still_missing += 1,
        }
    }
    Ok(found)
}

/// Writes the places `find_moved` found, all in one transaction. A place another file already
/// has is skipped. Returns how many files were updated.
pub fn apply_moved(db: &Db, matches: &[(i64, PathBuf)]) -> Result<usize> {
    let updated = db.write(|tx| {
        let mut updated = 0;
        for (file_id, path) in matches {
            let path = path.to_string_lossy();
            if books::file_at(tx, &path)?.is_some_and(|other| other.id != *file_id) {
                continue;
            }
            if let Some(file) = books::file(tx, *file_id)? {
                books::update_file(tx, *file_id, &path, file.size, &file.sha256)?;
                updated += 1;
            }
        }
        Ok(updated)
    })?;
    log::info!("{updated} moved files found again");
    Ok(updated)
}
