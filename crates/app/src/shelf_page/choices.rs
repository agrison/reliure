use gpui_kit::component::IndexPath;
use gpui_kit::component::searchable_list::SearchableListItem;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;

use crate::i18n::tr;

const FIELDS: &[(&str, &str)] = &[
    ("tag", "shelves.field.tag"),
    ("author", "shelves.field.author"),
    ("series", "shelves.field.series"),
    ("language", "shelves.field.language"),
    ("format", "shelves.field.format"),
    ("reading_status", "shelves.field.reading"),
    ("on_device", "shelves.field.onDevice"),
    ("added_within_days", "shelves.field.recentAdded"),
    ("title", "shelves.field.title"),
];

const OPERATORS: &[(&str, &str)] = &[
    ("is", "shelves.operator.is"),
    ("is_not", "shelves.operator.isNot"),
    ("contains", "shelves.operator.contains"),
    ("not_contains", "shelves.operator.notContains"),
    ("exists", "shelves.operator.exists"),
    ("not_exists", "shelves.operator.notExists"),
];

const MODES: &[(&str, &str)] = &[("all", "shelves.allRules"), ("any", "shelves.anyRule")];

pub(super) fn guided(field: &str, operator: &str) -> bool {
    matches!(field, "format" | "reading_status" | "on_device")
        && !matches!(operator, "contains" | "not_contains")
}

pub(super) fn takes_value(field: &str, operator: &str) -> bool {
    matches!(field, "added_within_days" | "on_device")
        || !matches!(operator, "exists" | "not_exists")
}

pub(super) fn placeholder(field: &str) -> SharedString {
    match field {
        "added_within_days" => "30".into(),
        "language" => "fr, en…".into(),
        _ => tr("shelves.value"),
    }
}

#[derive(Clone)]
pub(super) struct Choice {
    value: String,
    title: SharedString,
}

impl SearchableListItem for Choice {
    type Value = String;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }
}

pub(super) type Picker = Entity<SelectState<Vec<Choice>>>;
pub(super) type PickEvent = SelectEvent<Vec<Choice>>;

fn items(options: &[(&str, &str)], current: &str) -> Vec<Choice> {
    let mut items: Vec<_> = options
        .iter()
        .map(|(value, key)| Choice {
            value: (*value).to_owned(),
            title: if key.is_empty() {
                (*value).to_owned().into()
            } else {
                tr(key)
            },
        })
        .collect();
    if !current.is_empty() && !items.iter().any(|item| item.value == current) {
        items.push(Choice {
            value: current.into(),
            title: current.to_owned().into(),
        });
    }
    items
}

fn picker(items: Vec<Choice>, current: &str, window: &mut Window, cx: &mut App) -> Picker {
    let index = items
        .iter()
        .position(|choice| choice.value == current)
        .map(IndexPath::new);
    cx.new(|cx| SelectState::new(items, index, window, cx))
}

pub(super) fn field(current: &str, window: &mut Window, cx: &mut App) -> Picker {
    picker(items(FIELDS, current), current, window, cx)
}

pub(super) fn operator(current: &str, window: &mut Window, cx: &mut App) -> Picker {
    let current = if current.is_empty() { "is" } else { current };
    picker(items(OPERATORS, current), current, window, cx)
}

pub(super) fn mode(match_all: bool, window: &mut Window, cx: &mut App) -> Picker {
    picker(
        items(MODES, ""),
        if match_all { "all" } else { "any" },
        window,
        cx,
    )
}

fn values(field: &str, current: &str) -> Vec<Choice> {
    let options: &[(&str, &str)] = match field {
        "format" => &[("epub", ""), ("pdf", "")],
        "reading_status" => &[
            ("unread", "shelves.reading.unread"),
            ("reading", "nav.reading"),
            ("complete", "nav.complete"),
            ("abandoned", "nav.abandoned"),
        ],
        "on_device" => &[
            ("present", "view.filter.onDevice"),
            ("absent", "view.filter.offDevice"),
            ("unknown", "shelves.device.unknown"),
        ],
        _ => &[],
    };
    items(options, current)
}

pub(super) fn value(field: &str, current: &str, window: &mut Window, cx: &mut App) -> Picker {
    picker(values(field, current), current, window, cx)
}

pub(super) fn reset_value(
    select: &Picker,
    field: &str,
    current: &str,
    window: &mut Window,
    cx: &mut App,
) {
    select.update(cx, |state, cx| {
        state.set_items(values(field, current), window, cx);
        state.set_selected_value(&current.to_owned(), window, cx);
    });
}

pub(super) fn selected<'a>(picker: &'a Picker, cx: &'a App) -> &'a str {
    picker.read(cx).selected_value().map_or("", String::as_str)
}
