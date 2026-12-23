//! The book opened for reading (VIEWER.md, V1): chapters in spine order, table of contents,
//! resources kept inside the archive, damaged files.

mod common;

use common::epub::build_epub;
use reliure_core::viewer::{Book, TocEntry};

const XHTML: &[u8] = b"<html><body><p>x</p></body></html>";

fn opf(manifest: &str, spine: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata>
<manifest>{manifest}</manifest><spine{spine}</spine></package>"#
    )
}

fn entry(title: &str, level: usize, chapter: usize, anchor: Option<&str>) -> TocEntry {
    TocEntry {
        title: title.into(),
        level,
        chapter,
        anchor: anchor.map(str::to_string),
    }
}

#[test]
fn epub3_follows_the_spine_and_reads_the_nav() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = r#"
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="c2" href="Text/two.xhtml" media-type="application/xhtml+xml"/>
<item id="c1" href="Text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="note" href="Text/notes.xhtml" media-type="application/xhtml+xml"/>
<item id="img" href="Images/a.png" media-type="image/png"/>"#;
    let spine = r#">
<itemref idref="c1"/><itemref idref="c2"/><itemref idref="note" linear="no"/><itemref idref="ghost"/>"#;
    let nav = br#"<html xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol>
<li><a href="Text/one.xhtml">One</a><ol><li><a href="Text/one.xhtml#s2">Section</a></li></ol></li>
<li><a href="Text/two.xhtml">Two</a></li><li><a href="missing.xhtml">Lost</a></li>
</ol></nav></body></html>"#;
    let path = build_epub(
        dir.path(),
        "OEBPS/content.opf",
        &opf(manifest, spine),
        &[
            ("OEBPS/nav.xhtml", nav),
            ("OEBPS/Text/one.xhtml", XHTML),
            (
                "OEBPS/Text/two.xhtml",
                b"<html><body><p>deux</p></body></html>",
            ),
            ("OEBPS/Text/notes.xhtml", XHTML),
            ("OEBPS/Images/a.png", b"PNG"),
        ],
        true,
    );
    let mut book = Book::open(&path).unwrap();
    let paths: Vec<(&str, bool)> = book
        .chapters
        .iter()
        .map(|c| (c.path.as_str(), c.linear))
        .collect();
    assert_eq!(
        paths,
        [
            ("OEBPS/Text/one.xhtml", true),
            ("OEBPS/Text/two.xhtml", true),
            ("OEBPS/Text/notes.xhtml", false)
        ]
    );
    assert_eq!(
        book.toc,
        [
            entry("One", 0, 0, None),
            entry("Section", 1, 0, Some("s2")),
            entry("Two", 0, 1, None)
        ]
    );
    assert!(
        String::from_utf8(book.chapter_bytes(1).unwrap())
            .unwrap()
            .contains("deux")
    );
    assert_eq!(
        book.resource("OEBPS/Text/one.xhtml", "../Images/a.png")
            .unwrap(),
        b"PNG"
    );
    assert!(
        book.resource("OEBPS/Text/one.xhtml", "../../../etc/passwd")
            .is_err()
    );
    assert_eq!(
        book.link_target("OEBPS/Text/two.xhtml", "one.xhtml#n1"),
        Some((0, Some("n1".into())))
    );
    assert_eq!(
        book.link_target("OEBPS/Text/two.xhtml", "#top"),
        Some((1, Some("top".into())))
    );
    assert_eq!(
        book.link_target("OEBPS/Text/two.xhtml", "https://example.com"),
        None
    );
}

#[test]
fn epub2_reads_the_ncx_named_by_the_spine() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = r#"
<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
<item id="a" href="a.html" media-type="application/xhtml+xml"/>
<item id="b" href="b%20b.html" media-type="application/xhtml+xml"/>"#;
    let ncx = br#"<ncx><navMap>
<navPoint><navLabel><text>Alpha</text></navLabel><content src="a.html"/></navPoint>
<navPoint><navLabel><text>B&#233;ta</text></navLabel><content src="b%20b.html#x"/></navPoint>
</navMap></ncx>"#;
    let path = build_epub(
        dir.path(),
        "content.opf",
        &opf(
            manifest,
            r#" toc="ncx"><itemref idref="a"/><itemref idref="b"/>"#,
        ),
        &[("toc.ncx", ncx), ("a.html", XHTML), ("b b.html", XHTML)],
        true,
    );
    let book = Book::open(&path).unwrap();
    assert_eq!(book.chapters.len(), 2);
    assert_eq!(
        book.toc,
        [entry("Alpha", 0, 0, None), entry("Béta", 0, 1, Some("x"))]
    );
}

