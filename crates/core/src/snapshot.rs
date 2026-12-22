//! The whole library in memory. Loaded in one go after every change and never modified: the
//! UI sorts, filters and counts on it without going back to SQL (00-architecture §4).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use rusqlite::Connection;

use crate::books::{BOOK_SELECT, book_from_row};
use crate::collate::sort_key;
use crate::models::{Author, Book, BookFile, Contribution, Tag, parse_timestamp};
use crate::reading::{self, ReadingState};
use crate::shelves::{self, SmartShelf};

/// An author, a series or a tag with the number of books that carry it. The "without" group
/// has id 0 and an empty name: the UI gives it its translated name.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub id: i64,
    pub name: String,
    /// Sort key of the displayed name (ignores case and accents).
    pub key: String,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortBy {
    #[default]
    Title,
    Author,
    /// By series name, then index; the books without a series come last.
    Series,
    Added,
    /// When the book was last read, according to KOReader; never read counts as the oldest.
    LastRead,
}

/// A key and a direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sorting {
    pub by: SortBy,
    pub descending: bool,
}

impl Sorting {
    /// The usual direction of a key: names from A to Z, dates most recent first.
    pub fn natural(by: SortBy) -> Sorting {
        Sorting {
            by,
            descending: matches!(by, SortBy::Added | SortBy::LastRead),
        }
    }

    pub fn reversed(self) -> Sorting {
        Sorting {
            descending: !self.descending,
            ..self
        }
    }
}

#[derive(Debug, Default)]
pub struct Library {
    /// Sorted by title key, then id: the index of a book is its rank in "title" order.
    pub books: Vec<Book>,
    pub reading: HashMap<i64, ReadingState>,
    pub annotation_counts: HashMap<i64, usize>,
    /// Sorted by displayed name; the "without" group, if any, comes last.
    pub authors: Vec<Group>,
    pub series: Vec<Group>,
    pub tags: Vec<Group>,
    pub shelves: Vec<SmartShelf>,
    shelf_books: HashMap<i64, Vec<i64>>,
    by_id: HashMap<i64, usize>,
    /// Author sort key of each book, parallel to `books`.
    author_keys: Vec<String>,
    /// Sort key of the series name of each book, parallel to `books`; empty without a series.
    series_keys: Vec<String>,
}

impl Library {
    /// Reads everything: one query per table, none per book.
    pub fn load(conn: &Connection) -> Result<Library> {
        let mut books = load_books(conn)?;
        attach_relations(conn, &mut books)?;

        let title_keys: HashMap<i64, String> = books.iter().map(|b| (b.id, title_key(b))).collect();
        books.sort_by(|a, b| {
            title_keys[&a.id]
                .cmp(&title_keys[&b.id])
                .then(a.id.cmp(&b.id))
        });
        let by_id = books
            .iter()
            .enumerate()
            .map(|(index, book)| (book.id, index))
            .collect();
        let author_keys = books.iter().map(author_key).collect();
        let series_keys = books
            .iter()
            .map(|b| {
                b.series
                    .as_ref()
                    .map_or_else(String::new, |s| sort_key(&s.name))
            })
            .collect();

        let authors = groups(&books, |book| {
            book.authors
                .iter()
                .map(|c| (c.author.id, c.author.name.as_str()))
                .collect()
        });
        let series = groups(&books, |book| {
            book.series
                .iter()
                .map(|s| (s.id, s.name.as_str()))
                .collect()
        });
        let tags = groups(&books, |book| {
            book.tags.iter().map(|t| (t.id, t.name.as_str())).collect()
        });

        Ok(Library {
            books,
            reading: reading::all_states(conn)?
                .into_iter()
                .map(|s| (s.book_id, s))
                .collect(),
            annotation_counts: reading::annotation_counts(conn)?.into_iter().collect(),
            authors,
            series,
            tags,
            shelves: shelves::list(conn)?,
            shelf_books: HashMap::new(),
            by_id,
            author_keys,
            series_keys,
        })
    }

    pub fn book(&self, id: i64) -> Option<&Book> {
        self.by_id.get(&id).map(|&index| &self.books[index])
    }

    /// Cache membership before publishing this snapshot. Device changes can refresh the
    /// same cache once an inventory is available.
    pub fn evaluate_shelves(
        &mut self,
        device: Option<&HashMap<i64, shelves::DevicePresence>>,
        now: jiff::Timestamp,
    ) {
        self.shelf_books = self
            .shelves
            .iter()
            .map(|shelf| (shelf.id, shelves::books_of(shelf, self, device, now)))
            .collect();
    }

