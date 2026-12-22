//! Reliure domain logic, independent of the UI. Grows fiche by fiche (see `docs/port`).

pub mod books;
pub mod calibre;
pub mod catalog;
pub mod collate;
pub mod content;
pub mod dashboard;
pub mod db;
pub mod device;
pub mod device_sync;
pub mod discover;
pub mod formats;
pub mod koreader;
pub mod koreader_stats;
pub mod koreader_sync;
pub mod library;
pub mod metadata;
pub mod models;
pub mod opds;
pub mod paths;
pub mod reading;
pub mod relations;
pub mod search;
pub mod settings;
pub mod shelves;
pub mod snapshot;
pub mod watch_folder;