#[test]
fn without_spine_nor_toc_the_documents_are_used() {
    let dir = tempfile::tempdir().unwrap();
    // No OPF at all: the (X)HTML entries of the archive, by name.
    let path = build_epub(
        dir.path(),
        "content.opf",
        "",
        &[
            ("text/ch_2.xhtml", XHTML),
            ("text/ch_1.xhtml", XHTML),
            ("style.css", b"p{}"),
        ],
        false,
    );
    let book = Book::open(&path).unwrap();
    assert_eq!(book.chapters.len(), 2);
    assert_eq!(book.chapters[0].path, "text/ch_1.xhtml");
    assert_eq!(
        book.toc,
        [entry("ch 1", 0, 0, None), entry("ch 2", 0, 1, None)]
    );
}

#[test]
fn unreadable_files_give_a_clear_error() {
    let dir = tempfile::tempdir().unwrap();
    let garbage = dir.path().join("garbage.epub");
    std::fs::write(&garbage, b"not a zip").unwrap();
    assert!(Book::open(&garbage).is_err());

    let empty = build_epub(dir.path(), "content.opf", &opf("", ">"), &[], true);
    let error = Book::open(&empty).err().unwrap().to_string();
    assert!(error.contains("no chapter"), "{error}");

    let full = build_epub(
        dir.path(),
        "content.opf",
        &opf(
            r#"<item id="a" href="a.xhtml" media-type="application/xhtml+xml"/>"#,
            r#"><itemref idref="a"/>"#,
        ),
        &[("a.xhtml", XHTML)],
        true,
    );
    let bytes = std::fs::read(&full).unwrap();
    let cut = dir.path().join("cut.epub");
    std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
    assert!(Book::open(&cut).is_err());
}

// ----- Chapters turned into blocks (V2) -----

use reliure_core::viewer::document::{self, BlockKind, Marks};

/// KOReader's highlights are found by their text, in the chapter of their title first.
#[test]
fn annotations_are_placed_by_text_and_chapter_title() {
    use reliure_core::viewer::annotations::Wanted;
    let dir = tempfile::tempdir().unwrap();
    let manifest = r#"
<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
<item id="a" href="a.html" media-type="application/xhtml+xml"/>
<item id="b" href="b.html" media-type="application/xhtml+xml"/>"#;
    let ncx = br#"<ncx><navMap>
<navPoint><navLabel><text>Alpha</text></navLabel><content src="a.html"/></navPoint>
<navPoint><navLabel><text>B&#233;ta</text></navLabel><content src="b.html"/></navPoint>
</navMap></ncx>"#;
    let a = "<html><body><p>Le refrain revient.</p><p>Seulement ici, au début.</p></body></html>";
    let b = "<html><body><p>Titre</p><p>Encore : le refrain revient.</p></body></html>";
    let path = build_epub(
        dir.path(),
        "content.opf",
        &opf(
            manifest,
            r#" toc="ncx"><itemref idref="a"/><itemref idref="b"/>"#,
        ),
        &[
            ("toc.ncx", ncx),
            ("a.html", a.as_bytes()),
            ("b.html", b.as_bytes()),
        ],
        true,
    );
    let mut book = Book::open(&path).unwrap();
    let wanted = [
        Wanted {
            text: "le REFRAIN revient",
            chapter: "Beta",
        },
        Wanted {
            text: "seulement ici",
            chapter: "Ailleurs",
        },
        Wanted {
            text: "absent de ce livre",
            chapter: "Alpha",
        },
        Wanted {
            text: "a",
            chapter: "Alpha",
        },
    ];
    let placed = book.place(&wanted);
    let first = placed[0].as_ref().unwrap();
    assert_eq!((first.chapter, first.spans.clone()), (1, vec![(1, 9..27)]));
    let second = placed[1].as_ref().unwrap();
    assert_eq!(
        (second.chapter, second.spans.clone()),
        (0, vec![(1, 0..13)])
    );
    assert!(placed[2].is_none());
    assert!(placed[3].is_none(), "too short to place");
}