    pub fn by_shelf(&self, id: i64) -> &[i64] {
        self.shelf_books.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Ids of every book, each key in its usual direction.
    pub fn all(&self, sort: SortBy) -> Vec<i64> {
        self.all_by(Sorting::natural(sort))
    }

    pub fn all_by(&self, sorting: Sorting) -> Vec<i64> {
        let ids: Vec<i64> = self.books.iter().map(|b| b.id).collect();
        self.sorted_by(&ids, sorting)
    }

    /// `ids` in the given order, each key in its usual direction. Unknown ids go last.
    pub fn sorted(&self, ids: &[i64], sort: SortBy) -> Vec<i64> {
        self.sorted_by(ids, Sorting::natural(sort))
    }

    /// `ids` sorted. Equal keys keep the title order in both directions; unknown ids and, for
    /// the series, books without one, go last whatever the direction.
    pub fn sorted_by(&self, ids: &[i64], sorting: Sorting) -> Vec<i64> {
        let (mut known, unknown): (Vec<i64>, Vec<i64>) = ids
            .iter()
            .copied()
            .partition(|id| self.by_id.contains_key(id));
        let rank = |id: &i64| self.by_id[id];
        let direction = |order: Ordering| {
            if sorting.descending {
                order.reverse()
            } else {
                order
            }
        };
        let mut without_series = Vec::new();
        match sorting.by {
            SortBy::Title => {
                known.sort_by_key(rank);
                if sorting.descending {
                    known.reverse();
                }
            }
            SortBy::Author => known.sort_by(|a, b| {
                let (a, b) = (rank(a), rank(b));
                direction(self.author_keys[a].cmp(&self.author_keys[b])).then(a.cmp(&b))
            }),
            SortBy::Series => {
                (known, without_series) = known
                    .into_iter()
                    .partition(|id| !self.series_keys[rank(id)].is_empty());
                known.sort_by(|a, b| {
                    let (a, b) = (rank(a), rank(b));
                    direction(self.series_keys[a].cmp(&self.series_keys[b]))
                        .then_with(|| direction(index_order(&self.books[a], &self.books[b])))
                        .then(a.cmp(&b))
                });
                without_series.sort_by_key(rank);
            }
            SortBy::Added => known.sort_by(|a, b| {
                let (x, y) = (&self.books[rank(a)], &self.books[rank(b)]);
                direction(x.added_at.cmp(&y.added_at)).then(direction(x.id.cmp(&y.id)))
            }),
            SortBy::LastRead => known.sort_by(|a, b| {
                let read = |id: &i64| self.reading.get(id).map_or("", |s| s.last_read_at.as_str());
                direction(read(a).cmp(read(b))).then(rank(a).cmp(&rank(b)))
            }),
        }
        known.extend(without_series);
        known.extend(unknown);
        known
    }

    /// Books of an author, those in a series first (by index), then the others, each by title.
    /// Id 0: books without any author, by title.
    pub fn by_author(&self, id: i64) -> Vec<i64> {
        if id == 0 {
            return self.ids_where(|b| b.authors.is_empty());
        }
        let mut books: Vec<&Book> = self
            .books
            .iter()
            .filter(|b| b.authors.iter().any(|c| c.author.id == id))
            .collect();
        books.sort_by(|a, b| {
            a.series
                .is_none()
                .cmp(&b.series.is_none())
                .then_with(|| index_order(a, b))
        });
        books.into_iter().map(|b| b.id).collect()
    }

    /// Books of a series by index, then title. Id 0: books without a series, by title.
    pub fn by_series(&self, id: i64) -> Vec<i64> {
        if id == 0 {
            return self.ids_where(|b| b.series.is_none());
        }
        let mut books: Vec<&Book> = self
            .books
            .iter()
            .filter(|b| b.series.as_ref().is_some_and(|s| s.id == id))
            .collect();
        books.sort_by(|a, b| index_order(a, b));
        books.into_iter().map(|b| b.id).collect()
    }

    /// Books carrying a tag, by title. Id 0: books without tags.
    pub fn by_tag(&self, id: i64) -> Vec<i64> {
        if id == 0 {
            return self.ids_where(|b| b.tags.is_empty());
        }
        self.ids_where(|b| b.tags.iter().any(|t| t.id == id))
    }

    /// Books in a reading status, most recently read first, then by title.
    pub fn by_status(&self, status: &str) -> Vec<i64> {
        let mut found: Vec<(usize, &ReadingState)> = self
            .reading
            .values()
            .filter(|state| state.status == status)
            .filter_map(|state| self.by_id.get(&state.book_id).map(|&index| (index, state)))
            .collect();
        found.sort_by(|(ia, a), (ib, b)| b.last_read_at.cmp(&a.last_read_at).then(ia.cmp(ib)));
        found
            .into_iter()
            .map(|(index, _)| self.books[index].id)
            .collect()
    }

    /// Rated books, best rated first, then by title.
    pub fn rated(&self) -> Vec<i64> {
        let mut found: Vec<(usize, i64)> = self
            .reading
            .values()
            .filter(|state| state.rating > 0)
            .filter_map(|state| {
                self.by_id
                    .get(&state.book_id)
                    .map(|&index| (index, state.rating))
            })
            .collect();
        found.sort_by(|(ia, ra), (ib, rb)| rb.cmp(ra).then(ia.cmp(ib)));
        found
            .into_iter()
            .map(|(index, _)| self.books[index].id)
            .collect()
    }

    /// Number of books per non-empty reading status.
    pub fn status_counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for state in self.reading.values().filter(|s| !s.status.is_empty()) {
            *counts.entry(state.status.clone()).or_insert(0) += 1;
        }
        counts
    }

