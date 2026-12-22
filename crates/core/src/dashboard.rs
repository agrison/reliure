//! The numbers of the dashboard, computed from the `Library` snapshot: a pure function, no SQL
//! (only the state of the full-text index comes from outside).

use std::collections::HashMap;

use jiff::Timestamp;

use crate::content::Stats as ContentStats;
use crate::snapshot::{Group, Library};

pub const TOP: usize = 8;
pub const LANGUAGES: usize = 7;
pub const MONTHS: usize = 12;
pub const RECENT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameCount {
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReadingBreakdown {
    pub complete: usize,
    pub reading: usize,
    pub abandoned: usize,
    /// Everything that is not tracked.
    pub unread: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatingGroup {
    /// 5 down to 1, all five always present.
    pub rating: i64,
    pub books: Vec<i64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContentSummary {
    pub indexed_books: usize,
    pub empty_books: usize,
    pub failed_books: usize,
    pub pending_books: usize,
    pub indexed_chars: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dashboard {
    pub books: usize,
    pub authors: usize,
    pub series: usize,
    pub tags: usize,
    pub files: usize,
    pub total_size: i64,
    pub on_device: usize,
    pub annotations: usize,
    pub reading: ReadingBreakdown,
    pub ratings: Vec<RatingGroup>,
    pub formats: Vec<NameCount>,
    /// Language codes, most common first, at most [`LANGUAGES`].
    pub languages: Vec<NameCount>,
    /// Books of the languages beyond [`LANGUAGES`].
    pub other_languages: usize,
    pub top_authors: Vec<NameCount>,
    pub top_tags: Vec<NameCount>,
    /// The last [`MONTHS`] months up to now, empty months included: `("2026-12", 3)`.
    pub added_by_month: Vec<NameCount>,
    /// Most recently added first.
    pub recent: Vec<i64>,
    /// `None` when the content search is off.
    pub content: Option<ContentSummary>,
}

pub fn dashboard(
    library: &Library,
    on_device: usize,
    content: Option<ContentStats>,
    now: Timestamp,
) -> Dashboard {
    let books = library.books.len();
    let mut formats: HashMap<String, usize> = HashMap::new();
    let mut languages: HashMap<String, usize> = HashMap::new();
    let mut months: HashMap<String, usize> = HashMap::new();
    let (mut files, mut total_size) = (0, 0);
    for book in &library.books {
        files += book.files.len();
        for file in &book.files {
            total_size += file.size;
            if !file.format.is_empty() {
                *formats.entry(file.format.clone()).or_default() += 1;
            }
        }
        if !book.language.is_empty() {
            *languages.entry(book.language.clone()).or_default() += 1;
        }
        if book.added_at != Timestamp::default() {
            *months.entry(month_of(book.added_at)).or_default() += 1;
        }
    }
    let status = library.status_counts();
    let count = |name: &str| status.get(name).copied().unwrap_or(0);
    let mut reading = ReadingBreakdown {
        complete: count("complete"),
        reading: count("reading"),
        abandoned: count("abandoned"),
        unread: 0,
    };
    reading.unread = books.saturating_sub(reading.complete + reading.reading + reading.abandoned);
    let (languages, other_languages) = fold_others(by_count(languages), LANGUAGES);
    Dashboard {
        books,
        authors: named(&library.authors).count(),
        series: named(&library.series).count(),
        tags: named(&library.tags).count(),
        files,
        total_size,
        on_device,
        annotations: library.annotation_counts.values().sum(),
        reading,
        ratings: ratings(library),
        formats: by_count(formats),
        languages,
        other_languages,
        top_authors: top(&library.authors, TOP),
        top_tags: top(&library.tags, TOP),
        added_by_month: last_months(&months, now, MONTHS),
        recent: library.all(crate::snapshot::SortBy::Added)[..books.min(RECENT)].to_vec(),
        content: content.map(|stats| {
            let covered = stats.indexed_books + stats.empty_books + stats.failed_books;
            ContentSummary {
                indexed_books: stats.indexed_books,
                empty_books: stats.empty_books,
                failed_books: stats.failed_books,
                pending_books: books.saturating_sub(covered),
                indexed_chars: stats.indexed_chars,
            }
        }),
    }
}

/// The groups that really are one (not the "without" group of id 0).
fn named(groups: &[Group]) -> impl Iterator<Item = &Group> {
    groups.iter().filter(|group| group.id != 0)
}

/// Biggest first, then by name (ignoring case and accents).
fn top(groups: &[Group], limit: usize) -> Vec<NameCount> {
    let mut sorted: Vec<&Group> = named(groups).collect();
    sorted.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    sorted
        .into_iter()
        .take(limit)
        .map(|group| NameCount {
            name: group.name.clone(),
            count: group.count,
        })
        .collect()
}

fn by_count(counts: HashMap<String, usize>) -> Vec<NameCount> {
    let mut list: Vec<NameCount> = counts
        .into_iter()
        .map(|(name, count)| NameCount { name, count })
        .collect();
    list.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    list
}

/// Keeps `limit` entries; the books of the others are summed so a chart never grows a long tail.
fn fold_others(mut list: Vec<NameCount>, limit: usize) -> (Vec<NameCount>, usize) {
    if list.len() <= limit {
        return (list, 0);
    }
    let rest = list.split_off(limit).iter().map(|entry| entry.count).sum();
    (list, rest)
}

fn month_of(time: Timestamp) -> String {
    time.to_string().chars().take(7).collect()
}

fn last_months(months: &HashMap<String, usize>, now: Timestamp, count: usize) -> Vec<NameCount> {
    let current: Vec<i32> = month_of(now)
        .split('-')
        .filter_map(|part| part.parse().ok())
        .collect();
    let (year, month) = match current[..] {
        [year, month] => (year, month),
        _ => return Vec::new(),
    };
    let last = year * 12 + month - 1;
    (0..count as i32)
        .rev()
        .map(|back| {
            let index = last - back;
            let name = format!(
                "{:04}-{:02}",
                index.div_euclid(12),
                index.rem_euclid(12) + 1
            );
            let count = months.get(&name).copied().unwrap_or(0);
            NameCount { name, count }
        })
        .collect()
}

/// 5 stars down to 1, all rows always there; inside a row, the order of `Library::rated`.
fn ratings(library: &Library) -> Vec<RatingGroup> {
    let mut rows: Vec<RatingGroup> = (1..=5)
        .rev()
        .map(|rating| RatingGroup {
            rating,
            books: Vec::new(),
        })
        .collect();
    for id in library.rated() {
        let rating = library.reading.get(&id).map_or(0, |state| state.rating);
        if (1..=5).contains(&rating) {
            rows[(5 - rating) as usize].books.push(id);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(pairs: &[(&str, usize)]) -> HashMap<String, usize> {
        pairs.iter().map(|(n, c)| ((*n).to_owned(), *c)).collect()
    }

    #[test]
    fn the_last_months_include_the_empty_ones_and_cross_the_year() {
        let now: Timestamp = "2026-02-10T12:00:00Z".parse().unwrap();
        let months = counts(&[("2025-12", 2), ("2026-02", 5), ("2024-01", 9)]);
        let found = last_months(&months, now, 4);
        let names: Vec<&str> = found.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["2025-11", "2025-12", "2026-01", "2026-02"]);
        let values: Vec<usize> = found.iter().map(|m| m.count).collect();
        assert_eq!(values, [0, 2, 0, 5]);
        assert_eq!(last_months(&months, now, MONTHS).len(), 12);
    }

    #[test]
    fn languages_are_folded_into_others() {
        let list = by_count(counts(&[
            ("fr", 9),
            ("en", 9),
            ("de", 3),
            ("es", 2),
            ("it", 1),
        ]));
        assert_eq!(list[0].name, "en"); // equal counts: by name
        let (kept, rest) = fold_others(list.clone(), 3);
        assert_eq!((kept.len(), rest), (3, 3));
        let (all, none) = fold_others(list, 7);
        assert_eq!((all.len(), none), (5, 0));
    }
}
