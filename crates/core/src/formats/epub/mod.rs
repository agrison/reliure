//! EPUB: `META-INF/container.xml` → OPF package → Dublin Core, Calibre and EPUB 3 metadata,
//! cover image, and rewriting of the OPF. Nothing here panics or gives up on a damaged file.

pub(crate) mod opf;
pub(crate) mod text;
mod write;

use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use zip::ZipArchive;

use super::{Metadata, fallback_title};
pub use write::write_metadata;

/// The most bytes read from one entry, so a hostile archive cannot use all the memory. The
/// size announced by the archive is never trusted.
const MAX_ENTRY_BYTES: u64 = 32 << 20;

/// The metadata of an EPUB. A file that cannot be read gives its name as the title and
/// `degraded` says why; a damaged OPF keeps what was read before the damage.
pub fn metadata(path: &Path) -> Metadata {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fallback = |reason: String| Metadata {
        title: fallback_title(path),
        degraded: Some(format!("epub {name:?}: {reason}")),
        ..Metadata::default()
    };
    let mut archive = match Archive::open(path) {
        Ok(archive) => archive,
        Err(error) => return fallback(format!("not a readable archive: {error:#}")),
    };
    let (package, _) = match archive.package() {
        Ok(found) => found,
        Err(error) => return fallback(format!("{error:#}")),
    };
    let mut metadata = package.to_metadata();
    if metadata.title.trim().is_empty() {
        metadata.title = fallback_title(path);
    }
    metadata.degraded = package
        .damage
        .map(|damage| format!("epub {name:?}: {damage}"));
    metadata
}

/// The cover image of an EPUB, `None` when it has no image.
pub fn cover(path: &Path) -> Result<Option<Vec<u8>>> {
    let mut archive = Archive::open(path)?;
    let (package, opf_path) = archive.package()?;
    match package.cover_href() {
        Some(href) => Ok(Some(archive.read(&text::resolve_href(&opf_path, &href))?)),
        None => Ok(None),
    }
}

/// An EPUB file opened as a ZIP archive, with its entry names listed once.
pub(crate) struct Archive {
    zip: ZipArchive<File>,
    names: Vec<String>,
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Archive> {
        let file = File::open(path).context("cannot open the file")?;
        let zip = ZipArchive::new(file)?;
        let names = (0..zip.len())
            .map(|index| match zip.name_for_index(index) {
                Some(Ok(name)) => name.into_owned(),
                _ => String::new(),
            })
            .collect();
        Ok(Archive { zip, names })
    }

    /// The index of an entry: exact name first, then ignoring case (some archives disagree).
    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        let name = text::clean_path(name);
        self.names
            .iter()
            .position(|entry| text::clean_path(entry) == name)
            .or_else(|| {
                let lower = name.to_lowercase();
                self.names
                    .iter()
                    .position(|entry| text::clean_path(entry).to_lowercase() == lower)
            })
    }

    pub(crate) fn name(&self, index: usize) -> &str {
        &self.names[index]
    }

    pub(crate) fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let index = self
            .find(name)
            .ok_or_else(|| anyhow!("entry {name:?} not found"))?;
        self.read_index(index)
    }

    pub(crate) fn read_index(&mut self, index: usize) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.zip
            .by_index(index)?
            .take(MAX_ENTRY_BYTES)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    pub(crate) fn raw(&mut self, index: usize) -> Result<zip::read::ZipFile<'_, File>> {
        Ok(self.zip.by_index_raw(index)?)
    }

    /// The uncompressed size the archive announces (only an estimate: never trusted for reading).
    pub(crate) fn announced_size(&mut self, index: usize) -> u64 {
        self.zip.by_index_raw(index).map_or(0, |entry| entry.size())
    }

    pub(crate) fn len(&self) -> usize {
        self.names.len()
    }

    /// The path of the OPF: the one `container.xml` names, else the first `*.opf` entry.
    pub(crate) fn opf_path(&mut self) -> Option<String> {
        let from_container = self
            .read("META-INF/container.xml")
            .ok()
            .and_then(|bytes| opf::rootfile_path(&text::decode(&bytes).0));
        from_container.or_else(|| {
            self.names
                .iter()
                .find(|name| name.to_lowercase().ends_with(".opf"))
                .cloned()
        })
    }

    /// The parsed OPF and its path.
    pub(crate) fn package(&mut self) -> Result<(opf::Package, String)> {
        let opf_path = self
            .opf_path()
            .ok_or_else(|| anyhow!("no OPF package document found"))?;
        let bytes = self
            .read(&opf_path)
            .with_context(|| format!("reading {opf_path}"))?;
        Ok((opf::parse(&text::decode(&bytes).0), opf_path))
    }
}