    fn ids_where(&self, keep: impl Fn(&Book) -> bool) -> Vec<i64> {
        self.books
            .iter()
            .filter(|b| keep(b))
            .map(|b| b.id)
            .collect()
    }
}

/// By series index (books without one first, as SQLite sorts NULL), the order of the books
/// (title) breaking ties: `sort_by` is stable.
fn index_order(a: &Book, b: &Book) -> Ordering {
    match (a.series_index, b.series_index) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(x), Some(y)) => x.total_cmp(&y),
    }
}

/// The title used for sorting: the sort title if there is one.
fn title_key(book: &Book) -> String {
    sort_key(if book.title_sort.is_empty() {
        &book.title
    } else {
        &book.title_sort
    })
}

/// The sort key of the first author: the sort name, or the name when there is none.
fn author_key(book: &Book) -> String {
    book.authors.first().map_or_else(String::new, |c| {
        sort_key(if c.author.sort_name.is_empty() {
            &c.author.name
        } else {
            &c.author.sort_name
        })
    })
}

/// Counts books per author, series or tag (`entries` lists the ones a book carries: a book
/// counts once per entry even if linked twice) and adds the "without" group.
fn groups(books: &[Book], entries: impl for<'a> Fn(&'a Book) -> Vec<(i64, &'a str)>) -> Vec<Group> {
    let mut counts: HashMap<i64, Group> = HashMap::new();
    let mut without = 0;
    for book in books {
        let mut entries = entries(book);
        if entries.is_empty() {
            without += 1;
        }
        entries.sort_by_key(|(id, _)| *id);
        entries.dedup_by_key(|(id, _)| *id);
        for (id, name) in entries {
            counts
                .entry(id)
                .or_insert_with(|| Group {
                    id,
                    name: name.into(),
                    key: sort_key(name),
                    count: 0,
                })
                .count += 1;
        }
    }
    let mut groups: Vec<Group> = counts.into_values().collect();
    groups.sort_by(|a, b| a.key.cmp(&b.key).then(a.id.cmp(&b.id)));
    if without > 0 {
        groups.push(Group {
            id: 0,
            name: String::new(),
            key: String::new(),
            count: without,
        });
    }
    groups
}

fn load_books(conn: &Connection) -> Result<Vec<Book>> {
    let books = conn
        .prepare(BOOK_SELECT)?
        .query_map([], book_from_row)?
        .collect::<rusqlite::Result<Vec<Book>>>()?;
    Ok(books)
}

/// Authors, tags and files of every book, in three queries.
fn attach_relations(conn: &Connection, books: &mut [Book]) -> Result<()> {
    let index: HashMap<i64, usize> = books.iter().enumerate().map(|(i, b)| (b.id, i)).collect();

    let mut query = conn.prepare(
        "SELECT ba.book_id, a.id, a.name, a.sort_name, ba.role, ba.position
         FROM book_author ba JOIN author a ON a.id = ba.author_id
         ORDER BY ba.book_id, ba.position, a.sort_name",
    )?;
    for row in query.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            Contribution {
                author: Author {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    sort_name: row.get(3)?,
                },
                role: row.get(4)?,
                position: row.get(5)?,
            },
        ))
    })? {
        let (book_id, contribution) = row?;
        if let Some(&i) = index.get(&book_id) {
            books[i].authors.push(contribution);
        }
    }

    let mut query = conn.prepare(
        "SELECT bt.book_id, t.id, t.name FROM book_tag bt JOIN tag t ON t.id = bt.tag_id
         ORDER BY bt.book_id, t.name",
    )?;
    for row in query.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            Tag {
                id: row.get(1)?,
                name: row.get(2)?,
            },
        ))
    })? {
        let (book_id, tag) = row?;
        if let Some(&i) = index.get(&book_id) {
            books[i].tags.push(tag);
        }
    }

    let mut query = conn.prepare(
        "SELECT id, book_id, path, format, size, sha256, added_at FROM file ORDER BY book_id, id",
    )?;
    for file in query.query_map([], |row| {
        Ok(BookFile {
            id: row.get(0)?,
            book_id: row.get(1)?,
            path: row.get(2)?,
            format: row.get(3)?,
            size: row.get(4)?,
            sha256: row.get(5)?,
            added_at: parse_timestamp(&row.get::<_, String>(6)?),
        })
    })? {
        let file = file?;
        if let Some(&i) = index.get(&file.book_id) {
            books[i].files.push(file);
        }
    }
    Ok(())
}
