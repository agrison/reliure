//! KOReader's per-book sidecars (`<book>.sdr/metadata.<ext>.lua`): reading progress, status,
//! rating and annotations. A sidecar is a Lua chunk `return { … }`; it is evaluated in a bare
//! Luau machine (no library, a deadline) so that it is only ever data. Reliure reads these
//! files and never writes them.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use mlua::{Lua, LuaOptions, StdLib, Table, Value};

/// Longest evaluation of one sidecar.
const DEADLINE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Annotation {
    /// The highlighted passage; empty for a bare note.
    pub text: String,
    pub note: String,
    pub chapter: String,
    /// KOReader's `YYYY-MM-DD HH:MM:SS`, kept as it is.
    pub datetime: String,
    /// Highlight style (`lighten`, `underscore`…).
    pub drawer: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sidecar {
    /// The metadata file; empty when the data came from the network.
    pub path: String,
    /// The document file name rebuilt from the folder (`Book.sdr` → `Book.epub`).
    pub doc_basename: String,
    pub format: String,
    pub title: String,
    pub authors: Vec<String>,
    pub language: String,
    /// 0 to 1.
    pub percent_finished: f64,
    /// 0 when unknown.
    pub total_pages: i64,
    /// `new`, `reading`, `complete`, `abandoned`, or empty.
    pub status: String,
    pub modified_at: String,
    /// 1 to 5, 0 when not rated.
    pub rating: i64,
    pub annotations: Vec<Annotation>,
}

/// Parses sidecar bytes (read from a file or fetched from a reader).
pub fn parse(data: &[u8]) -> Result<Sidecar> {
    let source = String::from_utf8_lossy(data);
    let lua = Lua::new_with(StdLib::NONE, LuaOptions::default())?;
    let started = Instant::now();
    lua.set_interrupt(move |_| {
        if started.elapsed() > DEADLINE {
            Err(mlua::Error::runtime("sidecar too slow"))
        } else {
            Ok(mlua::VmState::Continue)
        }
    });
    // An empty environment: the chunk sees no function, no library.
    let table: Value = lua
        .load(&*source)
        .set_name("sidecar")
        .set_mode(mlua::chunk::ChunkMode::Text)
        .set_environment(lua.create_table()?)
        .eval()
        .context("evaluating the sidecar")?;
    let Value::Table(root) = table else {
        bail!("the sidecar is not a table");
    };
    // The table must not outlive the machine: only plain data leaves this function.
    read_root(&root)
}

pub fn parse_file(path: &Path) -> Result<Sidecar> {
    let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut sidecar = parse(&data)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    sidecar.path = path.to_string_lossy().into_owned();
    sidecar.format = format_of(name);
    sidecar.doc_basename = doc_basename(path, &sidecar.format);
    Ok(sidecar)
}

/// Every `*.sdr/metadata.*.lua` under `root`. A file that cannot be parsed is reported in the
/// second list, not fatal.
pub fn scan(root: &Path) -> (Vec<Sidecar>, Vec<String>) {
    let (mut sidecars, mut errors) = (Vec::new(), Vec::new());
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue; // unreadable folder: skip it, go on
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() && is_metadata_name(&entry.file_name().to_string_lossy()) {
                match parse_file(&path) {
                    Ok(sidecar) => sidecars.push(sidecar),
                    Err(error) => errors.push(format!("{}: {error:#}", path.display())),
                }
            }
        }
    }
    sidecars.sort_by(|a, b| a.path.cmp(&b.path));
    (sidecars, errors)
}

fn is_metadata_name(name: &str) -> bool {
    name.starts_with("metadata.") && name.ends_with(".lua")
}

/// `metadata.epub.lua` → `epub`.
fn format_of(name: &str) -> String {
    let name = name.strip_suffix(".lua").unwrap_or(name);
    name.strip_prefix("metadata.")
        .unwrap_or(name)
        .to_lowercase()
}

/// `Book.sdr/metadata.epub.lua` → `Book.epub`.
fn doc_basename(metadata: &Path, format: &str) -> String {
    let folder = metadata
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let stem = folder.strip_suffix(".sdr").unwrap_or(folder);
    let has_extension = Path::new(stem)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(format));
    if stem.is_empty() || format.is_empty() || has_extension {
        stem.to_string()
    } else {
        format!("{stem}.{format}")
    }
}

fn read_root(root: &Table) -> Result<Sidecar> {
    let mut sidecar = Sidecar {
        percent_finished: number(root, "percent_finished"),
        total_pages: total_pages(root),
        ..Sidecar::default()
    };
    if let Some(summary) = table(root, "summary") {
        sidecar.status = normalize_status(&text(&summary, "status")).into();
        sidecar.modified_at = text(&summary, "modified");
        sidecar.rating = (number(&summary, "rating") as i64).clamp(0, 5);
    }
    if let Some(props) = table(root, "doc_props") {
        sidecar.title = text(&props, "title");
        sidecar.authors = text(&props, "authors")
            .split('\n')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        sidecar.language = text(&props, "language");
    }
    sidecar.annotations = annotations(root);
    Ok(sidecar)
}

