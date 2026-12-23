//! Everything that changes books: metadata edits (moving the files with them), removal,
//! reading state, covers. The interface calls these functions from the background; they
//! touch the database and the files, never the screen.

mod edit;
mod files;
mod online;
mod quick_edit;
mod reading;
mod relocate;
mod trash;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;

use crate::db::Db;
use crate::settings::Settings;

pub use edit::{
    BookUpdate, CoverResult, RemoveResult, batch_set_series, parse_series_index, regenerate_covers,
    remove_book, set_author_sort, set_title_sort, update_book,
};
pub use files::is_managed;
pub use online::{Applied, apply_online_metadata};
pub use quick_edit::{
    QuickRow, QuickSaveResult, RowFailure, format_updated, rows as quick_rows, save as quick_save,
    split_list as split_quick_list,
};
pub use reading::{ReadingInput, set_rating, set_reading_state};
pub use relocate::{Found, Relocated, apply_moved, find_moved, missing, relocate};
pub use trash::move_to_trash;

/// What the operations need: the database, the settings at the time of the call, and where
/// the cover thumbnails are.
pub struct Catalog {
    pub db: Arc<Db>,
    pub settings: Settings,
    pub covers_dir: PathBuf,
    /// Sends a file to the trash. A field so that tests do not trash anything.
    pub trash: fn(&Path) -> Result<()>,
}

impl Catalog {
    pub fn new(db: Arc<Db>, settings: Settings, covers_dir: PathBuf) -> Catalog {
        Catalog {
            db,
            settings,
            covers_dir,
            trash: move_to_trash,
        }
    }
}
