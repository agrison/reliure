//! Drawing of the tabs and their cards.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex,
};
use gpui_kit::*;
use reliure_core::content::Context as ExcerptContext;
use reliure_core::settings::{ImportMode, Settings};

use super::{SettingsPage, Tab};
use crate::app_state;
use crate::i18n::{LANGUAGES, language_name, tr};
use crate::themes::ThemePreference;

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.tab {
            Tab::Network => self.network(cx),
            Tab::Library => self.library(cx),
            Tab::Features => self.features(cx),
            Tab::Appearance => self.appearance(cx),
        };
        v_flex().size_full().child(self.tabs(cx)).child(
            div()
                .id("settings-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(v_flex().p_6().gap_4().max_w(px(760.)).children(body)),
        )
    }
}

/// A card: title, description, then its controls.
fn card(cx: &App, title: &str, description: &str, content: Vec<AnyElement>) -> AnyElement {
    let theme = cx.theme();
    v_flex()
        .gap_3()
        .p_4()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr(title)))
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(tr(description)),
        )
        .children(content)
        .into_any_element()
}

fn hint(cx: &App, text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
        .into_any_element()
}

/// A control that a later fiche connects: drawn, disabled.
fn later_checkbox(id: &'static str, label: &str, checked: bool) -> AnyElement {
    Checkbox::new(id)
        .label(tr(label))
        .checked(checked)
        .disabled(true)
        .into_any_element()
}

