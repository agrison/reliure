//! The edit form: one input per field, created when entering edit mode.

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;

use super::BookDetailPage;
use super::view::{DetailView, FormTexts};
use crate::i18n::tr;

pub struct EditForm {
    pub title: Entity<InputState>,
    pub title_sort: Entity<InputState>,
    pub authors: Entity<InputState>,
    pub series: Entity<InputState>,
    pub series_index: Entity<InputState>,
    pub tags: Entity<InputState>,
    pub language: Entity<InputState>,
    pub published: Entity<InputState>,
    pub isbn: Entity<InputState>,
    pub override_path: Entity<InputState>,
    pub override_enabled: bool,
    pub description: Entity<TextareaState>,
    /// Enter in a field saves.
    _subs: Vec<Subscription>,
}

impl EditForm {
    pub fn new(
        view: &DetailView,
        window: &mut Window,
        cx: &mut Context<BookDetailPage>,
    ) -> EditForm {
        let texts = FormTexts::from_view(view);
        let input = |text: &str, window: &mut Window, cx: &mut Context<BookDetailPage>| {
            let state = cx.new(|cx| InputState::new(window, cx));
            state.update(cx, |state, cx| state.set_value(text, window, cx));
            state
        };
        let title = input(&texts.title, window, cx);
        let title_sort = input(&texts.title_sort, window, cx);
        let authors = input(&texts.authors, window, cx);
        let series = input(&texts.series, window, cx);
        let series_index = input(&texts.series_index, window, cx);
        let tags = input(&texts.tags, window, cx);
        let language = input(&texts.language, window, cx);
        let published = input(&texts.published, window, cx);
        let isbn = input(&texts.isbn, window, cx);
        let override_path = input(&texts.override_path, window, cx);
        for (state, key) in [
            (&authors, "detail.authorsPlaceholder"),
            (&tags, "detail.tagsPlaceholder"),
        ] {
            state.update(cx, |state, cx| state.set_placeholder(tr(key), window, cx));
        }
        let description = cx.new(|cx| TextareaState::new(window, cx));
        description.update(cx, |state, cx| {
            state.set_value(texts.description.as_str(), window, cx)
        });
        let subs = [
            &title,
            &title_sort,
            &authors,
            &series,
            &series_index,
            &tags,
            &language,
            &published,
            &isbn,
            &override_path,
        ]
        .into_iter()
        .map(|state| {
            cx.subscribe_in(state, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save(window, cx);
                }
            })
        })
        .collect();
        EditForm {
            title,
            title_sort,
            authors,
            series,
            series_index,
            tags,
            language,
            published,
            isbn,
            override_path,
            override_enabled: texts.override_enabled,
            description,
            _subs: subs,
        }
    }

    /// What the fields contain now.
    pub fn texts(&self, cx: &App) -> FormTexts {
        let text = |state: &Entity<InputState>| state.read(cx).value().to_string();
        FormTexts {
            title: text(&self.title),
            title_sort: text(&self.title_sort),
            authors: text(&self.authors),
            series: text(&self.series),
            series_index: text(&self.series_index),
            tags: text(&self.tags),
            language: text(&self.language),
            published: text(&self.published),
            isbn: text(&self.isbn),
            override_enabled: self.override_enabled,
            override_path: text(&self.override_path),
            description: self.description.read(cx).value().to_string(),
        }
    }
}
