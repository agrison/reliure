//! Where Reliure keeps its files. The layout is shared with the Go version (00-architecture §4).

use std::path::PathBuf;

use anyhow::{Context, Result};

/// Name of the application folder inside the OS configuration directory.
const APP_DIR: &str = "reliure";

/// Overrides the configuration folder (tests, demos, working on a copy of the library).
pub const CONFIG_DIR_ENV: &str = "RELIURE_CONFIG_DIR";

/// The configuration folder, created if needed: `RELIURE_CONFIG_DIR`, else the OS folder
/// (`~/Library/Application Support/reliure`, `%AppData%\reliure`, `~/.config/reliure`).
pub fn config_dir() -> Result<PathBuf> {
    let dir = match std::env::var_os(CONFIG_DIR_ENV) {
        Some(dir) => PathBuf::from(dir),
        None => dirs::config_dir()
            .context("no configuration folder on this system")?
            .join(APP_DIR),
    };
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// `<config>/library.db`.
pub fn db_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("library.db"))
}

/// `<config>/settings.json`: the old home of the settings, read once to import them.
pub fn settings_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("settings.json"))
}

/// `<config>/covers`: cached thumbnails, named `<book id>.jpg`.
pub fn covers_dir() -> Result<PathBuf> {
    Ok(config_dir()?.join("covers"))
}

/// `<config>/devices`: one inventory file per reader.
pub fn devices_dir() -> Result<PathBuf> {
    Ok(config_dir()?.join("devices"))
}

/// `<config>/reading_stats.json`: cached KOReader reading statistics.
pub fn reading_stats_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("reading_stats.json"))
}

/// `<config>/Library`: where copied books go unless the user picks another folder.
pub fn default_library_dir() -> Result<PathBuf> {
    Ok(config_dir()?.join("Library"))
}

/// `<config>/logs`.
pub fn logs_dir() -> Result<PathBuf> {
    Ok(config_dir()?.join("logs"))
}