impl SettingsPage {
    fn tabs(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let tabs = [
            (Tab::Network, "settings.network.title"),
            (Tab::Library, "settings.library.title"),
            (Tab::Features, "settings.features.title"),
            (Tab::Appearance, "settings.appearance.title"),
        ];
        h_flex()
            .flex_none()
            .h(px(48.))
            .px_4()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .children(tabs.map(|(tab, key)| {
                Button::new(("tab", tab as usize))
                    .ghost()
                    .small()
                    .label(tr(key))
                    .selected(self.tab == tab)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = tab;
                        cx.notify();
                    }))
            }))
    }

    // ----- Network -----

    fn network(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = app_state::settings(cx).clone();
        vec![
            card(
                cx,
                "settings.opds.enable",
                "settings.opds.description",
                vec![
                    // port: fiche 17
                    later_checkbox("opds", "settings.opds.enable", settings.opds_enabled),
                    hint(
                        cx,
                        format!("{} {}", tr("settings.port"), settings.opds_port),
                    ),
                ],
            ),
            card(
                cx,
                "settings.reader.title",
                "settings.reader.description",
                vec![
                    // port: fiche 19
                    later_checkbox(
                        "calibre",
                        "settings.reader.enable",
                        settings.calibre_enabled,
                    ),
                    hint(cx, tr("settings.reader.koreaderHint")),
                ],
            ),
        ]
    }

    // ----- Library -----

    fn library(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = app_state::settings(cx).clone();
        let copy = settings.import_mode == ImportMode::Copy;
        let mode_button =
            |id: &'static str, label: &str, mode: ImportMode, cx: &mut Context<Self>| {
                Button::new(id)
                    .small()
                    .label(tr(label))
                    .selected(settings.import_mode == mode)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
            };
        let mut import = vec![
            h_flex()
                .gap_2()
                .child(mode_button(
                    "mode-copy",
                    "settings.import.copy",
                    ImportMode::Copy,
                    cx,
                ))
                .child(mode_button(
                    "mode-ref",
                    "settings.import.reference",
                    ImportMode::Reference,
                    cx,
                ))
                .into_any_element(),
        ];
        if copy {
            import.push(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_sm()
                            .child(settings.library_dir.clone()),
                    )
                    .child(
                        Button::new("library-dir")
                            .small()
                            .label(tr("settings.change"))
                            .on_click(cx.listener(|this, _, _, cx| this.choose_library_dir(cx))),
                    )
                    .into_any_element(),
            );
            import.push(hint(cx, tr("settings.import.noMove")));
        } else {
            import.push(hint(cx, tr("settings.import.referenceHint")));
        }

        let remote = vec![
            Input::new(&self.template).into_any_element(),
            div()
                .text_sm()
                .child(format!("→ {}", self.preview))
                .into_any_element(),
            hint(cx, tr("settings.remotePath.variables")),
        ];

        let mut metadata = vec![
            Checkbox::new("write-metadata")
                .label(tr("settings.epubMetadata.write"))
                .checked(settings.write_metadata_to_file)
                .on_click(cx.listener(|_, checked: &bool, _, cx| {
                    let checked = *checked;
                    app_state::update_settings(cx, |s| s.write_metadata_to_file = checked);
                }))
                .into_any_element(),
        ];
        if !copy {
            let warning = cx.theme().warning;
            metadata.push(
                div()
                    .text_xs()
                    .text_color(warning)
                    .child(tr("settings.epubMetadata.warning"))
                    .into_any_element(),
            );
        }

        let covers = vec![
            Button::new("covers")
                .small()
                .disabled(self.generating)
                .label(if self.generating {
                    tr("settings.covers.generating")
                } else {
                    tr("settings.covers.regenerate")
                })
                .on_click(cx.listener(|this, _, window, cx| this.regenerate_covers(window, cx)))
                .into_any_element(),
        ];

        let content = self.content_controls(&settings, cx);
        vec![
            card(
                cx,
                "settings.import.title",
                "settings.import.description",
                import,
            ),
            card(
                cx,
                "settings.watch.title",
                "settings.watch.description",
                vec![
                    // port: fiche 24
                    later_checkbox(
                        "watch",
                        "settings.watch.enable",
                        settings.watch_folder_enabled,
                    ),
                    later_checkbox(
                        "watch-delete",
                        "settings.watch.deleteSource",
                        settings.watch_folder_delete_source,
                    ),
                ],
            ),
            card(
                cx,
                "settings.remotePath.title",
                "settings.remotePath.description",
                remote,
            ),
            card(
                cx,
                "settings.epubMetadata.title",
                "settings.epubMetadata.description",
                metadata,
            ),
            card(
                cx,
                "settings.covers.title",
                "settings.covers.description",
                covers,
            ),
            card(
                cx,
                "settings.content.title",
                "settings.content.description",
                content,
            ),
            card(
                cx,
                "settings.koreader.title",
                "settings.koreader.description",
                vec![
                    // port: fiche 20
                    hint(cx, tr("settings.koreader.noReader")),
                ],
            ),
            card(
                cx,
                "settings.stats.title",
                "settings.stats.description",
                vec![
                    // port: fiche 21
                    later_checkbox(
                        "stats",
                        "settings.stats.enable",
                        settings.reading_stats_enabled,
                    ),
                ],
            ),
        ]
    }

    /// The full-text search: on or off, how much text around a word, and a new reading.
    fn content_controls(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let index = crate::indexing::state(cx);
        let (running, done, total) = (index.running, index.done, index.total);
        let context = ExcerptContext::from_code(&settings.content_search_context);
        let contexts = [
            (
                ExcerptContext::Minimal,
                "minimal",
                "settings.content.context.minimal",
            ),
            (
                ExcerptContext::Phrase,
                "phrase",
                "settings.content.context.phrase",
            ),
            (
                ExcerptContext::Paragraph,
                "paragraph",
                "settings.content.context.paragraph",
            ),
        ];
        let mut controls = vec![
            Checkbox::new("content")
                .label(tr("settings.content.enable"))
                .checked(settings.content_search_enabled)
                .on_click(cx.listener(|_, checked: &bool, _, cx| {
                    crate::indexing::set_enabled(cx, *checked)
                }))
                .into_any_element(),
            div()
                .text_sm()
                .child(tr("settings.content.context"))
                .into_any_element(),
            h_flex()
                .gap_2()
                .children(contexts.map(|(value, code, key)| {
                    Button::new(("context", value as usize))
                        .small()
                        .label(tr(key))
                        .selected(context == value)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            app_state::update_settings(cx, |s| {
                                s.content_search_context = code.into()
                            })
                        }))
                }))
                .into_any_element(),
        ];
        let label = if running {
            format!("{} {done}/{total}", tr("settings.content.indexing"))
        } else {
            tr("settings.content.reindex").to_string()
        };
        controls.push(
            Button::new("reindex")
                .small()
                .disabled(running || !settings.content_search_enabled)
                .label(label)
                .on_click(cx.listener(|_, _, _, cx| crate::indexing::start(cx, None)))
                .into_any_element(),
        );
        controls.push(hint(cx, tr("settings.content.hint")));
        controls
    }

    // ----- Features -----

    fn features(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = app_state::settings(cx).clone();
        let discover = Checkbox::new("feature-discover")
            .label(tr("settings.features.discover.show"))
            .checked(settings.feature_discover)
            .on_click(cx.listener(|_, checked: &bool, _, cx| {
                let checked = *checked;
                app_state::update_settings(cx, |s| s.feature_discover = checked);
            }))
            .into_any_element();
        let shelves = Checkbox::new("feature-shelves")
            .label(tr("settings.features.shelves.show"))
            .checked(settings.feature_smart_shelves)
            .on_click(cx.listener(|_, checked: &bool, _, cx| {
                let checked = *checked;
                app_state::update_settings(cx, |s| s.feature_smart_shelves = checked);
            }))
            .into_any_element();
        vec![
            card(
                cx,
                "settings.features.discover.title",
                "settings.features.discover.description",
                vec![discover],
            ),
            card(
                cx,
                "settings.features.shelves.title",
                "settings.features.shelves.description",
                vec![shelves],
            ),
        ]
    }

    // ----- Appearance -----

    fn appearance(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = app_state::settings(cx).clone();
        let current = ThemePreference::from_code(&settings.theme);
        let themes = [
            (ThemePreference::System, "settings.theme.system"),
            (ThemePreference::Light, "settings.theme.light"),
            (ThemePreference::Dark, "settings.theme.dark"),
        ];
        let theme_row = h_flex()
            .gap_2()
            .children(themes.map(|(preference, key)| {
                Button::new(("theme", preference as usize))
                    .small()
                    .label(tr(key))
                    .selected(current == preference)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_theme(preference.code(), cx)),
                    )
            }))
            .into_any_element();
        let language_row = h_flex()
            .gap_2()
            .children(LANGUAGES.iter().map(|&code| {
                Button::new(("language", code.len() * 1000 + code.as_bytes()[0] as usize))
                    .small()
                    .label(language_name(code))
                    .selected(settings.language == code)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_language(code, cx)))
            }))
            .into_any_element();
        vec![card(
            cx,
            "settings.appearance.title",
            "settings.appearance.description",
            vec![
                div()
                    .text_sm()
                    .child(tr("settings.theme.label"))
                    .into_any_element(),
                theme_row,
                div()
                    .text_sm()
                    .child(tr("settings.language.label"))
                    .into_any_element(),
                language_row,
            ],
        )]
    }
}
