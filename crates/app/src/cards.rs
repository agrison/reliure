//! What a book card or row shows, computed once per library change so that `render` only
//! draws. Pure functions, tested without a window.

use std::path::{Path, PathBuf};

use gpui_kit::{Hsla, SharedString, hsla};
use reliure_core::models::Book;
use reliure_core::reading::ReadingState;
use reliure_core::snapshot::Library;

use crate::i18n::{tr, tr_args};

/// Smallest cell of the cover grid, and the space between cells.
pub const CELL_MIN_WIDTH: f32 = 148.;
pub const GAP: f32 = 18.;

/// One book, ready to draw in the grid or in the list.
pub struct CardView {
    pub id: i64,
    pub title: SharedString,
    pub authors: SharedString,
    /// The cover file; `None` draws the initials on a gradient.
    pub cover: Option<PathBuf>,
    pub initials: SharedString,
    pub tint: (Hsla, Hsla),
    /// "Cycle #2", or empty.
    pub series: SharedString,
    pub formats: SharedString,
    /// 0 when unrated.
    pub rating: i64,
    pub annotations: usize,
    /// 0..1; a complete book is full.
    pub progress: f32,
    pub complete: bool,
    /// "Lu" or "42 %", empty when not started.
    pub read_label: SharedString,
}

