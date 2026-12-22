//! What each column of the table shows, how a typed text goes back into a row, and where the
//! cursor goes on a key. All pure: the page only draws and forwards.

use reliure_core::catalog::{QuickRow, parse_series_index};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Col {
    Id,
    Title,
    TitleSort,
    Authors,
    Series,
    SeriesIndex,
    Tags,
    Language,
    Published,
    Isbn,
    RemotePath,
}

pub const COLS: [Col; 11] = [
    Col::Id,
    Col::Title,
    Col::TitleSort,
    Col::Authors,
    Col::Series,
    Col::SeriesIndex,
    Col::Tags,
    Col::Language,
    Col::Published,
    Col::Isbn,
    Col::RemotePath,
];

impl Col {
    pub fn width(self) -> f32 {
        match self {
            Col::Id => 64.,
            Col::Title => 280.,
            Col::TitleSort => 200.,
            Col::Authors => 240.,
            Col::Series => 180.,
            Col::SeriesIndex => 72.,
            Col::Tags => 200.,
            Col::Language => 72.,
            Col::Published => 112.,
            Col::Isbn => 140.,
            Col::RemotePath => 300.,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Col::Id => "quick.id",
            Col::Title => "quick.title",
            Col::TitleSort => "quick.titleSort",
            Col::Authors => "quick.authors",
            Col::Series => "quick.series",
            Col::SeriesIndex => "quick.seriesIndex.short",
            Col::Tags => "quick.tags",
            Col::Language => "quick.language",
            Col::Published => "quick.date",
            Col::Isbn => "quick.isbn",
            Col::RemotePath => "quick.koreaderPath",
        }
    }

    pub fn editable(self) -> bool {
        self != Col::Id
    }
}

/// Total width of a row, with the padding of each cell.
pub fn row_width() -> f32 {
    COLS.iter().map(|c| c.width()).sum()
}

pub fn text(row: &QuickRow, col: Col) -> String {
    match col {
        Col::Id => row.id.to_string(),
        Col::Title => row.title.clone(),
        Col::TitleSort => row.title_sort.clone(),
        Col::Authors => row.authors.clone(),
        Col::Series => row.series.clone(),
        Col::SeriesIndex => row.series_index.clone(),
        Col::Tags => row.tags.clone(),
        Col::Language => row.language.clone(),
        Col::Published => row.published.clone(),
        Col::Isbn => row.isbn.clone(),
        Col::RemotePath => row.remote_path_override.clone(),
    }
}

/// Puts a typed text in a row. The KOReader path is on when it is not empty.
pub fn set(row: &mut QuickRow, col: Col, text: &str) {
    let text = text.trim().to_string();
    match col {
        Col::Id => {}
        Col::Title => row.title = text,
        Col::TitleSort => row.title_sort = text,
        Col::Authors => row.authors = text,
        Col::Series => row.series = text,
        Col::SeriesIndex => row.series_index = text,
        Col::Tags => row.tags = text,
        Col::Language => row.language = text,
        Col::Published => row.published = text,
        Col::Isbn => row.isbn = text,
        Col::RemotePath => {
            row.remote_path_override_enabled = !text.is_empty();
            row.remote_path_override = text;
        }
    }
}

/// The key of the message for an invalid cell, checked before saving.
pub fn error(row: &QuickRow, col: Col) -> Option<&'static str> {
    match col {
        Col::Title if row.title.trim().is_empty() => Some("quick.error.requiredTitle"),
        Col::SeriesIndex
            if !row.series_index.trim().is_empty()
                && parse_series_index(&row.series_index).is_err() =>
        {
            Some("quick.error.invalidSeriesIndex")
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    Next,
    Previous,
}

/// Where the cursor goes from `(row, column)`: stays inside the table; Tab goes on to the next
/// row at the end of a line.
pub fn next_cell(at: (usize, usize), mv: Move, rows: usize, cols: usize) -> (usize, usize) {
    if rows == 0 || cols == 0 {
        return (0, 0);
    }
    let (row, col) = (at.0.min(rows - 1), at.1.min(cols - 1));
    match mv {
        Move::Up => (row.saturating_sub(1), col),
        Move::Down => ((row + 1).min(rows - 1), col),
        Move::Left => (row, col.saturating_sub(1)),
        Move::Right => (row, (col + 1).min(cols - 1)),
        Move::Next if col + 1 < cols => (row, col + 1),
        Move::Next => (
            (row + 1).min(rows - 1),
            if row + 1 < rows { 0 } else { col },
        ),
        Move::Previous if col > 0 => (row, col - 1),
        Move::Previous if row > 0 => (row - 1, cols - 1),
        Move::Previous => (row, col),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_stays_inside_the_table() {
        assert_eq!(next_cell((0, 0), Move::Up, 3, 4), (0, 0));
        assert_eq!(next_cell((2, 3), Move::Down, 3, 4), (2, 3));
        assert_eq!(next_cell((1, 0), Move::Left, 3, 4), (1, 0));
        assert_eq!(next_cell((1, 3), Move::Right, 3, 4), (1, 3));
        assert_eq!(next_cell((1, 1), Move::Down, 3, 4), (2, 1));
        assert_eq!(next_cell((5, 9), Move::Up, 3, 4), (1, 3));
        assert_eq!(next_cell((0, 0), Move::Down, 0, 4), (0, 0));
    }

    #[test]
    fn tab_wraps_to_the_next_and_previous_row() {
        assert_eq!(next_cell((0, 1), Move::Next, 3, 4), (0, 2));
        assert_eq!(next_cell((0, 3), Move::Next, 3, 4), (1, 0));
        assert_eq!(next_cell((2, 3), Move::Next, 3, 4), (2, 3));
        assert_eq!(next_cell((1, 0), Move::Previous, 3, 4), (0, 3));
        assert_eq!(next_cell((0, 0), Move::Previous, 3, 4), (0, 0));
    }

    #[test]
    fn typed_text_goes_back_into_the_row() {
        let mut row = QuickRow::default();
        set(&mut row, Col::Title, "  A title ");
        set(&mut row, Col::RemotePath, "Books/x");
        assert_eq!(
            (row.title.as_str(), row.remote_path_override_enabled),
            ("A title", true)
        );
        set(&mut row, Col::RemotePath, " ");
        assert!(!row.remote_path_override_enabled);
        assert_eq!(text(&row, Col::Title), "A title");
    }

    #[test]
    fn invalid_cells_are_reported() {
        let mut row = QuickRow {
            title: "x".into(),
            ..QuickRow::default()
        };
        assert_eq!(error(&row, Col::Title), None);
        row.series_index = "1,5".into();
        assert_eq!(error(&row, Col::SeriesIndex), None);
        row.series_index = "abc".into();
        assert_eq!(
            error(&row, Col::SeriesIndex),
            Some("quick.error.invalidSeriesIndex")
        );
        row.title = " ".into();
        assert_eq!(error(&row, Col::Title), Some("quick.error.requiredTitle"));
    }
}
