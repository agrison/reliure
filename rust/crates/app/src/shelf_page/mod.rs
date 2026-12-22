//! The shelf editor keeps an unsaved draft and evaluates its preview outside the UI thread.

mod choices;
mod render;

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use reliure_core::shelves::{self, Rule, SmartShelf};

use crate::app_state::{self, AppData};
use crate::i18n::{plural, tr, tr_args};
use choices::{PickEvent, Picker};

type OpenShelf = Rc<dyn Fn(i64, &mut Window, &mut App)>;

pub struct ShelfPage {
    name: Entity<InputState>,
    mode: Picker,
    rules: Vec<RuleEditor>,
    id: i64,
    position: i64,
    next_rule_id: usize,
    version: u64,
    preview: Option<usize>,
    preview_task: Option<Task<()>>,
    saving: bool,
    error: Option<SharedString>,
    open_shelf: OpenShelf,
    _subscriptions: Vec<Subscription>,
    _mode_subscription: Option<Subscription>,
}

struct RuleEditor {
    id: usize,
    field: Picker,
    operator: Picker,
    text: Entity<InputState>,
    guided_value: Picker,
    _subscriptions: Vec<Subscription>,
}

impl RuleEditor {
    fn rule(&self, cx: &App) -> Rule {
        let field = choices::selected(&self.field, cx);
        Rule {
            field: field.to_owned(),
            operator: choices::selected(&self.operator, cx).to_owned(),
            value: self.text.read(cx).value().to_string(),
        }
    }
}

fn blank_rule() -> Rule {
    Rule {
        field: "tag".into(),
        operator: "is".into(),
        value: String::new(),
    }
}

