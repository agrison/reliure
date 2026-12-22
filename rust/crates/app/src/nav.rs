//! Where the user is (route), what the sidebar lists and which books a view shows. Pure
//! functions on the `Library`, so they are tested without a window.

use reliure_core::search::Scope;
use reliure_core::settings::Settings;
use reliure_core::snapshot::{Group, Library, SortBy, Sorting};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingStatus {
    Reading,
    Complete,
    Abandoned,
}

impl ReadingStatus {
    pub const ALL: [ReadingStatus; 3] = [Self::Reading, Self::Complete, Self::Abandoned];

    /// The value stored in `reading_state.status`.
    pub fn code(self) -> &'static str {
        match self {
            Self::Reading => "reading",
            Self::Complete => "complete",
            Self::Abandoned => "abandoned",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Reading => "nav.reading",
            Self::Complete => "nav.complete",
            Self::Abandoned => "nav.abandoned",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    Authors,
    Series,
    Tags,
}

impl GroupKind {
    pub const ALL: [GroupKind; 3] = [Self::Authors, Self::Series, Self::Tags];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Authors => "nav.authors",
            Self::Series => "nav.series",
            Self::Tags => "nav.tags",
        }
    }

    fn without_key(self) -> &'static str {
        match self {
            Self::Authors => "group.withoutAuthor",
            Self::Series => "group.withoutSeries",
            Self::Tags => "group.withoutTag",
        }
    }

    /// The groups of this kind in the library.
    pub fn groups(self, library: &Library) -> &[Group] {
        match self {
            Self::Authors => &library.authors,
            Self::Series => &library.series,
            Self::Tags => &library.tags,
        }
    }

    /// The books list of one group (id 0: books without any).
    pub fn filter(self, id: i64) -> Filter {
        match self {
            Self::Authors => Filter::Author(id),
            Self::Series => Filter::Series(id),
            Self::Tags => Filter::Tag(id),
        }
    }
}

/// Which books a books page lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Book(i64),
    Author(i64),
    Series(i64),
    Tag(i64),
    Status(ReadingStatus),
    Shelf(i64),
}

impl Filter {
    /// Full-text search stays inside the current author, series or tag.
    pub fn scope(self) -> Scope {
        match self {
            Self::Book(id) => Scope::Book(id),
            Self::Author(id) => Scope::Author(id),
            Self::Series(id) => Scope::Series(id),
            Self::Tag(id) => Scope::Tag(id),
            Self::All | Self::Status(_) | Self::Shelf(_) => Scope::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Books(Filter),
    Groups(GroupKind),
    Dashboard,
    QuickEdit,
    Settings,
    Discover,
    Annotations,
    Shelves,
}

impl Route {
    pub const START: Route = Route::Books(Filter::All);

    /// The route named by `RELIURE_START_PAGE` (a development aid).
    pub fn from_name(name: &str) -> Option<Route> {
        Some(match name {
            "all" => Route::START,
            "dashboard" => Route::Dashboard,
            "quickedit" => Route::QuickEdit,
            "settings" => Route::Settings,
            "discover" => Route::Discover,
            "annotations" => Route::Annotations,
            "shelves" => Route::Shelves,
            "authors" => Route::Groups(GroupKind::Authors),
            "series" => Route::Groups(GroupKind::Series),
            "tags" => Route::Groups(GroupKind::Tags),
            _ => return None,
        })
    }

    /// Pages that list books and can be searched.
    pub fn searchable(self) -> bool {
        matches!(self, Route::Books(_) | Route::Groups(_))
    }
}

/// A text of the sidebar: a translation key, or a name that comes from the data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    Key(&'static str),
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// An icon and a label.
    Tool,
    /// A reading-status filter, with a colored dot.
    Status(ReadingStatus),
    Shelf,
    /// Folds or unfolds a group list.
    GroupHead {
        kind: GroupKind,
        open: bool,
    },
    /// One author, series or tag.
    Item,
    /// "-" inside an open group without entries.
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SidebarRow {
    pub kind: RowKind,
    pub label: Label,
    pub count: Option<usize>,
    /// Where the row leads; `None` for rows that only fold or say nothing.
    pub route: Option<Route>,
}

/// Which of the three group lists are unfolded. Authors are by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenGroups {
    pub authors: bool,
    pub series: bool,
    pub tags: bool,
}

impl Default for OpenGroups {
    fn default() -> Self {
        OpenGroups {
            authors: true,
            series: false,
            tags: false,
        }
    }
}

impl OpenGroups {
    pub fn is_open(self, kind: GroupKind) -> bool {
        match kind {
            GroupKind::Authors => self.authors,
            GroupKind::Series => self.series,
            GroupKind::Tags => self.tags,
        }
    }

