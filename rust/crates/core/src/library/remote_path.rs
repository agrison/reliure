//! The KOReader path of a book, from the user's template.

use crate::models::Book;

const DEFAULT_TEMPLATE: &str = "{authors}/{series}/{series_index} {title}";

/// Expands `{title} {authors} {author} {series} {series_index} {tags} {language}`. Segments
/// that end up empty are dropped; if nothing is left, the title is the path.
pub fn render(template: &str, book: &Book) -> String {
    let template = if template.trim().is_empty() {
        DEFAULT_TEMPLATE
    } else {
        template
    };
    let authors = book.author_names();
    let values = [
        ("title", book.title.clone()),
        ("authors", authors.join(", ")),
        (
            "author",
            authors.first().copied().unwrap_or_default().to_string(),
        ),
        (
            "series",
            book.series
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_default(),
        ),
        ("series_index", format_series_index(book.series_index)),
        (
            "tags",
            book.tags
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        ("language", book.language.clone()),
    ];
    let mut text = template.to_string();
    for (name, value) in values {
        text = text.replace(&format!("{{{name}}}"), &value);
    }
    clean(&text, &book.title)
}

fn clean(text: &str, fallback: &str) -> String {
    let mut parts: Vec<String> = text
        .split('/')
        .map(sanitize_part)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        parts.push(sanitize_part(fallback));
    }
    parts.join("/")
}

fn sanitize_part(part: &str) -> String {
    let replaced: String = part
        .chars()
        .map(|c| match c {
            '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    replaced.trim_matches([' ', '.']).to_string()
}

/// `3` → `03`, `2.5` → `2.5`, nothing → empty.
fn format_series_index(index: Option<f64>) -> String {
    match index {
        None => String::new(),
        Some(v) if v == v.trunc() && v.abs() < 1e15 => format!("{:02}", v as i64),
        Some(v) => format!("{v:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string(),
    }
}
