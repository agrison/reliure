//! Pure layout of the reading statistics (calendar, hours, durations), tested without a window.

use std::collections::HashMap;

use jiff::ToSpan as _;
use jiff::civil::Date;
use reliure_core::koreader_stats::ReadingStats;

use crate::i18n::tr;

pub const WEEKS: usize = 26;
/// Month names need at least this many columns between them.
const MIN_LABEL_GAP: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// `YYYY-MM-DD`.
    pub date: String,
    /// Reading seconds; `None` for a day that has not come yet.
    pub seconds: Option<i64>,
}

/// `WEEKS` columns of seven days (Monday on top), the last one being the current week.
pub fn heatmap(stats: &ReadingStats, today: Date, weeks: usize) -> Vec<Vec<Cell>> {
    let by_day: HashMap<&str, i64> = stats
        .by_day
        .iter()
        .map(|day| (day.date.as_str(), day.seconds))
        .collect();
    let monday = today - i64::from(today.weekday().to_monday_zero_offset()).days();
    let start = monday - (7 * (weeks as i64 - 1)).days();
    (0..weeks)
        .map(|week| {
            (0..7)
                .map(|offset| {
                    let date = start + (7 * week as i64 + offset).days();
                    let key = date.to_string();
                    Cell {
                        seconds: (date <= today)
                            .then(|| by_day.get(key.as_str()).copied().unwrap_or(0)),
                        date: key,
                    }
                })
                .collect()
        })
        .collect()
}

/// 0 for no reading, 1 to 4 by quarters of the busiest day.
pub fn level(seconds: i64, max: i64) -> u8 {
    if seconds <= 0 || max <= 0 {
        return 0;
    }
    let ratio = seconds as f64 / max as f64;
    match ratio {
        r if r < 0.25 => 1,
        r if r < 0.5 => 2,
        r if r < 0.75 => 3,
        _ => 4,
    }
}

/// `(column, month number)` where the month changes, at least three columns apart.
pub fn month_labels(columns: &[Vec<Cell>]) -> Vec<(usize, u32)> {
    let mut marks: Vec<(usize, u32)> = Vec::new();
    let mut previous = String::new();
    for (index, column) in columns.iter().enumerate() {
        let Some(first) = column.first() else {
            continue;
        };
        let month = first.date.get(..7).unwrap_or_default();
        if month != previous {
            if marks
                .last()
                .is_none_or(|(at, _)| index - at >= MIN_LABEL_GAP)
            {
                marks.push((index, first.date[5..7].parse().unwrap_or(1)));
            }
            previous = month.to_owned();
        }
    }
    marks
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HourRow {
    pub label: String,
    pub seconds: i64,
}

/// One row per hour with reading; a run of empty hours becomes one row ("00 h – 02 h").
pub fn collapse_hours(by_hour: &[i64]) -> Vec<HourRow> {
    let hour = |h: usize| format!("{h:02} h");
    let value = |h: usize| by_hour.get(h).copied().unwrap_or(0);
    let mut rows = Vec::new();
    let mut at = 0;
    while at < 24 {
        if value(at) > 0 {
            rows.push(HourRow {
                label: hour(at),
                seconds: value(at),
            });
            at += 1;
        } else {
            let mut end = at;
            while end < 24 && value(end) == 0 {
                end += 1;
            }
            let label = if end - 1 > at {
                format!("{} – {}", hour(at), hour(end - 1))
            } else {
                hour(at)
            };
            rows.push(HourRow { label, seconds: 0 });
            at = end;
        }
    }
    rows
}

/// "12 h 05", or "35 min" below an hour.
pub fn duration(seconds: i64) -> String {
    let (hours, minutes) = (seconds / 3600, (seconds % 3600 + 30) / 60);
    if hours > 0 {
        format!("{hours} h {minutes:02}")
    } else {
        format!("{minutes} min")
    }
}

/// "2026-12-21" → "21 décembre 2026" (the iso text when it is not a date).
pub fn long_date(iso: &str) -> String {
    match iso.parse::<Date>() {
        Ok(date) => format!(
            "{} {} {}",
            date.day(),
            tr(&format!("month.full.{}", date.month())).to_lowercase(),
            date.year()
        ),
        Err(_) => iso.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use reliure_core::koreader_stats::DayCount;

    fn stats(days: &[(&str, i64)]) -> ReadingStats {
        ReadingStats {
            by_day: days
                .iter()
                .map(|(date, seconds)| DayCount {
                    date: (*date).into(),
                    seconds: *seconds,
                })
                .collect(),
            ..ReadingStats::default()
        }
    }

    #[test]
    fn the_heatmap_ends_this_week_and_hides_the_future() {
        // 2026-12-23 is a Wednesday.
        let columns = heatmap(&stats(&[("2026-12-21", 600)]), date(2026, 12, 23), 26);
        assert_eq!(columns.len(), 26);
        assert!(columns.iter().all(|c| c.len() == 7));
        let last = columns.last().unwrap();
        assert_eq!(last[0].date, "2026-12-21"); // Monday on top
        assert_eq!(last[0].seconds, Some(600));
        assert_eq!(last[2].seconds, Some(0)); // today
        assert_eq!(last[3].seconds, None); // tomorrow
        assert_eq!(columns[0][0].date, "2026-06-29"); // 25 weeks before the Monday
    }

    #[test]
    fn levels_are_quarters_of_the_maximum() {
        let levels: Vec<u8> = [0, 1, 24, 25, 49, 50, 74, 75, 100]
            .iter()
            .map(|s| level(*s, 100))
            .collect();
        assert_eq!(levels, [0, 1, 1, 2, 2, 3, 3, 4, 4]);
        assert_eq!(level(5, 0), 0);
    }

    #[test]
    fn month_names_keep_three_columns_apart() {
        let columns = heatmap(&stats(&[]), date(2026, 12, 23), 26);
        let marks = month_labels(&columns);
        assert!(marks.windows(2).all(|w| w[1].0 - w[0].0 >= 3));
        assert_eq!(marks.first().map(|m| m.1), Some(6)); // June, from the first column
        assert_eq!(marks.last().map(|m| m.1), Some(12));
    }

    #[test]
    fn empty_hours_are_grouped() {
        let mut hours = vec![0; 24];
        hours[3] = 60;
        hours[22] = 30;
        let rows = collapse_hours(&hours);
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            ["00 h – 02 h", "03 h", "04 h – 21 h", "22 h", "23 h"]
        );
        assert_eq!(collapse_hours(&[]).len(), 1);
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(43_500), "12 h 05");
        assert_eq!(duration(2100), "35 min");
        assert_eq!(duration(0), "0 min");
    }
}