    pub fn toggle(&mut self, kind: GroupKind) {
        let open = match kind {
            GroupKind::Authors => &mut self.authors,
            GroupKind::Series => &mut self.series,
            GroupKind::Tags => &mut self.tags,
        };
        *open = !*open;
    }
}

fn row(kind: RowKind, label: Label, count: Option<usize>, route: Option<Route>) -> SidebarRow {
    SidebarRow {
        kind,
        label,
        count,
        route,
    }
}

/// Every row of the sidebar, flattened so that one virtual list draws them all.
pub fn sidebar_rows(library: &Library, settings: &Settings, open: OpenGroups) -> Vec<SidebarRow> {
    let tool = |key, count, route| row(RowKind::Tool, Label::Key(key), count, Some(route));
    let mut rows = vec![
        tool("nav.dashboard", None, Route::Dashboard),
        tool("nav.allBooks", Some(library.books.len()), Route::START),
    ];

    let counts = library.status_counts();
    for status in ReadingStatus::ALL {
        let count = counts.get(status.code()).copied().unwrap_or(0);
        if count > 0 {
            let route = Route::Books(Filter::Status(status));
            rows.push(row(
                RowKind::Status(status),
                Label::Key(status.label_key()),
                Some(count),
                Some(route),
            ));
        }
    }

    rows.push(tool("nav.quickEdit", None, Route::QuickEdit));
    if settings.feature_smart_shelves {
        rows.push(tool(
            "nav.shelves",
            Some(library.shelves.len()),
            Route::Shelves,
        ));
        for shelf in &library.shelves {
            let route = Route::Books(Filter::Shelf(shelf.id));
            rows.push(row(
                RowKind::Shelf,
                Label::Text(shelf.name.clone()),
                Some(library.by_shelf(shelf.id).len()),
                Some(route),
            ));
        }
    }
    if settings.feature_discover {
        rows.push(tool("nav.discover", None, Route::Discover));
    }
    let annotations = annotation_total(library);
    if annotations > 0 {
        rows.push(tool(
            "nav.annotations",
            Some(annotations),
            Route::Annotations,
        ));
    }

    for kind in GroupKind::ALL {
        let is_open = open.is_open(kind);
        // The "without" group is for the grouped view only, not for the sidebar.
        let groups: Vec<&Group> = kind.groups(library).iter().filter(|g| g.id != 0).collect();
        rows.push(row(
            RowKind::GroupHead {
                kind,
                open: is_open,
            },
            Label::Key(kind.label_key()),
            Some(groups.len()),
            None,
        ));
        if is_open {
            if groups.is_empty() {
                rows.push(row(RowKind::Empty, Label::Key("common.none"), None, None));
            }
            for group in groups {
                let route = Route::Books(kind.filter(group.id));
                rows.push(row(
                    RowKind::Item,
                    Label::Text(group.name.clone()),
                    Some(group.count),
                    Some(route),
                ));
            }
        }
    }
    rows
}

pub fn annotation_total(library: &Library) -> usize {
    library.annotation_counts.values().sum()
}

/// What a group tile or row shows as its name: the "without" group has no name of its own.
pub fn group_label(kind: GroupKind, group: &Group) -> Label {
    if group.id == 0 {
        Label::Key(kind.without_key())
    } else {
        Label::Text(group.name.clone())
    }
}

/// The sort keys offered for a filter, or none when the view keeps its own order.
pub fn sort_keys(filter: Filter) -> &'static [SortBy] {
    match filter {
        Filter::All => &[SortBy::Title, SortBy::Author, SortBy::Series, SortBy::Added],
        Filter::Status(_) => &[
            SortBy::LastRead,
            SortBy::Title,
            SortBy::Author,
            SortBy::Series,
            SortBy::Added,
        ],
        _ => &[],
    }
}

