//! User preferences, stored in the database (`setting` table, one JSON value per key). The
//! keys are camelCase; an old `settings.json`, if any, is imported the first time. Keys this
//! version does not know are kept when saving.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Deserializer, Serialize};

use crate::db::Db;

pub const DEFAULT_REMOTE_PATH_TEMPLATE: &str = "{authors}/{series}/{series_index} {title}";
pub const LANGUAGES: [&str; 5] = ["fr", "en", "de", "es", "it"];

/// How imported files are managed on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    /// Copy into the managed library folder.
    #[default]
    Copy,
    /// Index the files where they are.
    Reference,
    /// Store the files inside the database (`file_data`): a library in one file.
    Embed,
}

/// An unknown mode means `copy`.
fn lenient_import_mode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ImportMode, D::Error> {
    let text = String::deserialize(deserializer)?;
    Ok(match text.as_str() {
        "reference" => ImportMode::Reference,
        "embed" => ImportMode::Embed,
        _ => ImportMode::Copy,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    #[serde(deserialize_with = "lenient_import_mode")]
    pub import_mode: ImportMode,
    pub library_dir: String,
    pub remote_path_template: String,
    pub opds_enabled: bool,
    pub opds_port: u16,
    pub calibre_enabled: bool,
    pub last_device_name: String,
    pub write_metadata_to_file: bool,
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// One of [`LANGUAGES`].
    pub language: String,
    pub koreader_sync_dir: String,
    pub feature_discover: bool,
    pub feature_smart_shelves: bool,
    pub watch_folder_enabled: bool,
    pub watch_folder_dir: String,
    pub watch_folder_delay_seconds: u32,
    pub watch_folder_delete_source: bool,
    pub content_search_enabled: bool,
    /// `minimal`, `phrase` or `paragraph`.
    pub content_search_context: String,
    /// Fetch KOReader's statistics each time the reader connects.
    pub reading_stats_enabled: bool,
    /// Read the progress and annotations of the books on the reader each time it connects.
    pub koreader_sync_on_connect: bool,
    /// Typography and page of the built-in EPUB viewer.
    pub viewer: ViewerSettings,
    /// Keys written by another version of the program.
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            import_mode: ImportMode::Copy,
            library_dir: String::new(),
            remote_path_template: DEFAULT_REMOTE_PATH_TEMPLATE.into(),
            opds_enabled: false,
            opds_port: 8088,
            calibre_enabled: false,
            last_device_name: String::new(),
            write_metadata_to_file: false,
            theme: "system".into(),
            language: "fr".into(),
            koreader_sync_dir: String::new(),
            // Visible unless the user turned them off: also when the key is absent.
            feature_discover: true,
            feature_smart_shelves: true,
            watch_folder_enabled: false,
            watch_folder_dir: String::new(),
            watch_folder_delay_seconds: 10,
            watch_folder_delete_source: false,
            content_search_enabled: false,
            content_search_context: "minimal".into(),
            reading_stats_enabled: false,
            koreader_sync_on_connect: false,
            viewer: ViewerSettings::default(),
            extra: serde_json::Map::new(),
        }
    }
}

/// Reading settings of the EPUB viewer, stored as one object under the `viewer` key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewerSettings {
    /// Font family; empty means the font of the interface theme.
    pub font: String,
    /// Points.
    pub font_size: f64,
    /// Multiple of the font size.
    pub line_height: f64,
    /// Space after a paragraph, multiple of the font size.
    pub paragraph_spacing: f64,
    /// Widest text column, in pixels: wide margins are a narrow column.
    pub column_width: f64,
    /// Indent the first line of paragraphs.
    pub indent: bool,
    /// `paged` or `scroll`.
    pub mode: String,
    /// Two pages side by side when the window is wide enough.
    pub two_pages: bool,
    /// One of [`PAGE_THEMES`]: `theme` follows the colours of the interface.
    pub page_theme: String,
    /// Follow the publisher's styles (alignment, indents, margins, bold and italic).
    pub publisher_styles: bool,
}

