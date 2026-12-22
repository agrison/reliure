//! Reliure's version 1 reader inventory, shared with the Go application.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};

use crate::library::remote_path::is_inbox_path;
use crate::shelves::DevicePresence;
use crate::snapshot::Library;

pub const INVENTORY_FILENAME: &str = ".reliure";
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub book_id: i64,
    pub file_id: i64,
    pub remote_path: String,
    pub format: String,
    pub size: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sha256: String,
    pub sent_at: String,
    pub title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inventory {
    pub schema_version: u32,
    pub generated_at: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub device_name: String,
    #[serde(deserialize_with = "entries")]
    pub entries: Vec<Entry>,
}

fn entries<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Entry>, D::Error> {
    // Older Go inventories can write a nil slice as null.
    Ok(Option::<Vec<Entry>>::deserialize(deserializer)?.unwrap_or_default())
}

impl Inventory {
    pub fn new(device_name: &str) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            generated_at: Timestamp::now().to_string(),
            device_name: device_name.into(),
            entries: Vec::new(),
        }
    }

    pub fn upsert(&mut self, entries: impl IntoIterator<Item = Entry>) {
        let mut lookup: HashMap<_, _> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (key(entry), index))
            .collect();
        for mut entry in entries {
            if entry.sent_at.is_empty() {
                entry.sent_at = Timestamp::now().to_string();
            }
            let key = key(&entry);
            if let Some(&index) = lookup.get(&key) {
                self.entries[index] = entry;
            } else {
                lookup.insert(key, self.entries.len());
                self.entries.push(entry);
            }
        }
    }

    pub fn by_book_id(&self) -> HashMap<i64, &Entry> {
        self.entries
            .iter()
            .map(|entry| (entry.book_id, entry))
            .collect()
    }

    fn prepare(&mut self) {
        self.schema_version = SCHEMA_VERSION;
        self.generated_at = Timestamp::now().to_string();
        self.entries
            .sort_by_cached_key(|entry| (lower(&entry.remote_path), entry.file_id));
    }
}

/// Absence is known only after successfully loading the active or remembered reader's cache.
#[derive(Debug, Default)]
pub struct BookStates {
    present: Option<HashSet<i64>>,
}

impl BookStates {
    pub fn from_inventory(inventory: &Inventory) -> Self {
        Self {
            present: Some(
                inventory
                    .entries
                    .iter()
                    .map(|entry| entry.book_id)
                    .collect(),
            ),
        }
    }

    pub fn status(&self, book: i64) -> DevicePresence {
        match &self.present {
            Some(present) if present.contains(&book) => DevicePresence::Present,
            Some(_) => DevicePresence::Absent,
            None => DevicePresence::Unknown,
        }
    }

    pub fn snapshot(&self, library: &Library) -> Option<HashMap<i64, DevicePresence>> {
        self.present.as_ref().map(|_| {
            library
                .books
                .iter()
                .map(|book| (book.id, self.status(book.id)))
                .collect()
        })
    }
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn load(&self, device_name: &str) -> Result<Inventory> {
        let data = match fs::read(self.path(device_name)) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Inventory::new(device_name));
            }
            Err(error) => return Err(error).context("reading the device inventory"),
        };
        let mut inventory = decode(&data)?;
        // The requested cache key is authoritative, even in older manifests.
        inventory.device_name = device_name.into();
        Ok(inventory)
    }

    /// Commits the merged inventory locally before any attempt to send the same JSON.
    pub fn save(&self, inventory: &mut Inventory) -> Result<Vec<u8>> {
        ensure!(
            inventory.schema_version <= SCHEMA_VERSION,
            "unsupported device inventory schema"
        );
        ensure!(
            inventory
                .entries
                .iter()
                .all(|entry| is_inbox_path(&entry.remote_path)),
            "invalid device inventory path"
        );
        inventory.prepare();
        let data = serde_json::to_vec_pretty(inventory)?;
        fs::create_dir_all(&self.dir)?;
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        file.write_all(&data)?;
        file.as_file().sync_all()?;
        file.persist(self.path(&inventory.device_name))
            .context("saving the device inventory")?;
        Ok(data)
    }

    pub fn all_book_ids(&self) -> Result<HashSet<i64>> {
        let files = match fs::read_dir(&self.dir) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(HashSet::new()),
            Err(error) => return Err(error.into()),
        };
        let mut books = HashSet::new();
        for file in files {
            let file = file?;
            let path = file.path();
            if file.file_type()?.is_file()
                && path.extension().is_some_and(|ext| ext == "json")
                && let Ok(bytes) = fs::read(path)
                && let Ok(inventory) = decode(&bytes)
            {
                books.extend(
                    inventory
                        .entries
                        .into_iter()
                        .map(|entry| entry.book_id)
                        .filter(|id| *id > 0),
                );
            }
        }
        Ok(books)
    }

    fn path(&self, device_name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", safe_name(device_name)))
    }
}

fn decode(bytes: &[u8]) -> Result<Inventory> {
    let mut inventory: Inventory =
        serde_json::from_slice(bytes).context("invalid device inventory JSON")?;
    ensure!(
        inventory.schema_version <= SCHEMA_VERSION,
        "unsupported device inventory schema"
    );
    inventory.schema_version = SCHEMA_VERSION;
    inventory
        .entries
        .retain(|entry| is_inbox_path(&entry.remote_path));
    Ok(inventory)
}

fn key(entry: &Entry) -> String {
    if entry.file_id > 0 {
        format!("file:{}", entry.file_id)
    } else {
        format!("path:{}", lower(&entry.remote_path))
    }
}

fn lower(value: &str) -> String {
    value
        .chars()
        .map(|ch| ch.to_lowercase().next().unwrap_or(ch))
        .collect()
}

fn safe_name(device_name: &str) -> String {
    let name: String = device_name
        .trim()
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            ch if ch < ' ' => '_',
            _ => ch,
        })
        .collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() {
        "unknown-device".into()
    } else {
        name.into()
    }
}