/// The sorting in effect: the one chosen, else the view's own (title; last read for a status).
pub fn effective_sorting(filter: Filter, chosen: Option<Sorting>) -> Sorting {
    chosen.unwrap_or_else(|| match filter {
        Filter::Status(_) => Sorting::natural(SortBy::LastRead),
        _ => Sorting::natural(SortBy::Title),
    })
}

/// The ids of the books to list. A non-empty search comes in relevance order and replaces the
/// filter (it was already restricted to it); otherwise `chosen` only applies to "all books" and to the reading
/// statuses, the other views keep their own order (series index…).
pub fn visible_books(
    library: &Library,
    filter: Filter,
    chosen: Option<Sorting>,
    search: Option<&[i64]>,
) -> Vec<i64> {
    if let Some(found) = search {
        return found
            .iter()
            .copied()
            .filter(|id| library.book(*id).is_some())
            .collect();
    }
    match filter {
        Filter::All => library.all_by(effective_sorting(filter, chosen)),
        Filter::Book(id) => library.book(id).map(|book| book.id).into_iter().collect(),
        Filter::Author(id) => library.by_author(id),
        Filter::Series(id) => library.by_series(id),
        Filter::Tag(id) => library.by_tag(id),
        Filter::Status(status) => {
            let ids = library.by_status(status.code());
            match chosen {
                Some(sorting) => library.sorted_by(&ids, sorting),
                None => ids,
            }
        }
        Filter::Shelf(id) => library.by_shelf(id).to_vec(),
    }
}

/// When the page being shown has lost its content (the last book read became complete, the
/// last annotation vanished) or was switched off in the settings, where to go instead.
pub fn fallback(library: &Library, settings: &Settings, route: Route) -> Option<Route> {
    let empty = match route {
        // A module the user hid.
        Route::Discover => !settings.feature_discover,
        Route::Shelves => !settings.feature_smart_shelves,
        Route::Books(Filter::Shelf(id)) => {
            !settings.feature_smart_shelves || !library.shelves.iter().any(|shelf| shelf.id == id)
        }
        Route::Books(Filter::Book(id)) => library.book(id).is_none(),
        Route::Books(Filter::Status(status)) => {
            library
                .status_counts()
                .get(status.code())
                .copied()
                .unwrap_or(0)
                == 0
        }
        Route::Annotations => annotation_total(library) == 0,
        _ => false,
    };
    empty.then_some(Route::START)
}

