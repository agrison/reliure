//! Where imported files live on disk, and how they get there.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

/// A single path component is capped (in characters) to stay far from file system limits.
const MAX_NAME_CHARS: usize = 150;

/// The SHA-256 (hex) and the size of a file, read in one pass.
pub fn hash_file(path: &Path) -> Result<(String, i64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 256 << 10];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read;
    }
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((hex, size as i64))
}

/// An arbitrary author or title as one safe path component: reserved and control characters
/// become `_`, spaces and dots around it are removed (Windows dislikes them), and it is cut to
/// 150 characters. Reserved Windows names (`CON`, `NUL`…) are not handled, as in the Go version.
pub fn sanitize(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    let trimmed = replaced.trim_matches([' ', '.']);
    if trimmed.is_empty() {
        return "_".into();
    }
    let capped: String = trimmed.chars().take(MAX_NAME_CHARS).collect();
    capped.trim_end_matches([' ', '.']).to_string()
}

/// `library_dir/Author/Title/Title.ext`. The names stay in English: those folders exist already.
pub fn dest_path(
    library_dir: &Path,
    author: &str,
    title: &str,
    source: &Path,
    format: &str,
) -> PathBuf {
    let author = if author.is_empty() {
        "Unknown Author"
    } else {
        author
    };
    let title = if title.is_empty() { "Untitled" } else { title };
    let extension = match source.extension() {
        Some(ext) => format!(".{}", ext.to_string_lossy().to_lowercase()),
        None => format!(".{format}"),
    };
    let title = sanitize(title);
    library_dir
        .join(sanitize(author))
        .join(&title)
        .join(format!("{title}{extension}"))
}

/// Copies `source` to `dest` (a numeric suffix is added if the name is taken), creating the
/// folders. The file appears under its final name only once complete. Returns the final path.
pub fn place_file(source: &Path, dest: &Path) -> Result<PathBuf> {
    let parent = dest.parent().context("destination without folder")?;
    fs::create_dir_all(parent).with_context(|| format!("creating {parent:?}"))?;
    let final_path = unique_path(dest);
    let mut temp = final_path.clone().into_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let copied = copy_synced(source, &temp)
        .and_then(|()| fs::rename(&temp, &final_path).map_err(Into::into));
    if let Err(error) = copied {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(final_path)
}

fn copy_synced(source: &Path, dest: &Path) -> Result<()> {
    let mut input = File::open(source)?;
    let mut output = File::create(dest)?;
    io::copy(&mut input, &mut output)?;
    output.sync_all()?;
    Ok(())
}

/// `path` if it is free, else `stem (2).ext`, `stem (3).ext`… Deduplication already ruled out
/// an identical file, so a taken name means a different file.
fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let extension = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}){extension}")))
        .find(|candidate| !candidate.exists())
        .expect("an unbounded range always ends")
}
