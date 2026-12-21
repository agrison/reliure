//! Cover thumbnails, for every format: decode JPEG, PNG, GIF or WebP, shrink, encode JPEG.

use std::io::Cursor;

use anyhow::{Result, bail};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageReader, Limits, Rgb, RgbImage};

/// JPEG quality of thumbnails: a good size/quality trade-off for a cover grid.
const QUALITY: u8 = 82;
/// A decoded image above this is refused, whatever the file claims: protection against a
/// small file that expands into gigabytes.
const MAX_SIDE: u32 = 20_000;
const MAX_ALLOC: u64 = 512 << 20;

/// A JPEG thumbnail of `raw` whose longest side is at most `max_side` pixels, aspect ratio kept
/// and never enlarged. Transparent areas are laid on white (JPEG has no transparency).
pub fn thumbnail(raw: &[u8], max_side: u32) -> Result<Vec<u8>> {
    if max_side == 0 {
        bail!("thumbnail: the size must be positive");
    }
    let mut reader = ImageReader::new(Cursor::new(raw)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let source = reader.decode()?;
    let (width, height) = (source.width(), source.height());
    if width == 0 || height == 0 {
        bail!("thumbnail: empty source image");
    }

    let (new_width, new_height) = fit_within(width, height, max_side);
    let rgb = on_white(&source);
    // Catmull-Rom keeps the text of covers sharper than a bilinear filter.
    let scaled = if (new_width, new_height) == (width, height) {
        rgb
    } else {
        imageops::resize(&rgb, new_width, new_height, FilterType::CatmullRom)
    };
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, QUALITY).encode_image(&scaled)?;
    Ok(out)
}

/// The largest size that fits in `max_side` on both sides with the same proportions, never
/// larger than the source.
pub fn fit_within(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    if width <= max_side && height <= max_side {
        return (width, height);
    }
    let scale = |side: u64, long: u64| ((side * u64::from(max_side)) / long).max(1) as u32;
    if width >= height {
        (max_side, scale(height.into(), width.into()))
    } else {
        (scale(width.into(), height.into()), max_side)
    }
}

/// The image without transparency: each pixel blended with white by its alpha.
fn on_white(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let rgba = image.to_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (target, pixel) in out.pixels_mut().zip(rgba.pixels()) {
        let alpha = u32::from(pixel[3]);
        let blend =
            |channel: u8| ((u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
        *target = Rgb([blend(pixel[0]), blend(pixel[1]), blend(pixel[2])]);
    }
    out
}
