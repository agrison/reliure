//! Applying what the user picked in an online edition.

use std::fs;

use anyhow::{Context, Result};

use super::{BookUpdate, Catalog, update_book};
use crate::books;
use crate::formats::thumbnail;
use crate::library::DEFAULT_THUMBNAIL_MAX;
use crate::metadata::Client;

/// What `apply_online_metadata` did besides the metadata.
#[derive(Debug, Default)]
pub struct Applied {
    /// The thumbnail written: the interface must forget what it cached for it.
    pub cover: Option<String>,
    /// Why the cover was not applied. The metadata are saved anyway: this is a warning.
    pub cover_warning: Option<String>,
}

/// Saves `update` (an error is an error), then, if `cover_url` is given, downloads it, makes a
/// thumbnail like an imported cover and replaces the cover of the book. A cover that fails
/// does not undo the metadata.
pub fn apply_online_metadata(
    ctx: &Catalog,
    client: &Client,
    update: &BookUpdate,
    cover_url: &str,
) -> Result<Applied> {
    update_book(ctx, update)?;
    let mut applied = Applied::default();
    if cover_url.trim().is_empty() {
        return Ok(applied);
    }
    match replace_cover(ctx, client, update.id, cover_url.trim()) {
        Ok(name) => applied.cover = Some(name),
        Err(error) => {
            log::warn!("online cover of book {} not applied: {error:#}", update.id);
            applied.cover_warning = Some(format!("{error:#}"));
        }
    }
    Ok(applied)
}

fn replace_cover(ctx: &Catalog, client: &Client, book_id: i64, url: &str) -> Result<String> {
    let raw = client.fetch_image(url)?;
    let thumb = thumbnail::thumbnail(&raw, DEFAULT_THUMBNAIL_MAX).context("decoding the cover")?;
    fs::create_dir_all(&ctx.covers_dir)?;
    let name = format!("{book_id}.jpg");
    fs::write(ctx.covers_dir.join(&name), thumb)?;
    ctx.db.write(|tx| books::set_cover(tx, book_id, &name))?;
    Ok(name)
}
