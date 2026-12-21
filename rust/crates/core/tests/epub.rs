//! Port of `epub_test.go`, plus the damaged files the Go version did not test.

mod common;

use std::path::Path;

use common::epub::*;
use reliure_core::formats::{self, Format, Metadata};

fn metadata(path: &Path) -> Metadata {
    formats::metadata(Format::Epub, path)
}

fn cover(path: &Path) -> Option<Vec<u8>> {
    formats::cover(Format::Epub, path).unwrap()
}

#[test]
fn epub2_with_calibre_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(
        dir.path(),
        "OEBPS/content.opf",
        EPUB2_OPF,
        &[("OEBPS/images/cover.jpg", b"JPEGBYTES")],
        true,
    );
    let md = metadata(&path);
    assert_eq!(md.degraded, None);
    assert_eq!(md.title, "La Main gauche de la nuit");
    assert_eq!(md.title_sort, "Main gauche de la nuit, La");
    assert_eq!(
        (
            md.language.as_str(),
            md.publisher.as_str(),
            md.published.as_str()
        ),
        ("fr", "Robert Laffont", "1971-01-01")
    );
    assert_eq!(md.description, "Roman de science-fiction.");
    assert_eq!(
        (md.series.as_str(), md.series_index),
        ("Cycle de l'Ekumen", Some(4.0))
    );
    // Two people; the "calibre (7.0)" producer is dropped.
    let people: Vec<_> = md
        .contributors
        .iter()
        .map(|c| (c.name.as_str(), c.role.as_str(), c.sort_name.as_str()))
        .collect();
    assert_eq!(
        people,
        [
            ("Ursula K. Le Guin", "aut", "Le Guin, Ursula K."),
            ("Jean Bailhache", "trl", "Bailhache, Jean")
        ]
    );
    assert_eq!(md.isbn, "9782266112091", "hyphens are removed");
    assert_eq!(md.identifiers["calibre"], "1234");
    assert_eq!(md.tags, ["science-fiction", "classique"]);
}

#[test]
fn epub3_refinements() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(
        dir.path(),
        "content.opf",
        EPUB3_OPF,
        &[("cover.png", b"PNGBYTES")],
        true,
    );
    let md = metadata(&path);
    assert_eq!(md.title, "The Left Hand of Darkness");
    assert_eq!(
        md.title_sort, "Left Hand of Darkness, The",
        "from the file-as refinement of the title"
    );
    assert_eq!(md.contributors.len(), 1);
    assert_eq!(
        (
            md.contributors[0].role.as_str(),
            md.contributors[0].sort_name.as_str()
        ),
        ("aut", "Le Guin, Ursula K.")
    );
    assert_eq!(
        (md.series.as_str(), md.series_index),
        ("Hainish Cycle", Some(4.0)),
        "collection stands for the series"
    );
    assert_eq!(
        md.identifiers["uuid"],
        "12345678-1234-1234-1234-123456789abc"
    );
    assert_eq!(cover(&path).unwrap(), b"PNGBYTES");
}

#[test]
fn series_index_accepts_a_comma_and_rejects_junk() {
    let dir = tempfile::tempdir().unwrap();
    for (content, expected) in [("1,5", Some(1.5)), ("abc", None), ("", None), ("inf", None)] {
        let opf = format!(
            r#"<package><metadata xmlns:dc="x"><dc:title>T</dc:title><meta name="calibre:series" content="S"/><meta name="calibre:series_index" content="{content}"/></metadata></package>"#
        );
        let path = build_epub(dir.path(), "c.opf", &opf, &[], true);
        assert_eq!(metadata(&path).series_index, expected, "{content:?}");
    }
}

#[test]
fn identifiers_are_recognised_by_scheme_urn_or_shape() {
    let dir = tempfile::tempdir().unwrap();
    let opf = r#"<package><metadata xmlns:dc="x">
        <dc:title>T</dc:title>
        <dc:identifier>urn:isbn:978-2-07-036002-4</dc:identifier>
        <dc:identifier>0-306-40615-2</dc:identifier>
        <dc:identifier>2c2b4a52-1111-4222-8333-444455556666</dc:identifier>
        <dc:identifier>isbn:9999999999999</dc:identifier>
        <dc:identifier>whatever</dc:identifier>
        </metadata></package>"#;
    let md = metadata(&build_epub(dir.path(), "c.opf", opf, &[], true));
    assert_eq!(
        md.isbn, "978-2-07-036002-4",
        "the first one wins; a urn: value is not reformatted"
    );
    assert_eq!(
        md.identifiers["uuid"],
        "2c2b4a52-1111-4222-8333-444455556666"
    );
    assert!(
        !md.identifiers.contains_key(""),
        "no entry without a scheme"
    );
}