/// The modern `annotations` array, else the old `highlight` and `bookmarks` tables.
fn annotations(root: &Table) -> Vec<Annotation> {
    if let Some(array) = table(root, "annotations") {
        let found: Vec<Annotation> = tables_of(&array).iter().map(annotation).collect();
        if !found.is_empty() {
            return found;
        }
    }
    let mut found = Vec::new();
    // highlight = { [page] = { [i] = { text, chapter, datetime, drawer } } }
    if let Some(highlights) = table(root, "highlight") {
        let mut pages: Vec<(f64, Table)> = highlights
            .pairs::<Value, Value>()
            .flatten()
            .filter_map(|(key, value)| match value {
                Value::Table(page) => Some((as_number(&key).unwrap_or(f64::MAX), page)),
                _ => None,
            })
            .collect();
        pages.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, page) in pages {
            found.extend(tables_of(&page).iter().map(annotation));
        }
    }
    // In the old layout the notes are in the bookmarks.
    if let Some(bookmarks) = table(root, "bookmarks") {
        for bookmark in tables_of(&bookmarks) {
            let note = [text(&bookmark, "note"), text(&bookmark, "notes")]
                .into_iter()
                .find(|note| !note.is_empty())
                .unwrap_or_default();
            if !note.is_empty() {
                found.push(Annotation {
                    note,
                    text: text(&bookmark, "text"),
                    chapter: text(&bookmark, "chapter"),
                    datetime: text(&bookmark, "datetime"),
                    drawer: String::new(),
                });
            }
        }
    }
    found
}

fn annotation(t: &Table) -> Annotation {
    Annotation {
        text: text(t, "text"),
        note: text(t, "note"),
        chapter: text(t, "chapter"),
        datetime: text(t, "datetime"),
        drawer: text(t, "drawer"),
    }
}

/// `doc_pages`, or `stats.pages` when only the statistics plugin wrote it.
fn total_pages(root: &Table) -> i64 {
    let pages = number(root, "doc_pages") as i64;
    if pages > 0 {
        return pages;
    }
    table(root, "stats").map_or(0, |stats| (number(&stats, "pages") as i64).max(0))
}

fn normalize_status(status: &str) -> &'static str {
    match status.trim().to_lowercase().as_str() {
        "reading" => "reading",
        "complete" | "finished" => "complete",
        "abandoned" => "abandoned",
        "new" | "tbr" => "new",
        _ => "",
    }
}

// ----- Lua values -----

/// A text, trimmed. KOReader can write one cut in the middle of a character: read it as bytes
/// and replace what is not valid, so the rest of the file is not lost.
fn text(t: &Table, key: &str) -> String {
    match t.raw_get::<Value>(key) {
        Ok(Value::String(s)) => s.to_string_lossy().trim().to_string(),
        _ => String::new(),
    }
}

fn number(t: &Table, key: &str) -> f64 {
    t.raw_get::<Value>(key)
        .ok()
        .and_then(|v| as_number(&v))
        .unwrap_or(0.0)
}

fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => Some(*n),
        Value::Integer(n) => Some(*n as f64),
        _ => None,
    }
}

fn table(t: &Table, key: &str) -> Option<Table> {
    match t.raw_get::<Value>(key) {
        Ok(Value::Table(sub)) => Some(sub),
        _ => None,
    }
}

