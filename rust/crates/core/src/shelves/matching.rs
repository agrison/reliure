use std::borrow::Cow;
use std::collections::HashMap;

use jiff::Timestamp;

use super::{Rule, SmartShelf};
use crate::models::Book;
use crate::snapshot::Library;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevicePresence {
    Present,
    Absent,
    Unknown,
}

impl DevicePresence {
    fn code(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
            Self::Unknown => "unknown",
        }
    }
}

type Device = HashMap<i64, DevicePresence>;

pub fn matches(
    rule: &Rule,
    book: &Book,
    library: &Library,
    device: Option<&Device>,
    now: Timestamp,
) -> bool {
    PreparedRule::new(rule, now).matches(book, library, device)
}

pub fn books_of(
    shelf: &SmartShelf,
    library: &Library,
    device: Option<&Device>,
    now: Timestamp,
) -> Vec<i64> {
    matching_books(shelf, library, device, now)
        .map(|book| book.id)
        .collect()
}

pub fn count(
    shelf: &SmartShelf,
    library: &Library,
    device: Option<&Device>,
    now: Timestamp,
) -> usize {
    matching_books(shelf, library, device, now).count()
}

fn matching_books<'a>(
    shelf: &SmartShelf,
    library: &'a Library,
    device: Option<&'a Device>,
    now: Timestamp,
) -> impl Iterator<Item = &'a Book> + 'a {
    let rules: Vec<_> = shelf
        .rules
        .iter()
        .map(|rule| PreparedRule::new(rule, now))
        .collect();
    let match_all = shelf.match_all;
    library.books.iter().filter(move |book| {
        let mut outcomes = rules.iter().map(|rule| rule.matches(book, library, device));
        if match_all {
            outcomes.all(|matched| matched)
        } else {
            rules.is_empty() || outcomes.any(|matched| matched)
        }
    })
}

#[derive(Clone, Copy)]
enum Operator {
    Is,
    IsNot,
    Contains,
    NotContains,
    Exists,
    NotExists,
    Unknown,
}

struct PreparedRule {
    field: String,
    op: Operator,
    value: String,
    cutoff: Option<Timestamp>,
}

impl PreparedRule {
    fn new(rule: &Rule, now: Timestamp) -> Self {
        let field = rule.field.trim().to_ascii_lowercase();
        let op = match rule.operator.trim().to_ascii_lowercase().as_str() {
            "" | "is" => Operator::Is,
            "is_not" => Operator::IsNot,
            "contains" => Operator::Contains,
            "not_contains" => Operator::NotContains,
            "exists" => Operator::Exists,
            "not_exists" => Operator::NotExists,
            _ => Operator::Unknown,
        };
        let value = lowercase(rule.value.trim()).into_owned();
        // The Go comparison subtracts calendar days in UTC, keeping the time of day.
        let cutoff = if field == "added_within_days" {
            value
                .parse::<i64>()
                .ok()
                .filter(|days| *days >= 0)
                .map(|days| {
                    let seconds = now.as_second().saturating_sub(days.saturating_mul(86_400));
                    Timestamp::new(seconds, now.subsec_nanosecond()).unwrap_or(Timestamp::MIN)
                })
        } else {
            None
        };
        Self {
            field,
            op,
            value,
            cutoff,
        }
    }

    fn matches(&self, book: &Book, library: &Library, device: Option<&Device>) -> bool {
        match self.field.as_str() {
            "title" => self.test([book.title.as_str()]),
            "author" => self.test(book.authors.iter().map(|a| a.author.name.as_str())),
            "series" => self.test(book.series.iter().map(|s| s.name.as_str())),
            "tag" => self.test(book.tags.iter().map(|t| t.name.as_str())),
            "language" => self.test([book.language.as_str()]),
            "format" => self.test(book.files.iter().map(|f| f.format.as_str())),
            "reading_status" => {
                let status = library
                    .reading
                    .get(&book.id)
                    .map(|state| state.status.as_str())
                    .filter(|status| !status.is_empty())
                    .unwrap_or("unread");
                self.test([status])
            }
            "on_device" => match device {
                Some(device) => self.test([device
                    .get(&book.id)
                    .copied()
                    .unwrap_or(DevicePresence::Unknown)
                    .code()]),
                None => self.value == "unknown",
            },
            "added_within_days" => self.cutoff.is_some_and(|cutoff| {
                book.added_at != Timestamp::UNIX_EPOCH && book.added_at >= cutoff
            }),
            _ => self.test([]),
        }
    }

    fn test<'a>(&self, values: impl IntoIterator<Item = &'a str>) -> bool {
        let mut values = values.into_iter().map(str::trim);
        match self.op {
            Operator::Is => values.any(|value| lowercase(value) == self.value),
            Operator::IsNot => values.all(|value| lowercase(value) != self.value),
            Operator::Contains => {
                !self.value.is_empty() && values.any(|value| lowercase(value).contains(&self.value))
            }
            Operator::NotContains => {
                self.value.is_empty() || values.all(|value| !lowercase(value).contains(&self.value))
            }
            Operator::Exists => values.any(|value| !value.is_empty()),
            Operator::NotExists => values.all(str::is_empty),
            Operator::Unknown => false,
        }
    }
}

fn lowercase(value: &str) -> Cow<'_, str> {
    if value.is_ascii() {
        if value.bytes().any(|byte| byte.is_ascii_uppercase()) {
            return Cow::Owned(value.to_ascii_lowercase());
        }
        return Cow::Borrowed(value);
    }
    // Go maps each Unicode character to a single lowercase character.
    Cow::Owned(
        value
            .chars()
            .map(|ch| ch.to_lowercase().next().unwrap_or(ch))
            .collect(),
    )
}