/// Page colours of the viewer.
pub const PAGE_THEMES: [&str; 4] = ["theme", "paper", "sepia", "night"];
/// Bounds and steps of the viewer settings, shared by the controls and `normalize`.
pub const VIEWER_FONT_SIZE: (f64, f64, f64) = (12., 36., 1.);
pub const VIEWER_LINE_HEIGHT: (f64, f64, f64) = (1.1, 2.2, 0.05);
pub const VIEWER_PARAGRAPH_SPACING: (f64, f64, f64) = (0., 2., 0.1);
pub const VIEWER_COLUMN_WIDTH: (f64, f64, f64) = (420., 1000., 40.);

impl Default for ViewerSettings {
    fn default() -> Self {
        ViewerSettings {
            font: String::new(),
            font_size: 18.,
            line_height: 1.55,
            paragraph_spacing: 0.7,
            column_width: 680.,
            indent: false,
            mode: "paged".into(),
            two_pages: true,
            page_theme: "theme".into(),
            publisher_styles: true,
        }
    }
}

impl ViewerSettings {
    /// Brings every value back within its bounds.
    pub fn normalize(mut self) -> ViewerSettings {
        let clamp = |value: f64, (low, high, _): (f64, f64, f64), default: f64| {
            if value.is_finite() {
                // Two decimals: no float noise in the stored values.
                ((value * 100.).round() / 100.).clamp(low, high)
            } else {
                default
            }
        };
        let default = ViewerSettings::default();
        self.font_size = clamp(self.font_size, VIEWER_FONT_SIZE, default.font_size);
        self.line_height = clamp(self.line_height, VIEWER_LINE_HEIGHT, default.line_height);
        self.paragraph_spacing = clamp(
            self.paragraph_spacing,
            VIEWER_PARAGRAPH_SPACING,
            default.paragraph_spacing,
        );
        self.column_width = clamp(self.column_width, VIEWER_COLUMN_WIDTH, default.column_width);
        if !["paged", "scroll"].contains(&self.mode.as_str()) {
            self.mode = default.mode;
        }
        if !PAGE_THEMES.contains(&self.page_theme.as_str()) {
            self.page_theme = default.page_theme;
        }
        self
    }
}

/// The theme codes the application knows (`app/src/themes.rs`).
pub const THEMES: [&str; 6] = ["system", "light", "dark", "premium", "ocean", "sand"];

impl Settings {
    /// Fills in defaults for empty or invalid values. `default_library_dir` stands in for an
    /// empty library folder.
    pub fn normalize(mut self, default_library_dir: &str) -> Settings {
        if self.library_dir.is_empty() {
            self.library_dir = default_library_dir.into();
        }
        if self.remote_path_template.is_empty() {
            self.remote_path_template = DEFAULT_REMOTE_PATH_TEMPLATE.into();
        }
        // JSON numbers beyond u16 or negative failed to load: 0 and out of range end up here.
        if self.opds_port == 0 {
            self.opds_port = 8088;
        }
        if self.watch_folder_delay_seconds == 0 {
            self.watch_folder_delay_seconds = 10;
        }
        if !["minimal", "phrase", "paragraph"].contains(&self.content_search_context.as_str()) {
            self.content_search_context = "minimal".into();
        }
        if !THEMES.contains(&self.theme.as_str()) {
            self.theme = "system".into();
        }
        if !LANGUAGES.contains(&self.language.as_str()) {
            self.language = "fr".into();
        }
        self.viewer = self.viewer.normalize();
        self
    }