#[test]
fn covers_are_found_in_the_documented_order() {
    type Case<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a [(&'a str, &'a [u8])],
        Option<&'a [u8]>,
    );
    let cases: [Case; 5] = [
        (
            "epub2 meta name=cover",
            r#"<meta name="cover" content="cid"/>"#,
            r#"<item id="cid" href="img/c.jpg" media-type="image/jpeg"/>"#,
            &[("img/c.jpg", b"A")],
            Some(b"A"),
        ),
        (
            "epub3 cover-image property",
            "",
            r#"<item id="x" href="c.png" media-type="image/png" properties="cover-image"/>"#,
            &[("c.png", b"B")],
            Some(b"B"),
        ),
        (
            "an image named cover",
            "",
            r#"<item id="i0" href="a.jpg" media-type="image/jpeg"/><item id="i1" href="assets/mycover.jpeg" media-type="image/jpeg"/>"#,
            &[("a.jpg", b"X"), ("assets/mycover.jpeg", b"C")],
            Some(b"C"),
        ),
        (
            "first image",
            "",
            r#"<item id="p" href="p1.xhtml" media-type="application/xhtml+xml"/><item id="i" href="pic.jpg" media-type="image/jpeg"/>"#,
            &[("pic.jpg", b"D")],
            Some(b"D"),
        ),
        (
            "no image",
            "",
            r#"<item id="p" href="p1.xhtml" media-type="application/xhtml+xml"/>"#,
            &[],
            None,
        ),
    ];
    for (name, meta_cover, manifest, files, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        let path = build_epub(
            dir.path(),
            "content.opf",
            &cover_opf(meta_cover, manifest),
            files,
            true,
        );
        assert_eq!(cover(&path).as_deref(), expected, "{name}");
    }
}

#[test]
fn a_cover_href_is_relative_to_the_opf_and_url_decoded() {
    let dir = tempfile::tempdir().unwrap();
    let opf = cover_opf(
        r#"<meta name="cover" content="cid"/>"#,
        r#"<item id="cid" href="images/cover%20art.jpg#x" media-type="image/jpeg"/>"#,
    );
    let path = build_epub(
        dir.path(),
        "OEBPS/content.opf",
        &opf,
        &[("OEBPS/images/cover art.jpg", b"SPACED")],
        true,
    );
    assert_eq!(cover(&path).unwrap(), b"SPACED");
}

#[test]
fn entries_are_found_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let opf = cover_opf(
        r#"<meta name="cover" content="cid"/>"#,
        r#"<item id="cid" href="images/cover.jpg" media-type="image/jpeg"/>"#,
    );
    let path = build_epub(
        dir.path(),
        "content.opf",
        &opf,
        &[("Images/COVER.JPG", b"CASE")],
        true,
    );
    assert_eq!(cover(&path).unwrap(), b"CASE");
}

// ----- Damaged files: a book is never lost -----

#[test]
fn not_an_archive_gives_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Réellement Cassé.epub");
    std::fs::write(&path, "this is not a zip").unwrap();
    let md = metadata(&path);
    assert_eq!(md.title, "Réellement Cassé");
    assert!(md.degraded.is_some());
    assert!(formats::cover(Format::Epub, &path).is_err());
}

#[test]
fn a_truncated_archive_gives_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(dir.path(), "content.opf", EPUB2_OPF, &[], true);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    let md = metadata(&path);
    assert_eq!(md.title, "book");
    assert!(md.degraded.is_some());
}

#[test]
fn an_empty_file_gives_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vide.epub");
    std::fs::write(&path, b"").unwrap();
    assert_eq!(metadata(&path).title, "vide");
    assert_eq!(metadata(&dir.path().join("absent.epub")).title, "absent");
}

#[test]
fn without_a_container_the_opf_is_found_by_scanning() {
    let dir = tempfile::tempdir().unwrap();
    let md = metadata(&build_epub(dir.path(), "book.opf", EPUB2_OPF, &[], false));
    assert_eq!(
        (md.degraded, md.title.as_str()),
        (None, "La Main gauche de la nuit")
    );
}

#[test]
fn a_container_naming_a_missing_file_gives_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(dir.path(), "gone.opf", "", &[("random.txt", b"x")], true);
    let md = metadata(&path);
    assert_eq!(md.title, "book");
    assert!(md.degraded.is_some());
}

#[test]
fn no_opf_at_all_gives_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let md = metadata(&build_epub(
        dir.path(),
        "",
        "",
        &[("random.txt", b"x")],
        false,
    ));
    assert_eq!(md.title, "book");
    assert!(md.degraded.unwrap().contains("no OPF"));
}

/// The Go version dropped everything on a broken OPF; here what was read before the damage
/// is kept and the book says it is degraded.
#[test]
fn a_broken_opf_keeps_what_was_read() {
    let dir = tempfile::tempdir().unwrap();
    let md = metadata(&build_epub(
        dir.path(),
        "content.opf",
        "<package><metadata><dc:title>Oops</broken>",
        &[],
        true,
    ));
    assert_eq!(md.title, "Oops");
    assert!(md.degraded.is_some());
    let cut = &EPUB2_OPF[..EPUB2_OPF.find("<dc:language>").unwrap()];
    let md = metadata(&build_epub(dir.path(), "content.opf", cut, &[], true));
    assert_eq!(md.title, "La Main gauche de la nuit");
    assert_eq!(md.contributors.len(), 2);
    assert!(md.degraded.is_some());
}

