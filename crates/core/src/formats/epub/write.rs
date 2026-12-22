//! Writes metadata back into an EPUB: the inside of `<metadata>` is replaced and nothing else
//! of the OPF changes. The text is cut, not parsed into objects, so unknown elements outside
//! `<metadata>` survive. The archive is rewritten to a temporary file next to the original,
//! then renamed: an error leaves the original untouched.

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::Archive;
use super::text;
use crate::formats::Metadata;

static METADATA_OPEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<([a-z0-9_]+:)?metadata\b[^>]*>").expect("valid regex"));
static METADATA_CLOSE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)</([a-z0-9_]+:)?metadata>").expect("valid regex"));
static UNIQUE_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\bunique-identifier\s*=\s*"([^"]*)""#).expect("valid regex")
});
static COVER_META: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<meta\b[^>]*\bname\s*=\s*"cover"[^>]*/?>"#).expect("valid regex")
});
static XML_ENCODING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)(<\?xml[^>]*\bencoding\s*=\s*")[^"]*(")"#).expect("valid regex")
});

/// Rewrites the metadata of the EPUB at `path` (in place, atomically). The cover reference
/// and the package's unique identifier are kept; other custom metadata is dropped.
pub fn write_metadata(path: &Path, metadata: &Metadata) -> Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut archive = Archive::open(path).with_context(|| format!("epub write: open {name}"))?;
    let opf_path = archive
        .opf_path()
        .ok_or_else(|| anyhow!("epub write: no OPF in {name}"))?;
    let opf_index = archive
        .find(&opf_path)
        .ok_or_else(|| anyhow!("epub write: no OPF in {name}"))?;
    let raw = archive
        .read_index(opf_index)
        .context("epub write: reading the OPF")?;
    let (mut source, transcoded) = text::decode(&raw);
    if transcoded {
        // The text is now UTF-8: the declaration must say so.
        source = XML_ENCODING.replace(&source, "${1}UTF-8${2}").into_owned();
    }
    let rewritten = rewrite_opf(&source, metadata)?;
    rewrite_zip(path, &mut archive, opf_index, rewritten.as_bytes())
}

/// The OPF with the inside of `<metadata>` replaced. The opening tag is kept as it is, so its
/// namespace declarations stay valid for what we write.
fn rewrite_opf(source: &str, m: &Metadata) -> Result<String> {
    let open = METADATA_OPEN
        .find(source)
        .ok_or_else(|| anyhow!("epub write: no <metadata> element"))?;
    let inner_start = open.end();
    let close = METADATA_CLOSE
        .find(&source[inner_start..])
        .ok_or_else(|| anyhow!("epub write: unterminated <metadata> element"))?;
    let inner_end = inner_start + close.start();
    let old_inner = &source[inner_start..inner_end];

    let mut out = String::from("\n");
    // Our ISBN first, so that it wins when read again even if the preserved unique
    // identifier below is an ISBN too.
    if !m.isbn.is_empty() {
        element(
            &mut out,
            &format!(
                r#"<dc:identifier opf:scheme="ISBN">{}</dc:identifier>"#,
                escape(&m.isbn)
            ),
        );
    }
    // The unique identifier stays as written: `package/@unique-identifier` must point at it.
    if let Some(id) = UNIQUE_ID.captures(source).map(|c| c[1].to_string())
        && let Some(found) = find_identifier(old_inner, &id)
    {
        element(&mut out, found);
    }

    element(
        &mut out,
        &format!("<dc:title>{}</dc:title>", escape(&m.title)),
    );
    for creator in &m.contributors {
        let role = if creator.role.is_empty() {
            "aut"
        } else {
            &creator.role
        };
        let mut attributes = format!(r#" opf:role="{}""#, escape(role));
        if !creator.sort_name.is_empty() {
            attributes.push_str(&format!(r#" opf:file-as="{}""#, escape(&creator.sort_name)));
        }
        element(
            &mut out,
            &format!(
                "<dc:creator{attributes}>{}</dc:creator>",
                escape(&creator.name)
            ),
        );
    }
    for (tag, value) in [
        ("language", &m.language),
        ("description", &m.description),
        ("date", &m.published),
    ] {
        if !value.is_empty() {
            element(&mut out, &format!("<dc:{tag}>{}</dc:{tag}>", escape(value)));
        }
    }
    for tag in m.tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        element(
            &mut out,
            &format!("<dc:subject>{}</dc:subject>", escape(tag)),
        );
    }
    if !m.series.is_empty() {
        meta(&mut out, "calibre:series", &m.series);
        if let Some(index) = m.series_index {
            meta(&mut out, "calibre:series_index", &format_number(index));
        }
    }
    if !m.title_sort.is_empty() {
        meta(&mut out, "calibre:title_sort", &m.title_sort);
    }
    // Keep the cover reference, so that the cover still resolves.
    if let Some(cover) = COVER_META.find(old_inner) {
        element(&mut out, cover.as_str());
    }
    out.push_str("  ");
    Ok(format!(
        "{}{}{}",
        &source[..inner_start],
        out,
        &source[inner_end..]
    ))
}

/// Copies the archive to a temporary file next to it, with the OPF replaced, then renames it
/// over the original. `mimetype` goes first and stored, as EPUB requires; every other entry
/// is copied as it is, without being decompressed.
fn rewrite_zip(path: &Path, archive: &mut Archive, opf_index: usize, new_opf: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir)
        .context("epub write: cannot create the temporary file")?;
    let mut zip = ZipWriter::new(temp.as_file_mut());
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mimetype = (0..archive.len()).find(|i| archive.name(*i) == "mimetype");
    if let Some(index) = mimetype {
        let bytes = archive.read_index(index)?;
        zip.start_file("mimetype", stored)?;
        zip.write_all(&bytes)?;
    }
    for index in 0..archive.len() {
        if Some(index) == mimetype {
            continue;
        }
        if index == opf_index {
            zip.start_file(archive.name(index).to_string(), deflated)?;
            zip.write_all(new_opf)?;
        } else {
            zip.raw_copy_file(archive.raw(index)?)?;
        }
    }
    zip.finish()?;

    // The temporary file is private; the book keeps the permissions it had.
    if let Ok(original) = fs::metadata(path) {
        fs::set_permissions(temp.path(), original.permissions()).ok();
    }
    if temp.persist(path).is_err() {
        bail!("epub write: cannot replace {}", path.display());
    }
    Ok(())
}

/// The `<dc:identifier>` of `inner` whose `id` is `id`, as written.
fn find_identifier<'a>(inner: &'a str, id: &str) -> Option<&'a str> {
    let pattern = format!(
        r#"(?is)<([a-z0-9_]+:)?identifier\b[^>]*\bid\s*=\s*"{}"[^>]*>.*?</([a-z0-9_]+:)?identifier>"#,
        regex::escape(id)
    );
    Regex::new(&pattern)
        .ok()?
        .find(inner)
        .map(|found| found.as_str())
}

fn element(out: &mut String, xml: &str) {
    out.push_str("    ");
    out.push_str(xml);
    out.push('\n');
}

fn meta(out: &mut String, name: &str, content: &str) {
    element(
        out,
        &format!(
            r#"<meta name="{}" content="{}"/>"#,
            escape(name),
            escape(content)
        ),
    );
}

/// XML-escapes text for an element or an attribute.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            '\'' => out.push_str("&#39;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
    out
}

/// "2" for 2.0, "1.5" for 1.5.
fn format_number(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}
