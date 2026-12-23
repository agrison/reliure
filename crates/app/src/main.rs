//! Reliure desktop application (GPUI). Start with `RUST.md` at the repository root.

// Windows: no console window next to the app (release builds; debug builds keep it for the logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// GPUI derive macros (`actions!`…) generate `gpui::…` paths: this alias makes them resolve
// through gpui-kit, our only GPUI dependency.
extern crate gpui_kit as gpui;

mod annotations_page;
mod app_state;
mod assets;
mod book_detail;
mod cards;
mod cover_cache;
mod dashboard_page;
mod desktop;
mod discover_page;
mod i18n;
mod indexing;
mod koreader;
mod logging;
mod nav;
mod opds;
mod quick_edit;
mod reader;
mod settings_page;
mod shelf_page;
mod shell;
mod startup_error;
mod themes;
mod viewer;
mod watch;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

// Loads `locales/*.yml` at compile time; French is the fallback language.
rust_i18n::i18n!("locales", fallback = "fr");

actions!(
    reliure,
    [
        Quit,
        OpenSettings,
        Import,
        Find,
        GoBack,
        ClearSearch,
        QuickNext,
        QuickPrevious,
        QuickCancel,
        QuickSave
    ]
);

fn main() {
    logging::init();
    let launch = match desktop::parse_arguments(std::env::args().skip(1)) {
        Ok(launch) => launch,
        Err(message) => {
            eprintln!("reliure: {message}");
            eprintln!("{}", desktop::USAGE);
            std::process::exit(2);
        }
    };
    // One Reliure per library: a second launch hands its files to the first and ends.
    let mut listener = None;
    if let desktop::Launch::Library { import } = &launch {
        match desktop::instance::claim(import) {
            desktop::instance::Claim::First(first) => listener = Some(first),
            desktop::instance::Claim::Handed => return,
            desktop::instance::Claim::Alone => {}
        }
    }

    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            viewer::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            // The app ends with its last window.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let pending = match launch {
                desktop::Launch::Viewer(path) => {
                    open_viewer_alone(&path, cx);
                    return;
                }
                desktop::Launch::Library { import } => import,
            };
            match app_state::open() {
                Ok((db, settings)) => {
                    // Language and theme first: the window opens with the right ones.
                    match app_state::init(db, settings, cx) {
                        Ok(events) => {
                            set_app_menus(cx);
                            open_main_window(events, cx);
                            desktop::start(listener, pending, cx);
                        }
                        Err(error) => {
                            log::error!("cannot load the library: {error:#}");
                            set_app_menus(cx);
                            open_startup_error_window(format!("{error:#}"), cx);
                        }
                    }
                }
                Err(error) => {
                    log::error!("cannot start: {error:#}");
                    themes::apply(themes::ThemePreference::System, cx);
                    set_app_menus(cx);
                    open_startup_error_window(format!("{error:#}"), cx);
                }
            }
        });
}

/// The viewer without the library window: the app ends when it is closed.
fn open_viewer_alone(path: &std::path::Path, cx: &mut App) {
    let opened = app_state::open().and_then(|(db, settings)| {
        app_state::init_viewer(db, settings, cx);
        viewer::open_file(path, cx)
    });
    if let Err(error) = opened {
        log::error!("cannot open the viewer: {error:#}");
        if cx.try_global::<app_state::AppData>().is_none() {
            themes::apply(themes::ThemePreference::System, cx);
        }
        open_startup_error_window(format!("{error:#}"), cx);
    }
}

fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1180.), px(760.)),
            cx,
        ))),
        window_min_size: Some(size(px(880.), px(560.))),
        ..TitleBar::window_options()
    }
}

fn open_main_window(events: async_channel::Receiver<app_state::AppEvent>, cx: &mut App) {
    let opened = gpui_kit::open_window(window_options(cx), cx, |window, cx| {
        cx.new(|cx| shell::Shell::new(events, window, cx))
    });
    after_window_opened(opened, cx);
}

/// Shown when the library cannot be opened: the message and where the files are expected.
fn open_startup_error_window(message: String, cx: &mut App) {
    let path = reliure_core::paths::config_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let opened = gpui_kit::open_window(window_options(cx), cx, move |_, cx| {
        cx.new(|_| startup_error::StartupError {
            path: path.into(),
            message: message.into(),
        })
    });
    after_window_opened(opened, cx);
}

/// Opening a window is asynchronous: bring the app to the front once it is shown, quit if it
/// could not be opened.
fn after_window_opened<V: 'static>(
    opened: Task<anyhow::Result<(AnyWindowHandle, Entity<V>)>>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| match opened {
            Ok(_) => {
                log::info!("main window opened");
                cx.activate(true);
            }
            Err(error) => {
                log::error!("failed to open the window: {error:#}");
                cx.quit();
            }
        });
    })
    .detach();
}

/// A shortcut with the main modifier: ⌘ on macOS, Ctrl on Windows and Linux.
macro_rules! primary {
    ($keys:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $keys)
        } else {
            concat!("ctrl-", $keys)
        }
    };
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(primary!("q"), Quit, None),
        KeyBinding::new(primary!(","), OpenSettings, None),
        KeyBinding::new(primary!("o"), Import, None),
        KeyBinding::new(primary!("f"), Find, None),
        KeyBinding::new(primary!("["), GoBack, None),
        // Escape reaches the shell only when the focused widget did not use it.
        KeyBinding::new("escape", ClearSearch, Some("Shell")),
        // The table editor takes these before the window's focus traversal and the shell.
        KeyBinding::new("tab", QuickNext, Some("QuickEdit")),
        KeyBinding::new("shift-tab", QuickPrevious, Some("QuickEdit")),
        KeyBinding::new("escape", QuickCancel, Some("QuickEdit")),
        KeyBinding::new(primary!("s"), QuickSave, Some("QuickEdit")),
    ]);
}

/// Application menu. To call again when the language changes.
fn set_app_menus(cx: &mut App) {
    cx.set_menus([Menu::new("Reliure").items([
        MenuItem::action(i18n::tr("nav.settings"), OpenSettings),
        MenuItem::separator(),
        MenuItem::action(i18n::tr("menu.quit"), Quit),
    ])]);
}
