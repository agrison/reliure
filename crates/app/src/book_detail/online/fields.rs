//! What the dialog does with the fields: which ones there are, how to read them from a book and
//! from an edition, and the small text helpers.

use reliure_core::metadata::Candidate;

use crate::book_detail::view::FormTexts;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Title,
    Authors,
    Series,
    SeriesIndex,
    Language,
    Published,
    Isbn,
    Tags,
    Description,
}

/// In the order of the dialog, with the translation key of the label.
pub const FIELDS: [(Key, &str); 9] = [
    (Key::Title, "metadata.field.title"),
    (Key::Authors, "metadata.field.authors"),
    (Key::Series, "metadata.field.series"),
    (Key::SeriesIndex, "quick.seriesIndex"),
    (Key::Language, "metadata.field.language"),
    (Key::Published, "metadata.field.published"),
    (Key::Isbn, "metadata.field.isbn"),
    (Key::Tags, "metadata.field.tags"),
    (Key::Description, "metadata.field.description"),
];

pub fn current_value(current: &FormTexts, key: Key) -> String {
    match key {
        Key::Title => current.title.clone(),
        Key::Authors => current.authors.clone(),
        Key::Series => current.series.clone(),
        Key::SeriesIndex => current.series_index.clone(),
        Key::Language => current.language.clone(),
        Key::Published => current.published.clone(),
        Key::Isbn => current.isbn.clone(),
        Key::Tags => current.tags.clone(),
        Key::Description => current.description.clone(),
    }
}

pub fn set_text(texts: &mut FormTexts, key: Key, value: String) {
    match key {
        Key::Title => texts.title = value,
        Key::Authors => texts.authors = value,
        Key::Series => texts.series = value,
        Key::SeriesIndex => texts.series_index = value,
        Key::Language => texts.language = value,
        Key::Published => texts.published = value,
        Key::Isbn => texts.isbn = value,
        Key::Tags => texts.tags = value,
        Key::Description => texts.description = value,
    }
}

pub fn candidate_value(candidate: &Candidate, key: Key) -> String {
    match key {
        Key::Title => candidate.title.clone(),
        Key::Authors => candidate.authors.join(" ; "),
        Key::Series => candidate.series.clone(),
        Key::SeriesIndex => candidate
            .series_index
            .map_or_else(String::new, |index| index.to_string()),
        Key::Language => candidate.language.clone(),
        Key::Published => candidate.published.clone(),
        Key::Isbn => candidate.isbn.clone(),
        Key::Tags => candidate.tags.join(", "),
        Key::Description => candidate.description.clone(),
    }
}

/// `Hobb, Robin ; Le Guin, Ursula` → `Robin Hobb ; Ursula Le Guin`. A name without a comma stays.
pub fn flip_names(authors: &str) -> String {
    authors
        .split(';')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| match name.split_once(',') {
            Some((last, first)) if !last.trim().is_empty() => {
                format!("{} {}", first.trim(), last.trim())
                    .trim()
                    .to_string()
            }
            _ => name.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ; ")
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the GPUI glob brings a `test` macro that would shadow `#[test]`.
    use super::{Candidate, Key, candidate_value, flip_names};

    #[test]
    fn names_are_flipped_but_only_those_with_a_comma() {
        assert_eq!(
            flip_names("Hobb, Robin ; Le Guin, Ursula K. ; Plato"),
            "Robin Hobb ; Ursula K. Le Guin ; Plato"
        );
        assert_eq!(flip_names(" ; "), "");
        assert_eq!(flip_names(", Orphan"), ", Orphan");
    }

    #[test]
    fn a_candidate_is_read_field_by_field() {
        let candidate = Candidate {
            authors: vec!["A".into(), "B".into()],
            tags: vec!["x".into(), "y".into()],
            series_index: Some(2.5),
            ..Candidate::default()
        };
        assert_eq!(candidate_value(&candidate, Key::Authors), "A ; B");
        assert_eq!(candidate_value(&candidate, Key::Tags), "x, y");
        assert_eq!(candidate_value(&candidate, Key::SeriesIndex), "2.5");
        assert_eq!(candidate_value(&candidate, Key::Series), "");
    }
}
