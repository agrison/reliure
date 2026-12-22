//! Atom and OpenSearch XML, independent of HTTP and SQLite.

use std::io::Result;

use jiff::Timestamp;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};

use crate::models::{Book, BookFile};

pub const NAVIGATION: &str = "application/atom+xml;profile=opds-catalog;kind=navigation";
pub const ACQUISITION: &str = "application/atom+xml;profile=opds-catalog;kind=acquisition";
pub const EPUB: &str = "application/epub+zip";
pub const OPEN_SEARCH: &str = "application/opensearchdescription+xml";
const ATOM: &str = "http://www.w3.org/2005/Atom";
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub fn encode(value: &str) -> String {
    utf8_percent_encode(value, SEGMENT).to_string()
}

pub struct Document {
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

type Xml = Writer<Vec<u8>>;

pub fn root(base: &str, now: Timestamp) -> Result<Document> {
    feed(base, "/", "Reliure", NAVIGATION, now, |xml| {
        empty(
            xml,
            "link",
            &[
                ("rel", "search"),
                ("type", OPEN_SEARCH),
                ("href", &format!("{base}/opensearch.xml")),
                ("title", "Recherche"),
            ],
        )?;
        for (page, label) in [
            ("recent", "Ajouts récents"),
            ("authors", "Auteurs"),
            ("series", "Séries"),
        ] {
            nav_entry(xml, page, label, &format!("{base}/{page}"), now)?;
        }
        Ok(())
    })
}

pub fn groups(
    base: &str,
    path: &str,
    title: &str,
    groups: &[(i64, String, i64)],
    now: Timestamp,
) -> Result<Document> {
    feed(base, path, title, NAVIGATION, now, |xml| {
        for (id, name, count) in groups {
            nav_entry(
                xml,
                &id.to_string(),
                &format!("{name} ({count})"),
                &format!("{base}{path}/{id}"),
                now,
            )?;
        }
        Ok(())
    })
}

pub fn books<'a>(
    base: &str,
    path: &str,
    title: &str,
    books: impl IntoIterator<Item = &'a Book>,
    now: Timestamp,
) -> Result<Document> {
    feed(base, path, title, ACQUISITION, now, |xml| {
        for book in books {
            if let Some(file) = book
                .files
                .iter()
                .find(|file| file.format.eq_ignore_ascii_case("epub"))
            {
                book_entry(xml, base, book, file)?;
            }
        }
        Ok(())
    })
}

pub fn open_search(base: &str) -> Result<Document> {
    let mut xml = writer()?;
    let name = "OpenSearchDescription";
    start(
        &mut xml,
        name,
        &[("xmlns", "http://a9.com/-/spec/opensearch/1.1/")],
    )?;
    text(&mut xml, "ShortName", "Reliure")?;
    text(
        &mut xml,
        "Description",
        "Recherche dans la bibliothèque Reliure",
    )?;
    empty(
        &mut xml,
        "Url",
        &[
            ("type", ACQUISITION),
            ("template", &format!("{base}/search?q={{searchTerms}}")),
        ],
    )?;
    end(&mut xml, name)?;
    Ok(Document {
        content_type: OPEN_SEARCH,
        body: xml.into_inner(),
    })
}

fn feed(
    base: &str,
    path: &str,
    title: &str,
    content_type: &'static str,
    now: Timestamp,
    entries: impl FnOnce(&mut Xml) -> Result<()>,
) -> Result<Document> {
    let mut xml = writer()?;
    let url = format!("{base}{path}");
    start(&mut xml, "feed", &[("xmlns", ATOM)])?;
    entry_head(&mut xml, &url, title, now)?;
    link(&mut xml, "self", Some(content_type), &url)?;
    link(&mut xml, "start", Some(NAVIGATION), &format!("{base}/"))?;
    entries(&mut xml)?;
    end(&mut xml, "feed")?;
    Ok(Document {
        content_type,
        body: xml.into_inner(),
    })
}

