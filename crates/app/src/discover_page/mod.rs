//! The "Discover" page: free ebooks from Project Gutenberg and Standard Ebooks. The catalogues
//! are read and searched in the background; the covers are downloaded as they are needed; "Add"
//! downloads the EPUB and imports it like any other file.

mod render;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use gpui_kit::component::IndexPath;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::searchable_list::SearchableListItem;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use reliure_core::discover::{Book, Discover, Origin, Page, Query, Source};
use reliure_core::library::{self, ImportConfig, ImportMode};
use reliure_core::metadata::Client;

use crate::app_state;
use crate::cover_cache::image_from_bytes;
use crate::i18n::tr;

/// A catalogue that takes longer than this to answer gets an explanation.
const SLOW_AFTER: Duration = Duration::from_secs(4);
/// `(code, translation key)`; an empty code is any language.
const LANGUAGES: [(&str, &str); 6] = [
    ("fr", "language.fr"),
    ("en", "language.en"),
    ("es", "language.es"),
    ("de", "language.de"),
    ("it", "language.it"),
    ("", "discover.language.all"),
];
const SOURCES: [(&str, &str); 3] = [
    ("all", "discover.source.all"),
    ("gutenberg", "discover.source.gutenberg"),
    ("standardebooks", "discover.source.standardebooks"),
];

/// What happened to the "Add" of one card. It survives a change of page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Add {
    Adding,
    Added,
    Duplicate,
    Failed,
}

#[derive(Clone)]
struct Choice {
    value: &'static str,
    title: SharedString,
}

impl SearchableListItem for Choice {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &&'static str {
        &self.value
    }
}

type Picker = Entity<SelectState<Vec<Choice>>>;