pub fn card_view(library: &Library, id: i64, config_dir: &Path) -> Option<CardView> {
    let book = library.book(id)?;
    let state = library.reading.get(&id);
    let progress = progress(state);
    let authors = book.author_names().join(", ");
    Some(CardView {
        id,
        title: book.title.clone().into(),
        authors: if authors.is_empty() {
            tr("common.none")
        } else {
            authors.into()
        },
        cover: (!book.cover_path.is_empty())
            .then(|| config_dir.join("covers").join(&book.cover_path)),
        initials: initials(&book.title).into(),
        tint: tint(&book.title),
        series: series_label(book).into(),
        formats: book
            .files
            .iter()
            .map(|f| f.format.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .into(),
        rating: state.map_or(0, |s| s.rating),
        annotations: library.annotation_counts.get(&id).copied().unwrap_or(0),
        progress,
        complete: state.is_some_and(|s| s.status == "complete"),
        read_label: read_label(state, progress),
    })
}

/// A finished book reads as full, whatever the last recorded percentage.
pub fn progress(state: Option<&ReadingState>) -> f32 {
    match state {
        None => 0.,
        Some(s) if s.status == "complete" => 1.,
        Some(s) => s.percent.clamp(0., 1.) as f32,
    }
}

fn read_label(state: Option<&ReadingState>, progress: f32) -> SharedString {
    if state.is_some_and(|s| s.status == "complete") {
        tr("book.read")
    } else if progress > 0. {
        SharedString::from(format!("{} %", (progress * 100.).round() as u32))
    } else {
        SharedString::default()
    }
}

/// The tooltip of the progress bar: "42 % · page 80 / 190" or "42 % lu".
#[allow(dead_code)] // used from fiche 12 (tooltips)
pub fn progress_title(state: &ReadingState) -> SharedString {
    let percent = (progress(Some(state)) * 100.).round() as i64;
    if state.pages > 0 {
        let page = ((progress(Some(state)) * state.pages as f32).round() as i64).max(1);
        tr_args(
            "book.progressPage",
            &[
                ("pct", &percent.to_string()),
                ("page", &page.to_string()),
                ("pages", &state.pages.to_string()),
            ],
        )
    } else {
        tr_args("book.progressRead", &[("pct", &percent.to_string())])
    }
}

fn series_label(book: &Book) -> String {
    match (&book.series, book.series_index) {
        (Some(series), Some(index)) if index != 0. => format!("{} #{index}", series.name),
        (Some(series), _) => series.name.clone(),
        _ => String::new(),
    }
}

/// The first letter of the first two words, in capitals.
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

/// A hue from the title, so a missing cover keeps the same color as in the Svelte version
/// (which hashes UTF-16 units).
pub fn cover_hue(title: &str) -> u32 {
    title
        .encode_utf16()
        .fold(0, |hue, unit| (hue * 31 + u32::from(unit)) % 360)
}

/// The two ends of the gradient of a missing cover.
pub fn tint(title: &str) -> (Hsla, Hsla) {
    let hue = cover_hue(title) as f32;
    let color = |hue: f32, lightness: f32| hsla((hue % 360.) / 360., 0.45, lightness, 1.);
    (color(hue, 0.42), color(hue + 40., 0.26))
}

/// How many cells of at least `min_width` fit in `available` pixels, never less than one.
pub fn columns_for(available: f32, min_width: f32) -> usize {
    (((available + GAP) / (min_width + GAP)).floor() as usize).max(1)
}

/// The width of a cell when `columns` of them share `available` pixels.
pub fn cell_width(available: f32, columns: usize) -> f32 {
    ((available - GAP * (columns as f32 - 1.)) / columns as f32).max(1.)
}

/// The books of grid row `row` (`columns` per row) as an index range, clipped to `len`.
pub fn row_range(row: usize, columns: usize, len: usize) -> std::ops::Range<usize> {
    let first = (row * columns).min(len);
    first..(first + columns).min(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hues_match_the_svelte_version() {
        // Computed with the Svelte function (`charCodeAt`) in Node.
        for (title, hue) in [
            ("Dune", 96),
            ("Éclat", 21),
            ("Livre n°1 Éclat", 184),
            ("", 0),
            ("😀 smile", 259),
            ("Le Seigneur des Anneaux", 133),
        ] {
            assert_eq!(cover_hue(title), hue, "{title}");
        }
    }

    #[test]
    fn initials_come_from_the_first_two_words() {
        assert_eq!(initials("Le Seigneur des Anneaux"), "LS");
        assert_eq!(initials("dune"), "D");
        assert_eq!(initials("  éclat   noir "), "ÉN");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn columns_fill_the_width() {
        assert_eq!(columns_for(100., CELL_MIN_WIDTH), 1);
        assert_eq!(columns_for(CELL_MIN_WIDTH, CELL_MIN_WIDTH), 1);
        assert_eq!(columns_for(2. * CELL_MIN_WIDTH + GAP, CELL_MIN_WIDTH), 2);
        assert_eq!(
            columns_for(2. * CELL_MIN_WIDTH + GAP - 1., CELL_MIN_WIDTH),
            1
        );
        assert_eq!(columns_for(0., CELL_MIN_WIDTH), 1);
        // The remaining space is shared: cells are never narrower than the minimum.
        for width in (300..2000).step_by(7) {
            let width = width as f32;
            let columns = columns_for(width, CELL_MIN_WIDTH);
            if columns > 1 {
                assert!(
                    cell_width(width, columns) >= CELL_MIN_WIDTH - 0.01,
                    "{width}"
                );
            }
        }
    }

    #[test]
    fn rows_are_clipped_to_the_books() {
        assert_eq!(row_range(0, 4, 10), 0..4);
        assert_eq!(row_range(2, 4, 10), 8..10);
        assert_eq!(row_range(3, 4, 10), 10..10);
    }

    #[test]
    fn a_finished_book_is_full() {
        let state = |status: &str, percent: f64| ReadingState {
            status: status.into(),
            percent,
            ..Default::default()
        };
        assert_eq!(progress(None), 0.);
        assert_eq!(progress(Some(&state("complete", 0.3))), 1.);
        assert_eq!(progress(Some(&state("reading", 0.42))), 0.42);
        assert_eq!(
            progress(Some(&state("reading", 7.))),
            1.,
            "out-of-range values are clamped"
        );
        assert_eq!(read_label(Some(&state("reading", 0.42)), 0.42), "42 %");
        assert_eq!(read_label(None, 0.), "");
    }

    #[test]
    fn the_series_label_shows_a_whole_or_fractional_index() {
        use reliure_core::models::Series;
        let book = |index: Option<f64>| Book {
            series: Some(Series {
                name: "Cycle".into(),
                ..Default::default()
            }),
            series_index: index,
            ..Default::default()
        };
        assert_eq!(series_label(&book(Some(2.))), "Cycle #2");
        assert_eq!(series_label(&book(Some(1.5))), "Cycle #1.5");
        assert_eq!(series_label(&book(None)), "Cycle");
        assert_eq!(series_label(&Book::default()), "");
    }
}
