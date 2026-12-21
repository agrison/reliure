//! The table editor: every book is a row, one cell edited at a time with a single input moved
//! into the current cell. Changes stay in memory until saved; each row is saved on its own.

mod cells;
mod grid;

use std::collections::HashMap;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use reliure_core::catalog::{QuickRow, RowFailure, quick_rows, quick_save};

use crate::app_state::{self, AppData};
use crate::i18n::{plural, tr, tr_args};
use cells::{COLS, Move, next_cell};

pub struct QuickEditPage {
    focus: FocusHandle,
    filter: Entity<InputState>,
    /// The one input, shown in the cell being edited.
    input: Entity<InputState>,
    version: u64,
    /// The books as loaded; a saved row is patched here.
    rows: Vec<QuickRow>,
    /// Indexes in `rows` of the lines shown, after the filter.
    visible: Vec<usize>,
    /// Changed rows by book id, with the `updated_at` they were loaded with.
    edits: HashMap<i64, QuickRow>,
    /// Why a row was not saved, by book id.
    errors: HashMap<i64, String>,
    /// (line in `visible`, index in `COLS`).
    cursor: (usize, usize),
    editing: bool,
    saving: bool,
    confirm_reload: bool,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl QuickEditPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(tr("quick.filter")));
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&filter, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refilter(cx);
                }
            }),
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.editing {
                    this.commit(cx);
                    this.go(Move::Down, window, cx);
                }
            }),
            cx.observe_global_in::<AppData>(window, |this, _, cx| {
                if app_state::version(cx) != this.version {
                    this.load(cx);
                    cx.notify();
                }
            }),
        ];
        let mut page = QuickEditPage {
            focus: cx.focus_handle(),
            filter,
            input,
            version: 0,
            rows: Vec::new(),
            visible: Vec::new(),
            edits: HashMap::new(),
            errors: HashMap::new(),
            cursor: (0, 1),
            editing: false,
            saving: false,
            confirm_reload: false,
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        page.load(cx);
        page
    }

    /// Number of changed rows: the shell asks before leaving the page with some.
    pub fn dirty(&self) -> usize {
        self.edits.len()
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    // ----- Data -----

    /// Reads the library again. Changed rows stay as they are: they keep the date they were
    /// loaded with, so saving them reports a conflict if the book changed in between.
    fn load(&mut self, cx: &mut Context<Self>) {
        let library = app_state::library(cx);
        self.rows = quick_rows(&library);
        self.version = app_state::version(cx);
        self.edits.retain(|id, _| library.book(*id).is_some());
        self.errors.retain(|id, _| self.edits.contains_key(id));
        self.refilter(cx);
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().trim().to_lowercase();
        self.visible = (0..self.rows.len())
            .filter(|&i| query.is_empty() || matches_query(self.row(i), &query))
            .collect();
        self.cursor.0 = self.cursor.0.min(self.visible.len().saturating_sub(1));
        cx.notify();
    }

    /// The row as the user sees it: changed, or as loaded.
    fn row(&self, index: usize) -> &QuickRow {
        let loaded = &self.rows[index];
        self.edits.get(&loaded.id).unwrap_or(loaded)
    }

    fn cursor_row(&self) -> Option<usize> {
        self.visible.get(self.cursor.0).copied()
    }

    fn set_cell(&mut self, row: usize, col: cells::Col, text: &str) {
        let mut changed = self.row(row).clone();
        if cells::text(&changed, col) == text.trim() {
            return;
        }
        cells::set(&mut changed, col, text);
        let id = changed.id;
        if changed.same_content(&self.rows[row]) {
            self.edits.remove(&id);
        } else {
            self.edits.insert(id, changed);
        }
        self.errors.remove(&id);
    }

    // ----- Editing -----

    fn begin_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(row), col) = (self.cursor_row(), COLS[self.cursor.1]) else {
            return;
        };
        if !col.editable() {
            return;
        }
        let text = cells::text(self.row(row), col);
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.editing = true;
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Keeps what was typed in the cell being edited.
    fn commit(&mut self, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        self.editing = false;
        if let Some(row) = self.cursor_row() {
            let text = self.input.read(cx).value().to_string();
            self.set_cell(row, COLS[self.cursor.1], &text);
        }
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Moves the cursor, keeping what was typed, and leaves the keyboard to the table.
    fn go(&mut self, mv: Move, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(cx);
        self.cursor = next_cell(self.cursor, mv, self.visible.len(), COLS.len());
        self.scroll
            .scroll_to_item(self.cursor.0, ScrollStrategy::Nearest);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn select(
        &mut self,
        at: (usize, usize),
        edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing && self.cursor == at {
            return;
        }
        self.commit(cx);
        self.cursor = at;
        window.focus(&self.focus, cx);
        if edit {
            self.begin_edit(window, cx);
        }
        cx.notify();
    }

    /// Arrows and Enter; Tab, Escape and the shortcut to save are actions (see `bind_keys`).
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing {
            return;
        }
        let mv = match event.keystroke.key.as_str() {
            "up" => Move::Up,
            "down" => Move::Down,
            "left" => Move::Left,
            "right" => Move::Right,
            "enter" => {
                self.begin_edit(window, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        self.go(mv, window, cx);
        cx.stop_propagation();
    }

    fn on_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing {
            self.cancel(window, cx);
        } else {
            cx.propagate();
        }
    }

    // ----- Saving -----

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(cx);
        if self.saving || self.edits.is_empty() {
            return;
        }
        let mut rows: Vec<QuickRow> = self.edits.values().cloned().collect();
        rows.sort_by_key(|row| row.id);
        self.saving = true;
        let catalog = app_state::catalog(cx);
        let running = cx
            .background_executor()
            .spawn(async move { quick_save(&catalog, &rows) });
        cx.spawn_in(window, async move |this, cx| {
            let result = running.await;
            this.update_in(cx, |this, window, cx| {
                this.saved(result, window, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn saved(
        &mut self,
        result: reliure_core::catalog::QuickSaveResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.saving = false;
        for (id, updated_at) in result.rows {
            self.errors.remove(&id);
            if let Some(saved) = self.edits.remove(&id)
                && let Some(loaded) = self.rows.iter_mut().find(|row| row.id == id)
            {
                *loaded = QuickRow {
                    updated_at,
                    ..saved
                };
            }
        }
        for (id, failure) in result.errors {
            let message = match failure {
                RowFailure::Conflict => tr("quick.error.conflict").to_string(),
                RowFailure::Other(message) => message,
            };
            self.errors.insert(id, message);
        }
        let count = result.updated.to_string();
        let params = [("count", count.as_str()), ("s", plural(result.updated))];
        window.push_notification(
            Notification::info(tr_args("toast.batchUpdated", &params)),
            cx,
        );
        if result.failed > 0 {
            let failed = result.failed.to_string();
            let params = [("count", failed.as_str()), ("s", plural(result.failed))];
            window.push_notification(Notification::error(tr_args("quick.failures", &params)), cx);
        }
        app_state::reload(cx);
        cx.notify();
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = false;
        self.confirm_reload = false;
        self.edits.clear();
        self.errors.clear();
        self.load(cx);
        window.focus(&self.focus, cx);
    }
}

fn matches_query(row: &QuickRow, query: &str) -> bool {
    [&row.title, &row.authors, &row.series, &row.tags, &row.isbn]
        .iter()
        .any(|field| field.to_lowercase().contains(query))
        || row.id.to_string() == query
}