fn picker(
    options: &[(&'static str, &str)],
    current: &str,
    window: &mut Window,
    cx: &mut Context<DiscoverPage>,
) -> Picker {
    let items: Vec<Choice> = options
        .iter()
        .map(|(value, key)| Choice {
            value,
            title: tr(key),
        })
        .collect();
    let index = options
        .iter()
        .position(|(v, _)| *v == current)
        .map(IndexPath::new);
    cx.new(|cx| SelectState::new(items, index, window, cx))
}

pub struct DiscoverPage {
    discover: Arc<Discover>,
    client: Arc<Client>,
    query: Entity<InputState>,
    language: Picker,
    source: Picker,
    /// `None` until the first answer.
    result: Option<Page>,
    error: Option<String>,
    searching: bool,
    /// The search has been running for a while: the catalogue is probably being downloaded.
    slow: bool,
    /// Searches started so far: an older answer is ignored.
    generation: u64,
    thumbs: HashMap<String, Arc<Image>>,
    requested: HashSet<String>,
    adds: HashMap<(Origin, String), Add>,
    _subs: Vec<Subscription>,
}

impl DiscoverPage {
    pub fn new(config_dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(tr("discover.searchPlaceholder"), window, cx);
            state
        });
        let language = picker(&LANGUAGES, "fr", window, cx);
        let source = picker(&SOURCES, "all", window, cx);
        let subs = vec![
            cx.subscribe_in(&query, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.search(1, window, cx);
                }
            }),
            cx.subscribe_in(
                &language,
                window,
                |this, _, _: &SelectEvent<Vec<Choice>>, window, cx| this.search(1, window, cx),
            ),
            cx.subscribe_in(
                &source,
                window,
                |this, _, _: &SelectEvent<Vec<Choice>>, window, cx| this.source_changed(window, cx),
            ),
        ];
        let mut page = DiscoverPage {
            discover: Arc::new(Discover::new(config_dir.join("discover"))),
            client: Arc::new(Client::new()),
            query,
            language,
            source,
            result: None,
            error: None,
            searching: false,
            slow: false,
            generation: 0,
            thumbs: HashMap::new(),
            requested: HashSet::new(),
            adds: HashMap::new(),
            _subs: subs,
        };
        page.search(1, window, cx);
        page
    }

    fn selected(picker: &Picker, cx: &App) -> &'static str {
        picker.read(cx).selected_value().copied().unwrap_or("")
    }

    /// Standard Ebooks has English books only: French would find nothing.
    fn source_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if Self::selected(&self.source, cx) == "standardebooks"
            && Self::selected(&self.language, cx) == "fr"
        {
            // The language change searches by itself.
            self.language
                .update(cx, |state, cx| state.set_selected_value(&"en", window, cx));
        } else {
            self.search(1, window, cx);
        }
    }

    fn current_query(&self, page: usize, cx: &App) -> Query {
        Query {
            source: match Self::selected(&self.source, cx) {
                "gutenberg" => Source::Gutenberg,
                "standardebooks" => Source::StandardEbooks,
                _ => Source::All,
            },
            search: self.query.read(cx).value().trim().to_string(),
            languages: vec![Self::selected(&self.language, cx).to_string()],
            page,
        }
    }

    fn search(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.current_query(page, cx);
        self.generation += 1;
        let generation = self.generation;
        self.searching = true;
        self.slow = false;
        self.error = None;
        cx.notify();
        let discover = Arc::clone(&self.discover);
        let running = cx
            .background_executor()
            .spawn(async move { discover.search(&query) });
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SLOW_AFTER).await;
            this.update(cx, |this, cx| {
                if this.generation == generation && this.searching {
                    this.slow = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let answer = running.await;
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.searching = false;
                this.slow = false;
                match answer {
                    Ok(result) => {
                        this.result = Some(result);
                        this.fetch_covers(window, cx);
                    }
                    Err(error) => {
                        log::warn!("discover search failed: {error:#}");
                        this.result = None;
                        this.error = Some(format!("{error:#}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Downloads the covers of the page that were not seen yet.
    fn fetch_covers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let urls: Vec<String> = self
            .result
            .iter()
            .flat_map(|page| page.books.iter())
            .map(|book| book.cover_url.clone())
            .filter(|url| !url.is_empty())
            .collect();
        for url in urls {
            if !self.requested.insert(url.clone()) {
                continue;
            }
            let client = Arc::clone(&self.client);
            let fetched = url.clone();
            let running = cx
                .background_executor()
                .spawn(async move { client.fetch_image(&fetched) });
            cx.spawn_in(window, async move |this, cx| {
                let Some(image) = running.await.ok().and_then(image_from_bytes) else {
                    return;
                };
                this.update(cx, |this, cx| {
                    this.thumbs.insert(url, image);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Downloads the EPUB and imports it, always by copy: the downloaded file goes away.
    fn add(&mut self, book: Book, window: &mut Window, cx: &mut Context<Self>) {
        let key = (book.origin, book.id.clone());
        if matches!(
            self.adds.get(&key),
            Some(Add::Adding | Add::Added | Add::Duplicate)
        ) {
            return;
        }
        self.adds.insert(key.clone(), Add::Adding);
        cx.notify();
        let settings = app_state::settings(cx);
        let covers_dir = reliure_core::paths::covers_dir().unwrap_or_default();
        let config = ImportConfig::new(
            ImportMode::Copy,
            PathBuf::from(&settings.library_dir),
            covers_dir,
        );
        let (db, discover) = (app_state::db(cx), Arc::clone(&self.discover));
        let running = cx.background_executor().spawn(async move {
            let file = discover.download(&book)?;
            let never = AtomicBool::new(false);
            let summary =
                library::import(&db, &config, vec![file.path().to_owned()], &never, |_| {});
            anyhow::Ok(summary)
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = running.await;
            this.update(cx, |this, cx| {
                let state = match outcome {
                    Ok(summary) if summary.imported + summary.attached > 0 => Add::Added,
                    Ok(summary) if summary.duplicates > 0 => Add::Duplicate,
                    Ok(_) => Add::Failed,
                    Err(error) => {
                        log::warn!("discover download failed: {error:#}");
                        Add::Failed
                    }
                };
                this.adds.insert(key, state);
                if state == Add::Added {
                    app_state::reload(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Drop for DiscoverPage {
    /// The parsed catalogues are big: they are read again (from the files) on the next visit.
    fn drop(&mut self) {
        self.discover.release();
    }
}