/// The tables among the values of `t`, in the order of Lua.
fn tables_of(t: &Table) -> Vec<Table> {
    t.pairs::<Value, Value>()
        .flatten()
        .filter_map(|(_, value)| match value {
            Value::Table(sub) => Some(sub),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODERN: &str = r#"-- we can read Lua syntax here!
return {
    ["percent_finished"] = 0.4237,
    ["doc_pages"] = 312,
    ["doc_props"] = { ["title"] = "L'assassin royal", ["authors"] = "Robin Hobb", ["language"] = "fr" },
    ["summary"] = { ["status"] = "reading", ["modified"] = "2026-07-10", ["rating"] = 9 },
    ["annotations"] = {
        [1] = { ["datetime"] = "2026-07-09 21:14:03", ["drawer"] = "lighten", ["chapter"] = "Chapitre 1", ["text"] = "Une phrase surlignée" },
        [2] = { ["datetime"] = "2026-07-10 08:02:55", ["chapter"] = "Chapitre 2", ["text"] = "Un passage", ["note"] = "ma note perso" },
    },
    ["stats"] = { ["total_time_in_sec"] = 3600 },
}"#;

    const LEGACY: &str = r#"return {
    ["percent_finished"] = 1,
    ["summary"] = { ["status"] = "complete" },
    ["doc_props"] = { ["title"] = "Old Book", ["authors"] = "Jane Doe\nJohn Roe" },
    ["highlight"] = { [12] = { [1] = { ["text"] = "legacy highlight", ["chapter"] = "Ch. 3", ["datetime"] = "2020-01-01 00:00:00" } } },
    ["bookmarks"] = {
        [1] = { ["notes"] = "a legacy note", ["text"] = "Page 12", ["chapter"] = "Ch. 3" },
        [2] = { ["text"] = "no note: ignored" },
    },
}"#;

    #[test]
    fn a_modern_sidecar() {
        let sidecar = parse(MODERN.as_bytes()).unwrap();
        assert_eq!(
            (sidecar.title.as_str(), sidecar.language.as_str()),
            ("L'assassin royal", "fr")
        );
        assert_eq!(sidecar.authors, ["Robin Hobb"]);
        assert_eq!(
            (sidecar.status.as_str(), sidecar.total_pages, sidecar.rating),
            ("reading", 312, 5)
        );
        assert!((sidecar.percent_finished - 0.4237).abs() < 1e-9);
        assert_eq!(sidecar.annotations.len(), 2);
        assert_eq!(
            (
                sidecar.annotations[0].text.as_str(),
                sidecar.annotations[0].drawer.as_str()
            ),
            ("Une phrase surlignée", "lighten")
        );
        assert_eq!(sidecar.annotations[1].note, "ma note perso");
    }

    #[test]
    fn a_legacy_sidecar() {
        let sidecar = parse(LEGACY.as_bytes()).unwrap();
        assert_eq!(
            (sidecar.status.as_str(), sidecar.percent_finished),
            ("complete", 1.0)
        );
        assert_eq!(sidecar.authors, ["Jane Doe", "John Roe"]);
        let texts: Vec<_> = sidecar
            .annotations
            .iter()
            .map(|a| (a.text.as_str(), a.note.as_str()))
            .collect();
        assert_eq!(
            texts,
            [("legacy highlight", ""), ("Page 12", "a legacy note")]
        );
    }

    #[test]
    fn pages_come_from_the_stats_when_missing() {
        let sidecar = parse(br#"return { ["stats"] = { ["pages"] = 77 } }"#).unwrap();
        assert_eq!(sidecar.total_pages, 77);
    }

    #[test]
    fn malformed_sidecars_are_errors() {
        assert!(parse(b"return 42").is_err());
        assert!(parse(b"this is not lua {{{").is_err());
        assert!(parse(b"").is_err());
    }

    #[test]
    fn the_sandbox_has_no_library_and_no_loop_survives() {
        assert!(parse(b"os.exit(1) return {}").is_err());
        assert!(parse(b"io.open('/etc/passwd') return {}").is_err());
        assert!(parse(b"require('x') return {}").is_err());
        assert!(parse(b"bytecode = string.dump return {}").is_err());
        assert!(parse(b"while true do end return {}").is_err());
    }

    #[test]
    fn a_text_cut_in_the_middle_of_a_character_does_not_lose_the_file() {
        let mut data = br#"return { ["doc_props"] = { ["title"] = "Caf"#.to_vec();
        data.push(0xC3); // half of "é"
        data.extend(br#"" }, ["percent_finished"] = 0.5 }"#);
        let sidecar = parse(&data).unwrap();
        assert!(sidecar.title.starts_with("Caf"));
        assert_eq!(sidecar.percent_finished, 0.5);
    }

    #[test]
    fn twenty_thousand_annotations() {
        let mut source = String::from(r#"return { ["annotations"] = {"#);
        for n in 0..20_000 {
            source.push_str(&format!(
                r#"{{ ["text"] = "passage {n}", ["chapter"] = "c" }},"#
            ));
        }
        source.push_str("} }");
        assert_eq!(parse(source.as_bytes()).unwrap().annotations.len(), 20_000);
    }

    #[test]
    fn scan_finds_sidecars_and_names_the_document() {
        let root = tempfile::tempdir().unwrap();
        let sdr = root.path().join("Books").join("L'assassin royal.sdr");
        std::fs::create_dir_all(&sdr).unwrap();
        std::fs::write(sdr.join("metadata.epub.lua"), MODERN).unwrap();
        std::fs::write(sdr.join("metadata.pdf.lua"), "not lua {{").unwrap();
        std::fs::write(root.path().join("note.txt"), "x").unwrap();
        let (sidecars, errors) = scan(root.path());
        assert_eq!(sidecars.len(), 1);
        assert_eq!(errors.len(), 1);
        assert_eq!(
            (
                sidecars[0].format.as_str(),
                sidecars[0].doc_basename.as_str()
            ),
            ("epub", "L'assassin royal.epub")
        );
    }
}