fn texts(doc: &document::Document) -> Vec<String> {
    doc.blocks.iter().map(|b| b.text()).collect()
}

#[test]
fn paragraphs_headings_and_marks() {
    let doc = document::parse(
        br#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Chapitre 1</title>
<link rel="stylesheet" href="../Styles/a.css"/><style>p { text-indent: 1em }</style></head>
<body><h1 id="top">Le  d&eacute;but</h1>
<p class="first">Il   &#233;tait <i>une</i> <b>fois</b>,<br/>dit-il<sup><a epub:type="noteref" href="notes.xhtml#n1">1</a></sup>.</p>
<div><p>   </p></div>
<p>Fin <span id="mid" class="sc">ici</span></p></body></html>"#,
    );
    assert_eq!(doc.title.as_deref(), Some("Chapitre 1"));
    assert_eq!(doc.stylesheets, ["../Styles/a.css"]);
    assert_eq!(doc.styles, ["p { text-indent: 1em }"]);
    assert_eq!(
        texts(&doc),
        ["Le début", "Il était une fois,\ndit-il1.", "Fin ici"]
    );
    assert_eq!(doc.blocks[0].kind, BlockKind::Heading(1));
    assert_eq!(doc.anchors["top"], 0);
    assert_eq!(doc.anchors["mid"], 2);
    let p = &doc.blocks[1];
    assert_eq!((p.tag.as_str(), p.class.as_str()), ("p", "first"));
    let italic = p.spans.iter().find(|s| s.text == "une").unwrap();
    assert!(italic.marks.italic && !italic.marks.bold);
    let note = p.spans.iter().find(|s| s.text == "1").unwrap();
    assert_eq!(note.link.as_deref(), Some("notes.xhtml#n1"));
    assert!(note.noteref && note.marks.sup);
    assert_eq!(doc.blocks[2].spans[1].class, "sc");
    assert_eq!(doc.blocks[2].spans[0].marks, Marks::default());
}

#[test]
fn lists_quotes_pre_images_rules_and_tables() {
    let doc = document::parse(
        br#"<html><body>
<ol start="3"><li>trois</li><li><p>quatre</p><p>suite</p><ul><li>puce</li></ul></li></ol>
<blockquote><p>citation</p></blockquote>
<pre>  a
  b</pre>
<hr/><p>avant<img src="../Images/i.png" alt="Une image"/>apr&egrave;s</p>
<table><tr><th>A</th><td>1</td></tr><tr><td></td><td></td></tr></table>
<svg><image href="cover.jpg"/></svg>
<aside epub:type="footnote" id="n1"><p>La note.</p></aside>
<script>alert(1)</script>
</body></html>"#,
    );
    let kinds: Vec<&BlockKind> = doc.blocks.iter().map(|b| &b.kind).collect();
    assert_eq!(
        kinds[0],
        &BlockKind::ListItem {
            marker: "3.".into()
        }
    );
    assert_eq!(
        kinds[1],
        &BlockKind::ListItem {
            marker: "4.".into()
        }
    );
    assert_eq!(kinds[2], &BlockKind::Paragraph);
    assert_eq!(
        kinds[3],
        &BlockKind::ListItem {
            marker: "•".into()
        }
    );
    assert_eq!((doc.blocks[2].list, doc.blocks[3].list), (1, 2));
    assert_eq!(doc.blocks[4].quote, 1);
    assert_eq!(kinds[5], &BlockKind::Preformatted);
    assert_eq!(doc.blocks[5].text(), "  a\n  b");
    assert_eq!(kinds[6], &BlockKind::Rule);
    assert_eq!(texts(&doc)[7], "avant");
    assert_eq!(
        kinds[8],
        &BlockKind::Image {
            src: "../Images/i.png".into(),
            alt: "Une image".into()
        }
    );
    assert_eq!(texts(&doc)[9], "après");
    let BlockKind::TableRow { cells } = kinds[10] else {
        panic!("{:?}", kinds[10]);
    };
    assert_eq!(cells.len(), 2);
    assert!(cells[0][0].marks.bold);
    assert_eq!(
        kinds[11],
        &BlockKind::Image {
            src: "cover.jpg".into(),
            alt: String::new()
        }
    );
    assert!(doc.blocks[12].footnote);
    assert_eq!(doc.anchors["n1"], 12);
    assert_eq!(doc.blocks.len(), 13, "{:?}", texts(&doc));
}

