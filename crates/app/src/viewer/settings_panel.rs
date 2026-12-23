//! The "Aa" panel of the viewer: font, size, spacing, column width, indent, two pages and page
//! colours. Every change is saved in the `setting` table and applies to every viewer window.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::settings::{
    PAGE_THEMES, VIEWER_COLUMN_WIDTH, VIEWER_FONT_SIZE, VIEWER_LINE_HEIGHT,
    VIEWER_PARAGRAPH_SPACING, ViewerSettings,
};

use super::ViewerWindow;
use super::page::PageColors;
use crate::app_state::update_settings;
use crate::i18n::tr;

/// Width of the panel.
pub const WIDTH: f32 = 280.;

/// Families offered when installed, in this order: book faces first, then sans-serif ones.
const CANDIDATES: [&str; 15] = [
    "Literata",
    "Bookerly",
    "Charter",
    "Iowan Old Style",
    "Georgia",
    "Palatino",
    "Baskerville",
    "Times New Roman",
    "Merriweather",
    "Atkinson Hyperlegible",
    "Avenir Next",
    "Helvetica Neue",
    "Verdana",
    "Open Sans",
    "Noto Serif",
];

/// The reading fonts installed on this computer.
pub fn reading_fonts(cx: &App) -> Vec<SharedString> {
    let installed: std::collections::HashSet<String> =
        cx.text_system().all_font_names().into_iter().collect();
    CANDIDATES
        .iter()
        .filter(|name| installed.contains(**name))
        .map(|name| SharedString::from(*name))
        .collect()
}

/// One step bigger or smaller (`Cmd +` / `Cmd -`).
pub fn step_font(direction: f64, cx: &mut App) {
    update_settings(cx, |s| {
        s.viewer.font_size = stepped(s.viewer.font_size, direction, VIEWER_FONT_SIZE)
    });
}

/// `value` moved by one step, kept within the bounds and rounded to the step.
fn stepped(value: f64, direction: f64, (low, high, step): (f64, f64, f64)) -> f64 {
    let next = ((value / step).round() + direction) * step;
    (next.clamp(low, high) * 100.).round() / 100.
}

/// What a field of the settings is: its bounds, how it reads and how it is written.
struct Field {
    label: &'static str,
    bounds: (f64, f64, f64),
    get: fn(&ViewerSettings) -> f64,
    set: fn(&mut ViewerSettings, f64),
    show: fn(f64) -> String,
}

const FIELDS: [Field; 4] = [
    Field {
        label: "viewer.fontSize",
        bounds: VIEWER_FONT_SIZE,
        get: |v| v.font_size,
        set: |v, x| v.font_size = x,
        show: |x| format!("{x:.0}"),
    },
    Field {
        label: "viewer.lineHeight",
        bounds: VIEWER_LINE_HEIGHT,
        get: |v| v.line_height,
        set: |v, x| v.line_height = x,
        show: |x| format!("{x:.2}"),
    },
    Field {
        label: "viewer.paragraphSpacing",
        bounds: VIEWER_PARAGRAPH_SPACING,
        get: |v| v.paragraph_spacing,
        set: |v, x| v.paragraph_spacing = x,
        show: |x| format!("{x:.1}"),
    },
    Field {
        label: "viewer.columnWidth",
        bounds: VIEWER_COLUMN_WIDTH,
        get: |v| v.column_width,
        set: |v, x| v.column_width = x,
        show: |x| format!("{x:.0} px"),
    },
];

