//! The "online metadata" dialog: search Google Books, Open Library and the BnF for the book,
//! pick an edition, tick the fields to take (each value can be edited first) and apply.
//! Nothing is applied without the user ticking it.

mod fields;

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reliure_core::catalog::{self, split_quick_list};
use reliure_core::metadata::{Candidate, Client, Query, Source};

use crate::app_state;
use crate::book_detail::view::{DetailView, FormTexts};
use crate::cover_cache::{CoverCache, image_from_bytes};
use crate::i18n::{tr, tr_args};
use fields::{FIELDS, Key, candidate_value, current_value, flip_names, set_text};

/// Opens the dialog on the book shown by `view`; the search starts at once.
pub fn open(view: &DetailView, covers: Entity<CoverCache>, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| OnlineMatch::new(view, covers, window, cx));
    window.open_dialog(cx, move |dialog_box, _, _| {
        dialog_box
            .title(tr("metadata.online.title"))
            .width(px(1040.))
            .child(dialog.clone())
    });
}

/// One line of the merge: take the value or not, and the value, editable.
struct Row {
    key: Key,
    apply: bool,
    editor: Editor,
}

enum Editor {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

impl Editor {
    fn value(&self, cx: &App) -> String {
        match self {
            Editor::Line(state) => state.read(cx).value().to_string(),
            Editor::Area(state) => state.read(cx).value().to_string(),
        }
    }