impl ShelfPage {
    pub fn new(
        open_shelf: impl Fn(i64, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("shelves.namePlaceholder")));
        let subscriptions = vec![
            cx.observe_global::<AppData>(|this, cx| {
                let version = app_state::version(cx);
                if this.version != version {
                    this.version = version;
                    this.refresh_preview(cx);
                }
                cx.notify();
            }),
            cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && this.error.take().is_some() {
                    cx.notify();
                }
            }),
        ];
        let mut page = Self {
            name,
            mode: choices::mode(true, window, cx),
            rules: Vec::new(),
            id: 0,
            position: 0,
            next_rule_id: 0,
            version: app_state::version(cx),
            preview: None,
            preview_task: None,
            saving: false,
            error: None,
            open_shelf: Rc::new(open_shelf),
            _subscriptions: subscriptions,
            _mode_subscription: None,
        };
        page.reset(window, cx);
        page
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(
            SmartShelf {
                match_all: true,
                rules: vec![blank_rule()],
                ..SmartShelf::default()
            },
            window,
            cx,
        );
    }

    fn edit(&mut self, shelf: SmartShelf, window: &mut Window, cx: &mut Context<Self>) {
        self.id = shelf.id;
        self.position = shelf.position;
        self.error = None;
        self.name
            .update(cx, |input, cx| input.set_value(shelf.name, window, cx));
        self.mode = choices::mode(shelf.match_all, window, cx);
        self._mode_subscription = Some(cx.subscribe(&self.mode, |this, _, _: &PickEvent, cx| {
            this.refresh_preview(cx);
        }));
        self.rules.clear();
        for rule in shelf.rules {
            self.push_rule(rule, window, cx);
        }
        self.refresh_preview(cx);
    }

    fn push_rule(&mut self, rule: Rule, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_rule_id;
        self.next_rule_id += 1;
        let field_code = rule.field.trim().to_ascii_lowercase();
        let field = choices::field(&field_code, window, cx);
        let operator = choices::operator(&rule.operator.trim().to_ascii_lowercase(), window, cx);
        let guided_value = choices::value(&field_code, &rule.value, window, cx);
        let text = cx.new(|cx| {
            let mut input =
                InputState::new(window, cx).placeholder(choices::placeholder(&field_code));
            input.set_value(rule.value, window, cx);
            input
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &field,
                window,
                move |this, picker, _: &PickEvent, window, cx| {
                    if let Some(editor) = this.rules.iter().find(|editor| editor.id == id) {
                        let code = choices::selected(picker, cx).to_owned();
                        choices::reset_value(&editor.guided_value, &code, "", window, cx);
                        editor.text.update(cx, |input, cx| {
                            input.set_value("", window, cx);
                            input.set_placeholder(choices::placeholder(&code), window, cx);
                        });
                    }
                    this.refresh_preview(cx);
                },
            ),
            cx.subscribe_in(
                &operator,
                window,
                move |this, picker, _: &PickEvent, window, cx| {
                    if let Some(editor) = this.rules.iter().find(|editor| editor.id == id) {
                        let field = choices::selected(&editor.field, cx).to_owned();
                        if choices::guided(&field, choices::selected(picker, cx)) {
                            let value = editor.text.read(cx).value();
                            choices::reset_value(&editor.guided_value, &field, &value, window, cx);
                        }
                    }
                    this.refresh_preview(cx);
                },
            ),
            cx.subscribe_in(
                &guided_value,
                window,
                move |this, picker, _: &PickEvent, window, cx| {
                    if let Some(editor) = this.rules.iter().find(|editor| editor.id == id) {
                        let value = choices::selected(picker, cx).to_owned();
                        editor
                            .text
                            .update(cx, |input, cx| input.set_value(value, window, cx));
                    }
                    this.refresh_preview(cx);
                },
            ),
            cx.subscribe(&text, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.refresh_preview(cx);
                }
            }),
        ];
        self.rules.push(RuleEditor {
            id,
            field,
            operator,
            text,
            guided_value,
            _subscriptions: subscriptions,
        });
    }

    fn draft(&self, cx: &App) -> SmartShelf {
        SmartShelf {
            id: self.id,
            name: self.name.read(cx).value().to_string(),
            match_all: choices::selected(&self.mode, cx) != "any",
            rules: self.rules.iter().map(|editor| editor.rule(cx)).collect(),
            position: self.position,
            ..SmartShelf::default()
        }
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let shelf = self.draft(cx);
        let library = app_state::library(cx);
        let reader = crate::reader::connected_states(cx);
        self.preview = None;
        self.preview_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let count = cx
                .background_executor()
                .spawn(async move {
                    let presence = reader
                        .as_ref()
                        .and_then(|presence| presence.snapshot(&library));
                    shelves::count(&shelf, &library, presence.as_ref(), jiff::Timestamp::now())
                })
                .await;
            this.update(cx, |this, cx| {
                this.preview = Some(count);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let shelf = self.draft(cx);
        if shelf.name.trim().is_empty() {
            self.error = Some(tr("shelves.nameRequired"));
            cx.notify();
            return;
        }
        self.saving = true;
        self.error = None;
        cx.notify();
        let db = app_state::db(cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move { db.write(|tx| shelves::save(tx, &shelf)) })
                .await;
            cx.update(|window, cx| match saved {
                Ok(saved) => {
                    app_state::reload(cx);
                    app_state::notify(
                        cx,
                        tr_args("toast.shelfSaved", &[("name", &saved.name)]).to_string(),
                        false,
                    );
                    this.update(cx, |this, cx| {
                        this.saving = false;
                        this.edit(saved, window, cx);
                    })
                    .ok();
                }
                Err(error) => {
                    let error = SharedString::from(format!("{error:#}"));
                    this.update(cx, |this, cx| {
                        this.saving = false;
                        this.error = Some(error);
                        cx.notify();
                    })
                    .ok();
                }
            })
            .ok();
        })
        .detach();
    }

    fn confirm_delete(&self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
            let page = page.clone();
            alert
                .title(tr("shelves.deleteTitle"))
                .description(tr("shelves.deleteDescription"))
                .ok_variant(ButtonVariant::Danger)
                .ok_text(tr("common.delete"))
                .cancel_text(tr("common.cancel"))
                .show_cancel(true)
                .on_ok(move |_, window, cx| {
                    page.update(cx, |this, cx| this.delete(id, window, cx)).ok();
                    true
                })
        });
    }

    fn delete(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        cx.notify();
        let db = app_state::db(cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { db.write(|tx| shelves::delete(tx, id)) })
                .await;
            cx.update(|window, cx| {
                if let Err(error) = &result {
                    app_state::notify(cx, format!("{error:#}"), true);
                } else {
                    app_state::reload(cx);
                    app_state::notify(cx, tr("toast.shelfDeleted").to_string(), false);
                }
                this.update(cx, |this, cx| {
                    this.saving = false;
                    if result.is_ok() && this.id == id {
                        this.reset(window, cx);
                    }
                    cx.notify();
                })
                .ok();
            })
            .ok();
        })
        .detach();
    }
}

fn count_label(count: usize) -> SharedString {
    tr_args(
        "shelves.count",
        &[("count", &count.to_string()), ("s", plural(count))],
    )
}
