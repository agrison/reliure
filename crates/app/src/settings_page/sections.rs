//! Drawing of the tabs and their cards.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex,
};
use gpui_kit::*;
use reliure_core::content::Context as ExcerptContext;
use reliure_core::settings::{ImportMode, Settings};

use super::{SettingsPage, Tab};
use crate::app_state;
use crate::i18n::{LANGUAGES, language_name, tr, tr_args};
use crate::themes::ThemePreference;

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.tab {
            Tab::Network => self.network(cx),
            Tab::Library => self.library(cx),
            Tab::Koreader => self.koreader(cx),
            Tab::Features => self.features(cx),
            Tab::Appearance => self.appearance(cx),
        };
        v_flex().size_full().child(self.tabs(cx)).child(
            div()
                .id("settings-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .child(v_flex().p_6().gap_4().max_w(px(760.)).children(body)),
        )
    }
}

/// A card: title, description, then its controls.
pub(super) fn card(
    cx: &App,
    title: &str,
    description: &str,
    content: Vec<AnyElement>,
) -> AnyElement {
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

pub(super) fn hint(cx: &App, text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
        .into_any_element()
}

impl SettingsPage {
    fn tabs(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let tabs = [
            (Tab::Network, "settings.network.title"),
            (Tab::Library, "settings.library.title"),
            (Tab::Koreader, "settings.koreader.tab"),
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
        let opds = crate::opds::state(cx);
        let busy = opds.busy;
        let mut controls = vec![
            Checkbox::new("opds")
                .label(tr("settings.opds.enable"))
                .checked(settings.opds_enabled)
                .disabled(busy || self.invalid_opds_port)
                .on_click(
                    cx.listener(|_, checked: &bool, _, cx| crate::opds::set_enabled(cx, *checked)),
                )
                .into_any_element(),
            h_flex()
                .gap_3()
                .child(div().text_sm().child(tr("settings.port")))
                .child(
                    div()
                        .w(px(90.))
                        .child(Input::new(&self.opds_port).small().disabled(busy)),
                )
                .into_any_element(),
        ];
        if self.invalid_opds_port {
            controls.push(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(tr("settings.opds.invalidPort"))
                    .into_any_element(),
            );
        } else if let Some(error) = &opds.error {
            controls.push(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .into_any_element(),
            );
        } else if let Some(url) = opds.url.clone() {
            controls.push(
                h_flex()
                    .gap_2()
                    .child(div().min_w_0().truncate().text_sm().child(url.clone()))
                    .child(
                        Button::new("copy-opds")
                            .small()
                            .label(tr("settings.opds.copy"))
                            .on_click(move |_, _, cx| crate::opds::copy(&url, cx)),
                    )
                    .into_any_element(),
            );
        } else if busy {
            controls.push(hint(cx, tr("settings.opds.updating")));
        }
        let reader = self.reader_controls(&settings, cx);
        vec![
            card(
                cx,
                "settings.opds.title",
                "settings.opds.description",
                controls,
            ),
            card(
                cx,
                "settings.reader.title",
                "settings.reader.description",
                reader,
            ),
        ]
    }

    fn reader_controls(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let reader = crate::reader::state(cx);
        let mut controls =
            vec![
                Checkbox::new("calibre")
                    .label(tr("settings.reader.enable"))
                    .checked(settings.calibre_enabled)
                    .disabled(reader.busy)
                    .on_click(cx.listener(|_, enabled: &bool, _, cx| {
                        crate::reader::set_enabled(cx, *enabled)
                    }))
                    .into_any_element(),
            ];
        if let Some(error) = &reader.error {
            controls.push(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .into_any_element(),
            );
        } else if let Some(address) = reader.address.clone() {
            controls.push(
                h_flex()
                    .gap_2()
                    .child(div().text_sm().child(address.clone()))
                    .child(
                        Button::new("copy-calibre")
                            .small()
                            .label(tr("settings.opds.copy"))
                            .on_click(move |_, _, cx| crate::opds::copy(&address, cx)),
                    )
                    .into_any_element(),
            );
            controls.push(hint(cx, tr("settings.reader.koreaderHint")));
        }
        if let Some(device) = &reader.device {
            controls.push(hint(
                cx,
                tr_args("settings.reader.connectedDevice", &[("device", device)]),
            ));
        } else if !settings.last_device_name.is_empty() {
            controls.push(hint(
                cx,
                tr_args(
                    "settings.reader.lastDevice",
                    &[("device", &settings.last_device_name)],
                ),
            ));
        }
        controls
    }

    /// Everything KOReader gives back, in one place: what is read when the reader connects, the
    /// same on demand, and a folder of sidecars for a reader that is not connected.
    fn koreader_controls(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let koreader = crate::koreader::state(cx);
        let (running, fetching) = (koreader.running, koreader.fetching);
        let stats_line = koreader.stats_line.clone();
        let mut controls = vec![
            Checkbox::new("sync-on-connect")
                .label(tr("settings.koreader.syncOnConnect"))
                .checked(settings.koreader_sync_on_connect)
                .on_click(cx.listener(|_, enabled: &bool, _, cx| {
                    let enabled = *enabled;
                    app_state::update_settings(cx, |settings| {
                        settings.koreader_sync_on_connect = enabled
                    });
                }))
                .into_any_element(),
            Checkbox::new("stats")
                .label(tr("settings.stats.enable"))
                .checked(settings.reading_stats_enabled)
                .on_click(cx.listener(|_, enabled: &bool, _, cx| {
                    let enabled = *enabled;
                    app_state::update_settings(cx, |settings| {
                        settings.reading_stats_enabled = enabled
                    });
                    if enabled {
                        crate::koreader::fetch_stats(cx, true);
                    }
                }))
                .into_any_element(),
        ];
        match crate::reader::state(cx).device.clone() {
            Some(device) => controls.push(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("sync-reader")
                            .small()
                            .primary()
                            .disabled(running || fetching)
                            .label(if running {
                                tr("settings.koreader.syncing")
                            } else {
                                tr_args("settings.koreader.syncFrom", &[("device", &device)])
                            })
                            .on_click(|_, _, cx| crate::koreader::sync_from_reader(cx)),
                    )
                    .child(
                        Button::new("stats-fetch")
                            .small()
                            .disabled(running || fetching)
                            .label(if fetching {
                                tr("settings.stats.fetching")
                            } else {
                                tr("settings.stats.fetch")
                            })
                            .on_click(|_, _, cx| crate::koreader::fetch_stats(cx, true)),
                    )
                    .into_any_element(),
            ),
            None => {
                controls.push(hint(cx, tr("settings.koreader.noReader")));
                controls.push(hint(cx, tr("settings.koreader.noReaderHint")));
            }
        }
        let dir = settings.koreader_sync_dir.clone();
        let mut folder = h_flex().gap_2().child(
            Button::new("sync-folder-choose")
                .small()
                .disabled(running)
                .label(if dir.is_empty() {
                    tr("settings.koreader.fromFolder")
                } else {
                    tr("settings.koreader.changeFolder")
                })
                .on_click(cx.listener(|this, _, _, cx| this.choose_koreader_dir(cx))),
        );
        if !dir.is_empty() {
            folder = folder.child(
                Button::new("sync-folder-again")
                    .small()
                    .disabled(running)
                    .label(tr("settings.koreader.resync"))
                    .on_click({
                        let dir = dir.clone();
                        move |_, _, cx| crate::koreader::sync_folder(cx, dir.clone().into())
                    }),
            );
        }
        controls.push(folder.into_any_element());
        if !dir.is_empty() {
            controls.push(hint(
                cx,
                tr_args("settings.koreader.folder", &[("dir", &dir)]),
            ));
        }
        if let Some(last) = &crate::koreader::state(cx).last {
            let (matched, updated) = (last.matched.to_string(), last.updated.to_string());
            let (annotations, unmatched) =
                (last.annotations.to_string(), last.unmatched.to_string());
            controls.push(hint(
                cx,
                tr_args(
                    "settings.koreader.summary",
                    &[
                        ("matched", &matched),
                        ("updated", &updated),
                        ("annotations", &annotations),
                        ("unmatched", &unmatched),
                    ],
                ),
            ));
        }
        if let Some(line) = stats_line {
            controls.push(hint(cx, line));
        }
        controls.push(hint(cx, tr("settings.stats.hint")));
        controls
    }

    /// The watched folder: on or off, the folder, the delay, the deletion, and what it is doing.
    fn watch_controls(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let copy = settings.import_mode == ImportMode::Copy;
        let status = crate::watch::state(cx).status.clone();
        let mut folder = h_flex().gap_2().items_center().child(
            Button::new("watch-choose")
                .small()
                .label(tr("settings.watch.chooseFolder"))
                .on_click(cx.listener(|this, _, _, cx| this.choose_watch_folder(cx))),
        );
        if !settings.watch_folder_dir.is_empty() {
            folder = folder
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(settings.watch_folder_dir.clone()),
                )
                .child(
                    Button::new("watch-clear")
                        .small()
                        .label(tr("settings.watch.clear"))
                        .on_click(|_, _, cx| {
                            app_state::update_settings(cx, |settings| {
                                settings.watch_folder_dir.clear();
                                settings.watch_folder_enabled = false;
                            })
                        }),
                );
        }
        let mut controls = vec![
            Checkbox::new("watch")
                .label(tr("settings.watch.enable"))
                .checked(settings.watch_folder_enabled)
                .disabled(settings.watch_folder_dir.is_empty())
                .on_click(|enabled: &bool, _, cx| {
                    let enabled = *enabled;
                    app_state::update_settings(cx, |settings| {
                        settings.watch_folder_enabled = enabled
                    })
                })
                .into_any_element(),
            folder.into_any_element(),
            h_flex()
                .gap_2()
                .items_center()
                .child(div().text_sm().child(tr("settings.watch.delay")))
                .child(div().w(px(80.)).child(Input::new(&self.watch_delay)))
                .child(div().text_sm().child(tr("common.seconds")))
                .into_any_element(),
        ];
        if self.invalid_watch_delay {
            controls.push(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(tr("settings.watch.invalidDelay"))
                    .into_any_element(),
            );
        }
        controls.push(
            Checkbox::new("watch-delete")
                .label(tr("settings.watch.deleteSource"))
                .checked(settings.watch_folder_delete_source && copy)
                .disabled(!copy)
                .on_click(|enabled: &bool, _, cx| {
                    let enabled = *enabled;
                    app_state::update_settings(cx, |settings| {
                        settings.watch_folder_delete_source = enabled
                    })
                })
                .into_any_element(),
        );
        if !copy {
            controls.push(hint(cx, tr("settings.watch.deleteDisabled")));
        }
        if let Some(error) = &status.error {
            controls.push(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .into_any_element(),
            );
        } else if status.running {
            controls.push(hint(cx, tr("settings.watch.active")));
        }
        controls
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
                .child(mode_button(
                    "mode-embed",
                    "settings.import.embed",
                    ImportMode::Embed,
                    cx,
                ))
                .into_any_element(),
        ];
        if copy || settings.import_mode == ImportMode::Embed {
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
            import.push(hint(
                cx,
                tr(if copy {
                    "settings.import.noMove"
                } else {
                    "settings.import.embedHint"
                }),
            ));
        } else {
            import.push(hint(cx, tr("settings.import.referenceHint")));
        }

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
        let watch = self.watch_controls(&settings, cx);
        let storage = self.storage_card(cx);
        vec![
            card(
                cx,
                "settings.import.title",
                "settings.import.description",
                import,
            ),
            storage,
            card(
                cx,
                "settings.watch.title",
                "settings.watch.description",
                watch,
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
        ]
    }

    /// The KOReader tab: where the books go on the reader, and what comes back from it.
    fn koreader(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = app_state::settings(cx).clone();
        let remote = vec![
            Input::new(&self.template).into_any_element(),
            div()
                .text_sm()
                .child(format!("→ {}", self.preview))
                .into_any_element(),
            hint(cx, tr("settings.remotePath.variables")),
        ];
        let reading = self.koreader_controls(&settings, cx);
        vec![
            card(
                cx,
                "settings.remotePath.title",
                "settings.remotePath.description",
                remote,
            ),
            card(
                cx,
                "settings.koreader.title",
                "settings.koreader.description",
                reading,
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
                .on_click(cx.listener(|_, _, _, cx| crate::indexing::start(cx)))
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
        let theme_row = self.theme_picker(current, cx).into_any_element();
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
