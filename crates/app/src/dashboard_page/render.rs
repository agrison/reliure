use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::dashboard::{Dashboard, NameCount};

use super::{DashboardPage, Tab, Target};
use crate::cards;
use crate::cover_cache::cover_element;
use crate::i18n::tr;
use crate::nav::ReadingStatus;

const TILE_MIN: f32 = 150.;
const CARD_MIN: f32 = 300.;
const BAR_HEIGHT: f32 = 9.;
const STATUS_BAR_HEIGHT: f32 = 14.;
const MONTH_COLUMN_HEIGHT: f32 = 120.;

/// 12345 → "12 345" (no-break space).
pub(super) fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

fn human_size(bytes: i64) -> String {
    let units = ["o", "Ko", "Mo", "Go", "To"];
    let (mut value, mut unit) = (bytes.max(0) as f64, 0);
    while value >= 1024. && unit < units.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", units[0])
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

fn language_label(code: &str) -> SharedString {
    let key = format!("language.{code}");
    let text = tr(&key);
    if text.as_ref() == key {
        code.to_uppercase().into()
    } else {
        text
    }
}

/// "2026-12" → "décembre 26".
fn month_label(month: &str) -> String {
    let mut parts = month.split('-');
    let (year, number) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let name = tr(&format!("month.{}", number.trim_start_matches('0')));
    format!("{name} {}", year.get(2..).unwrap_or(year))
}

impl DashboardPage {
    pub(super) fn tile(
        &self,
        number: impl Into<SharedString>,
        label: impl Into<SharedString>,
        cx: &App,
    ) -> Div {
        let theme = cx.theme();
        v_flex()
            .flex_1()
            .min_w(px(TILE_MIN))
            .p_4()
            .gap_1()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(number.into()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(label.into()),
            )
    }

    /// A card that grows along its row; `wide` takes the whole row.
    pub(super) fn card(&self, title: SharedString, wide: bool, cx: &App) -> Div {
        let theme = cx.theme();
        v_flex()
            .gap_3()
            .p_4()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .when(wide, |card| card.w_full())
            .when(!wide, |card| card.flex_1().min_w(px(CARD_MIN)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
    }

    /// One horizontal bar: label, track with a single tint, count.
    pub(super) fn bar(&self, label: SharedString, count: usize, max: usize, cx: &App) -> Div {
        let theme = cx.theme();
        let fraction = if max == 0 {
            0.
        } else {
            count as f32 / max as f32
        };
        h_flex()
            .gap_2()
            .items_center()
            .child(div().w(px(110.)).truncate().text_sm().child(label))
            .child(
                div()
                    .flex_1()
                    .h(px(BAR_HEIGHT))
                    .rounded_full()
                    .bg(theme.muted)
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(theme.primary)
                            .w(relative(fraction)),
                    ),
            )
            .child(
                div()
                    .w(px(48.))
                    .text_sm()
                    .text_right()
                    .text_color(theme.muted_foreground)
                    .child(grouped(count)),
            )
    }

    fn bars(&self, title: &str, rows: Vec<(SharedString, usize)>, cx: &App) -> Div {
        let max = rows.iter().map(|(_, count)| *count).max().unwrap_or(0);
        let mut card = self.card(tr(title), false, cx);
        if rows.is_empty() {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr("common.none")),
            );
        }
        card.children(
            rows.into_iter()
                .map(|(label, count)| self.bar(label, count, max, cx)),
        )
    }

    fn book_cover(&self, id: i64, index: usize, cx: &App) -> Option<AnyElement> {
        let card = cards::card_view(&self.library, id, &self.config_dir)?;
        let open = self.open.clone();
        let theme = cx.theme();
        Some(
            v_flex()
                .id(("dash-book", index))
                .w(px(84.))
                .gap_1()
                .cursor_pointer()
                .on_click(move |_, window, cx| open(Target::Book(id), window, cx))
                .child(
                    div()
                        .w(px(84.))
                        .h(px(124.))
                        .rounded(px(5.))
                        .overflow_hidden()
                        .bg(theme.muted)
                        .child(cover_element(
                            &self.covers,
                            card.cover.as_ref(),
                            card.tint,
                            card.initials,
                            false,
                        )),
                )
                .child(div().truncate().text_xs().child(card.title))
                .into_any_element(),
        )
    }

    fn cover_row(&self, ids: &[i64], salt: usize, cx: &App) -> Div {
        h_flex().flex_wrap().gap_3().children(
            ids.iter()
                .enumerate()
                .filter_map(|(i, id)| self.book_cover(*id, salt * 1000 + i, cx)),
        )
    }

    fn status_card(&self, data: &Dashboard, cx: &App) -> Div {
        let theme = cx.theme();
        let reading = data.reading;
        let amber = if theme.is_dark() {
            hsla(0.11, 0.7, 0.62, 1.)
        } else {
            hsla(0.1, 0.75, 0.46, 1.)
        };
        let parts = [
            (
                reading.complete,
                theme.success,
                Some(ReadingStatus::Complete),
                "nav.complete",
            ),
            (
                reading.reading,
                theme.primary,
                Some(ReadingStatus::Reading),
                "nav.reading",
            ),
            (
                reading.abandoned,
                amber,
                Some(ReadingStatus::Abandoned),
                "nav.abandoned",
            ),
            (
                reading.unread,
                theme.muted_foreground.opacity(0.16),
                None,
                "dashboard.reading.unread",
            ),
        ];
        let mut card = self.card(tr("dashboard.reading.title"), true, cx);
        if data.books == 0 {
            return card.child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr("dashboard.noBook")),
            );
        }
        let total = data.books as f32;
        card = card.child(
            h_flex()
                .h(px(STATUS_BAR_HEIGHT))
                .w_full()
                .rounded_full()
                .overflow_hidden()
                .children(parts.iter().filter(|(count, ..)| *count > 0).map(
                    |(count, color, ..)| {
                        div().h_full().w(relative(*count as f32 / total)).bg(*color)
                    },
                )),
        );
        card.child(
            h_flex()
                .flex_wrap()
                .gap_4()
                .children(
                    parts
                        .into_iter()
                        .enumerate()
                        .map(|(i, (count, color, status, key))| {
                            let open = self.open.clone();
                            h_flex()
                                .id(("legend", i))
                                .gap_2()
                                .items_center()
                                .when_some(status, |item, status| {
                                    item.cursor_pointer().on_click(move |_, window, cx| {
                                        open(Target::Status(status), window, cx)
                                    })
                                })
                                .child(div().size(px(10.)).rounded_full().bg(color))
                                .child(div().text_sm().child(tr(key)))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(grouped(count)),
                                )
                        }),
                ),
        )
    }

    fn ratings_card(&self, data: &Dashboard, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let max = data
            .ratings
            .iter()
            .map(|g| g.books.len())
            .max()
            .unwrap_or(0);
        let mut card = self.card(tr("dashboard.ratings.title"), true, cx);
        for group in &data.ratings {
            let rating = group.rating;
            let count = group.books.len();
            let open = self.expanded_rating == Some(rating);
            let fraction = if max == 0 {
                0.
            } else {
                count as f32 / max as f32
            };
            card = card.child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .id(("rating", rating as usize))
                            .gap_2()
                            .items_center()
                            .when(count > 0, |row| {
                                row.cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.expanded_rating =
                                            if this.expanded_rating == Some(rating) {
                                                None
                                            } else {
                                                Some(rating)
                                            };
                                        cx.notify();
                                    }))
                            })
                            .child(
                                h_flex()
                                    .w(px(90.))
                                    .child(
                                        div()
                                            .text_color(theme.warning)
                                            .child("★".repeat(rating as usize)),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground.opacity(0.4))
                                            .child("★".repeat(5 - rating as usize)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(BAR_HEIGHT))
                                    .rounded_full()
                                    .bg(theme.muted)
                                    .child(
                                        div()
                                            .h_full()
                                            .rounded_full()
                                            .bg(theme.warning)
                                            .w(relative(fraction)),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(48.))
                                    .text_sm()
                                    .text_right()
                                    .text_color(theme.muted_foreground)
                                    .child(grouped(count)),
                            )
                            .child(div().w(px(12.)).text_color(theme.muted_foreground).child(
                                if count == 0 {
                                    ""
                                } else if open {
                                    "▾"
                                } else {
                                    "▸"
                                },
                            )),
                    )
                    .when(open && count > 0, |rows| {
                        rows.child(self.cover_row(&group.books, rating as usize, cx))
                    }),
            );
        }
        card
    }

    fn months_card(&self, data: &Dashboard, cx: &App) -> Div {
        let theme = cx.theme();
        let max = data
            .added_by_month
            .iter()
            .map(|m| m.count)
            .max()
            .unwrap_or(0)
            .max(1);
        self.card(tr("dashboard.addedByMonth"), true, cx).child(
            h_flex()
                .gap_1()
                .items_end()
                .children(data.added_by_month.iter().map(|month: &NameCount| {
                    let fraction = month.count as f32 / max as f32;
                    v_flex()
                        .flex_1()
                        .gap_1()
                        .items_center()
                        .child(
                            v_flex()
                                .h(px(MONTH_COLUMN_HEIGHT))
                                .w_full()
                                .justify_end()
                                .rounded(px(4.))
                                .bg(theme.muted.opacity(0.5))
                                .child(
                                    div()
                                        .w_full()
                                        .rounded(px(4.))
                                        .bg(theme.primary)
                                        .h(relative(fraction)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(month_label(&month.name)),
                        )
                })),
        )
    }

    fn content_card(&self, data: &Dashboard, cx: &App) -> Option<Div> {
        let content = data.content?;
        let theme = cx.theme();
        let line = |key: &str, value: String| {
            h_flex()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(tr(key)),
                )
        };
        let total = data.books.max(1) as f32;
        let part =
            |count: usize, color: Hsla| div().h_full().w(relative(count as f32 / total)).bg(color);
        Some(
            self.card(tr("dashboard.content.title"), true, cx)
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_4()
                        .child(line(
                            "dashboard.content.indexed",
                            grouped(content.indexed_books),
                        ))
                        .child(line(
                            "dashboard.content.pending",
                            grouped(content.pending_books),
                        ))
                        .child(line(
                            "dashboard.content.empty",
                            grouped(content.empty_books),
                        ))
                        .child(line(
                            "dashboard.content.failed",
                            grouped(content.failed_books),
                        ))
                        .child(line(
                            "dashboard.content.chars",
                            grouped(content.indexed_chars.max(0) as usize),
                        )),
                )
                .when(data.books > 0, |card| {
                    card.child(
                        h_flex()
                            .h(px(BAR_HEIGHT))
                            .w_full()
                            .rounded_full()
                            .overflow_hidden()
                            .bg(theme.muted)
                            .child(part(content.indexed_books, theme.success))
                            .child(part(content.empty_books, theme.muted_foreground))
                            .child(part(content.failed_books, theme.danger)),
                    )
                }),
        )
    }
}