    fn set(&self, text: &str, window: &mut Window, cx: &mut Context<OnlineMatch>) {
        match self {
            Editor::Line(state) => state.update(cx, |s, cx| s.set_value(text, window, cx)),
            Editor::Area(state) => state.update(cx, |s, cx| s.set_value(text, window, cx)),
        }
    }
}

enum Status {
    Searching,
    Done,
    /// Every source failed.
    Failed(String),
}

struct OnlineMatch {
    book_id: i64,
    /// The book as it is now: authors joined by `;` (a name may contain a comma).
    current: FormTexts,
    covers: Entity<CoverCache>,
    client: Arc<Client>,
    title: Entity<InputState>,
    authors: Entity<InputState>,
    isbn: Entity<InputState>,
    language: Entity<InputState>,
    status: Status,
    /// The sources that did not answer although others did.
    missing: Vec<Source>,
    candidates: Vec<Candidate>,
    /// Downloaded thumbnails by URL.
    thumbs: HashMap<String, Arc<Image>>,
    selected: Option<usize>,
    rows: Vec<Row>,
    cover_apply: bool,
    /// Searches started so far: an answer for an older one is ignored.
    generation: u64,
    applying: bool,
    _subs: Vec<Subscription>,
}

impl OnlineMatch {
    fn new(
        view: &DetailView,
        covers: Entity<CoverCache>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut current = FormTexts::from_view(view);
        current.authors = view
            .authors
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(" ; ");
        let input = |text: &str, window: &mut Window, cx: &mut Context<Self>| {
            let state = cx.new(|cx| InputState::new(window, cx));
            state.update(cx, |s, cx| s.set_value(text, window, cx));
            state
        };
        let title = input(&current.title, window, cx);
        let authors = input(&current.authors, window, cx);
        let isbn = input(&current.isbn, window, cx);
        let language = input(&current.language, window, cx);
        let subs = [&title, &authors, &isbn, &language]
            .into_iter()
            .map(|state| {
                cx.subscribe_in(state, window, |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.search(window, cx);
                    }
                })
            })
            .collect();
        let rows = FIELDS
            .iter()
            .map(|(key, _)| Row {
                key: *key,
                apply: false,
                editor: if *key == Key::Description {
                    Editor::Area(cx.new(|cx| TextareaState::new(window, cx)))
                } else {
                    Editor::Line(cx.new(|cx| InputState::new(window, cx)))
                },
            })
            .collect();
        let mut this = OnlineMatch {
            book_id: view.id,
            current,
            covers,
            client: Arc::new(Client::new()),
            title,
            authors,
            isbn,
            language,
            status: Status::Searching,
            missing: Vec::new(),
            candidates: Vec::new(),
            thumbs: HashMap::new(),
            selected: None,
            rows,
            cover_apply: false,
            generation: 0,
            applying: false,
            _subs: subs,
        };
        this.search(window, cx);
        this
    }

    fn query(&self, cx: &App) -> Query {
        Query {
            title: self.title.read(cx).value().to_string(),
            authors: self
                .authors
                .read(cx)
                .value()
                .split(';')
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty())
                .collect(),
            isbn: self.isbn.read(cx).value().trim().to_string(),
            language: self.language.read(cx).value().trim().to_string(),
        }
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query(cx);
        self.generation += 1;
        let generation = self.generation;
        self.status = Status::Searching;
        self.selected = None;
        self.candidates.clear();
        self.missing.clear();
        cx.notify();
        if query.title.trim().is_empty() && query.isbn.is_empty() {
            self.status = Status::Done;
            return;
        }
        let client = Arc::clone(&self.client);
        let running = cx
            .background_executor()
            .spawn(async move { client.search(&query) });
        cx.spawn_in(window, async move |this, cx| {
            let result = running.await;
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(found) => {
                        this.missing = found.failed.iter().map(|(source, _)| *source).collect();
                        this.candidates = found.candidates;
                        this.status = Status::Done;
                        this.fetch_thumbnails(generation, window, cx);
                        if !this.candidates.is_empty() {
                            this.select(0, window, cx);
                        }
                    }
                    Err(error) => {
                        log::warn!("online metadata search failed: {error:#}");
                        this.status = Status::Failed(format!("{error:#}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Downloads the covers in the background; each one shows up when it arrives.
    fn fetch_thumbnails(&mut self, generation: u64, window: &mut Window, cx: &mut Context<Self>) {
        for url in self.candidates.iter().map(|c| c.cover_url.clone()) {
            if url.is_empty() || self.thumbs.contains_key(&url) {
                continue;
            }
            let client = Arc::clone(&self.client);
            let fetched = url.clone();
            let running = cx
                .background_executor()
                .spawn(async move { client.fetch_image(&fetched) });
            cx.spawn_in(window, async move |this, cx| {
                let Ok(bytes) = running.await else { return };
                let Some(image) = image_from_bytes(bytes) else {
                    return;
                };
                this.update(cx, |this, cx| {
                    if this.generation == generation {
                        this.thumbs.insert(url, image);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Fills the merge from an edition. A field is ticked when it brings something new.
    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(candidate) = self.candidates.get(index) else {
            return;
        };
        self.selected = Some(index);
        let values: Vec<String> = self
            .rows
            .iter()
            .map(|row| candidate_value(candidate, row.key))
            .collect();
        self.cover_apply = !candidate.cover_url.is_empty();
        for (row, value) in self.rows.iter_mut().zip(values) {
            row.apply = !value.is_empty() && value != current_value(&self.current, row.key);
            row.editor.set(&value, window, cx);
        }
        cx.notify();
    }

    /// `Last, First` → `First Last` for each author of the field.
    fn flip_authors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.iter().find(|r| r.key == Key::Authors) {
            let flipped = flip_names(&row.editor.value(cx));
            row.editor.set(&flipped, window, cx);
        }
    }

    fn nothing_ticked(&self) -> bool {
        !self.rows.iter().any(|r| r.apply) && !self.cover_apply
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(candidate) = self.selected.and_then(|i| self.candidates.get(i)) else {
            return;
        };
        if self.applying || self.nothing_ticked() {
            return;
        }
        let mut texts = self.current.clone();
        for row in self.rows.iter().filter(|r| r.apply) {
            set_text(&mut texts, row.key, row.editor.value(cx).trim().to_string());
        }
        if texts.title.trim().is_empty() {
            texts.title = self.current.title.clone();
        }
        let mut update = texts.to_update(self.book_id);
        // Authors are cut on `;` only (a name may contain a comma).
        update.authors = texts
            .authors
            .split([';', '\n'])
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .collect();
        update.tags = split_quick_list(&texts.tags);
        let cover_url = if self.cover_apply {
            candidate.cover_url.clone()
        } else {
            String::new()
        };
        self.applying = true;
        cx.notify();
        let catalog = app_state::catalog(cx);
        let covers_dir = catalog.covers_dir.clone();
        let client = Arc::clone(&self.client);
        let running = cx.background_executor().spawn(async move {
            catalog::apply_online_metadata(&catalog, &client, &update, &cover_url)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = running.await;
            this.update_in(cx, |this, window, cx| {
                this.applying = false;
                match result {
                    Ok(applied) => {
                        if let Some(name) = &applied.cover {
                            let path = covers_dir.join(name);
                            this.covers
                                .update(cx, |covers, cx| covers.remove(&path, cx));
                        }
                        if let Some(warning) = applied.cover_warning {
                            app_state::notify(cx, warning, true);
                        }
                        app_state::notify(cx, tr("toast.onlineMetadataApplied").to_string(), false);
                        app_state::reload(cx);
                        window.close_dialog(cx);
                    }
                    Err(error) => {
                        log::warn!("applying online metadata failed: {error:#}");
                        app_state::notify(cx, format!("{error:#}"), true);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn source_label(source: Source) -> &'static str {
    match source {
        Source::GoogleBooks => "Google Books",
        Source::OpenLibrary => "Open Library",
        Source::Bnf => "BnF",
    }
}

// ----- Drawing -----

impl Render for OnlineMatch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().gap_3().child(self.search_bar(cx)).child(
            h_flex()
                .gap_4()
                .items_start()
                .h(px(560.))
                .child(self.results(cx))
                .child(self.merge(cx)),
        )
    }
}

impl OnlineMatch {
    fn search_bar(&self, cx: &mut Context<Self>) -> Div {
        let field = |key: &str, state: &Entity<InputState>, width: Option<f32>| {
            let column = v_flex().gap_1().child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr(key)),
            );
            match width {
                Some(w) => column.w(px(w)).child(Input::new(state)),
                None => column.flex_1().child(Input::new(state)),
            }
        };
        h_flex()
            .gap_3()
            .items_end()
            .child(field("metadata.field.title", &self.title, None))
            .child(field("metadata.online.author", &self.authors, None))
            .child(field("metadata.field.isbn", &self.isbn, Some(150.)))
            .child(field("metadata.online.language", &self.language, Some(70.)))
            .child(
                Button::new("online-search")
                    .primary()
                    .label(tr("common.search"))
                    .disabled(matches!(self.status, Status::Searching))
                    .on_click(cx.listener(|this, _, window, cx| this.search(window, cx))),
            )
    }

    fn results(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let mut list = v_flex().gap_1();
        match &self.status {
            Status::Searching => list = list.child(note(tr("metadata.online.searching"), &theme)),
            Status::Failed(error) => {
                list = list.child(
                    div()
                        .p_2()
                        .text_sm()
                        .text_color(theme.danger)
                        .child(error.clone()),
                )
            }
            Status::Done if self.candidates.is_empty() => {
                list = list.child(note(tr("metadata.online.noResult"), &theme))
            }
            Status::Done => {}
        }
        for (index, candidate) in self.candidates.iter().enumerate() {
            let selected = self.selected == Some(index);
            let meta = [
                candidate.authors.first().cloned().unwrap_or_default(),
                candidate.published.chars().take(4).collect::<String>(),
                candidate.language.clone(),
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            list = list.child(
                h_flex()
                    .id(("candidate", index))
                    .gap_2()
                    .p_2()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if selected {
                        theme.primary
                    } else {
                        theme.transparent
                    })
                    .when(selected, |row| row.bg(theme.accent))
                    .hover(|row| row.bg(theme.accent))
                    .child(thumb(self.thumbs.get(&candidate.cover_url), 36., &theme))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(candidate.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(meta),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(source_label(candidate.source)),
                            ),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.select(index, window, cx)),
                    ),
            );
        }
        if !self.missing.is_empty() && matches!(self.status, Status::Done) {
            let names: Vec<&str> = self.missing.iter().map(|s| source_label(*s)).collect();
            list = list.child(note(
                tr_args(
                    "metadata.online.unreachable",
                    &[("sources", &names.join(", "))],
                ),
                &theme,
            ));
        }
        v_flex().w(px(340.)).h_full().child(
            div()
                .id("online-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(list),
        )
    }

    fn merge(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let Some(candidate) = self.selected.and_then(|i| self.candidates.get(i)) else {
            return v_flex()
                .flex_1()
                .child(note(tr("metadata.online.selectEdition"), &theme));
        };
        let mut rows = v_flex().gap_3();
        for (index, row) in self.rows.iter().enumerate() {
            let label_key = FIELDS[index].1;
            let current = current_value(&self.current, row.key);
            rows = rows.child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Checkbox::new(("apply", index))
                                    .label(tr(label_key))
                                    .checked(row.apply)
                                    .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                        this.rows[index].apply = *checked;
                                        cx.notify();
                                    })),
                            )
                            .when(row.key == Key::Authors, |line| {
                                line.child(
                                    Button::new("flip")
                                        .small()
                                        .label(tr("metadata.flipName"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.flip_authors(window, cx)
                                        })),
                                )
                            }),
                    )
                    .child(match &row.editor {
                        Editor::Line(state) => Input::new(state).into_any_element(),
                        Editor::Area(state) => Textarea::new(state).h(px(110.)).into_any_element(),
                    })
                    .when(!current.is_empty(), |column| {
                        column.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .line_clamp(2)
                                .child(tr_args("metadata.online.current", &[("value", &current)])),
                        )
                    }),
            );
        }
        let cover = h_flex()
            .gap_3()
            .items_center()
            .child(
                Checkbox::new("apply-cover")
                    .label(tr("metadata.online.cover"))
                    .checked(self.cover_apply)
                    .disabled(candidate.cover_url.is_empty())
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.cover_apply = *checked;
                        cx.notify();
                    })),
            )
            .child(if candidate.cover_url.is_empty() {
                note(tr("metadata.online.noCover"), &theme).into_any_element()
            } else {
                thumb(self.thumbs.get(&candidate.cover_url), 64., &theme).into_any_element()
            });
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_3()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "{} {}",
                        tr_args(
                            "metadata.online.source",
                            &[("source", source_label(candidate.source))]
                        ),
                        tr("metadata.online.mergeHint")
                    )),
            )
            .child(
                div()
                    .id("online-merge")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pr_2()
                    .child(v_flex().gap_3().child(rows).child(cover)),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("online-apply")
                        .primary()
                        .label(tr(if self.applying {
                            "metadata.online.applying"
                        } else {
                            "metadata.online.apply"
                        }))
                        .disabled(self.applying || self.nothing_ticked())
                        .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                ),
            )
    }
}

fn note(text: SharedString, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .p_2()
        .text_sm()
        .text_color(theme.muted_foreground)
        .child(text)
}

/// A cover `width` wide (2:3), or a grey box while it downloads or when there is none.
fn thumb(image: Option<&Arc<Image>>, width: f32, theme: &gpui_kit::component::Theme) -> Div {
    let frame = div()
        .flex_none()
        .w(px(width))
        .h(px(width * 1.5))
        .rounded(px(3.))
        .overflow_hidden()
        .bg(theme.muted);
    match image {
        Some(image) => frame.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover)),
        None => frame,
    }
}