    /// Reads the settings from the `setting` table; a key that is absent has its default.
    ///
    /// The first time (empty table), the `settings.json` of older versions is imported if it
    /// exists, and left where it is. A value that is not valid is an error: nothing is
    /// overwritten, so the user can fix it.
    pub fn load(db: &Db, legacy_file: &Path, default_library_dir: &str) -> Result<Settings> {
        let mut values = db.read(read_rows)?;
        if values.is_empty() && legacy_file.exists() {
            let data = std::fs::read(legacy_file)
                .with_context(|| format!("reading {}", legacy_file.display()))?;
            let imported: Settings = serde_json::from_slice(&data).with_context(|| {
                format!("{} is not valid, fix or remove it", legacy_file.display())
            })?;
            imported.normalize(default_library_dir).save(db)?;
            values = db.read(read_rows)?;
        }
        let settings: Settings = serde_json::from_value(serde_json::Value::Object(values))
            .context("the settings in the database are not valid")?;
        let settings = settings.normalize(default_library_dir);
        settings.save(db)?;
        Ok(settings)
    }

    /// The settings as they are in the database now, without writing anything back (a background
    /// thread that must see the user's latest choices).
    pub fn read(db: &Db, default_library_dir: &str) -> Result<Settings> {
        let values = db.read(read_rows)?;
        let settings: Settings = serde_json::from_value(serde_json::Value::Object(values))
            .context("the settings in the database are not valid")?;
        Ok(settings.normalize(default_library_dir))
    }

    /// Writes every key in one transaction.
    pub fn save(&self, db: &Db) -> Result<()> {
        let serde_json::Value::Object(values) = serde_json::to_value(self)? else {
            unreachable!("settings serialize to an object");
        };
        db.write(|tx| {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )?;
            for (key, value) in &values {
                upsert.execute((key, value.to_string()))?;
            }
            Ok(())
        })
    }
}

