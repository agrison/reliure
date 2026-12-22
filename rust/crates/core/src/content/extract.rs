//! Plain text of a book, in fragments the index can search and show. Best effort: a book whose
//! text cannot be read is not an error for the library, only for its index entry.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, bail};

/// Most bytes read from one entry of an EPUB.
const MAX_ENTRY_BYTES: u64 = 2 << 20;
/// Most characters kept for a whole book.
const MAX_CHARS: usize = 2_000_000;
/// Size at which PDF strings are cut into a new fragment.
const PDF_FRAGMENT_CHARS: usize = 2500;

/// A piece of text with the page (PDF) or chapter number (EPUB) it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fragment {
    pub page: i64,
    pub text: String,
}

/// Fragments of the file, by format (`epub` or `pdf`).
pub fn extract(path: &Path, format: &str) -> Result<Vec<Fragment>> {
    match format.to_ascii_lowercase().as_str() {
        "epub" => epub(path),
        "pdf" => pdf(path),
        other => bail!("unsupported content format {other:?}"),
    }
}

/// One fragment per chapter file, in the order of the archive.
pub fn epub(path: &Path) -> Result<Vec<Fragment>> {
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("not a zip archive")?;
    let mut fragments = Vec::new();
    let mut total = 0;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let Ok(name) = entry.name() else {
            continue;
        };
        if !is_text_entry(&name) {
            continue;
        }
        let mut data = Vec::new();
        if entry.take(MAX_ENTRY_BYTES).read_to_end(&mut data).is_err() {
            continue;
        }
        let text = html_to_text(&data);
        if text.is_empty() {
            continue;
        }
        total += text.chars().count();
        fragments.push(Fragment {
            page: fragments.len() as i64 + 1,
            text,
        });
        if total >= MAX_CHARS {
            break;
        }
    }
    Ok(fragments)
}

fn is_text_entry(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".xhtml", ".html", ".htm"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

/// The visible text of an HTML page: tags, comments, scripts and styles removed, entities
/// decoded, white space collapsed. One pass over the bytes, no regular expression.
pub fn html_to_text(data: &[u8]) -> String {
    let html = String::from_utf8_lossy(data);
    let bytes = html.as_bytes();
    let mut text = String::with_capacity(html.len() / 2);
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'<' if starts_tag(&bytes[at + 1..]) => {
                at = skip_tag(&html, at);
                text.push(' ');
            }
            b'&' => match entity(&html[at..]) {
                Some((decoded, length)) => {
                    text.push(decoded);
                    at += length;
                }
                None => {
                    text.push('&');
                    at += 1;
                }
            },
            _ => {
                let end = memchr::memchr2(b'<', b'&', &bytes[at + 1..])
                    .map_or(html.len(), |p| at + 1 + p);
                text.push_str(&html[at..end]);
                at = end;
            }
        }
    }
    collapse_spaces(&text)
}

/// A `<` starts a tag when a letter, `/`, `!` or `?` follows: "a < b" is text.
fn starts_tag(rest: &[u8]) -> bool {
    rest.first()
        .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'))
}

/// Index just after the tag starting at `at`; a script or a style goes to its closing tag.
fn skip_tag(html: &str, at: usize) -> usize {
    let rest = &html[at..];
    if rest.starts_with("<!--") {
        return rest.find("-->").map_or(html.len(), |p| at + p + 3);
    }
    let name: String = rest[1..]
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let after_open = rest.find('>').map_or(html.len(), |p| at + p + 1);
    if name == "script" || name == "style" {
        let closing = format!("</{name}");
        return match find_ignore_case(&html[after_open..], &closing) {
            Some(p) => html[after_open + p..]
                .find('>')
                .map_or(html.len(), |q| after_open + p + q + 1),
            None => html.len(),
        };
    }
    after_open
}

fn find_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let (haystack, needle) = (haystack.as_bytes(), needle.as_bytes());
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

/// The character of the entity at the start of `text` (`&amp;`, `&#233;`, `&#xE9;`) and the
/// bytes it takes.
pub(crate) fn entity(text: &str) -> Option<(char, usize)> {
    let end = memchr::memchr(b';', &text.as_bytes()[..12.min(text.len())])?;
    let name = &text[1..end];
    let decoded = if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        char::from_u32(code)?
    } else {
        named_entity(name)?
    };
    Some((decoded, end + 1))
}

fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "laquo" => '«',
        "raquo" => '»',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "oelig" => 'œ',
        "OElig" => 'Œ',
        "aelig" => 'æ',
        "szlig" => 'ß',
        "ccedil" => 'ç',
        "Ccedil" => 'Ç',
        _ => return accented(name),
    })
}