#[test]
fn broken_html_keeps_what_can_be_read() {
    let doc = document::parse(b"<html><body><p>un <b>deux<p>trois &nbsp; &unknown; <i>quatre");
    assert_eq!(texts(&doc), ["un deux", "trois \u{a0} &unknown; quatre"]);
    assert!(document::parse(b"").blocks.is_empty());
    assert_eq!(
        texts(&document::parse(b"juste du texte")),
        ["juste du texte"]
    );
    // Without a <title>, the first heading names the chapter.
    assert_eq!(
        document::parse(b"<body><h2>Deux</h2></body>")
            .title
            .as_deref(),
        Some("Deux")
    );
}

#[test]
#[ignore = "timing, run with --ignored in release"]
fn a_one_megabyte_chapter_is_parsed_quickly() {
    let mut html = String::from("<html><body>");
    while html.len() < 1 << 20 {
        html.push_str("<p>Il était une <i>fois</i> un <b>roi</b> qui avait trois filles, et la plus jeune était si belle que le soleil s'étonnait.</p>\n");
    }
    let started = std::time::Instant::now();
    let doc = document::parse(html.as_bytes());
    let elapsed = started.elapsed();
    println!("{} blocks in {elapsed:?}", doc.blocks.len());
    assert!(elapsed.as_millis() < 30, "{elapsed:?}");
}

/// A PNG of this size, made with the `image` crate.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbImage::new(width, height)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

