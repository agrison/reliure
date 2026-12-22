//! Port of `pdf_test.go` and `cover_test.go`, plus damaged files.

use std::path::{Path, PathBuf};

use reliure_core::formats::{self, Format, Metadata};

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A PDF whose only content is `info` in an object.
fn pdf_with_info(dir: &Path, name: &str, info: &str) -> PathBuf {
    write(
        dir,
        name,
        format!("%PDF-1.7\n1 0 obj\n{info}\nendobj\n%%EOF\n").as_bytes(),
    )
}

fn metadata(path: &Path) -> Metadata {
    formats::metadata(Format::Pdf, path)
}

#[test]
fn the_info_dictionary_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = pdf_with_info(
        dir.path(),
        "book.pdf",
        r"<<
/Title (The \(Portable\) Book)
/Author (Alice Example)
/Subject (A compact subject)
/Keywords (fiction, reference; fiction)
/CreationDate (D:20240315120000+01'00')
>>",
    );
    let md = metadata(&path);
    assert_eq!(md.degraded, None);
    assert_eq!(md.title, "The (Portable) Book");
    assert_eq!(
        (
            md.contributors[0].name.as_str(),
            md.contributors[0].role.as_str()
        ),
        ("Alice Example", "aut")
    );
    assert_eq!(md.description, "A compact subject");
    assert_eq!(md.tags, ["fiction", "reference"]);
    assert_eq!(md.published, "2024-03-15");
}

#[test]
fn without_information_the_file_name_is_the_title() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "No Metadata.pdf",
        b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj",
    );
    let md = metadata(&path);
    assert_eq!((md.title.as_str(), md.degraded), ("No Metadata", None));
}

#[test]
fn utf16_hex_and_utf16_literal_strings_are_decoded() {
    let dir = tempfile::tempdir().unwrap();
    let hex = pdf_with_info(
        dir.path(),
        "a.pdf",
        "<< /Title <FEFF004C0065002000540069007400720065> >>",
    );
    assert_eq!(metadata(&hex).title, "Le Titre");
    // An odd number of digits is padded with a zero.
    let odd = pdf_with_info(dir.path(), "b.pdf", "<< /Title <4142 4> >>");
    assert_eq!(metadata(&odd).title, "AB@");
    let mut literal = b"%PDF-1.7\n1 0 obj\n<< /Author (".to_vec();
    literal.extend([0xFF, 0xFE]);
    literal.extend("Zoé".encode_utf16().flat_map(u16::to_le_bytes));
    literal.extend(b") >>\nendobj");
    let path = write(dir.path(), "c.pdf", &literal);
    assert_eq!(metadata(&path).contributors[0].name, "Zoé");
}

#[test]
fn escapes_and_nested_parentheses_are_handled() {
    let dir = tempfile::tempdir().unwrap();
    let path = pdf_with_info(
        dir.path(),
        "a.pdf",
        r"<< /Title (a (nested) \101\102\7 \\ \
joined \n) >>",
    );
    assert_eq!(metadata(&path).title, "a (nested) AB\u{7} \\ joined");
}

#[test]
fn latin1_text_is_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = b"%PDF-1.7\n1 0 obj\n<< /Title (Caf".to_vec();
    bytes.push(0xE9);
    bytes.extend(b") >>\nendobj");
    assert_eq!(metadata(&write(dir.path(), "a.pdf", &bytes)).title, "Café");
}

#[test]
fn a_key_that_only_starts_like_the_one_wanted_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = pdf_with_info(
        dir.path(),
        "a.pdf",
        "<< /TitleX (Wrong) /Title (Right) /Author << /Nested 1 >> >>",
    );
    let md = metadata(&path);
    assert_eq!(md.title, "Right");
    assert!(md.contributors.is_empty(), "a dictionary is not a string");
}

#[test]
fn dates_are_shortened() {
    let dir = tempfile::tempdir().unwrap();
    for (raw, expected) in [
        ("D:20240315", "2024-03-15"),
        ("D:2024", "2024"),
        ("2024-03-15T10:00", "2024"),
        ("D:xyz", "xyz"),
    ] {
        let path = pdf_with_info(dir.path(), "d.pdf", &format!("<< /CreationDate ({raw}) >>"));
        assert_eq!(metadata(&path).published, expected, "{raw}");
    }
}

#[test]
fn damaged_pdfs_keep_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        ("vide.pdf", &b""[..]),
        ("tronqué.pdf", b"%PDF-1.7\n1 0 obj\n<< /Title (Never clo"),
        ("hex.pdf", b"<< /Title <ZZ> >>"),
        ("fin.pdf", b"/Title "),
        ("fin2.pdf", b"/Title"),
    ] {
        let md = metadata(&write(dir.path(), name, bytes));
        assert_eq!(md.title, name.trim_end_matches(".pdf"), "{name}");
    }
    let missing = metadata(&dir.path().join("absent.pdf"));
    assert_eq!(missing.title, "absent");
    assert!(missing.degraded.is_some());
}