fn read_rows(conn: &rusqlite::Connection) -> Result<serde_json::Map<String, serde_json::Value>> {
    let mut statement = conn.prepare("SELECT key, value FROM setting")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut values = serde_json::Map::new();
    for row in rows {
        let (key, text) = row?;
        let value = serde_json::from_str(&text)
            .with_context(|| format!("the setting {key} is not valid JSON"))?;
        values.insert(key, value);
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FALLBACK: &str = "/fallback";

    fn load(db: &Db) -> Settings {
        Settings::load(db, Path::new("/none/settings.json"), FALLBACK).unwrap()
    }

    fn put(db: &Db, key: &str, value: &str) {
        db.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO setting VALUES (?1, ?2)",
                (key, value),
            )?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn an_empty_database_gets_defaults_and_stores_them() {
        let db = Db::open_in_memory().unwrap();
        let settings = load(&db);
        assert_eq!(settings.import_mode, ImportMode::Copy);
        assert_eq!(settings.library_dir, FALLBACK);
        assert_eq!(settings.remote_path_template, DEFAULT_REMOTE_PATH_TEMPLATE);
        assert_eq!(
            (settings.opds_port, settings.watch_folder_delay_seconds),
            (8088, 10)
        );
        let rows: i64 = db
            .read(|c| Ok(c.query_row("SELECT COUNT(*) FROM setting", [], |r| r.get(0))?))
            .unwrap();
        assert!(rows >= 19);
    }

    #[test]
    fn changes_survive_a_reload() {
        let db = Db::open_in_memory().unwrap();
        let mut settings = load(&db);
        settings.import_mode = ImportMode::Reference;
        settings.library_dir = "/custom".into();
        settings.opds_port = 9000;
        settings.save(&db).unwrap();
        let reloaded = load(&db);
        assert_eq!(reloaded.import_mode, ImportMode::Reference);
        assert_eq!(
            (reloaded.library_dir.as_str(), reloaded.opds_port),
            ("/custom", 9000)
        );
    }

    #[test]
    fn invalid_values_are_normalized() {
        let db = Db::open_in_memory().unwrap();
        for (key, value) in [
            ("importMode", "\"nonsense\""),
            ("libraryDir", "\"\""),
            ("theme", "\"neon\""),
            ("language", "\"xx\""),
            ("contentSearchContext", "\"wide\""),
            ("opdsPort", "0"),
            ("watchFolderDelaySeconds", "0"),
            ("remotePathTemplate", "\"\""),
        ] {
            put(&db, key, value);
        }
        let settings = load(&db);
        assert_eq!(settings.import_mode, ImportMode::Copy);
        assert_eq!(settings.library_dir, FALLBACK);
        assert_eq!(
            (settings.theme.as_str(), settings.language.as_str()),
            ("system", "fr")
        );
        assert_eq!(settings.content_search_context, "minimal");
        assert_eq!(
            (settings.opds_port, settings.watch_folder_delay_seconds),
            (8088, 10)
        );
        assert_eq!(settings.remote_path_template, DEFAULT_REMOTE_PATH_TEMPLATE);
    }

    #[test]
    fn feature_toggles_default_visible_but_can_be_disabled() {
        let db = Db::open_in_memory().unwrap();
        let mut settings = load(&db);
        assert!(settings.feature_discover && settings.feature_smart_shelves);
        settings.feature_discover = false;
        settings.feature_smart_shelves = false;
        settings.save(&db).unwrap();
        let reloaded = load(&db);
        assert!(!reloaded.feature_discover && !reloaded.feature_smart_shelves);
    }

    #[test]
    fn a_value_that_is_not_json_is_an_error_and_is_left_alone() {
        let db = Db::open_in_memory().unwrap();
        put(&db, "theme", "{not json");
        assert!(Settings::load(&db, Path::new("/none"), FALLBACK).is_err());
        let value: String = db
            .read(|c| {
                Ok(
                    c.query_row("SELECT value FROM setting WHERE key = 'theme'", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap();
        assert_eq!(value, "{not json");
    }

    #[test]
    fn viewer_settings_are_one_object_bounded_and_completed() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(load(&db).viewer, ViewerSettings::default());
        put(
            &db,
            "viewer",
            r#"{"fontSize":99,"lineHeight":0.2,"mode":"spiral","pageTheme":"sepia","font":"Georgia"}"#,
        );
        let viewer = load(&db).viewer;
        assert_eq!((viewer.font_size, viewer.line_height), (36., 1.1));
        assert_eq!(viewer.mode, "paged");
        assert_eq!(
            (viewer.page_theme.as_str(), viewer.font.as_str()),
            ("sepia", "Georgia")
        );
        // Missing fields take their default.
        assert_eq!(viewer.column_width, 680.);
        // Float noise is rounded away.
        put(&db, "viewer", r#"{"lineHeight":1.5499999523162842}"#);
        assert_eq!(load(&db).viewer.line_height, 1.55);
        let mut settings = load(&db);
        settings.viewer.indent = true;
        settings.save(&db).unwrap();
        assert!(load(&db).viewer.indent);
    }

    #[test]
    fn unknown_keys_are_kept() {
        let db = Db::open_in_memory().unwrap();
        put(&db, "futureOption", r#"{"a":1}"#);
        let settings = load(&db);
        settings.save(&db).unwrap();
        let value: String = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT value FROM setting WHERE key = 'futureOption'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(value, r#"{"a":1}"#);
    }

    #[test]
    fn the_old_settings_file_is_imported_once_and_left_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(
            &file,
            r#"{"importMode":"reference","libraryDir":"/lib","language":"de","extra":1}"#,
        )
        .unwrap();
        let db = Db::open_in_memory().unwrap();
        let settings = Settings::load(&db, &file, FALLBACK).unwrap();
        assert_eq!(
            (
                settings.import_mode,
                settings.library_dir.as_str(),
                settings.language.as_str()
            ),
            (ImportMode::Reference, "/lib", "de")
        );
        // The file no longer counts: changing it changes nothing.
        std::fs::write(&file, r#"{"language":"en"}"#).unwrap();
        assert_eq!(Settings::load(&db, &file, FALLBACK).unwrap().language, "de");
        assert!(file.exists());
    }

    #[test]
    fn a_corrupt_old_file_is_an_error_and_nothing_is_stored() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, "{not json").unwrap();
        let db = Db::open_in_memory().unwrap();
        assert!(Settings::load(&db, &file, FALLBACK).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{not json");
    }
}
