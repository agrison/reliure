//! Drawing of the viewer window: toolbar, pages (or the scrolled chapter), footer.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _,
};
use gpui_kit::component::{TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::slider::Slider;

use super::page::{self, Clicked, Draw, Frame, Look, Mark, OnLink, PageColors, PageStyle};
use super::paginate::Page;
use super::side::{self, Side};
use super::{Mode, NextChapter, Popup, PreviousChapter, ViewerWindow, settings_panel, spoken};
use crate::i18n::{tr, tr_args};
use reliure_core::viewer::document::Document;

/// Heights of what surrounds the page: title bar, toolbar, footer.
const TITLE_BAR: f32 = 34.;
const TOOLBAR: f32 = 40.;
const FOOTER: f32 = 32.;
/// Margins around the text of a page.
const MARGIN_X: f32 = 48.;
const MARGIN_Y: f32 = 36.;
/// Narrowest column for two pages side by side.
const SPREAD_COLUMN: f32 = 420.;

/// Column width, page height and pages side by side for this window size.
fn geometry(
    viewport: Size<Pixels>,
    style: &PageStyle,
    side_panel: f32,
    two_pages: bool,
) -> (f32, f32, usize) {
    let width = f32::from(viewport.width) - side_panel;
    let height = f32::from(viewport.height);
    let page_height = (height - TITLE_BAR - TOOLBAR - FOOTER - 2. * MARGIN_Y)
        .floor()
        .max(80.);
    let available = width - 2. * MARGIN_X;
    if two_pages && available >= 2. * SPREAD_COLUMN + MARGIN_X {
        let column = ((available - MARGIN_X) / 2.)
            .min(style.column_width)
            .floor();
        (column, page_height, 2)
    } else {
        (
            available.min(style.column_width).max(120.).floor(),
            page_height,
            1,
        )
    }
}

impl Render for ViewerWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = crate::app_state::settings(cx).viewer.clone();
        let colors = PageColors::new(&settings.page_theme, cx);
        // The window around the page keeps the interface colours and font.
        let ui = PageColors::new("theme", cx);
        let ui_font = cx.theme().font_family.clone();
        self.style = PageStyle::new(&settings, cx);
        self.switch_mode(Mode::from_code(&settings.mode));
        let side_panels = if self.side.is_some() { side::WIDTH } else { 0. }
            + if self.show_settings {
                settings_panel::WIDTH
            } else {
                0.
            };
        let (column, page_height, spread) = geometry(
            window.viewport_size(),
            &self.style,
            side_panels,
            settings.two_pages && self.mode == Mode::Paged,
        );
        let frame = Frame {
            column,
            page_height,
        };
        self.ensure_pages(frame, spread, window, cx);
        if self.doc.is_some() {
            self.sync_slider(window, cx);
            self.remember(cx);
        }
        let weak = cx.entity().downgrade();
        let on_link: OnLink = Rc::new(move |clicked, _, cx| {
            weak.update(cx, |this, cx| match clicked {
                Clicked::Link { href, noteref } => this.follow(href, noteref, cx),
                Clicked::Note(text) => {
                    this.popup = Some(Popup::Note(text));
                    cx.notify();
                }
            })
            .ok();
        });
        let page = match (&self.doc, &self.error) {
            (_, Some(error)) => centered(tr_args("viewer.error", &[("error", error)]), &colors),
            (Some(doc), None) => match self.mode {
                Mode::Paged => {
                    self.spread_element(doc.clone(), frame, &colors, &on_link, window, cx)
                }
                Mode::Scroll => self.scroll_element(doc.clone(), frame, &colors, &on_link),
            },
            (None, None) => centered(tr("viewer.opening"), &colors),
        };
        let content = h_flex()
            .size_full()
            .when_some(self.side, |row, which| {
                row.child(self.side_panel(which, &ui, cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .bg(colors.background)
                    .text_color(colors.text)
                    .font_family(self.style.font_family.clone())
                    .text_size(px(self.style.font_size))
                    .child(page)
                    .children(self.popup_element(&ui, cx)),
            )
            .when(self.show_settings, |row| {
                row.child(self.settings_panel(&settings, &ui, cx))
            });
        v_flex()
            .id("viewer")
            .role(Role::Document)
            .aria_label(self.title.clone())
            .key_context("Viewer")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::next_page))
            .on_action(cx.listener(Self::previous_page))
            .on_action(cx.listener(Self::next_chapter))
            .on_action(cx.listener(Self::previous_chapter))
            .on_action(cx.listener(Self::close_overlay))
            .on_action(cx.listener(Self::increase_font))
            .on_action(cx.listener(Self::decrease_font))
            .on_action(cx.listener(Self::reset_font))
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::find_in_book))
            .on_action(cx.listener(Self::toggle_bookmark))
            .on_action(cx.listener(Self::go_back_action))
            .size_full()
            .bg(ui.background)
            .text_color(ui.text)
            .font_family(ui_font)
            .child(TitleBar::new())
            .child(self.toolbar(&ui, cx))
            .child(div().flex_1().min_h_0().child(content))
            .when(self.doc.is_some(), |d| d.child(self.footer(&ui)))
    }
}