impl ViewerWindow {
    pub(super) fn settings_panel(
        &self,
        settings: &ViewerSettings,
        colors: &PageColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let heading = |key: &'static str| {
            div()
                .pt_3()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(tr(key))
        };
        let font_row = |index: usize, family: SharedString, label: SharedString| {
            let active = settings.font == family.as_ref();
            let chosen = family.to_string();
            div()
                .id(("font", index))
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_selected(active)
                .px_2()
                .py_1()
                .rounded(px(6.))
                .cursor_pointer()
                .when(!family.is_empty(), |d| d.font_family(family.clone()))
                .when(active, |d| {
                    d.bg(theme.accent).text_color(theme.accent_foreground)
                })
                .hover(|d| d.bg(theme.accent))
                .child(label)
                .on_click(move |_, _, cx| {
                    let chosen = chosen.clone();
                    update_settings(cx, |s| s.viewer.font = chosen);
                })
        };
        let mut fonts = vec![font_row(0, SharedString::default(), tr("viewer.themeFont"))];
        for (index, family) in self.fonts.iter().enumerate() {
            fonts.push(font_row(index + 1, family.clone(), family.clone()));
        }
        let steppers = FIELDS.iter().enumerate().map(|(index, field)| {
            let value = (field.get)(settings);
            let (low, high, _) = field.bounds;
            let button = |id: &'static str, label: &'static str, direction: f64| {
                let (bounds, set, get) = (field.bounds, field.set, field.get);
                Button::new((id, index))
                    .ghost()
                    .small()
                    .label(label)
                    .accessibility_label(format!("{} {label}", tr(field.label)))
                    .disabled(if direction < 0. {
                        value <= low
                    } else {
                        value >= high
                    })
                    .on_click(move |_, _, cx| {
                        update_settings(cx, |s| {
                            let next = stepped(get(&s.viewer), direction, bounds);
                            set(&mut s.viewer, next);
                        })
                    })
            };
            h_flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().text_sm().child(tr(field.label)))
                .child(button("minus", "−", -1.))
                .child(div().w(px(56.)).text_center().text_sm().child(Text::new(
                    ("value", index).into(),
                    (field.show)(value).into(),
                )))
                .child(button("plus", "+", 1.))
        });
        let swatches = PAGE_THEMES.iter().map(|code| {
            let swatch = PageColors::new(code, cx);
            let active = settings.page_theme == *code;
            div()
                .id(*code)
                .role(Role::Button)
                .aria_label(tr(&format!("viewer.page.{code}")))
                .aria_selected(active)
                .flex_1()
                .h(px(52.))
                .rounded(px(8.))
                .border_2()
                .border_color(if active { theme.ring } else { colors.border })
                .bg(swatch.background)
                .text_color(swatch.text)
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(div().text_base().child("Aa"))
                .child(div().text_xs().child(tr(&format!("viewer.page.{code}"))))
                .on_click(move |_, _, cx| {
                    update_settings(cx, |s| s.viewer.page_theme = code.to_string())
                })
        });
        v_flex()
            .id("reading-settings-panel")
            .w(px(WIDTH))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_color(colors.border)
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .font_family(theme.font_family.clone())
            .text_size(px(14.))
            .px_3()
            .pb_4()
            .overflow_y_scrollbar()
            .child(heading("viewer.pageColors"))
            .child(h_flex().gap_2().children(swatches))
            .child(heading("viewer.font"))
            .child(v_flex().gap_0p5().children(fonts))
            .child(heading("viewer.layout"))
            .child(v_flex().gap_1().children(steppers))
            .child(
                v_flex()
                    .pt_3()
                    .gap_2()
                    .child(
                        Checkbox::new("indent")
                            .label(tr("viewer.indent"))
                            .checked(settings.indent)
                            .on_click(|checked: &bool, _, cx| {
                                let checked = *checked;
                                update_settings(cx, |s| s.viewer.indent = checked)
                            }),
                    )
                    .child(
                        Checkbox::new("publisher-styles")
                            .label(tr("viewer.publisherStyles"))
                            .checked(settings.publisher_styles)
                            .on_click(|checked: &bool, _, cx| {
                                let checked = *checked;
                                update_settings(cx, |s| s.viewer.publisher_styles = checked)
                            }),
                    )
                    .child(
                        Checkbox::new("two-pages")
                            .label(tr("viewer.twoPages"))
                            .checked(settings.two_pages)
                            .on_click(|checked: &bool, _, cx| {
                                let checked = *checked;
                                update_settings(cx, |s| s.viewer.two_pages = checked)
                            }),
                    ),
            )
            .child(
                h_flex().pt_4().child(
                    Button::new("reset-reading")
                        .ghost()
                        .small()
                        .label(tr("viewer.resetSettings"))
                        .disabled(
                            *settings
                                == ViewerSettings {
                                    mode: settings.mode.clone(),
                                    ..ViewerSettings::default()
                                },
                        )
                        .on_click(|_, _, cx| {
                            update_settings(cx, |s| {
                                s.viewer = ViewerSettings {
                                    mode: s.viewer.mode.clone(),
                                    ..ViewerSettings::default()
                                }
                            })
                        }),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::stepped;

    #[test]
    fn steps_stay_on_the_grid_and_within_bounds() {
        assert_eq!(stepped(18., 1., (12., 36., 1.)), 19.);
        assert_eq!(stepped(36., 1., (12., 36., 1.)), 36.);
        assert_eq!(stepped(1.55, 1., (1.1, 2.2, 0.05)), 1.6);
        assert_eq!(stepped(0.7, -1., (0., 2., 0.1)), 0.6);
        assert_eq!(stepped(0., -1., (0., 2., 0.1)), 0.);
        assert_eq!(stepped(680., 1., (420., 1000., 40.)), 720.);
    }
}