#[test]
fn a_chapter_is_loaded_with_its_styles_and_pictures() {
    use reliure_core::viewer::style::Align;
    let dir = tempfile::tempdir().unwrap();
    let manifest = r#"
<item id="c1" href="Text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="c2" href="Text/two.xhtml" media-type="application/xhtml+xml"/>"#;
    let chapter = br#"<html><head>
<link rel="stylesheet" href="../Styles/book.css"/>
<style>p.first { text-indent: 0 }</style></head><body>
<h1 class="title">Titre</h1>
<p class="first">Premier.</p>
<p>Suivant <span class="em">en italique</span>.</p>
<p class="hidden" id="gone">Cach&#233;.</p>
<p id="after" style="text-align: right">Apr&#232;s.</p>
<img src="../Images/a.png" alt="A"/>
<img src="../Images/broken.png" alt="B"/>
<img src="../../outside.png" alt="C"/>
</body></html>"#;
    let css = b"h1.title { text-align: center; margin-top: 3em } p { text-indent: 1.5em }
.em { font-style: italic } .hidden { display: none }";
    let path = build_epub(
        dir.path(),
        "OEBPS/content.opf",
        &opf(manifest, r#"><itemref idref="c1"/><itemref idref="c2"/>"#),
        &[
            ("OEBPS/Text/one.xhtml", chapter),
            ("OEBPS/Text/two.xhtml", br#"<html><head><link rel="stylesheet" href="../Styles/book.css"/></head><body><p>x</p></body></html>"#),
            ("OEBPS/Styles/book.css", css),
            ("OEBPS/Images/a.png", &png(30, 20)),
            ("OEBPS/Images/broken.png", b"not a png"),
        ],
        true,
    );
    let mut book = Book::open(&path).unwrap();
    let loaded = book.load(0).unwrap();
    let blocks = &loaded.doc.blocks;
    let texts: Vec<String> = blocks.iter().map(|b| b.text()).collect();
    assert_eq!(
        texts[..4],
        ["Titre", "Premier.", "Suivant en italique.", "Après."]
    );
    let decl = |i: usize| blocks[i].publisher.unwrap();
    assert_eq!(
        (decl(0).align, decl(0).margin_top),
        (Some(Align::Center), Some(3.))
    );
    // The <style> of the chapter comes after the linked sheet, and is more specific.
    assert_eq!(decl(1).indent, Some(0.));
    assert_eq!(decl(2).indent, Some(1.5));
    assert!(blocks[2].spans[1].publisher.italic && !blocks[2].spans[0].publisher.italic);
    assert_eq!(decl(3).align, Some(Align::End));
    // The hidden paragraph is gone; its anchor moved to the next block.
    assert_eq!(loaded.doc.anchors["gone"], 3);
    assert_eq!(loaded.doc.anchors["after"], 3);
    // Only the readable image inside the book is kept, with its size.
    assert_eq!(loaded.pictures.len(), 1);
    let picture = &loaded.pictures["../Images/a.png"];
    assert_eq!((picture.width, picture.height), (30, 20));
    // The second chapter reuses the sheet.
    let two = book.load(1).unwrap();
    assert_eq!(two.doc.blocks[0].publisher.unwrap().indent, Some(1.5));
}

#[test]
fn damaged_content_is_read_as_far_as_possible() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = r#"
<item id="c1" href="one.xhtml" media-type="application/xhtml+xml"/>
<item id="c2" href="two.xhtml" media-type="application/xhtml+xml"/>
<item id="c3" href="three.xhtml" media-type="application/xhtml+xml"/>"#;
    // A GIF header announcing 50 000 × 50 000 pixels, and nothing after it.
    let mut huge = b"GIF89a".to_vec();
    huge.extend_from_slice(&50_000u16.to_le_bytes());
    huge.extend_from_slice(&50_000u16.to_le_bytes());
    huge.extend_from_slice(&[0, 0, 0]);
    let garbage: Vec<u8> = (0..4096u32).map(|i| (i * 7919 % 251) as u8).collect();
    let path = build_epub(
        dir.path(),
        "OEBPS/content.opf",
        &opf(
            manifest,
            r#"><itemref idref="c1"/><itemref idref="c2"/><itemref idref="c3"/>"#,
        ),
        &[
            (
                "OEBPS/one.xhtml",
                br#"<html><head><link rel="stylesheet" href="bad.css"/></head><body>
<p>Avant.</p><img src="huge.gif" alt="trop grande"/><img src="nowhere.png"/><p>Apr&#232;s"#,
            ),
            ("OEBPS/two.xhtml", &garbage),
            ("OEBPS/bad.css", &garbage),
            ("OEBPS/huge.gif", &huge),
        ],
        true,
    );
    let mut book = Book::open(&path).unwrap();
    // The missing third file is not a chapter.
    assert_eq!(book.chapters.len(), 2);
    let one = book.load(0).unwrap();
    let texts: Vec<String> = one.doc.blocks.iter().map(|b| b.text()).collect();
    assert_eq!(texts.first().map(String::as_str), Some("Avant."));
    assert_eq!(texts.last().map(String::as_str), Some("Après"));
    assert!(
        one.pictures.is_empty(),
        "an outsized or missing image is not kept"
    );
    // Binary garbage as a chapter: no panic, whatever text it holds.
    book.load(1).unwrap();
    assert!(book.search("avant", 10).len() == 1);
}

/// Opens every EPUB of `RELIURE_EPUB_CORPUS` (a folder the user chose), loads every chapter
/// and searches a word. Prints counts and times only, never a title or a path.
#[test]
#[ignore = "needs RELIURE_EPUB_CORPUS=<folder of EPUBs>, run in release"]
fn a_real_corpus_opens_and_reads() {
    let Ok(root) = std::env::var("RELIURE_EPUB_CORPUS") else {
        return;
    };
    let mut files = Vec::new();
    let mut folders = vec![std::path::PathBuf::from(root)];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("epub"))
            {
                files.push(path);
            }
        }
    }
    let (mut opened, mut chapters, mut failed_chapters, mut slowest) =
        (0, 0, 0, std::time::Duration::ZERO);
    let started = std::time::Instant::now();
    for file in &files {
        let book_started = std::time::Instant::now();
        let Ok(mut book) = Book::open(file) else {
            continue;
        };
        opened += 1;
        for index in 0..book.chapters.len() {
            chapters += 1;
            if book.load(index).is_err() {
                failed_chapters += 1;
            }
        }
        book.search("the", 50);
        slowest = slowest.max(book_started.elapsed());
    }
    println!(
        "{} EPUBs, {opened} opened, {chapters} chapters ({failed_chapters} unreadable), \
         {:?} in all, slowest book {slowest:?}",
        files.len(),
        started.elapsed()
    );
    assert!(files.is_empty() || opened > 0);
}
