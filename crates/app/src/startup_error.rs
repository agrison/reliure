//! Shown instead of the main window when the database or the settings cannot be opened.

use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

pub struct StartupError {
    pub path: SharedString,
    pub message: SharedString,
}

impl Render for StartupError {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .gap_3()
            .p_8()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Reliure"),
            )
            .child(div().text_color(theme.danger).child(self.message.clone()))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(self.path.clone()),
            )
    }
}