/// `eacute`, `Agrave`, `uuml`… : a vowel followed by its accent.
fn accented(name: &str) -> Option<char> {
    let (letter, accent) = name.split_at_checked(1)?;
    let table: &[(&str, [char; 2])] = match accent {
        "acute" => &[
            ("a", ['á', 'Á']),
            ("e", ['é', 'É']),
            ("i", ['í', 'Í']),
            ("o", ['ó', 'Ó']),
            ("u", ['ú', 'Ú']),
        ],
        "grave" => &[
            ("a", ['à', 'À']),
            ("e", ['è', 'È']),
            ("i", ['ì', 'Ì']),
            ("o", ['ò', 'Ò']),
            ("u", ['ù', 'Ù']),
        ],
        "circ" => &[
            ("a", ['â', 'Â']),
            ("e", ['ê', 'Ê']),
            ("i", ['î', 'Î']),
            ("o", ['ô', 'Ô']),
            ("u", ['û', 'Û']),
        ],
        "uml" => &[
            ("a", ['ä', 'Ä']),
            ("e", ['ë', 'Ë']),
            ("i", ['ï', 'Ï']),
            ("o", ['ö', 'Ö']),
            ("u", ['ü', 'Ü']),
        ],
        _ => return None,
    };
    let upper = letter.chars().next()?.is_ascii_uppercase();
    let lower = letter.to_ascii_lowercase();
    table
        .iter()
        .find(|(l, _)| *l == lower)
        .map(|(_, pair)| pair[usize::from(upper)])
}

/// Control characters are spaces; runs of white space become one space.
fn collapse_spaces(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ----- PDF -----

/// The text strings of the file, cut into fragments of about 2 500 characters. Poor on many
/// PDF files (text is often compressed): the Go version is no better.
pub fn pdf(path: &Path) -> Result<Vec<Fragment>> {
    let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut fragments = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0;
    let mut total = 0;
    for string in pdf_strings(&data) {
        if !current.is_empty() {
            current.push('\n');
            current_chars += 1;
        }
        current_chars += string.chars().count();
        current.push_str(&string);
        if current_chars >= PDF_FRAGMENT_CHARS {
            total += current_chars;
            fragments.push(Fragment {
                page: fragments.len() as i64 + 1,
                text: std::mem::take(&mut current),
            });
            current_chars = 0;
        }
        if total >= MAX_CHARS {
            return Ok(fragments);
        }
    }
    if !current.trim().is_empty() {
        fragments.push(Fragment {
            page: fragments.len() as i64 + 1,
            text: current,
        });
    }
    Ok(fragments)
}

/// Literal strings `( … )` with at least three letters.
fn pdf_strings(data: &[u8]) -> Vec<String> {
    let mut strings = Vec::new();
    let mut at = 0;
    while let Some(open) = memchr::memchr(b'(', &data[at..]) {
        let Some((bytes, next)) = read_literal(data, at + open + 1) else {
            at += open + 1;
            continue;
        };
        at = next;
        let text = collapse_spaces(&decode_bytes(&bytes));
        if text.chars().filter(|c| c.is_alphabetic()).count() >= 3 {
            strings.push(text);
        }
    }
    strings
}

/// UTF-8 when it is valid, else one character per byte (Latin-1).
fn decode_bytes(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// The content of a literal string whose `(` is just before `at`, and the index after its `)`.
fn read_literal(data: &[u8], mut at: usize) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::new();
    let mut depth = 1;
    while at < data.len() {
        let byte = data[at];
        at += 1;
        match byte {
            b'\\' => {
                let escape = *data.get(at)?;
                at += 1;
                match escape {
                    b'n' | b'r' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    b'(' | b')' | b'\\' => out.push(escape),
                    b'0'..=b'7' => {
                        let mut value = u32::from(escape - b'0');
                        for _ in 0..2 {
                            match data.get(at) {
                                Some(&d @ b'0'..=b'7') => {
                                    value = value * 8 + u32::from(d - b'0');
                                    at += 1;
                                }
                                _ => break,
                            }
                        }
                        out.push(value as u8);
                    }
                    _ => {}
                }
            }
            b'(' => {
                depth += 1;
                out.push(byte);
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((out, at));
                }
                out.push(byte);
            }
            _ if byte >= 0x20 || matches!(byte, b'\n' | b'\r' | b'\t') => out.push(byte),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_keeps_visible_text_only() {
        let html = br#"<html><head><style>p { color: red }</style></head><body><h1>Titre</h1>
            <p>Un passage vraiment unique.</p><SCRIPT type="x">cache()</SCRIPT><!-- note --></body></html>"#;
        let text = html_to_text(html);
        assert_eq!(text, "Titre Un passage vraiment unique.");
    }

    #[test]
    fn entities_are_decoded() {
        let text = html_to_text(
            "<p>caf&eacute; &amp; &#233;l&#xE9;gance&nbsp;&laquo;x&raquo; &unknown; a &lt; b &</p>"
                .as_bytes(),
        );
        assert_eq!(text, "café & élégance «x» &unknown; a < b &");
    }

    #[test]
    fn a_lone_angle_bracket_is_text() {
        assert_eq!(html_to_text(b"1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
    }

    #[test]
    fn an_unclosed_script_ends_the_text() {
        assert_eq!(html_to_text(b"<p>avant</p><script>jamais"), "avant");
    }

    #[test]
    fn pdf_strings_are_read_with_escapes() {
        let data = b"BT (Hello \\(world\\)) Tj (ab) Tj (Caf\\351 cr\\350me) Tj ET (unclosed";
        assert_eq!(pdf_strings(data), ["Hello (world)", "Café crème"]);
    }
}
