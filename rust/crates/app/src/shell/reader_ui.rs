use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex,
};
use gpui_kit::*;
use reliure_core::shelves::DevicePresence;

use super::{Shell, dot};
use crate::i18n::{tr, tr_args};
use crate::{app_state, nav::Route, reader};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ReaderFilter {
    #[default]
    All,
    Present,
    Absent,
}

impl ReaderFilter {
    pub fn matches(self, presence: DevicePresence) -> bool {
        match self {
            Self::All => true,
            Self::Present => presence == DevicePresence::Present,
            Self::Absent => presence == DevicePresence::Absent,
        }
    }

    fn label(self) -> SharedString {
        tr(match self {
            Self::All => "view.filter.all",
            Self::Present => "view.filter.onDevice",
            Self::Absent => "view.filter.offDevice",
        })
    }
}

impl Shell {
    pub(super) fn reader_footer(&self, cx: &App) -> Option<Div> {
        let reader = reader::state(cx);
        let address = reader.address.as_ref()?;
        let (color, label, tip) = if let Some(device) = &reader.device {
            (
                cx.theme().success,
                SharedString::from(device.clone()),
                tr_args("nav.reader.connectedTitle", &[("device", device)]),
            )
        } else {
            (
                cx.theme().muted_foreground,
                tr_args("nav.reader.status", &[("status", address)]),
                tr("nav.reader.waitingTitle"),
            )
        };
        Some(
            h_flex().gap_1().px_2().child(dot(color)).child(
                Button::new("sidebar-reader")
                    .small()
                    .ghost()
                    .max_w(px(200.))
                    .child(div().truncate().child(label))
                    .tooltip(tip)
                    .on_click({
                        let address = address.clone();
                        move |_, _, cx| crate::opds::copy(&address, cx)
                    }),
            ),
        )
    }

    pub(super) fn reader_filter_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let reader = reader::state(cx);
        if !matches!(self.route, Route::Books(_))
            || reader.device.is_none() && app_state::settings(cx).last_device_name.is_empty()
        {
            return None;
        }
        let selected = self.reader_filter;
        let shell = cx.weak_entity();
        Some(
            Button::new("reader-filter")
                .small()
                .ghost()
                .icon(Icon::new(IconName::ChevronDown))
                .label(selected.label())
                .tooltip(tr("view.filter.aria"))
                .dropdown_menu(move |mut menu, _, _| {
                    for filter in [
                        ReaderFilter::All,
                        ReaderFilter::Present,
                        ReaderFilter::Absent,
                    ] {
                        let shell = shell.clone();
                        menu = menu.item(
                            PopupMenuItem::new(filter.label())
                                .checked(filter == selected)
                                .on_click(move |_, _, cx| {
                                    shell
                                        .update(cx, |this, cx| this.set_reader_filter(filter, cx))
                                        .ok();
                                }),
                        );
                    }
                    menu
                })
                .into_any_element(),
        )
    }

    pub(super) fn set_reader_filter(&mut self, filter: ReaderFilter, cx: &mut Context<Self>) {
        self.reader_filter = filter;
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.rebuild(cx);
    }

    pub(super) fn reader_progress(&self, cx: &App) -> Option<Div> {
        let progress = reader::state(cx).progress.as_ref()?;
        let theme = cx.theme();
        let text = if progress.done == 0 {
            tr("view.sending")
        } else {
            tr_args(
                "toast.sendProgress",
                &[
                    ("done", &progress.done.to_string()),
                    ("total", &progress.total.to_string()),
                    ("title", &progress.title),
                    ("failed", ""),
                ],
            )
        };
        Some(
            div()
                .flex_none()
                .px_4()
                .py_2()
                .text_sm()
                .bg(theme.primary.opacity(0.08))
                .truncate()
                .child(text),
        )
    }

    pub(super) fn send_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        let reader = reader::state(cx);
        let device = reader.device.as_ref()?;
        let label = if reader.progress.is_some() {
            tr("view.sending")
        } else {
            tr_args("view.sendToReader", &[("device", device)])
        };
        Some(
            Button::new("send-reader")
                .small()
                .primary()
                .max_w(px(200.))
                .child(div().truncate().child(label.clone()))
                .tooltip(label)
                .disabled(reader.busy || reader.progress.is_some())
                .on_click(cx.listener(|this, _, _, cx| {
                    if reader::send(cx, this.selected_in_order()) {
                        this.selection.clear();
                        cx.notify();
                    }
                })),
        )
    }
}
