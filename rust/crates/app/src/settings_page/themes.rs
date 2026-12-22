//! Settings › Appearance: one tile per theme with a miniature of its colours.

use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use super::SettingsPage;
use crate::i18n::tr;
use crate::themes::{self, Preview, ThemePreference};

const TILE_WIDTH: f32 = 170.;
const PICTURE_HEIGHT: f32 = 84.;

/// A tiny window: sidebar, two lines of text, a primary button and two status dots.
fn miniature(preview: Preview) -> Div {
    let muted = |width: f32| {
        div()
            .h(px(4.))
            .w(px(width))
            .rounded_full()
            .bg(preview.muted)
    };
    let dot = |color| div().size(px(8.)).rounded_full().bg(color);
    h_flex()
        .flex_1()
        .h_full()
        .child(
            v_flex()
                .w(px(30.))
                .h_full()
                .gap_1()
                .p_1p5()
                .bg(preview.sidebar)
                .child(
                    div()
                        .h(px(4.))
                        .w(px(16.))
                        .rounded_full()
                        .bg(preview.primary),
                )
                .child(muted(14.))
                .child(muted(18.)),
        )
        .child(
            v_flex()
                .flex_1()
                .h_full()
                .gap_1p5()
                .p_2()
                .bg(preview.background)
                .child(
                    div()
                        .h(px(5.))
                        .w(px(60.))
                        .rounded_full()
                        .bg(preview.foreground.opacity(0.75)),
                )
                .child(muted(80.))
                .child(
                    h_flex()
                        .gap_1()
                        .child(div().h(px(10.)).w(px(28.)).rounded_sm().bg(preview.primary))
                        .child(
                            div()
                                .h(px(10.))
                                .w(px(18.))
                                .rounded_sm()
                                .bg(preview.secondary.opacity(0.6)),
                        ),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .child(dot(preview.success))
                        .child(dot(preview.warning)),
                ),
        )
}

impl SettingsPage {
    fn theme_tile(
        &self,
        preference: ThemePreference,
        current: ThemePreference,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = preference == current;
        let picture = if preference == ThemePreference::System {
            // Half light, half dark.
            let half = |dark| {
                div()
                    .w_1_2()
                    .h_full()
                    .overflow_hidden()
                    .flex()
                    .child(miniature(themes::preview(preference, dark, cx)))
            };
            h_flex().size_full().child(half(false)).child(half(true))
        } else {
            h_flex()
                .size_full()
                .child(miniature(themes::preview(preference, false, cx)))
        };
        let theme = cx.theme().clone();
        let mut label = h_flex()
            .gap_1()
            .items_center()
            .text_sm()
            .child(tr(preference.i18n_key()));
        if selected {
            label = label
                .font_weight(FontWeight::SEMIBOLD)
                .child(Icon::new(IconName::Check).small().text_color(theme.primary));
        }
        let hover = theme.primary.opacity(0.6);
        v_flex()
            .id(("theme", preference as usize))
            .w(px(TILE_WIDTH))
            .gap_1p5()
            .cursor_pointer()
            .child(
                div()
                    .h(px(PICTURE_HEIGHT))
                    .w_full()
                    .rounded_md()
                    .overflow_hidden()
                    .border_2()
                    .border_color(if selected {
                        theme.primary
                    } else {
                        theme.border
                    })
                    .hover(move |style| style.border_color(hover))
                    .child(picture),
            )
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| this.set_theme(preference.code(), cx)))
    }

    pub(super) fn theme_picker(&self, current: ThemePreference, cx: &mut Context<Self>) -> Div {
        let mut row = h_flex().flex_wrap().gap_4();
        for preference in ThemePreference::ALL {
            row = row.child(self.theme_tile(preference, current, cx));
        }
        row
    }
}
