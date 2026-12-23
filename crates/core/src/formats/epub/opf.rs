//! The OPF package document. Elements and attributes are matched by local name, so the
//! `dc:` / `opf:` prefixes that vary between producers do not matter, and a damaged file
//! keeps everything that was read before the damage.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use super::text::{entity, unescape};
use crate::formats::{Contributor, Metadata};

/// A `dc:title`, `dc:creator`, `dc:subject`… : its text and attributes.
#[derive(Debug, Default, Clone)]
struct Element {
    value: String,
    id: String,
    role: String,
    file_as: String,
    scheme: String,
}

/// A `<meta>`: EPUB 2 (`name` + `content`) or EPUB 3 (`property`, `refines`, text).
#[derive(Debug, Default, Clone)]
struct Meta {
    name: String,
    content: String,
    property: String,
    refines: String,
    id: String,
    value: String,
}

#[derive(Debug, Default, Clone)]
struct Item {
    id: String,
    href: String,
    media_type: String,
    properties: String,
}

#[derive(Debug, Default)]
pub struct Package {
    titles: Vec<Element>,
    creators: Vec<Element>,
    contributors: Vec<Element>,
    identifiers: Vec<Element>,
    languages: Vec<String>,
    descriptions: Vec<String>,
    publishers: Vec<String>,
    dates: Vec<String>,
    subjects: Vec<String>,
    metas: Vec<Meta>,
    items: Vec<Item>,
    /// `<spine>` children in reading order: (manifest id, linear).
    spine: Vec<(String, bool)>,
    /// The `toc` attribute of `<spine>`: manifest id of the EPUB 2 NCX.
    spine_toc: String,
    /// What went wrong while reading, if anything.
    pub damage: Option<String>,
}

