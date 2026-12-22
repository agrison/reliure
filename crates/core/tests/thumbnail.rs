//! Port of `thumbnail_test.go`, plus transparency and hostile images.

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use reliure_core::formats::thumbnail::{fit_within, thumbnail};

fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> Rgba<u8>) -> Vec<u8> {
    let image = RgbaImage::from_fn(width, height, pixel);
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn decode(bytes: &[u8]) -> (ImageFormat, image::DynamicImage) {
    (
        image::guess_format(bytes).unwrap(),
        image::load_from_memory(bytes).unwrap(),
    )
}

#[test]
fn a_portrait_is_shrunk_keeping_its_proportions() {
    let raw = png(200, 300, |x, y| Rgba([x as u8, y as u8, 128, 255]));
    let (format, image) = decode(&thumbnail(&raw, 100).unwrap());
    assert_eq!(format, ImageFormat::Jpeg);
    assert_eq!((image.width(), image.height()), (66, 100));
}

#[test]
fn a_small_image_is_not_enlarged() {
    let raw = png(40, 50, |_, _| Rgba([1, 2, 3, 255]));
    let (_, image) = decode(&thumbnail(&raw, 100).unwrap());
    assert_eq!((image.width(), image.height()), (40, 50));
}

#[test]
fn a_webp_is_accepted() {
    use base64::Engine as _;
    let raw = base64::engine::general_purpose::STANDARD
        .decode("UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA")
        .unwrap();
    let (format, image) = decode(&thumbnail(&raw, 100).unwrap());
    assert_eq!(
        (format, image.width(), image.height()),
        (ImageFormat::Jpeg, 1, 1)
    );
}

#[test]
fn gif_and_jpeg_are_accepted_too() {
    let image = RgbaImage::from_pixel(30, 20, Rgba([200, 10, 10, 255]));
    for format in [ImageFormat::Gif, ImageFormat::Jpeg] {
        let mut out = Cursor::new(Vec::new());
        if format == ImageFormat::Jpeg {
            image::DynamicImage::ImageRgba8(image.clone())
                .to_rgb8()
                .write_to(&mut out, format)
                .unwrap();
        } else {
            image.write_to(&mut out, format).unwrap();
        }
        let (_, thumb) = decode(&thumbnail(&out.into_inner(), 10).unwrap());
        assert_eq!((thumb.width(), thumb.height()), (10, 6), "{format:?}");
    }
}

#[test]
fn garbage_and_empty_input_are_refused() {
    assert!(thumbnail(b"not an image", 100).is_err());
    assert!(thumbnail(b"", 100).is_err());
    assert!(thumbnail(&png(2, 2, |_, _| Rgba([0, 0, 0, 255])), 0).is_err());
}

#[test]
fn transparent_areas_become_white_not_black() {
    let raw = png(20, 20, |_, _| Rgba([0, 0, 0, 0]));
    let (_, image) = decode(&thumbnail(&raw, 20).unwrap());
    let pixel = image.to_rgb8().get_pixel(10, 10).0;
    assert!(pixel.iter().all(|c| *c > 245), "{pixel:?}");
    // Half transparent black over white is mid grey.
    let raw = png(20, 20, |_, _| Rgba([0, 0, 0, 128]));
    let (_, image) = decode(&thumbnail(&raw, 20).unwrap());
    assert!(
        image
            .to_rgb8()
            .get_pixel(10, 10)
            .0
            .iter()
            .all(|c| (118..=138).contains(c))
    );
}

#[test]
fn an_image_with_absurd_dimensions_is_refused_not_decoded() {
    // A 30 000 × 30 000 PNG header: tiny file, enormous image.
    let mut raw = png(2, 2, |_, _| Rgba([0, 0, 0, 255]));
    raw[16..20].copy_from_slice(&30_000u32.to_be_bytes());
    raw[20..24].copy_from_slice(&30_000u32.to_be_bytes());
    assert!(thumbnail(&raw, 100).is_err());
}

#[test]
fn sizes_fit_within_the_limit() {
    assert_eq!(fit_within(1200, 1800, 400), (266, 400));
    assert_eq!(fit_within(1800, 1200, 400), (400, 266));
    assert_eq!(fit_within(400, 400, 400), (400, 400));
    assert_eq!(fit_within(10, 5000, 100), (1, 100), "never zero");
    assert_eq!(fit_within(50, 60, 400), (50, 60));
}