#[test]
fn garbage_in_place_of_the_opf_gives_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let md = metadata(&build_epub(
        dir.path(),
        "content.opf",
        "just words, no markup",
        &[],
        true,
    ));
    assert_eq!(md.title, "book");
    assert!(md.degraded.is_some());
}

#[test]
fn an_empty_title_falls_back_to_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let opf = r#"<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title></dc:title>
    <dc:creator>Some Author</dc:creator>
    <dc:language>fr</dc:language>
  </metadata><manifest/></package>"#;
    let md = metadata(&build_epub(dir.path(), "content.opf", opf, &[], true));
    assert_eq!(md.degraded, None, "an empty title is not an error");
    assert_eq!(md.title, "book");
    assert_eq!(md.contributors[0].name, "Some Author");
}

#[test]
fn html_entities_in_the_opf_do_not_break_it() {
    let dir = tempfile::tempdir().unwrap();
    let opf = r#"<package><metadata xmlns:dc="x"><dc:title>Tom&nbsp;&amp;&nbsp;Jerry &eacute;</dc:title><dc:creator>A &#38; B</dc:creator></metadata></package>"#;
    let md = metadata(&build_epub(dir.path(), "content.opf", opf, &[], true));
    // &nbsp; is the no-break space; an entity nobody defined stays as written.
    assert_eq!(md.title, "Tom\u{a0}&\u{a0}Jerry &eacute;");
    assert_eq!(md.contributors[0].name, "A & B");
    assert_eq!(md.degraded, None);
}

#[test]
fn a_cdata_description_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let opf = r#"<package><metadata xmlns:dc="x"><dc:title>T</dc:title><dc:description><![CDATA[<p>Hello & bye</p>]]></dc:description></metadata></package>"#;
    assert_eq!(
        metadata(&build_epub(dir.path(), "content.opf", opf, &[], true)).description,
        "<p>Hello & bye</p>"
    );
}

#[test]
fn an_opf_with_a_bom_or_in_utf16_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let bom = format!("\u{feff}{EPUB2_OPF}");
    assert_eq!(
        metadata(&build_epub(dir.path(), "content.opf", &bom, &[], true)).title,
        "La Main gauche de la nuit"
    );

    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(EPUB2_OPF.encode_utf16().flat_map(u16::to_le_bytes));
    // The factory takes text: build with no package, then add the UTF-16 entry.
    let path = build_epub(
        dir.path(),
        "content.opf",
        "",
        &[("content.opf", &utf16)],
        true,
    );
    let md = metadata(&path);
    assert_eq!(md.title, "La Main gauche de la nuit");
    assert_eq!(md.degraded, None);
}

#[test]
fn a_huge_entry_is_not_read_whole() {
    // 40 MiB of zeros, deflated to almost nothing: reading stops at the limit.
    let dir = tempfile::tempdir().unwrap();
    let big = vec![0u8; 40 << 20];
    let opf = cover_opf(
        r#"<meta name="cover" content="c"/>"#,
        r#"<item id="c" href="big.jpg" media-type="image/jpeg"/>"#,
    );
    let path = build_epub(dir.path(), "content.opf", &opf, &[("big.jpg", &big)], true);
    assert_eq!(cover(&path).unwrap().len(), 32 << 20);
}

#[test]
fn formats_are_detected_by_extension() {
    for (path, expected) in [
        ("/x/Book.EPUB", true),
        ("/x/book.epub.images", true),
        ("/x/book.epub.noimages", true),
        ("/x/book.epub3", true),
        ("/x/book.epub3.images", true),
        ("/x/book.kepub", true),
        ("/x/book.kepub.epub", true),
        ("/x/book.pdf", false),
        ("/x/book.images", false),
        ("/x/", false),
    ] {
        assert_eq!(
            formats::detect(Path::new(path)) == Some(Format::Epub),
            expected,
            "{path}"
        );
    }
    assert_eq!(Format::Epub.code(), "epub");
}

/// Real EPUBs dropped in `RELIURE_EPUB_CORPUS` (a folder) must parse without panic and always
/// give a title. Not run when the variable is unset.
#[test]
fn a_real_corpus_never_fails() {
    let Ok(dir) = std::env::var("RELIURE_EPUB_CORPUS") else {
        eprintln!("RELIURE_EPUB_CORPUS not set: corpus skipped");
        return;
    };
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if formats::detect(&path).is_none() {
            continue;
        }
        let md = metadata(&path);
        assert!(!md.title.is_empty(), "{}", path.display());
        let _ = formats::cover(Format::Epub, &path);
    }
}