impl Render for DashboardPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(data) = self.data.clone() else {
            return div().size_full().into_any_element();
        };
        let theme = cx.theme().clone();
        let mut tiles = vec![
            self.tile(grouped(data.books), tr("dashboard.books"), cx),
            self.tile(
                human_size(data.total_size),
                format!(
                    "{} {}",
                    grouped(data.files),
                    tr(if data.files == 1 {
                        "common.file"
                    } else {
                        "common.files"
                    })
                ),
                cx,
            ),
            self.tile(grouped(data.authors), tr("dashboard.authors"), cx),
            self.tile(grouped(data.series), tr("dashboard.series"), cx),
            self.tile(grouped(data.tags), tr("dashboard.tags"), cx),
        ];
        if data.on_device > 0 {
            tiles.push(self.tile(grouped(data.on_device), tr("dashboard.onReader"), cx));
        }
        if data.annotations > 0 {
            tiles.push(self.tile(grouped(data.annotations), tr("dashboard.annotations"), cx));
        }
        if let Some(content) = data.content {
            tiles.push(self.tile(
                grouped(content.indexed_books),
                tr("dashboard.indexedBooks"),
                cx,
            ));
        }
        let named = |list: &[NameCount]| -> Vec<(SharedString, usize)> {
            list.iter()
                .map(|entry| (SharedString::from(entry.name.clone()), entry.count))
                .collect()
        };
        let mut languages: Vec<(SharedString, usize)> = data
            .languages
            .iter()
            .map(|entry| (language_label(&entry.name), entry.count))
            .collect();
        if data.other_languages > 0 {
            languages.push((tr("language.other"), data.other_languages));
        }
        let formats: Vec<(SharedString, usize)> = data
            .formats
            .iter()
            .map(|entry| (SharedString::from(entry.name.to_uppercase()), entry.count))
            .collect();
        let has_ratings = data.ratings.iter().any(|g| !g.books.is_empty());
        let ratings = has_ratings.then(|| self.ratings_card(&data, cx));
        let content = self.content_card(&data, cx);
        let status = self.status_card(&data, cx);
        let months = (data.added_by_month.len() > 1).then(|| self.months_card(&data, cx));
        let recent = (!data.recent.is_empty()).then(|| {
            v_flex()
                .gap_3()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr("dashboard.recent")),
                )
                .child(self.cover_row(&data.recent, 99, cx))
        });
        let overview = v_flex()
            .gap_4()
            .child(h_flex().flex_wrap().gap_3().children(tiles))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_3()
                    .items_start()
                    .child(status)
                    .children(ratings),
            )
            .children(recent);
        let collection = h_flex()
            .flex_wrap()
            .gap_3()
            .items_start()
            .children(content)
            .child(self.bars("dashboard.formats", formats, cx))
            .child(self.bars("dashboard.languages", languages, cx))
            .child(self.bars("dashboard.topAuthors", named(&data.top_authors), cx))
            .children(
                (!data.top_tags.is_empty())
                    .then(|| self.bars("dashboard.topTags", named(&data.top_tags), cx)),
            )
            .children(months);
        let has_stats = self.stats.is_some();
        // The statistics tabs disappear with the statistics: fall back to the first one.
        let tab = match self.tab {
            Tab::Reading if !has_stats => Tab::Overview,
            tab => tab,
        };
        let body = match tab {
            Tab::Overview => overview.into_any_element(),
            Tab::Collection => collection.into_any_element(),
            Tab::Reading => self
                .reading_tab(cx)
                .map_or_else(|| div().into_any_element(), IntoElement::into_any_element),
        };
        v_flex()
            .size_full()
            .child(self.tabs(tab, has_stats, cx))
            .child(
                div()
                    .id("dashboard")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(v_flex().p_5().text_color(theme.foreground).child(body)),
            )
            .into_any_element()
    }
}

impl DashboardPage {
    fn tabs(&self, current: Tab, has_stats: bool, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let mut tabs = vec![
            (Tab::Overview, "dashboard.tab.overview"),
            (Tab::Collection, "dashboard.tab.collection"),
        ];
        if has_stats {
            tabs.push((Tab::Reading, "dashboard.tab.reading"));
        }
        h_flex()
            .flex_none()
            .h(px(48.))
            .px_4()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .children(tabs.into_iter().map(|(tab, key)| {
                Button::new(("dashboard-tab", tab as usize))
                    .ghost()
                    .small()
                    .label(tr(key))
                    .selected(current == tab)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = tab;
                        cx.notify();
                    }))
            }))
    }
}