impl ViewerWindow {
    /// What to mark in the chapter shown, by block: the search hit and the highlights.
    fn chapter_marks(&self) -> Rc<HashMap<usize, Vec<Mark>>> {
        let mut marks: HashMap<usize, Vec<Mark>> = self.highlight_marks(self.chapter);
        if let Some((chapter, block, range)) = &self.highlight
            && *chapter == self.chapter
        {
            marks.entry(*block).or_default().push(Mark {
                range: range.clone(),
                look: Look::Hit,
                note: None,
            });
        }
        Rc::new(marks)
    }

    /// The page(s) shown, with click zones on the sides and the wheel turning pages.
    fn spread_element(
        &self,
        doc: std::sync::Arc<Document>,
        frame: Frame,
        colors: &PageColors,
        on_link: &OnLink,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pages = (self.page..self.page + self.spread).filter_map(|i| self.pages.get(i));
        let marks = self.chapter_marks();
        let mut row = h_flex()
            .size_full()
            .justify_center()
            .items_start()
            .pt(px(MARGIN_Y))
            .gap(px(MARGIN_X));
        for page in pages {
            let draw = Draw {
                style: &self.style,
                colors,
                frame,
                pictures: &self.pictures,
                on_link: Some(on_link),
            };
            row = row.child(page_element(page, &doc, draw, &marks, window));
        }
        div()
            .id("pages")
            .size_full()
            .relative()
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                let main = if delta.y.abs() >= delta.x.abs() {
                    delta.y
                } else {
                    delta.x
                };
                this.on_wheel(f32::from(main), cx);
            }))
            .child(row)
            // A click on the left or right edge of the window turns the page.
            .child(
                zone("previous-zone", "viewer.previousPage", true)
                    .on_click(cx.listener(|this, _, _, cx| this.turn(false, cx))),
            )
            .child(
                zone("next-zone", "viewer.nextPage", false)
                    .on_click(cx.listener(|this, _, _, cx| this.turn(true, cx))),
            )
            .into_any_element()
    }

    fn scroll_element(
        &self,
        doc: std::sync::Arc<Document>,
        frame: Frame,
        colors: &PageColors,
        on_link: &OnLink,
    ) -> AnyElement {
        let (style, colors, on_link) = (self.style.clone(), *colors, on_link.clone());
        let pictures = self.pictures.clone();
        let marks = self.chapter_marks();
        list(self.list.clone(), move |index, window, _| {
            let Some(block) = doc.blocks.get(index) else {
                return div().into_any_element();
            };
            let marks = marks.get(&index).map_or(&[][..], Vec::as_slice);
            let id = index << 12;
            let row = div()
                .w_full()
                .flex()
                .justify_center()
                .px(px(MARGIN_X))
                .child(
                    div()
                        .w_full()
                        .max_w(px(style.column_width))
                        .when(index == 0, |d| d.pt(px(MARGIN_Y)))
                        .when(index + 1 == doc.blocks.len(), |d| d.pb_16())
                        .child(page::block(
                            id,
                            block,
                            Draw {
                                style: &style,
                                colors: &colors,
                                frame,
                                pictures: &pictures,
                                on_link: Some(&on_link),
                            },
                            marks,
                        )),
                );
            if window.is_a11y_active() {
                let clickable = page::clickable(block, marks);
                return spoken::exposed(row, id, block, spoken::whole(block), clickable)
                    .into_any_element();
            }
            row.into_any_element()
        })
        .size_full()
        .into_any_element()
    }

    fn toolbar(&self, colors: &PageColors, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.linear.iter().filter(|l| **l).count();
        let current = self.linear[..self.chapter.min(self.linear.len())]
            .iter()
            .filter(|l| **l)
            .count()
            + 1;
        let chapter_title = self
            .doc
            .as_ref()
            .and_then(|d| d.title.clone())
            .unwrap_or_else(|| self.title.to_string());
        let mode_button = |id: &'static str, mode: Mode, icon: Icon, label: &'static str| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .tooltip(tr(label))
                .selected(self.mode == mode)
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
        };
        h_flex()
            .flex_none()
            .h(px(TOOLBAR))
            .px_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(colors.border)
            .child(
                Button::new("toc")
                    .ghost()
                    .small()
                    .icon(Icon::new(gpui_kit::assets::IconName::List))
                    .tooltip(tr("viewer.toc"))
                    .selected(self.side == Some(Side::Toc))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_side(Side::Toc, cx))),
            )
            .when(!self.history.is_empty(), |bar| {
                bar.child(
                    Button::new("back")
                        .ghost()
                        .small()
                        .label(tr("viewer.back"))
                        .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
                )
            })
            .child(
                Button::new("previous-chapter")
                    .ghost()
                    .small()
                    .label("‹")
                    .accessibility_label(tr("viewer.previousChapter"))
                    .tooltip(tr("viewer.previousChapter"))
                    .disabled(self.neighbour(false).is_none())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.previous_chapter(&PreviousChapter, window, cx)
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(colors.muted)
                    .text_center()
                    .child(Text::new("chapter-title".into(), chapter_title.into())),
            )
            .when(total > 0, |bar| {
                bar.child(div().text_xs().text_color(colors.muted).child(tr_args(
                    "viewer.chapterOf",
                    &[("n", &current.to_string()), ("total", &total.to_string())],
                )))
            })
            .child(
                Button::new("next-chapter")
                    .ghost()
                    .small()
                    .label("›")
                    .accessibility_label(tr("viewer.nextChapter"))
                    .tooltip(tr("viewer.nextChapter"))
                    .disabled(self.neighbour(true).is_none())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.next_chapter(&NextChapter, window, cx)
                    })),
            )
            .child(
                Button::new("search")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Search))
                    .tooltip(tr("viewer.search"))
                    .selected(self.side == Some(Side::Search))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.side == Some(Side::Search) {
                            this.toggle_side(Side::Search, cx);
                        } else {
                            this.find_in_book(&super::FindInBook, window, cx);
                        }
                    })),
            )
            .child({
                let marked = self.has_bookmark_here();
                Button::new("bookmark")
                    .ghost()
                    .small()
                    .icon(Icon::new(if marked {
                        gpui_kit::assets::IconName::BookmarkCheck
                    } else {
                        gpui_kit::assets::IconName::Bookmark
                    }))
                    .tooltip(tr(if marked {
                        "viewer.removeBookmark"
                    } else {
                        "viewer.addBookmark"
                    }))
                    .selected(marked)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_bookmark(&super::ToggleBookmark, window, cx)
                    }))
            })
            .child(
                Button::new("reading-settings")
                    .ghost()
                    .small()
                    .label("Aa")
                    .accessibility_label(tr("viewer.settings"))
                    .tooltip(tr("viewer.settings"))
                    .selected(self.show_settings)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_settings = !this.show_settings;
                        cx.notify();
                    })),
            )
            .child(mode_button(
                "mode-paged",
                Mode::Paged,
                Icon::new(IconName::BookOpen),
                "viewer.paged",
            ))
            .child(mode_button(
                "mode-scroll",
                Mode::Scroll,
                Icon::new(gpui_kit::assets::IconName::Rows3),
                "viewer.scroll",
            ))
    }

    /// Progress slider through the whole book, page of the chapter and percentage.
    fn footer(&self, colors: &PageColors) -> impl IntoElement {
        let total = self.pages.len();
        let last = (self.page + self.spread).min(total);
        let shown = if last > self.page + 1 {
            format!("{}–{last}", self.page + 1)
        } else {
            (self.page + 1).to_string()
        };
        let percent = format!("{} %", (self.progress() * 100.).round() as u32);
        h_flex()
            .flex_none()
            .h(px(FOOTER))
            .px(px(MARGIN_X))
            .gap_4()
            .items_center()
            .text_xs()
            .text_color(colors.muted)
            .child(
                div().flex_1().child(
                    Slider::new(&self.slider)
                        .horizontal()
                        .accessibility_label(tr("viewer.progress")),
                ),
            )
            // Not while a long chapter is still being cut into pages.
            .when(
                self.mode == Mode::Paged && total > 0 && self.measuring.is_none(),
                |d| {
                    let pages = tr_args(
                        "viewer.pageOf",
                        &[("n", &shown), ("total", &total.to_string())],
                    );
                    d.child(Text::new("page-of".into(), pages))
                },
            )
            .child(
                div()
                    .w(px(40.))
                    .text_right()
                    .child(Text::new("percent".into(), percent.into())),
            )
    }

    /// A note, or the question before opening an external link, over the bottom of the page.
    fn popup_element(&self, colors: &PageColors, cx: &mut Context<Self>) -> Option<AnyElement> {
        let popup = self.popup.clone()?;
        let theme = cx.theme().clone();
        let close = Button::new("popup-close")
            .ghost()
            .small()
            .label(tr("common.close"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.popup = None;
                cx.notify();
            }));
        let body = match popup {
            Popup::Note(text) => v_flex()
                .gap_3()
                .child(
                    div()
                        .text_size(px(self.style.font_size * 0.9))
                        .child(Text::new("note".into(), text)),
                )
                .child(h_flex().justify_end().child(close)),
            Popup::External(url) => v_flex()
                .gap_3()
                .child(Text::new("open-link".into(), tr("viewer.openLink")))
                .child(
                    div()
                        .text_sm()
                        .text_color(colors.muted)
                        .truncate()
                        .child(Text::new("url".into(), url.clone().into())),
                )
                .child(
                    h_flex().justify_end().gap_2().child(close).child(
                        Button::new("popup-open")
                            .primary()
                            .small()
                            .label(tr("viewer.openInBrowser"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.open_url(&url);
                                this.popup = None;
                                cx.notify();
                            })),
                    ),
                ),
        };
        Some(
            div()
                .absolute()
                .bottom(px(16.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .px_6()
                .child(
                    div()
                        .id("popup")
                        .occlude()
                        .w_full()
                        .max_w(px(560.))
                        .max_h(px(320.))
                        .overflow_y_scrollbar()
                        .p_4()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.popover)
                        .text_color(theme.popover_foreground)
                        .font_family(theme.font_family.clone())
                        .text_size(px(14.))
                        .shadow_lg()
                        .child(body),
                )
                .into_any_element(),
        )
    }
}