/// The `full-path` of the first `<rootfile>` of `META-INF/container.xml`.
pub fn rootfile_path(xml: &str) -> Option<String> {
    let mut reader = tolerant_reader(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if local(&e) == "rootfile" => {
                let path = attribute(&e, "full-path").trim().to_string();
                if !path.is_empty() {
                    return Some(super::text::clean_path(&path));
                }
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

fn tolerant_reader(xml: &str) -> Reader<&[u8]> {
    let mut reader = Reader::from_str(xml);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.expand_empty_elements = true;
    reader
}

fn local(e: &BytesStart) -> String {
    e.local_name().as_ref().to_string()
}

/// The value of the attribute with this local name (whatever its prefix), or empty.
fn attribute(e: &BytesStart, name: &str) -> String {
    for attr in e.attributes().with_checks(false).flatten() {
        if attr.key.local_name().as_ref() == name {
            return unescape(&attr.value);
        }
    }
    String::new()
}

/// Reads an OPF. Never fails: `damage` tells if the document was cut short or malformed.
pub fn parse(xml: &str) -> Package {
    let mut package = Package::default();
    let mut reader = tolerant_reader(xml);
    // Local names of the open elements: [package, metadata, title].
    let mut stack: Vec<String> = Vec::new();
    let mut current: Option<(String, Element, Meta, Item)> = None;
    let mut saw_root = false;
    loop {
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(error) => {
                package.damage = Some(format!("parsing the package document: {error}"));
                break;
            }
        };
        match event {
            Event::Start(e) => {
                saw_root = true;
                stack.push(local(&e));
                if stack.len() == 2 && stack[1] == "spine" {
                    package.spine_toc = attribute(&e, "toc");
                }
                if stack.len() == 3 && stack[1] == "spine" && stack[2] == "itemref" {
                    let linear = !attribute(&e, "linear").trim().eq_ignore_ascii_case("no");
                    package.spine.push((attribute(&e, "idref"), linear));
                }
                // A child of <metadata> or of <manifest>.
                if stack.len() == 3 && matches!(stack[1].as_str(), "metadata" | "manifest") {
                    let element = Element {
                        id: attribute(&e, "id"),
                        role: attribute(&e, "role"),
                        file_as: attribute(&e, "file-as"),
                        scheme: attribute(&e, "scheme"),
                        ..Element::default()
                    };
                    let meta = Meta {
                        name: attribute(&e, "name"),
                        content: attribute(&e, "content"),
                        property: attribute(&e, "property"),
                        refines: attribute(&e, "refines"),
                        id: attribute(&e, "id"),
                        ..Meta::default()
                    };
                    let item = Item {
                        id: attribute(&e, "id"),
                        href: attribute(&e, "href"),
                        media_type: attribute(&e, "media-type"),
                        properties: attribute(&e, "properties"),
                    };
                    current = Some((stack[1].clone() + "/" + &stack[2], element, meta, item));
                }
            }
            Event::Text(t) => append(&mut current, &stack, &t),
            Event::CData(t) => append(&mut current, &stack, &t),
            Event::GeneralRef(r) => {
                let name: &str = &r;
                let text = match entity(name) {
                    Some(c) => c.to_string(),
                    None => format!("&{name};"),
                };
                append(&mut current, &stack, &text);
            }
            Event::End(_) => {
                if stack.len() == 3
                    && let Some((kind, element, meta, item)) = current.take()
                {
                    package.add(&kind, element, meta, item);
                }
                stack.pop();
            }
            Event::Eof => {
                if !saw_root {
                    package.damage = Some("no XML element in the package document".into());
                } else if !stack.is_empty() {
                    package.damage = Some("the package document ends too early".into());
                }
                break;
            }
            _ => {}
        }
    }
    // A document cut inside an element still gives what was complete before.
    package
}

/// The text directly inside the element being read (not the text of its children).
fn append(current: &mut Option<(String, Element, Meta, Item)>, stack: &[String], text: &str) {
    if stack.len() == 3
        && let Some((_, element, meta, _)) = current
    {
        element.value.push_str(text);
        meta.value.push_str(text);
    }
}

impl Package {
    fn add(&mut self, kind: &str, element: Element, meta: Meta, item: Item) {
        let value = element.value.clone();
        match kind {
            "metadata/title" => self.titles.push(element),
            "metadata/creator" => self.creators.push(element),
            "metadata/contributor" => self.contributors.push(element),
            "metadata/identifier" => self.identifiers.push(element),
            "metadata/language" => self.languages.push(value),
            "metadata/description" => self.descriptions.push(value),
            "metadata/publisher" => self.publishers.push(value),
            "metadata/date" => self.dates.push(value),
            "metadata/subject" => self.subjects.push(value),
            "metadata/meta" => self.metas.push(meta),
            "manifest/item" => self.items.push(item),
            _ => {}
        }
    }

    /// Maps the package onto the format-neutral metadata. The title may be empty: the caller
    /// then uses the file name.
    pub fn to_metadata(&self) -> Metadata {
        let mut md = Metadata::default();

        // EPUB 3 `<meta refines="#id">`, by the id they refine.
        let mut refines: HashMap<&str, Vec<&Meta>> = HashMap::new();
        for meta in self.metas.iter().filter(|m| !m.refines.is_empty()) {
            refines
                .entry(meta.refines.trim_start_matches('#'))
                .or_default()
                .push(meta);
        }
        let refinements = |id: &str| refines.get(id).cloned().unwrap_or_default();

        if let Some(title) = self.titles.first() {
            md.title = title.value.trim().to_string();
            for refinement in refinements(&title.id) {
                if local_name(&refinement.property) == "file-as" {
                    md.title_sort = refinement.value.trim().to_string();
                }
            }
        }
        md.contributors = agents(&self.creators, &refines, "aut");
        md.contributors
            .extend(agents(&self.contributors, &refines, "ctb"));

        md.language = first_non_empty(&self.languages);
        md.description = first_non_empty(&self.descriptions);
        md.publisher = first_non_empty(&self.publishers);
        md.published = first_non_empty(&self.dates);
        md.tags = self
            .subjects
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        for id in &self.identifiers {
            let (scheme, value) = normalize_identifier(&id.scheme, &id.value);
            if !scheme.is_empty() && !value.is_empty() {
                md.identifiers.entry(scheme).or_insert(value);
            }
        }
        md.isbn = md.identifiers.get("isbn").cloned().unwrap_or_default();

        // Calibre metadata, very common in real files.
        for meta in &self.metas {
            match meta.name.trim().to_lowercase().as_str() {
                "calibre:series" => md.series = meta.content.trim().to_string(),
                "calibre:series_index" => md.series_index = parse_float(&meta.content),
                "calibre:title_sort" if md.title_sort.is_empty() => {
                    md.title_sort = meta.content.trim().to_string();
                }
                _ => {}
            }
        }

        // An EPUB 3 collection stands for the series when Calibre did not say.
        if md.series.is_empty() {
            for meta in self
                .metas
                .iter()
                .filter(|m| local_name(&m.property) == "belongs-to-collection")
            {
                let name = meta.value.trim();
                let (mut collection_type, mut position) = (String::new(), String::new());
                for refinement in refinements(&meta.id) {
                    match local_name(&refinement.property).as_str() {
                        "collection-type" => collection_type = refinement.value.trim().to_string(),
                        "group-position" => position = refinement.value.clone(),
                        _ => {}
                    }
                }
                if !name.is_empty() && (collection_type == "series" || collection_type.is_empty()) {
                    md.series = name.to_string();
                    if md.series_index.is_none() {
                        md.series_index = parse_float(&position);
                    }
                    break;
                }
            }
        }
        md
    }

    /// The manifest `href` of the cover (relative to the OPF), by decreasing certainty: EPUB 2
    /// `<meta name="cover">`, EPUB 3 `cover-image` property, an image named "cover", the first
    /// image.
    pub fn cover_href(&self) -> Option<String> {
        let cover_id = self
            .metas
            .iter()
            .find(|m| m.name.trim().eq_ignore_ascii_case("cover") && !m.content.is_empty())
            .map(|m| m.content.as_str());
        let by_id = cover_id.and_then(|id| {
            self.items
                .iter()
                .find(|item| item.id == id && item.is_image())
        });
        let by_property = || {
            self.items.iter().find(|item| {
                item.properties
                    .split_whitespace()
                    .any(|p| p.eq_ignore_ascii_case("cover-image"))
            })
        };
        let by_name = || {
            self.items.iter().find(|item| {
                item.is_image()
                    && (item.id.to_lowercase().contains("cover")
                        || item.href.to_lowercase().contains("cover"))
            })
        };
        let first_image = || self.items.iter().find(|item| item.is_image());
        by_id
            .or_else(by_property)
            .or_else(by_name)
            .or_else(first_image)
            .map(|item| item.href.clone())
    }
}

/// A document of the reading order, as the OPF gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineItem {
    /// Relative to the OPF, as written in the manifest.
    pub href: String,
    pub linear: bool,
}

impl Package {
    /// The reading order: the spine, or when it is empty or names nothing known, every
    /// (X)HTML document of the manifest in manifest order.
    pub fn reading_order(&self) -> Vec<SpineItem> {
        let by_id: HashMap<&str, &Item> = self.items.iter().map(|i| (i.id.as_str(), i)).collect();
        let spine: Vec<SpineItem> = self
            .spine
            .iter()
            .filter_map(|(id, linear)| {
                by_id.get(id.as_str()).map(|item| SpineItem {
                    href: item.href.clone(),
                    linear: *linear,
                })
            })
            .collect();
        if !spine.is_empty() {
            return spine;
        }
        self.items
            .iter()
            .filter(|item| item.is_document())
            .map(|item| SpineItem {
                href: item.href.clone(),
                linear: true,
            })
            .collect()
    }

    /// The EPUB 3 navigation document (`properties="nav"`), relative to the OPF.
    pub fn nav_href(&self) -> Option<String> {
        self.items
            .iter()
            .find(|item| item.properties.split_whitespace().any(|p| p == "nav"))
            .map(|item| item.href.clone())
    }

    /// The EPUB 2 NCX: the one `<spine toc>` names, else any item of the NCX media type.
    pub fn ncx_href(&self) -> Option<String> {
        self.items
            .iter()
            .find(|item| !self.spine_toc.is_empty() && item.id == self.spine_toc)
            .or_else(|| {
                self.items.iter().find(|item| {
                    item.media_type
                        .eq_ignore_ascii_case("application/x-dtbncx+xml")
                })
            })
            .map(|item| item.href.clone())
    }
}

impl Item {
    fn is_document(&self) -> bool {
        let media = self.media_type.to_lowercase();
        media == "application/xhtml+xml" || media == "text/html"
    }

    fn is_image(&self) -> bool {
        if self.media_type.to_lowercase().starts_with("image/") {
            return true;
        }
        let href = self
            .href
            .split(['#', '?'])
            .next()
            .unwrap_or_default()
            .to_lowercase();
        [".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg"]
            .iter()
            .any(|ext| href.ends_with(ext))
    }
}

/// Creators or contributors as people: EPUB 3 refinements are resolved, producers and Calibre
/// itself (not people) are dropped.
fn agents(
    list: &[Element],
    refines: &HashMap<&str, Vec<&Meta>>,
    default_role: &str,
) -> Vec<Contributor> {
    let mut out = Vec::new();
    for agent in list {
        let name = agent.value.trim();
        if name.is_empty() {
            continue;
        }
        let (mut role, mut file_as) = (agent.role.clone(), agent.file_as.clone());
        for refinement in refines.get(agent.id.as_str()).into_iter().flatten() {
            match local_name(&refinement.property).as_str() {
                "role" if role.is_empty() => role = refinement.value.trim().to_string(),
                "file-as" if file_as.is_empty() => file_as = refinement.value.trim().to_string(),
                _ => {}
            }
        }
        if role == "bkp" || name.to_lowercase().contains("calibre") {
            continue;
        }
        if role.is_empty() {
            role = default_role.to_string();
        }
        out.push(Contributor {
            name: name.to_string(),
            sort_name: file_as.trim().to_string(),
            role,
        });
    }
    out
}

fn first_non_empty(values: &[String]) -> String {
    values
        .iter()
        .map(|v| v.trim())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// "dcterms:modified" → "modified", lowercase.
fn local_name(name: &str) -> String {
    let name = name.trim();
    name.rsplit(':').next().unwrap_or(name).to_lowercase()
}

/// A number with a dot or a comma ("4", "4.0", "1,5"); nothing if it is not one.
fn parse_float(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// The scheme and value of an identifier: `urn:` forms are unwrapped, an ISBN or a UUID is
/// recognised by its shape when the scheme is missing, ISBN separators are removed.
fn normalize_identifier(scheme: &str, value: &str) -> (String, String) {
    let value = value.trim();
    let lower = value.to_lowercase();
    for (prefix, scheme) in [
        ("urn:isbn:", "isbn"),
        ("urn:uuid:", "uuid"),
        ("isbn:", "isbn"),
    ] {
        if lower.starts_with(prefix) {
            return (scheme.to_string(), value[prefix.len()..].to_string());
        }
    }
    let mut scheme = scheme.trim().to_lowercase();
    if scheme.is_empty() {
        if looks_like_isbn(value) {
            scheme = "isbn".into();
        } else if looks_like_uuid(value) {
            scheme = "uuid".into();
        }
    }
    let value = if scheme == "isbn" {
        value.replace(['-', ' '], "")
    } else {
        value.to_string()
    };
    (scheme, value)
}

fn looks_like_isbn(text: &str) -> bool {
    let digits: Vec<char> = text.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    let last = digits.len().wrapping_sub(1);
    matches!(digits.len(), 10 | 13)
        && digits.iter().enumerate().all(|(i, c)| {
            c.is_ascii_digit() || (digits.len() == 10 && i == last && matches!(c, 'X' | 'x'))
        })
}

fn looks_like_uuid(text: &str) -> bool {
    let text = text.trim();
    text.len() == 36
        && text.chars().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}
