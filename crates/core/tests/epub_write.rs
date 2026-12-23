//! Writing metadata into an EPUB, and what the rewrite must keep intact.

mod common;

use std::io::Read as _;
use std::path::Path;

use common::epub::*;
use reliure_core::formats::{self, Contributor, Format, Metadata};

fn new_metadata() -> Metadata {
    Metadata {
        title: "Nouveau Titre".into(),
        title_sort: "Titre, Nouveau".into(),
        contributors: vec![Contributor {
            name: "Alice Auteur".into(),
            sort_name: "Auteur, Alice".into(),
            role: "aut".into(),
        }],
        language: "en".into(),
        description: "Nouvelle description.".into(),
        isbn: "9781234567890".into(),
        published: "2020".into(),
        series: "Ma Série".into(),
        series_index: Some(2.0),
        tags: vec!["tag-a".into(), "tag-b".into()],
        ..Metadata::default()
    }
}

fn write(path: &Path, metadata: &Metadata) -> anyhow::Result<bool> {
    formats::write_metadata(Format::Epub, path, metadata)
}

fn read(path: &Path) -> Metadata {
    formats::metadata(Format::Epub, path)
}

#[test]
fn what_is_written_is_read_back_and_the_cover_survives() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(
        dir.path(),
        "OEBPS/content.opf",
        EPUB2_OPF,
        &[("OEBPS/images/cover.jpg", b"JPEGDATA")],
        true,
    );
    assert!(write(&path, &new_metadata()).unwrap());

    let md = read(&path);
    assert_eq!(md.degraded, None);
    assert_eq!(md.title, "Nouveau Titre");
    assert_eq!(md.title_sort, "Titre, Nouveau");
    assert_eq!(
        md.contributors,
        [Contributor {
            name: "Alice Auteur".into(),
            sort_name: "Auteur, Alice".into(),
            role: "aut".into()
        }]
    );
    assert_eq!(
        (
            md.language.as_str(),
            md.description.as_str(),
            md.published.as_str()
        ),
        ("en", "Nouvelle description.", "2020")
    );
    assert_eq!(
        md.isbn, "9781234567890",
        "ours wins over the preserved identifier, which is an ISBN too"
    );
    assert_eq!(
        (md.series.as_str(), md.series_index),
        ("Ma Série", Some(2.0))
    );
    assert_eq!(md.tags, ["tag-a", "tag-b"]);
    assert_eq!(
        formats::cover(Format::Epub, &path).unwrap().unwrap(),
        b"JPEGDATA",
        "the cover reference was lost"
    );
}

#[test]
fn special_characters_survive() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(dir.path(), "content.opf", EPUB2_OPF, &[], true);
    let metadata = Metadata {
        title: r#"Tom & Jerry <"guillemets"> l'été"#.into(),
        description: "ligne 1\nligne 2\t(tab)".into(),
        contributors: vec![Contributor {
            name: "A & B".into(),
            ..Contributor::default()
        }],
        ..Metadata::default()
    };
    write(&path, &metadata).unwrap();
    let md = read(&path);
    assert_eq!(md.degraded, None);
    assert_eq!(md.title, metadata.title);
    assert_eq!(md.description, metadata.description);
    assert_eq!(
        (
            md.contributors[0].name.as_str(),
            md.contributors[0].role.as_str()
        ),
        ("A & B", "aut"),
        "an empty role means author"
    );
}

#[test]
fn the_archive_stays_a_valid_epub() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(
        dir.path(),
        "OEBPS/content.opf",
        EPUB2_OPF,
        &[("OEBPS/content.xhtml", b"<p>chapter</p>")],
        true,
    );
    write(&path, &new_metadata()).unwrap();

    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let first = zip.by_index(0).unwrap();
    assert_eq!(first.name().unwrap(), "mimetype");
    assert_eq!(
        first.compression(),
        zip::CompressionMethod::Stored,
        "mimetype must not be compressed"
    );
    drop(first);
    let mut chapter = String::new();
    zip.by_name("OEBPS/content.xhtml")
        .unwrap()
        .read_to_string(&mut chapter)
        .unwrap();
    assert_eq!(
        chapter, "<p>chapter</p>",
        "other entries are copied untouched"
    );
    let mut container = String::new();
    zip.by_name("META-INF/container.xml")
        .unwrap()
        .read_to_string(&mut container)
        .unwrap();
    assert!(container.contains("OEBPS/content.opf"));
}

#[test]
fn only_the_inside_of_metadata_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(dir.path(), "content.opf", EPUB2_OPF, &[], true);
    write(&path, &new_metadata()).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut opf = String::new();
    zip.by_name("content.opf")
        .unwrap()
        .read_to_string(&mut opf)
        .unwrap();
    let (before_old, after_old) = EPUB2_OPF.split_once("</metadata>").unwrap();
    assert!(opf.ends_with(after_old), "manifest and spine are kept");
    let open = &before_old[..before_old.find("<dc:title>").unwrap()];
    assert!(
        opf.starts_with(open.trim_end()),
        "the package and metadata opening tags are kept"
    );
    assert!(
        opf.contains(
            r#"<dc:identifier id="uid" opf:scheme="ISBN">978-2-266-11209-1</dc:identifier>"#
        ),
        "unique identifier kept verbatim"
    );
}

#[test]
fn a_utf16_opf_is_written_back_as_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let opf = EPUB2_OPF.replace("utf-8", "utf-16");
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(opf.encode_utf16().flat_map(u16::to_le_bytes));
    let path = build_epub(
        dir.path(),
        "content.opf",
        "",
        &[("content.opf", &utf16)],
        true,
    );
    write(&path, &new_metadata()).unwrap();
    let md = read(&path);
    assert_eq!((md.degraded, md.title.as_str()), (None, "Nouveau Titre"));
}

#[test]
fn a_failed_write_leaves_the_original_and_no_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("not-an-epub.epub");
    std::fs::write(&path, "garbage").unwrap();
    assert!(write(&path, &new_metadata()).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "garbage");

    // An EPUB whose OPF has no <metadata>: refused, nothing changes.
    let broken = build_epub(dir.path(), "content.opf", "<package></package>", &[], true);
    let before = std::fs::read(&broken).unwrap();
    assert!(write(&broken, &new_metadata()).is_err());
    assert_eq!(std::fs::read(&broken).unwrap(), before);

    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "no temporary file left: {names:?}");
}

#[cfg(unix)]
#[test]
fn the_permissions_of_the_book_are_kept() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = build_epub(dir.path(), "content.opf", EPUB2_OPF, &[], true);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    write(&path, &new_metadata()).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o644
    );
}

#[test]
fn a_prefix_less_metadata_element_is_handled() {
    let dir = tempfile::tempdir().unwrap();
    let opf = r#"<package xmlns="http://www.idpf.org/2007/opf" unique-identifier="u" version="2.0">
  <opf:metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>Old</dc:title><dc:identifier id="u">abc</dc:identifier>
  </opf:metadata><manifest/></package>"#;
    let path = build_epub(dir.path(), "c.opf", opf, &[], true);
    write(
        &path,
        &Metadata {
            title: "New".into(),
            ..Metadata::default()
        },
    )
    .unwrap();
    assert_eq!(read(&path).title, "New");
}
