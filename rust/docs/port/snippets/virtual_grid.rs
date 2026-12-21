// Référence du port : compilée (cargo check) contre gpui-kit 1.0, pas encore regardée à l'écran.
// Montre : grille virtualisée, dépôt de fichiers, champ de recherche, évènements venant d'un thread.
extern crate gpui_kit as gpui;
mod cover_cache;
mod icons;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, TitleBar, h_flex, v_flex};
use gpui_kit::*;
use std::path::PathBuf;
use std::rc::Rc;

enum AppEvent {
    Progress(usize),
}
const CARD_W: f32 = 166.;
const ROW_H: f32 = 320.;

struct Grid {
    covers: Rc<Vec<(SharedString, PathBuf)>>,
    cache: Entity<cover_cache::CoverCache>,
    scroll: UniformListScrollHandle,
    search: Entity<InputState>,
    done: usize,
    drop_hover: bool,
    _subs: Vec<Subscription>,
}
impl Grid {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Rechercher…"));
        let sub = cx.subscribe_in(&search, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.done += 1;
                cx.notify();
            }
        });
        let (tx, rx) = async_channel::unbounded::<AppEvent>();
        std::thread::spawn(move || {
            for i in 0..3 {
                let _ = tx.send_blocking(AppEvent::Progress(i));
            }
        });
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                let alive = this.update(cx, |this, cx| {
                    let AppEvent::Progress(n) = event;
                    this.done = n;
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Grid {
            covers: Rc::new(Vec::new()),
            cache: cover_cache::CoverCache::new(300, cx),
            scroll: UniformListScrollHandle::new(),
            search,
            done: 0,
            drop_hover: false,
            _subs: vec![sub],
        }
    }
}
impl Render for Grid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width) - 244.;
        let columns = ((width / CARD_W) as usize).max(1);
        let covers = self.covers.clone();
        let rows = covers.len().div_ceil(columns);
        let cache = self.cache.clone();
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .id("grid-root")
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.done = paths.paths().len();
                this.drop_hover = false;
                cx.notify();
            }))
            .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .child(TitleBar::new().child(h_flex().child("Reliure")))
            .child(Input::new(&self.search))
            .child(
                uniform_list("books", rows, move |range, _window, cx| {
                    range
                        .map(|row| {
                            let first = row * columns;
                            let last = (first + columns).min(covers.len());
                            h_flex()
                                .h(px(ROW_H))
                                .gap_4()
                                .children((first..last).map(|ix| {
                                    let (title, path) = &covers[ix];
                                    v_flex()
                                        .id(ix)
                                        .w(px(148.))
                                        .cursor_pointer()
                                        .on_click(|_, _, _| {})
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(222.))
                                                .rounded(px(8.))
                                                .overflow_hidden()
                                                .bg(cx.theme().secondary)
                                                .child(
                                                    img(path.clone())
                                                        .image_cache(&cache)
                                                        .size_full()
                                                        .object_fit(ObjectFit::Cover)
                                                        .with_fallback(|| {
                                                            div().child("?").into_any_element()
                                                        }),
                                                ),
                                        )
                                        .child(div().truncate().text_sm().child(title.clone()))
                                }))
                        })
                        .collect::<Vec<_>>()
                })
                .track_scroll(&self.scroll)
                .flex_1(),
            )
    }
}
fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(TitleBar::window_options(), cx, |window, cx| {
                cx.new(|cx| Grid::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
