//! Tables of contents: the EPUB 3 navigation document (`<nav epub:type="toc">`) and the
//! EPUB 2 NCX (`<navMap>`). Both readers are tolerant: a damaged file gives the entries read
//! before the damage.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::formats::epub::text::decode;

use super::{html_unescape as unescape, reference};

/// An entry as the file writes it: `href` is relative to the navigation file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub title: String,
    pub level: usize,
    pub href: String,
}

fn reader(xml: &str) -> Reader<&[u8]> {
    let mut reader = Reader::from_str(xml);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.expand_empty_elements = true;
    reader
}

fn local(e: &BytesStart) -> String {
    e.local_name().as_ref().to_lowercase()
}

fn attribute(e: &BytesStart, name: &str) -> String {
    for attr in e.attributes().with_checks(false).flatten() {
        if attr.key.local_name().as_ref() == name {
            return unescape(&attr.value);
        }
    }
    String::new()
}

/// Spaces and line breaks collapsed to single spaces.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// EPUB 3: the `<nav>` whose `epub:type` contains `toc`; each `<li>` gives one entry, its
/// level being the depth of `<ol>` around it. An entry without a link (a `<span>` heading) is
/// skipped, its children are kept.
pub fn parse_nav(bytes: &[u8]) -> Vec<Link> {
    let (xml, _) = decode(bytes);
    let mut reader = reader(&xml);
    let mut links = Vec::new();
    // Depth of open elements inside the toc <nav>; 0 when outside of it.
    let mut nav_depth = 0usize;
    let mut lists = 0usize;
    // The link being read: (href, text, depth of the <a>).
    let mut current: Option<(String, String, usize)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = local(&e);
                if nav_depth == 0 {
                    if name == "nav"
                        && attribute(&e, "type")
                            .split_whitespace()
                            .any(|t| t.eq_ignore_ascii_case("toc"))
                    {
                        nav_depth = 1;
                    }
                    continue;
                }
                nav_depth += 1;
                match name.as_str() {
                    "ol" | "ul" => lists += 1,
                    "a" if current.is_none() => {
                        current = Some((attribute(&e, "href"), String::new(), nav_depth));
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => {
                if let Some((_, text, _)) = current.as_mut() {
                    text.push_str(&unescape(&t));
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some((_, text, _)) = current.as_mut() {
                    text.push_str(&reference(&r));
                }
            }
            Ok(Event::End(e)) => {
                if nav_depth == 0 {
                    continue;
                }
                let name = e.local_name().as_ref().to_lowercase();
                if current
                    .as_ref()
                    .is_some_and(|(_, _, depth)| *depth == nav_depth)
                    && let Some((href, text, _)) = current.take()
                {
                    let title = collapse(&text);
                    if !href.is_empty() && !title.is_empty() {
                        links.push(Link {
                            title,
                            level: lists.saturating_sub(1),
                            href,
                        });
                    }
                }
                if matches!(name.as_str(), "ol" | "ul") {
                    lists = lists.saturating_sub(1);
                }
                nav_depth -= 1;
                if nav_depth == 0 && !links.is_empty() {
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    links
}

/// EPUB 2: each `<navPoint>` of `<navMap>`, its level being its nesting.
pub fn parse_ncx(bytes: &[u8]) -> Vec<Link> {
    let (xml, _) = decode(bytes);
    let mut reader = reader(&xml);
    let mut links = Vec::new();
    // One slot per open navPoint: (title, href); written out when the first child navPoint
    // opens or when it closes, so parents come before their children.
    let mut open: Vec<Option<(String, String)>> = Vec::new();
    let mut in_text = false;
    let flush = |slot: &mut Option<(String, String)>, level: usize, links: &mut Vec<Link>| {
        if let Some((title, href)) = slot.take() {
            let title = collapse(&title);
            if !title.is_empty() && !href.is_empty() {
                links.push(Link { title, level, href });
            }
        }
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local(&e).as_str() {
                "navpoint" => {
                    let level = open.len().saturating_sub(1);
                    if let Some(parent) = open.last_mut() {
                        flush(parent, level, &mut links);
                    }
                    open.push(Some((String::new(), String::new())));
                }
                "text" => in_text = true,
                "content" => {
                    if let Some(Some((_, href))) = open.last_mut()
                        && href.is_empty()
                    {
                        *href = attribute(&e, "src");
                    }
                }
                _ => {}
            },
            Ok(Event::Text(t)) if in_text => {
                if let Some(Some((title, _))) = open.last_mut() {
                    title.push_str(&unescape(&t));
                }
            }
            Ok(Event::GeneralRef(r)) if in_text => {
                if let Some(Some((title, _))) = open.last_mut() {
                    title.push_str(&reference(&r));
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref().to_lowercase().as_str() {
                "navpoint" => {
                    let level = open.len().saturating_sub(1);
                    if let Some(mut slot) = open.pop() {
                        flush(&mut slot, level, &mut links);
                    }
                }
                "text" => in_text = false,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(title: &str, level: usize, href: &str) -> Link {
        Link {
            title: title.into(),
            level,
            href: href.into(),
        }
    }

    #[test]
    fn nav_entries_keep_their_nesting() {
        let nav = br#"<?xml version="1.0"?><html xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="landmarks"><ol><li><a href="cover.xhtml">Cover</a></li></ol></nav>
<nav epub:type="toc"><h1>Contents</h1><ol>
  <li><a href="ch1.xhtml">Chapitre
      un</a></li>
  <li><span>Partie II</span><ol>
     <li><a href="ch2.xhtml#s1">L&apos;&eacute;t&#233;</a></li>
  </ol></li>
</ol></nav></body></html>"#;
        assert_eq!(
            parse_nav(nav),
            [
                link("Chapitre un", 0, "ch1.xhtml"),
                link("L'été", 1, "ch2.xhtml#s1")
            ]
        );
    }

    #[test]
    fn ncx_parents_come_before_children() {
        let ncx = br#"<ncx><navMap>
<navPoint id="a"><navLabel><text>Part One</text></navLabel><content src="p1.xhtml"/>
  <navPoint id="b"><navLabel><text>Chapter 1</text></navLabel><content src="c1.xhtml#x"/></navPoint>
</navPoint>
<navPoint id="c"><navLabel><text>Epilogue</text></navLabel><content src="e.xhtml"/></navPoint>
</navMap></ncx>"#;
        assert_eq!(
            parse_ncx(ncx),
            [
                link("Part One", 0, "p1.xhtml"),
                link("Chapter 1", 1, "c1.xhtml#x"),
                link("Epilogue", 0, "e.xhtml")
            ]
        );
    }

    #[test]
    fn damaged_files_keep_what_was_read() {
        assert_eq!(
            parse_ncx(b"<ncx><navMap><navPoint><navLabel><text>A</text></navLabel><content src=\"a.xhtml\"/></navPoint><navPoint><navLa"),
            [link("A", 0, "a.xhtml")]
        );
        assert!(parse_nav(b"not xml at all").is_empty());
    }
}