/// Groups whose name contains `query` (ignoring case and accents), for the search box of the
/// grouped view.
pub fn filter_groups<'a>(groups: &'a [Group], query: &str) -> Vec<&'a Group> {
    let key = reliure_core::collate::sort_key(query.trim());
    groups
        .iter()
        .filter(|group| key.is_empty() || group.key.contains(&key))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use reliure_core::db::Db;
    use reliure_core::models::{Author, Book, Contribution, Series, Tag};
    use reliure_core::reading::{self, ReadingState};
    use reliure_core::shelves::{self, SmartShelf};

    fn book(title: &str, author: &str) -> Book {
        Book {
            title: title.into(),
            authors: vec![Contribution {
                author: Author {
                    name: author.into(),
                    ..Default::default()
                },
                role: "aut".into(),
                position: 0,
            }],
            ..Default::default()
        }
    }

    /// Three books, two authors, one series, one tag, one book being read, one shelf.
    fn library() -> Library {
        let db = Db::open_in_memory().unwrap();
        db.write(|tx| {
            let mut dune = book("Dune", "Frank Herbert");
            dune.series = Some(Series {
                name: "Dune".into(),
                ..Default::default()
            });
            dune.series_index = Some(1.0);
            dune.tags = vec![Tag {
                name: "sf".into(),
                ..Default::default()
            }];
            let dune = reliure_core::books::create(tx, &dune)?;
            reliure_core::books::create(tx, &book("Fondation", "Isaac Asimov"))?;
            reliure_core::books::create(
                tx,
                &Book {
                    title: "Orphan".into(),
                    ..Default::default()
                },
            )?;
            let state = ReadingState {
                book_id: dune,
                status: "reading".into(),
                percent: 0.4,
                ..Default::default()
            };
            reading::upsert_state(tx, &state)?;
            shelves::save(
                tx,
                &SmartShelf {
                    name: "À lire".into(),
                    match_all: true,
                    ..Default::default()
                },
            )?;
            Ok(())
        })
        .unwrap();
        let mut library = db.read(Library::load).unwrap();
        library.evaluate_shelves(None, jiff::Timestamp::now());
        library
    }

    fn labels(rows: &[SidebarRow]) -> Vec<String> {
        rows.iter()
            .map(|r| match &r.label {
                Label::Key(key) => key.to_string(),
                Label::Text(text) => text.clone(),
            })
            .collect()
    }

    #[test]
    fn the_sidebar_lists_every_entry_with_its_count() {
        let library = library();
        let rows = sidebar_rows(&library, &Settings::default(), OpenGroups::default());
        assert_eq!(
            labels(&rows),
            [
                "nav.dashboard",
                "nav.allBooks",
                "nav.reading",
                "nav.quickEdit",
                "nav.shelves",
                "À lire",
                "nav.discover",
                "nav.authors",
                "Frank Herbert",
                "Isaac Asimov",
                "nav.series",
                "nav.tags"
            ]
        );
        let count = |label: &str| {
            rows.iter()
                .find(|r| labels(std::slice::from_ref(r))[0] == label)
                .unwrap()
                .count
        };
        assert_eq!(count("nav.allBooks"), Some(3));
        assert_eq!(count("nav.reading"), Some(1));
        assert_eq!(
            count("nav.authors"),
            Some(2),
            "the 'without' group is not counted"
        );
        assert_eq!(count("nav.series"), Some(1));
        assert_eq!(count("nav.shelves"), Some(1));
        assert_eq!(count("À lire"), Some(3));
    }

    #[test]
    fn feature_toggles_hide_shelves_and_discover() {
        let library = library();
        let mut settings = Settings::default();
        settings.feature_discover = false;
        settings.feature_smart_shelves = false;
        let rows = labels(&sidebar_rows(&library, &settings, OpenGroups::default()));
        assert!(
            !rows
                .iter()
                .any(|l| l == "nav.shelves" || l == "nav.discover" || l == "À lire")
        );
    }

    #[test]
    fn folding_a_group_shows_or_hides_its_entries() {
        let library = library();
        let mut open = OpenGroups::default();
        open.toggle(GroupKind::Authors);
        open.toggle(GroupKind::Tags);
        let rows = sidebar_rows(&library, &Settings::default(), open);
        let names = labels(&rows);
        assert!(!names.contains(&"Frank Herbert".to_string()));
        assert!(names.contains(&"sf".to_string()));
        assert!(rows.iter().any(|r| r.kind
            == RowKind::GroupHead {
                kind: GroupKind::Tags,
                open: true
            }));
    }

    #[test]
    fn an_open_empty_group_says_so() {
        let db = Db::open_in_memory().unwrap();
        let library = db.read(Library::load).unwrap();
        let rows = sidebar_rows(&library, &Settings::default(), OpenGroups::default());
        assert_eq!(
            rows.last().unwrap().kind,
            RowKind::GroupHead {
                kind: GroupKind::Tags,
                open: false
            }
        );
        assert!(rows.iter().any(|r| r.kind == RowKind::Empty));
        // Nothing read, no annotation, no status entry.
        assert!(!labels(&rows).contains(&"nav.annotations".to_string()));
    }

    #[test]
    fn items_lead_to_their_books() {
        let library = library();
        let rows = sidebar_rows(&library, &Settings::default(), OpenGroups::default());
        let herbert = rows
            .iter()
            .find(|r| r.label == Label::Text("Frank Herbert".into()))
            .unwrap();
        let Some(Route::Books(Filter::Author(id))) = herbert.route else {
            panic!("{herbert:?}")
        };
        assert_eq!(library.by_author(id).len(), 1);
    }

    #[test]
    fn visible_books_follow_filter_sort_and_search() {
        let library = library();
        let title = |ids: Vec<i64>| -> Vec<String> {
            ids.iter()
                .map(|id| library.book(*id).unwrap().title.clone())
                .collect()
        };
        assert_eq!(
            title(visible_books(&library, Filter::All, None, None)),
            ["Dune", "Fondation", "Orphan"]
        );
        assert_eq!(
            title(visible_books(
                &library,
                Filter::Status(ReadingStatus::Reading),
                None,
                None
            )),
            ["Dune"]
        );
        assert!(
            visible_books(
                &library,
                Filter::Status(ReadingStatus::Complete),
                None,
                None
            )
            .is_empty()
        );
        assert_eq!(
            visible_books(&library, Filter::Shelf(1), None, None).len(),
            3
        );

        // The sort does not apply to a series; a search keeps its relevance order and ignores
        // ids that are gone.
        let series = library.series[0].id;
        assert_eq!(
            title(visible_books(&library, Filter::Series(series), None, None)),
            ["Dune"]
        );
        let found = [library.books[2].id, 9999, library.books[0].id];
        assert_eq!(
            title(visible_books(&library, Filter::All, None, Some(&found))),
            ["Orphan", "Dune"]
        );
        assert!(visible_books(&library, Filter::All, None, Some(&[])).is_empty());
    }

    #[test]
    fn an_emptied_page_falls_back_to_all_books() {
        let library = library();
        assert_eq!(
            fallback(
                &library,
                &Settings::default(),
                Route::Books(Filter::Status(ReadingStatus::Complete))
            ),
            Some(Route::START)
        );
        assert_eq!(
            fallback(&library, &Settings::default(), Route::Annotations),
            Some(Route::START)
        );
        assert_eq!(
            fallback(
                &library,
                &Settings::default(),
                Route::Books(Filter::Status(ReadingStatus::Reading))
            ),
            None
        );
        assert_eq!(
            fallback(&library, &Settings::default(), Route::Dashboard),
            None
        );
        let mut hidden = Settings::default();
        hidden.feature_discover = false;
        hidden.feature_smart_shelves = false;
        for route in [
            Route::Discover,
            Route::Shelves,
            Route::Books(Filter::Shelf(1)),
        ] {
            assert_eq!(fallback(&library, &hidden, route), Some(Route::START));
            assert_eq!(fallback(&library, &Settings::default(), route), None);
        }
    }

    #[test]
    fn a_search_is_scoped_to_the_current_view() {
        assert_eq!(Filter::Author(3).scope(), Scope::Author(3));
        assert_eq!(Filter::Tag(0).scope(), Scope::Tag(0));
        assert_eq!(Filter::Status(ReadingStatus::Reading).scope(), Scope::All);
        assert_eq!(Filter::All.scope(), Scope::All);
    }

    #[test]
    fn group_names_filter_ignoring_case_and_accents() {
        let library = library();
        let found = filter_groups(&library.authors, "  HERBÉ");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Frank Herbert");
        assert_eq!(
            filter_groups(&library.authors, "").len(),
            library.authors.len()
        );
        assert!(filter_groups(&library.authors, "zzz").is_empty());
    }

    #[test]
    fn the_start_page_can_be_named() {
        assert_eq!(
            Route::from_name("tags"),
            Some(Route::Groups(GroupKind::Tags))
        );
        assert_eq!(Route::from_name("nope"), None);
        assert!(Route::START.searchable() && !Route::Settings.searchable());
    }
}
