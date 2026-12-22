//! Small text helpers shared by the sources: language codes, ISBN digits, HTML to text.

use std::sync::LazyLock;

use regex::Regex;

use crate::content::extract::entity;

/// Three-letter (MARC / ISO 639-2) codes mapped to the two-letter ones EPUBs and Google Books
/// use, so the same French book compares equal whatever the source.
const MARC_TO_ISO: [(&str, &str); 30] = [
    ("fre", "fr"),
    ("fra", "fr"),
    ("eng", "en"),
    ("ger", "de"),
    ("deu", "de"),
    ("spa", "es"),
    ("ita", "it"),
    ("por", "pt"),
    ("dut", "nl"),
    ("nld", "nl"),
    ("rus", "ru"),
    ("jpn", "ja"),
    ("chi", "zh"),
    ("zho", "zh"),
    ("lat", "la"),
    ("pol", "pl"),
    ("swe", "sv"),
    ("nor", "no"),
    ("dan", "da"),
    ("fin", "fi"),
    ("gre", "el"),
    ("ell", "el"),
    ("ara", "ar"),
    ("heb", "he"),
    ("kor", "ko"),
    ("tur", "tr"),
    ("cze", "cs"),
    ("ces", "cs"),
    ("hun", "hu"),
    ("ukr", "uk"),
];

/// Lower-case ISO 639-1 code: the region is dropped (`fr-FR` → `fr`), known three-letter codes
/// are mapped (`fre` → `fr`), anything else is returned trimmed and lower-cased.
pub fn normalize_lang(tag: &str) -> String {
    let tag = tag.trim().to_lowercase();
    let tag = tag.split(['-', '_']).next().unwrap_or_default();
    if tag.len() == 3
        && let Some((_, iso)) = MARC_TO_ISO.iter().find(|(marc, _)| *marc == tag)
    {
        return (*iso).to_owned();
    }
    tag.to_owned()
}

/// Only the digits: ISBNs compare equal whatever their hyphens (a final `X` is dropped, which is
/// fine to build a key).
pub fn digits_only(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

static BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").expect("valid regex"));
static PARAGRAPH_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</p>").expect("valid regex"));
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").expect("valid regex"));
static BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").expect("valid regex"));

/// A small piece of HTML as readable text: `<br>` and `</p>` become line breaks, the other tags
/// go, entities are decoded.
pub fn strip_html(html: &str) -> String {
    if !html.contains('<') {
        return unescape(html).trim().to_owned();
    }
    let text = BREAK.replace_all(html, "\n");
    let text = PARAGRAPH_END.replace_all(&text, "\n\n");
    let text = TAG.replace_all(&text, "");
    let text = unescape(&text).replace('\u{a0}', " ");
    BLANK_LINES.replace_all(&text, "\n\n").trim().to_owned()
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match entity(rest) {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_normalised() {
        for (input, want) in [
            ("fr", "fr"),
            ("FR", "fr"),
            ("fr-FR", "fr"),
            ("fr_CA", "fr"),
            ("fre", "fr"),
            ("fra", "fr"),
            ("eng", "en"),
            ("ger", "de"),
            ("", ""),
            ("xyz", "xyz"),
        ] {
            assert_eq!(normalize_lang(input), want, "{input:?}");
        }
    }

    #[test]
    fn html_becomes_text() {
        for (input, want) in [
            ("plain text", "plain text"),
            ("<p>Un&nbsp;r&eacute;sum&eacute;</p>", "Un résumé"),
            ("line<br/>break", "line\nbreak"),
            ("<b>bold</b> &amp; more", "bold & more"),
            ("5 &lt; 6 & 7", "5 < 6 & 7"),
        ] {
            assert_eq!(strip_html(input), want, "{input:?}");
        }
    }

    #[test]
    fn isbns_lose_their_hyphens() {
        assert_eq!(digits_only("978-0-14-143960-0"), "9780141439600");
    }
}