#[test]
fn a_big_pdf_is_scanned_at_both_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = b"%PDF-1.7\n".to_vec();
    bytes.resize(10 << 20, b' ');
    bytes.extend(b"\n1 0 obj\n<< /Title (At the end) >>\nendobj\n%%EOF");
    assert_eq!(
        metadata(&write(dir.path(), "big.pdf", &bytes)).title,
        "At the end"
    );
    // In the middle, out of both windows: not found.
    let mut middle = b"%PDF-1.7\n".to_vec();
    middle.resize(5 << 20, b' ');
    middle.extend(b"/Title (Hidden)");
    middle.resize(12 << 20, b' ');
    assert_eq!(
        metadata(&write(dir.path(), "mid.pdf", &middle)).title,
        "mid"
    );
}

// ----- Cover -----

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
    });
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
        .encode_image(&image)
        .unwrap();
    out
}

/// Bytes shaped like a PDF with one image XObject (enough for the byte scan).
fn pdf_with_image(dir: &Path, jpeg: &[u8], width: u32, height: u32, filter: &str) -> PathBuf {
    let mut bytes = format!(
        "%PDF-1.5\n1 0 obj\n<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /{filter} /Length {} >>\nstream\n",
        jpeg.len()
    )
    .into_bytes();
    bytes.extend(jpeg);
    bytes.extend(b"\nendstream\nendobj\n%%EOF");
    write(dir, "doc.pdf", &bytes)
}

fn cover(path: &Path) -> Option<Vec<u8>> {
    formats::cover(Format::Pdf, path).unwrap()
}

#[test]
fn the_first_big_jpeg_is_the_cover() {
    let dir = tempfile::tempdir().unwrap();
    let source = jpeg(300, 420);
    let found =
        cover(&pdf_with_image(dir.path(), &source, 300, 420, "DCTDecode")).expect("a cover");
    assert_eq!(found, source);
    let decoded = image::load_from_memory(&found).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (300, 420));
}

#[test]
fn tiny_images_are_not_covers() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        cover(&pdf_with_image(
            dir.path(),
            &jpeg(32, 32),
            32,
            32,
            "DCTDecode"
        ))
        .is_none()
    );
}

#[test]
fn a_pdf_without_image_has_no_cover_and_no_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "text.pdf",
        b"%PDF-1.5\n1 0 obj\n<< /Type /Page >>\nendobj\n%%EOF",
    );
    assert!(cover(&path).is_none());
}

#[test]
fn other_filters_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    assert!(
        cover(&pdf_with_image(
            dir.path(),
            &jpeg(300, 420),
            300,
            420,
            "FlateDecode"
        ))
        .is_none()
    );
}

#[test]
fn a_logo_is_skipped_for_the_page_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (logo, page) = (jpeg(40, 40), jpeg(260, 300));
    let mut bytes = Vec::new();
    for (jpeg, side) in [(&logo, (40, 40)), (&page, (260, 300))] {
        bytes.extend(
            format!(
                "1 0 obj\n<< /Subtype /Image /Width {} /Height {} /Filter /DCTDecode >>\nstream\n",
                side.0, side.1
            )
            .as_bytes(),
        );
        bytes.extend(jpeg.iter());
        bytes.extend(b"\nendstream\nendobj\n");
    }
    assert_eq!(cover(&write(dir.path(), "two.pdf", &bytes)).unwrap(), page);
}

#[test]
fn unknown_dimensions_need_a_big_enough_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut noisy = Vec::new();
    // Incompressible content, so that the JPEG is over 20 KiB.
    let mut state = 12345u32;
    let image = image::RgbImage::from_fn(200, 200, |_, _| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        image::Rgb([(state >> 24) as u8, (state >> 16) as u8, (state >> 8) as u8])
    });
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut noisy, 90)
        .encode_image(&image)
        .unwrap();
    assert!(noisy.len() >= 20 << 10, "{}", noisy.len());
    assert!(cover(&pdf_with_image(dir.path(), &noisy, 0, 0, "DCTDecode")).is_some());
    assert!(
        cover(&pdf_with_image(
            dir.path(),
            &jpeg(50, 50),
            0,
            0,
            "DCTDecode"
        ))
        .is_none()
    );
}

#[test]
fn a_cut_jpeg_gives_no_cover() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = "<< /Subtype /Image /Width 300 /Height 300 /Filter /DCTDecode >>\nstream\n"
        .to_string()
        .into_bytes();
    let mut bytes = bytes;
    bytes.extend([0xFF, 0xD8, 1, 2, 3]);
    assert!(cover(&write(dir.path(), "cut.pdf", &bytes)).is_none());
}

#[test]
fn a_pdf_is_never_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = pdf_with_info(dir.path(), "a.pdf", "<< /Title (T) >>");
    let before = std::fs::read(&path).unwrap();
    assert!(!formats::write_metadata(Format::Pdf, &path, &Metadata::default()).unwrap());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(formats::detect(Path::new("/x/Book.PDF")), Some(Format::Pdf));
    assert_eq!(Format::Pdf.code(), "pdf");
}
