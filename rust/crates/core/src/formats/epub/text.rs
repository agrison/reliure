//! Small text helpers: decoding, entities, ZIP entry paths.

/// Decodes an XML file to text. Handles UTF-8 (with or without a BOM) and UTF-16 (with a BOM,
/// or recognised by its first characters); invalid UTF-8 is replaced, not refused. The second
/// value tells whether the bytes were transcoded (the XML declaration then lies).
pub fn decode(bytes: &[u8]) -> (String, bool) {
    let utf16 = |bytes: &[u8], little: bool| {
        let units = bytes.as_chunks::<2>().0.iter().map(|pair| {
            if little {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        });
        (
            char::decode_utf16(units)
                .map(|c| c.unwrap_or('\u{FFFD}'))
                .collect(),
            true,
        )
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => (String::from_utf8_lossy(rest).into_owned(), false),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        [b'<', 0, ..] => utf16(bytes, true),
        [0, b'<', ..] => utf16(bytes, false),
        _ => (String::from_utf8_lossy(bytes).into_owned(), false),
    }
}

/// Replaces the XML character references of `text`: the five XML entities, numbers, and
/// `&nbsp;`, which HTML-minded producers put in OPF files. Anything else is left as written.
pub fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        // An entity is short: do not look for its `;` far away.
        match rest.char_indices().take(12).find(|(_, c)| *c == ';') {
            Some((end, _)) => match entity(&rest[1..end]) {
                Some(c) => {
                    out.push(c);
                    rest = &rest[end + 1..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            },
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The character of an entity name (without `&` and `;`).
pub fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

/// `path.Clean` of Go: no empty, `.` or `..` parts, a leading `/` kept.
pub fn clean_path(path: &str) -> String {
    let rooted = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !rooted {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    match (rooted, joined.is_empty()) {
        (true, _) => format!("/{joined}"),
        (false, true) => ".".to_string(),
        (false, false) => joined,
    }
}

/// Where a manifest `href` (relative to the OPF) points in the archive: fragment and query
/// removed, `%20` decoded.
pub fn resolve_href(opf_path: &str, href: &str) -> String {
    let href = href.split(['#', '?']).next().unwrap_or_default();
    let href = percent_decode(href).unwrap_or_else(|| href.to_string());
    let dir = match opf_path.rfind('/') {
        Some(index) => &opf_path[..index],
        None => ".",
    };
    clean_path(&format!("{dir}/{href}"))
}

/// `None` when a `%` is not followed by two hex digits (the text is then used as it is).
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_are_replaced_and_unknown_ones_kept() {
        assert_eq!(
            unescape("Tom &amp; Jerry &lt;3 &#233;&#xE9; a&nbsp;b"),
            "Tom & Jerry <3 éé a\u{a0}b"
        );
        assert_eq!(
            unescape("AT&T; &unknown; & alone &"),
            "AT&T; &unknown; & alone &"
        );
        assert_eq!(unescape("&#99999999;"), "&#99999999;");
    }

    #[test]
    fn paths_are_cleaned_like_go() {
        for (input, expected) in [
            ("a//b/./c", "a/b/c"),
            ("a/../b", "b"),
            ("../a", "../a"),
            ("/../a", "/a"),
            ("", "."),
            ("./x", "x"),
            ("OEBPS/../x.jpg", "x.jpg"),
        ] {
            assert_eq!(clean_path(input), expected, "{input}");
        }
    }

    #[test]
    fn hrefs_are_resolved_against_the_opf() {
        assert_eq!(
            resolve_href("OEBPS/content.opf", "images/c%20d.jpg#frag"),
            "OEBPS/images/c d.jpg"
        );
        assert_eq!(resolve_href("content.opf", "a.jpg"), "a.jpg");
        assert_eq!(resolve_href("OEBPS/content.opf", "../c.jpg"), "c.jpg");
        assert_eq!(resolve_href("content.opf", "bad%zz.jpg"), "bad%zz.jpg");
    }

    #[test]
    fn text_is_decoded_from_utf8_and_utf16() {
        assert_eq!(decode("\u{feff}é".as_bytes()), ("é".to_string(), false));
        let utf16: Vec<u8> = [0xFFu8, 0xFE]
            .into_iter()
            .chain("<a>é".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode(&utf16), ("<a>é".to_string(), true));
        assert_eq!(decode(&[b'a', 0xFF, b'b']).0, "a\u{fffd}b");
    }
}
