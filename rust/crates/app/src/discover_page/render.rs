//! Drawing the Discover page.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::select::Select;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::discover::{Book, Origin};

use super::{Add, DiscoverPage};
use crate::cards::{initials, tint};
use crate::i18n::{plural, tr, tr_args};

const CARD_WIDTH: f32 = 188.;

impl Render for DiscoverPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .child(self.toolbar(cx))
            .when(self.slow, |page| {
                page.child(
                    div()
                        .px_4()
                        .pb_2()
                        .text_sm()
                        .text_color(theme.warning)
                        .child(tr("discover.loadingCatalog")),
                )
            })
            .child(
                div()
                    .id("discover-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_4()
                    .pb_4()
                    .child(self.body(cx)),
            )
    }
}

impl DiscoverPage {
    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        h_flex()
            .gap_2()
            .items_center()
            .p_4()
            .child(div().w(px(320.)).child(Input::new(&self.query)))
            .child(div().w(px(150.)).child(Select::new(&self.language)))
            .child(div().w(px(170.)).child(Select::new(&self.source)))
            .child(
                Button::new("discover-search")
                    .primary()
                    .label(if self.searching {
                        "…".into()
                    } else {
                        tr("common.search")
                    })
                    .disabled(self.searching)
                    .on_click(cx.listener(|this, _, window, cx| this.search(1, window, cx))),
            )
            .child(
                div()
                    .ml_2()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr("discover.publicDomain")),
            )
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let message = |text: SharedString, color: Hsla| {
            div()
                .py_8()
                .text_sm()
                .text_color(color)
                .child(text)
                .into_any_element()
        };
        if let Some(error) = &self.error {
            return message(error.clone().into(), theme.danger);
        }
        let Some(result) = &self.result else {
            return message(tr("common.loading"), theme.muted_foreground);
        };
        if result.books.is_empty() {
            return message(tr("discover.empty"), theme.muted_foreground);
        }
        let count = result.count.to_string();
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr_args(
                        "discover.total",
                        &[("count", &count), ("s", plural(result.count))],
                    ))
                    .child(tr_args(
                        "discover.page",
                        &[("page", &result.page.to_string())],
                    )),
            )
            .child(
                h_flex().flex_wrap().gap_4().items_start().children(
                    result
                        .books
                        .iter()
                        .enumerate()
                        .map(|(i, b)| self.card(i, b, cx)),
                ),
            )
            .child(self.pager(result.page, result.has_prev, result.has_next, cx))
            .into_any_element()
    }

    fn pager(&self, page: usize, prev: bool, next: bool, cx: &mut Context<Self>) -> Div {
        h_flex()
            .gap_2()
            .justify_center()
            .child(
                Button::new("discover-prev")
                    .small()
                    .label("‹")
                    .disabled(!prev || self.searching)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.search(page - 1, window, cx)),
                    ),
            )
            .child(
                Button::new("discover-next")
                    .small()
                    .label("›")
                    .disabled(!next || self.searching)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.search(page + 1, window, cx)),
                    ),
            )
    }

    fn card(&self, index: usize, book: &Book, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let state = self.adds.get(&(book.origin, book.id.clone())).copied();
        let label = match state {
            Some(Add::Adding) => tr("discover.adding"),
            Some(Add::Added) => tr("discover.status.added"),
            Some(Add::Duplicate) => tr("discover.status.duplicate"),
            Some(Add::Failed) => tr("discover.status.failed"),
            None if book.epub_urls.is_empty() => tr("discover.noEpub.short"),
            None => tr("discover.add"),
        };
        let locked = book.epub_urls.is_empty()
            || matches!(state, Some(Add::Adding | Add::Added | Add::Duplicate));
        let source = match book.origin {
            Origin::Gutenberg => tr("discover.source.gutenberg"),
            Origin::StandardEbooks => tr("discover.source.standardebooks"),
        };
        let meta = [source.to_string(), book.languages.join(", ")]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let (from, to) = tint(&book.title);
        let cover = match self.thumbs.get(&book.cover_url) {
            Some(image) => img(image.clone())
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(linear_gradient(
                    145.,
                    linear_color_stop(from, 0.),
                    linear_color_stop(to, 1.),
                ))
                .text_color(hsla(0., 0., 1., 0.85))
                .font_weight(FontWeight::BOLD)
                .text_2xl()
                .child(initials(&book.title))
                .into_any_element(),
        };
        let book = book.clone();
        v_flex()
            .w(px(CARD_WIDTH))
            .gap_2()
            .child(
                div()
                    .w(px(CARD_WIDTH))
                    .h(px(CARD_WIDTH * 1.5))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(theme.muted)
                    .child(cover),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .line_clamp(2)
                    .child(book.title.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .truncate()
                    .child(book.authors.join(", ")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(meta),
            )
            .child(
                Button::new(("discover-add", index))
                    .small()
                    .when(state.is_none(), |button| button.primary())
                    .label(label)
                    .disabled(locked)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.add(book.clone(), window, cx)),
                    ),
            )
    }
}