fn nav_entry(xml: &mut Xml, id: &str, title: &str, href: &str, now: Timestamp) -> Result<()> {
    start(xml, "entry", &[])?;
    entry_head(xml, &format!("{href}#{id}"), title, now)?;
    link(xml, "subsection", Some(NAVIGATION), href)?;
    end(xml, "entry")
}

fn book_entry(xml: &mut Xml, base: &str, book: &Book, file: &BookFile) -> Result<()> {
    let id = format!("{base}/books/{}", book.id);
    start(xml, "entry", &[])?;
    entry_head(xml, &id, &book.title, book.updated_at)?;
    if !book.description.is_empty() {
        text(xml, "summary", &book.description)?;
    }
    if let Some(series) = &book.series {
        let label = match book.series_index {
            Some(index) => format!("{} #{index}", series.name),
            None => series.name.clone(),
        };
        text(xml, "content", &label)?;
    }
    for author in &book.authors {
        start(xml, "author", &[])?;
        text(xml, "name", &author.author.name)?;
        end(xml, "author")?;
    }
    let href = format!("{id}/files/{}", file.id);
    let length = file.size.to_string();
    let mut attrs = vec![
        ("rel", "http://opds-spec.org/acquisition"),
        ("type", EPUB),
        ("href", &href),
    ];
    if file.size != 0 {
        attrs.push(("length", &length));
    }
    empty(xml, "link", &attrs)?;
    if super::valid_cover_name(&book.cover_path) {
        let href = format!("{base}/covers/{}", encode(&book.cover_path));
        link(xml, "http://opds-spec.org/image/thumbnail", None, &href)?;
        link(xml, "http://opds-spec.org/image", None, &href)?;
    }
    if !book.published_at.is_empty() {
        text(xml, "published", &book.published_at)?;
    }
    end(xml, "entry")
}

fn entry_head(xml: &mut Xml, id: &str, title: &str, updated: Timestamp) -> Result<()> {
    text(xml, "id", id)?;
    text(xml, "title", title)?;
    let seconds = Timestamp::from_second(updated.as_second()).unwrap_or(updated);
    text(xml, "updated", &seconds.to_string())
}

fn link(xml: &mut Xml, rel: &str, content_type: Option<&str>, href: &str) -> Result<()> {
    match content_type {
        Some(kind) => empty(xml, "link", &[("rel", rel), ("type", kind), ("href", href)]),
        None => empty(xml, "link", &[("rel", rel), ("href", href)]),
    }
}

fn writer() -> Result<Xml> {
    let mut xml = Writer::new_with_indent(Vec::new(), ' ', 2);
    xml.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    Ok(xml)
}

fn start(xml: &mut Xml, name: &str, attrs: &[(&str, &str)]) -> Result<()> {
    xml.write_event(Event::Start(
        BytesStart::new(name).with_attributes(attrs.iter().copied()),
    ))
}

fn empty(xml: &mut Xml, name: &str, attrs: &[(&str, &str)]) -> Result<()> {
    xml.write_event(Event::Empty(
        BytesStart::new(name).with_attributes(attrs.iter().copied()),
    ))
}

fn end(xml: &mut Xml, name: &str) -> Result<()> {
    xml.write_event(Event::End(BytesEnd::new(name)))
}

fn text(xml: &mut Xml, name: &str, value: &str) -> Result<()> {
    start(xml, name, &[])?;
    // XML 1.0 cannot represent these characters, even escaped.
    let value = if value.chars().any(|c| !xml_char(c)) {
        std::borrow::Cow::Owned(
            value
                .chars()
                .map(|c| if xml_char(c) { c } else { '�' })
                .collect::<String>(),
        )
    } else {
        std::borrow::Cow::Borrowed(value)
    };
    xml.write_event(Event::Text(BytesText::new(&value)))?;
    end(xml, name)
}

fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}
