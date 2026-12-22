use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::ops::Range;
use std::path::Path;

use tiny_http::{Header, Response, ResponseBox, StatusCode};

use super::feed;

pub fn serve(
    path: &Path,
    content_type: &str,
    name: Option<&str>,
    requested: Option<&str>,
) -> io::Result<ResponseBox> {
    // Stat first so that special files such as FIFOs are never opened.
    if !path.metadata()?.is_file() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let range = match requested.map(|raw| byte_range(raw, size)) {
        None => 0..size,
        Some(Some(range)) => range,
        Some(None) => {
            return Ok(Response::new_empty(StatusCode(416))
                .with_header(header("Content-Range", &format!("bytes */{size}"))?)
                .with_header(header("Accept-Ranges", "bytes")?)
                .boxed());
        }
    };
    if range.start > 0 {
        file.seek(SeekFrom::Start(range.start))?;
    }
    let len = range.end - range.start;
    let length = usize::try_from(len).map_err(io::Error::other)?;
    let mut response = Response::new(
        StatusCode(if requested.is_some() { 206 } else { 200 }),
        vec![
            header("Content-Type", content_type)?,
            header("Accept-Ranges", "bytes")?,
        ],
        file.take(len),
        Some(length),
        None,
    )
    .with_chunked_threshold(usize::MAX);
    if requested.is_some() {
        response.add_header(header(
            "Content-Range",
            &format!("bytes {}-{}/{size}", range.start, range.end - 1),
        )?);
    }
    if let Some(title) = name {
        response.add_header(header("Content-Disposition", &disposition(title))?);
    }
    Ok(response.boxed())
}

pub fn header(name: &str, value: &str) -> io::Result<Header> {
    Header::from_bytes(name, value)
        .map_err(|()| io::Error::new(io::ErrorKind::InvalidInput, "invalid response header"))
}

fn byte_range(raw: &str, size: u64) -> Option<Range<u64>> {
    let (start, end) = raw.strip_prefix("bytes=")?.split_once('-')?;
    if start.is_empty() {
        let suffix: u64 = end.parse().ok()?;
        return (size > 0 && suffix > 0).then(|| size.saturating_sub(suffix)..size);
    }
    let start: u64 = start.parse().ok()?;
    let end = if end.is_empty() {
        size
    } else {
        end.parse::<u64>().ok()?.saturating_add(1).min(size)
    };
    (start < end).then_some(start..end)
}

fn disposition(title: &str) -> String {
    let mut name: String = title
        .trim()
        .chars()
        .filter_map(|ch| match ch {
            ch if ch.is_control() => None,
            '/' | '\\' | ':' => Some('-'),
            _ => Some(ch),
        })
        .collect();
    if name.trim().is_empty() {
        name = "book".into();
    }
    name.push_str(".epub");
    let mut fallback = String::new();
    for ch in name.chars() {
        match ch {
            '"' => fallback.push_str("\\\""),
            ch if ch.is_ascii() => fallback.push(ch),
            _ => fallback.push('_'),
        }
    }
    format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{}",
        feed::encode(&name)
    )
}

pub fn cover_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "application/octet-stream",
    }
}
