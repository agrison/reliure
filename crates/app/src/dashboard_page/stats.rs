//! The reading statistics of the dashboard (fiche 21b): tiles, calendar, weekday and hour
//! charts, most read books, and the books read per month.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::koreader_stats::{BookTime, ReadingStats};

use super::DashboardPage;
use super::layout::{self, Cell, WEEKS, duration, long_date};
use super::render::grouped;
use crate::i18n::tr;

const CELL: f32 = 13.;
const GAP: f32 = 3.;
/// Width of the weekday names column and its gap, before the first week.
const LEFT: f32 = 31.;
/// Accent mixes of the four levels of the calendar.
const LEVEL_OPACITY: [f32; 4] = [0.28, 0.52, 0.76, 1.0];

fn weekday(index: usize) -> SharedString {
    tr(&format!("weekday.short.{index}"))
}

fn title_with_author(book: &BookTime) -> String {
    if book.authors.is_empty() {
        book.title.clone()
    } else {
        format!("{} — {}", book.title, book.authors)
    }
}

impl DashboardPage {
    /// The "Reading" tab: totals, weekday and hour charts, most read books.
    pub(super) fn reading_tab(&self, cx: &mut Context<Self>) -> Option<Div> {
        let stats = self.stats.clone()?;
        let mut tiles = vec![
            self.tile(
                duration(stats.total_seconds),
                tr("dashboard.stats.totalTime"),
                cx,
            ),
            self.tile(
                grouped(stats.days_read as usize),
                tr("dashboard.stats.daysRead"),
                cx,
            ),
            self.tile(
                grouped(stats.total_pages as usize),
                tr("dashboard.stats.pagesRead"),
                cx,
            ),
            self.tile(
                grouped(stats.books as usize),
                tr("dashboard.stats.booksTracked"),
                cx,
            ),
        ];
        if stats.longest_day.seconds > 0 {
            tiles.push(self.tile(
                duration(stats.longest_day.seconds),
                format!(
                    "{} · {}",
                    tr("dashboard.stats.longestDay"),
                    long_date(&stats.longest_day.date)
                ),
                cx,
            ));
        }
        let weekdays: Vec<(SharedString, i64)> = (0..7)
            .map(|i| (weekday(i), stats.by_weekday.get(i).copied().unwrap_or(0)))
            .collect();
        let hours: Vec<(SharedString, i64)> = layout::collapse_hours(&stats.by_hour)
            .into_iter()
            .map(|row| (SharedString::from(row.label), row.seconds))
            .collect();
        Some(
            v_flex()
                .gap_4()
                .child(h_flex().flex_wrap().gap_3().children(tiles))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_3()
                        .items_start()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(px(300.))
                                .gap_3()
                                .child(self.seconds_card("dashboard.stats.byWeekday", weekdays, cx))
                                .child(self.calendar_card(&stats, cx)),
                        )
                        .child(self.seconds_card("dashboard.stats.byHour", hours, cx)),
                )
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_3()
                        .items_start()
                        .children(self.top_books_card(&stats, cx))
                        .children(self.timeline_card(&stats, cx)),
                ),
        )
    }

    fn seconds_card(&self, title: &str, rows: Vec<(SharedString, i64)>, cx: &App) -> Div {
        let theme = cx.theme();
        let max = rows.iter().map(|(_, s)| *s).max().unwrap_or(0).max(1);
        self.card(tr(title), false, cx)
            .children(rows.into_iter().map(|(label, seconds)| {
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(80.)).text_sm().child(label))
                    .child(
                        div()
                            .flex_1()
                            .h(px(9.))
                            .rounded_full()
                            .bg(theme.muted)
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(theme.primary)
                                    .w(relative(seconds as f32 / max as f32)),
                            ),
                    )
                    .child(
                        div()
                            .w(px(64.))
                            .text_sm()
                            .text_right()
                            .text_color(theme.muted_foreground)
                            .child(if seconds > 0 {
                                duration(seconds)
                            } else {
                                String::new()
                            }),
                    )
            }))
    }

    fn calendar_card(&self, stats: &ReadingStats, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let today = ::jiff::ZonedDateTime::now().date();
        let columns = layout::heatmap(stats, today, WEEKS);
        let max = stats.by_day.iter().map(|d| d.seconds).max().unwrap_or(0);
        let active = self
            .selected_day
            .clone()
            .or_else(|| stats.by_day.last().map(|d| d.date.clone()));
        let pitch = CELL + GAP;
        let labels = div().relative().h(px(14.)).w_full().children(
            layout::month_labels(&columns)
                .into_iter()
                .map(|(col, month)| {
                    div()
                        .absolute()
                        .left(px(LEFT + col as f32 * pitch))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(tr(&format!("month.{month}")))
                }),
        );
        let names = v_flex()
            .w(px(LEFT - GAP))
            .gap(px(GAP))
            .children((0..7).map(|i| {
                div()
                    .h(px(CELL))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(if i % 2 == 0 {
                        weekday(i)
                    } else {
                        SharedString::default()
                    })
            }));
        let grid = h_flex()
            .gap(px(GAP))
            .children(columns.iter().enumerate().map(|(c, column)| {
                v_flex()
                    .gap(px(GAP))
                    .children(column.iter().enumerate().map(|(r, cell): (usize, &Cell)| {
                        let color = match cell.seconds {
                            None => gpui_kit::transparent_black(),
                            Some(seconds) => match layout::level(seconds, max) {
                                0 => theme.muted,
                                l => theme.primary.opacity(LEVEL_OPACITY[l as usize - 1]),
                            },
                        };
                        let date = cell.date.clone();
                        let selected = active.as_deref() == Some(cell.date.as_str());
                        div()
                            .id(("heat", c * 7 + r))
                            .size(px(CELL))
                            .rounded(px(3.))
                            .bg(color)
                            .when(selected && cell.seconds.is_some(), |d| {
                                d.border_1().border_color(theme.foreground)
                            })
                            .when(cell.seconds.is_some(), |d| {
                                d.cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_day = Some(date.clone());
                                        cx.notify();
                                    }))
                            })
                    }))
            }));
        let detail = active.map(|day| {
            let books = stats.day_books.get(&day).cloned().unwrap_or_default();
            v_flex()
                .gap_1()
                .pt_2()
                .child(
                    h_flex()
                        .justify_between()
                        .child(div().text_sm().child(long_date(&day)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(duration(stats.seconds_on(&day))),
                        ),
                )
                .children(books.iter().map(|book| {
                    h_flex()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .child(title_with_author(book)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(duration(book.seconds)),
                        )
                }))
                .when(books.is_empty(), |d| {
                    d.child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(tr("dashboard.stats.dayEmpty")),
                    )
                })
        });
        self.card(tr("dashboard.stats.calendar"), false, cx)
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(labels)
                    .child(h_flex().gap(px(GAP)).child(names).child(grid)),
            )
            .children(detail)
    }

    fn top_books_card(&self, stats: &ReadingStats, cx: &App) -> Option<Div> {
        if stats.top_books.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let max = stats
            .top_books
            .iter()
            .map(|b| b.seconds)
            .max()
            .unwrap_or(1)
            .max(1);
        Some(
            self.card(tr("dashboard.stats.topBooks"), false, cx)
                .children(stats.top_books.iter().map(|book| {
                    let mut value = duration(book.seconds);
                    if !book.last_read.is_empty() {
                        value = format!("{value} · {}", long_date(&book.last_read));
                    }
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .w(px(130.))
                                .truncate()
                                .text_sm()
                                .child(title_with_author(book)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(9.))
                                .rounded_full()
                                .bg(theme.muted)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(theme.primary)
                                        .w(relative(book.seconds as f32 / max as f32)),
                                ),
                        )
                        .child(
                            div()
                                .w(px(200.))
                                .flex_none()
                                .whitespace_nowrap()
                                .text_sm()
                                .text_right()
                                .text_color(theme.muted_foreground)
                                .child(value),
                        )
                })),
        )
    }

    fn timeline_card(&self, stats: &ReadingStats, cx: &mut Context<Self>) -> Option<Div> {
        let mut years: Vec<String> = stats
            .month_books
            .keys()
            .filter_map(|k| k.get(..4).map(str::to_owned))
            .collect();
        years.sort();
        years.dedup();
        years.reverse();
        if years.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let now = ::jiff::ZonedDateTime::now().year().to_string();
        let active = self
            .year
            .clone()
            .filter(|y| years.contains(y))
            .unwrap_or_else(|| {
                if years.contains(&now) {
                    now
                } else {
                    years[0].clone()
                }
            });
        // (month number, books most read first, total seconds)
        let rows: Vec<(u32, Vec<BookTime>, i64)> = (1..=12)
            .filter_map(|month| {
                let mut books = stats
                    .month_books
                    .get(&format!("{active}-{month:02}"))?
                    .clone();
                if books.is_empty() {
                    return None;
                }
                books.sort_by_key(|book| std::cmp::Reverse(book.seconds));
                let total = books.iter().map(|b| b.seconds).sum();
                Some((month, books, total))
            })
            .collect();
        let year_max = rows.iter().map(|r| r.2).max().unwrap_or(1).max(1);
        let selector = h_flex()
            .gap_1()
            .children(years.iter().enumerate().map(|(i, year)| {
                let value = year.clone();
                Button::new(("year", i))
                    .small()
                    .ghost()
                    .selected(*year == active)
                    .label(year.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.year = Some(value.clone());
                        this.expanded_month = None;
                        cx.notify();
                    }))
            }));
        let mut card = self
            .card(tr("dashboard.stats.timeline"), false, cx)
            .child(selector);
        if rows.is_empty() {
            return Some(
                card.child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(tr("dashboard.stats.timelineEmpty")),
                ),
            );
        }
        for (month, books, total) in rows {
            let key = format!("{active}-{month}");
            let open = self.expanded_month.as_deref() == Some(key.as_str());
            let toggle = key.clone();
            let top = books.first().map_or(1, |b| b.seconds).max(1);
            card = card.child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .id(("month", month as usize))
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.expanded_month =
                                    if this.expanded_month.as_deref() == Some(toggle.as_str()) {
                                        None
                                    } else {
                                        Some(toggle.clone())
                                    };
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .w(px(12.))
                                    .text_color(theme.muted_foreground)
                                    .child(if open { "▾" } else { "▸" }),
                            )
                            .child(
                                div()
                                    .w(px(110.))
                                    .text_sm()
                                    .child(tr(&format!("month.full.{month}"))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(9.))
                                    .rounded_full()
                                    .bg(theme.muted)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(theme.primary)
                                            .w(relative(total as f32 / year_max as f32)),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(64.))
                                    .text_sm()
                                    .text_right()
                                    .text_color(theme.muted_foreground)
                                    .child(duration(total)),
                            ),
                    )
                    .when(open, |rows| {
                        rows.children(books.iter().map(|book| {
                            h_flex()
                                .gap_2()
                                .items_center()
                                .pl_6()
                                .child(
                                    div()
                                        .w(px(220.))
                                        .truncate()
                                        .text_sm()
                                        .child(book.title.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h(px(5.))
                                        .rounded_full()
                                        .bg(theme.muted)
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .bg(theme.primary.opacity(0.6))
                                                .w(relative(book.seconds as f32 / top as f32)),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(64.))
                                        .text_xs()
                                        .text_right()
                                        .text_color(theme.muted_foreground)
                                        .child(duration(book.seconds)),
                                )
                        }))
                    }),
            );
        }
        Some(card)
    }
}
