//! PDF without a PDF library: the file is scanned as bytes, like the Go version. Metadata come
//! from the `Info` dictionary, the cover is the first large JPEG image embedded in the file.
//! A PDF is not UTF-8, so everything here works on `&[u8]`.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::Result;
use memchr::memmem;

use super::{Contributor, Metadata, fallback_title};

/// The info dictionary is looked for in the first and the last 4 MiB.
const SCAN_WINDOW: u64 = 4 << 20;
/// The cover is looked for in the first 48 MiB: it is nearly always on the first pages.
const COVER_SCAN_BYTES: u64 = 48 << 20;
/// Smaller images are logos and decorations, not covers.
const MIN_COVER_SIDE: usize = 200;
const MIN_COVER_BYTES: usize = 20 << 10;

/// The metadata of a PDF. Never fails: without readable information the file name is the title.
pub fn metadata(path: &Path) -> Metadata {
    let mut md = Metadata {
        title: fallback_title(path).trim().to_string(),
        ..Metadata::default()
    };
    let data = match read_scan_bytes(path) {
        Ok(data) => data,
        Err(error) => {
            md.degraded = Some(format!(
                "pdf {:?}: metadata scan: {error:#}",
                path.file_name().unwrap_or_default()
            ));
            return md;
        }
    };
    let info = |key: &str| info_string(&data, key);
    if let Some(title) = info("Title").filter(|t| !t.trim().is_empty()) {
        md.title = title.trim().to_string();
    }
    if let Some(author) = info("Author").filter(|a| !a.trim().is_empty()) {
        md.contributors = vec![Contributor {
            name: author.trim().to_string(),
            role: "aut".into(),
            ..Contributor::default()
        }];
    }
    if let Some(subject) = info("Subject") {
        md.description = subject.trim().to_string();
    }
    if let Some(keywords) = info("Keywords") {
        md.tags = split_keywords(&keywords);
    }
    if let Some(created) = info("CreationDate") {
        md.published = pdf_date(&created);
    }
    md
}

/// The first embedded JPEG big enough to be a cover. Nothing is rasterized: a text-only PDF, or
/// a scan stored with another filter, has no cover. Errors only when the file cannot be read.
pub fn cover(path: &Path) -> Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    File::open(path)?
        .take(COVER_SCAN_BYTES)
        .read_to_end(&mut data)?;
    Ok(first_embedded_jpeg(&data).map(<[u8]>::to_vec))
}

/// The first and last 4 MiB of the file (all of it when it is smaller than twice that).
fn read_scan_bytes(path: &Path) -> Result<Vec<u8>> {
    use std::io::{Seek, SeekFrom};
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    if size <= SCAN_WINDOW * 2 {
        let mut all = Vec::with_capacity(size as usize);
        file.read_to_end(&mut all)?;
        return Ok(all);
    }
    let mut data = vec![0; SCAN_WINDOW as usize];
    file.read_exact(&mut data)?;
    data.push(b'\n');
    file.seek(SeekFrom::Start(size - SCAN_WINDOW))?;
    let mut tail = vec![0; SCAN_WINDOW as usize];
    file.read_exact(&mut tail)?;
    data.extend(tail);
    Ok(data)
}

/// The value of `/Key (…)` or `/Key <…>`, the first one that reads.
fn info_string(data: &[u8], key: &str) -> Option<String> {
    let needle = format!("/{key}");
    let finder = memmem::Finder::new(needle.as_bytes());
    let mut offset = 0;
    while let Some(found) = finder.find(&data[offset..]) {
        let after = offset + found + needle.len();
        // `/Title` must not be the start of `/TitleSomething`.
        if data.get(after).is_some_and(|b| is_name_char(*b)) {
            offset = after;
            continue;
        }
        let start = skip_space(data, after);
        match data.get(start) {
            None => return None,
            Some(b'(') => return literal_string(data, start + 1),
            // `<<` opens a dictionary, not a string.
            Some(b'<') if data.get(start + 1) != Some(&b'<') => return hex_string(data, start + 1),
            _ => offset = after,
        }
    }
    None
}