/// One page: each slice shows its block clipped to the lines that belong on this page.
fn page_element(
    page: &Page,
    doc: &Document,
    draw: Draw,
    marks: &HashMap<usize, Vec<Mark>>,
    window: &Window,
) -> impl IntoElement {
    v_flex()
        .flex_none()
        .w(px(draw.frame.column))
        .h(px(draw.frame.page_height))
        .overflow_hidden()
        .children(page.slices.iter().filter_map(|slice| {
            let block = doc.blocks.get(slice.block)?;
            let marks = marks.get(&slice.block).map_or(&[][..], Vec::as_slice);
            let id = (slice.block << 12) | (slice.first_line & 0xfff);
            let part = div()
                .flex_none()
                .w_full()
                .h(px(slice.height))
                .overflow_hidden()
                .child(
                    div()
                        .w_full()
                        .mt(px(-slice.skip))
                        .child(page::block(id, block, draw, marks)),
                );
            if !window.is_a11y_active() {
                return Some(part.into_any_element());
            }
            let text = spoken::on_page(block, slice, draw.style, draw.frame, window.text_system());
            let clickable = page::clickable(block, marks);
            Some(spoken::exposed(part, id, block, text, clickable).into_any_element())
        }))
}

/// An invisible strip on one side of the page that turns it when clicked.
fn zone(id: &'static str, label: &str, left: bool) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(tr(label))
        .absolute()
        .top_0()
        .bottom_0()
        .w(relative(0.12))
        .when(left, |d| d.left_0())
        .when(!left, |d| d.right_0())
        .cursor_pointer()
}

fn centered(text: impl Into<SharedString>, colors: &PageColors) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px_8()
        .text_center()
        .text_color(colors.muted)
        .child(text.into())
        .into_any_element()
}
