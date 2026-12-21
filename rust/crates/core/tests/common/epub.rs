//! A factory of small EPUB files, shared by the tests that need books (fiches 07, 09, 15, 17).
#![allow(dead_code)]

use std::io::Write as _;
use std::path::{Path, PathBuf};

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

/// Writes a minimal EPUB as `book.epub` in `dir`. `opf_path` is where the package lives; an
/// empty `opf_xml` writes no package. Without `with_container`, `META-INF/container.xml` is
/// left out (to exercise the scan for any `*.opf`). `extra` are more entries.
pub fn build_epub(
    dir: &Path,
    opf_path: &str,
    opf_xml: &str,
    extra: &[(&str, &[u8])],
    with_container: bool,
) -> PathBuf {
    let path = dir.join("book.epub");
    let mut zip = ZipWriter::new(std::fs::File::create(&path).unwrap());
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // A real EPUB starts with an uncompressed `mimetype`.
    zip.start_file("mimetype", stored).unwrap();
    zip.write_all(b"application/epub+zip").unwrap();
    let mut add = |name: &str, content: &[u8]| {
        zip.start_file(name, deflated).unwrap();
        zip.write_all(content).unwrap();
    };
    if with_container {
        let container = format!(
            r#"<?xml version="1.0"?>
<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0">
  <rootfiles><rootfile full-path="{opf_path}" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#
        );
        add("META-INF/container.xml", container.as_bytes());
    }
    if !opf_xml.is_empty() {
        add(opf_path, opf_xml.as_bytes());
    }
    for (name, content) in extra {
        add(name, content);
    }
    zip.finish().unwrap();
    path
}

pub const EPUB2_OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:title>La Main gauche de la nuit</dc:title>
    <dc:creator opf:role="aut" opf:file-as="Le Guin, Ursula K.">Ursula K. Le Guin</dc:creator>
    <dc:contributor opf:role="trl" opf:file-as="Bailhache, Jean">Jean Bailhache</dc:contributor>
    <dc:contributor opf:role="bkp">calibre (7.0)</dc:contributor>
    <dc:language>fr</dc:language>
    <dc:identifier id="uid" opf:scheme="ISBN">978-2-266-11209-1</dc:identifier>
    <dc:identifier opf:scheme="calibre">1234</dc:identifier>
    <dc:date>1971-01-01</dc:date>
    <dc:publisher>Robert Laffont</dc:publisher>
    <dc:description>Roman de science-fiction.</dc:description>
    <dc:subject>science-fiction</dc:subject>
    <dc:subject>classique</dc:subject>
    <meta name="calibre:series" content="Cycle de l'Ekumen"/>
    <meta name="calibre:series_index" content="4.0"/>
    <meta name="calibre:title_sort" content="Main gauche de la nuit, La"/>
    <meta name="cover" content="cover-img"/>
  </metadata>
  <manifest>
    <item id="cover-img" href="images/cover.jpg" media-type="image/jpeg"/>
    <item id="content" href="content.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="content"/></spine>
</package>"#;

pub const EPUB3_OPF: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title id="t1">The Left Hand of Darkness</dc:title>
    <meta refines="#t1" property="file-as">Left Hand of Darkness, The</meta>
    <dc:creator id="cre1">Ursula K. Le Guin</dc:creator>
    <meta refines="#cre1" property="role" scheme="marc:relators">aut</meta>
    <meta refines="#cre1" property="file-as">Le Guin, Ursula K.</meta>
    <dc:language>en</dc:language>
    <dc:identifier id="uid">urn:uuid:12345678-1234-1234-1234-123456789abc</dc:identifier>
    <meta property="belongs-to-collection" id="col1">Hainish Cycle</meta>
    <meta refines="#col1" property="collection-type">series</meta>
    <meta refines="#col1" property="group-position">4</meta>
  </metadata>
  <manifest>
    <item id="cover-img" href="cover.png" media-type="image/png" properties="cover-image"/>
    <item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="c1"/></spine>
</package>"##;

/// A tiny OPF that exercises one cover-resolution path.
pub fn cover_opf(meta_cover: &str, manifest: &str) -> String {
    format!(
        r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title>{meta_cover}</metadata>
  <manifest>{manifest}</manifest></package>"#
    )
}