fn literal_string(data: &[u8], mut i: usize) -> Option<String> {
    let mut out = Vec::new();
    let mut depth = 1;
    while i < data.len() {
        let c = data[i];
        i += 1;
        match c {
            b'\\' => {
                let Some(&escaped) = data.get(i) else {
                    return Some(decode_pdf_string(&out));
                };
                i += 1;
                match escaped {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'(' | b')' | b'\\' => out.push(escaped),
                    // A backslash before a line break continues the line.
                    b'\r' => {
                        if data.get(i) == Some(&b'\n') {
                            i += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut value = u32::from(escaped - b'0');
                        let mut digits = 1;
                        while digits < 3 && data.get(i).is_some_and(|d| (b'0'..=b'7').contains(d)) {
                            value = value * 8 + u32::from(data[i] - b'0');
                            i += 1;
                            digits += 1;
                        }
                        // Three octal digits can exceed a byte: the Go version dropped those.
                        if let Ok(byte) = u8::try_from(value) {
                            out.push(byte);
                        }
                    }
                    other => out.push(other),
                }
            }
            b'(' => {
                depth += 1;
                out.push(c);
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(decode_pdf_string(&out));
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    // A string that never closes is not a value.
    None
}

fn hex_string(data: &[u8], start: usize) -> Option<String> {
    let end = start + data[start..].iter().position(|b| *b == b'>')?;
    let mut digits: Vec<u8> = data[start..end]
        .iter()
        .copied()
        .filter(|b| !is_space(*b))
        .collect();
    if digits.len() % 2 == 1 {
        digits.push(b'0');
    }
    let bytes: Option<Vec<u8>> = digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    Some(decode_pdf_string(&bytes?))
}

/// A PDF text string: UTF-16 with a BOM, else UTF-8, else Latin-1 (PDFDocEncoding is close to it).
fn decode_pdf_string(bytes: &[u8]) -> String {
    let utf16 = |bytes: &[u8], from: fn([u8; 2]) -> u16| {
        let units = bytes.as_chunks::<2>().0.iter().map(|pair| from(*pair));
        char::decode_utf16(units)
            .map(|c| c.unwrap_or('\u{FFFD}'))
            .collect::<String>()
    };
    let text = match bytes {
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    };
    text.trim().to_string()
}

/// Keywords separated by commas, semicolons or line breaks, without duplicates (ignoring case).
fn split_keywords(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    text.split([',', ';', '\n', '\r'])
        .map(str::trim)
        .filter(|keyword| !keyword.is_empty() && seen.insert(keyword.to_lowercase()))
        .map(str::to_string)
        .collect()
}

/// "D:20240315120000+01'00'" → "2024-03-15"; a bare year stays a year; anything else as it is.
fn pdf_date(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix("D:").unwrap_or(text).trim();
    let digits = |n: usize| text.len() >= n && text.as_bytes()[..n].iter().all(u8::is_ascii_digit);
    if digits(8) {
        format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..8])
    } else if digits(4) {
        text[..4].to_string()
    } else {
        text.to_string()
    }
}

/// The raw bytes of the first image stream filtered with `DCTDecode` (a JPEG) that is large
/// enough to be a cover: for scanned books and comics, the first page.
fn first_embedded_jpeg(data: &[u8]) -> Option<&[u8]> {
    let subtype = memmem::Finder::new(b"/Subtype");
    let stream = memmem::Finder::new(b"stream");
    let mut offset = 0;
    while offset < data.len() {
        let p = offset + subtype.find(&data[offset..])?;
        offset = p + b"/Subtype".len();
        let stream_at = stream.find(&data[p..])?;
        let dict = &data[p..p + stream_at];
        if memmem::find(dict, b"/Image").is_none() || memmem::find(dict, b"/DCTDecode").is_none() {
            continue;
        }
        // The JPEG starts with SOI (FF D8) just after the "stream" keyword and its line
        // break, and ends with EOI (FF D9).
        let body = &data[p + stream_at + b"stream".len()..];
        let Some(soi) = memmem::find(body, &[0xFF, 0xD8]).filter(|soi| *soi <= 64) else {
            continue;
        };
        let Some(eoi) = memmem::find(&body[soi..], &[0xFF, 0xD9]) else {
            continue;
        };
        let jpeg = &body[soi..soi + eoi + 2];

        let (width, height) = (int_after(dict, b"/Width"), int_after(dict, b"/Height"));
        let big_enough = (width >= MIN_COVER_SIDE && height >= MIN_COVER_SIDE)
            || ((width == 0 || height == 0) && jpeg.len() >= MIN_COVER_BYTES);
        if big_enough {
            return Some(jpeg);
        }
    }
    None
}

/// The integer after `key` in `dict`, 0 when there is none.
fn int_after(dict: &[u8], key: &[u8]) -> usize {
    let Some(at) = memmem::find(dict, key) else {
        return 0;
    };
    let start = skip_space(dict, at + key.len());
    let digits = dict[start..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    std::str::from_utf8(&dict[start..start + digits])
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn skip_space(data: &[u8], mut i: usize) -> usize {
    while data.get(i).is_some_and(|b| is_space(*b)) {
        i += 1;
    }
    i
}

fn is_space(b: u8) -> bool {
    matches!(b, 0 | b'\t' | b'\n' | 12 | b'\r' | b' ')
}

fn is_name_char(b: u8) -> bool {
    !is_space(b) && !b"[]<>{}()/%".contains(&b)
}
