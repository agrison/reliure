//! A synthetic library, to measure the budgets of docs/port/00-architecture.md §9.
//!
//! ```text
//! cargo run --release -p reliure-core --example make_library -- [BOOKS] [FOLDER]
//! ```
//!
//! Writes `FOLDER/library.db` (default: a temporary folder, printed) with BOOKS books (default
//! 10 000), 2 000 authors, 300 series, tags, reading states and annotations, all deterministic,
//! then times what the interface does with it. Nothing touches a real library.

use std::path::PathBuf;
use std::time::Instant;

use anyhow::Result;
use reliure_core::books;
use reliure_core::db::Db;
use reliure_core::models::{Author, Book, BookFile, Contribution, Series, Tag};
use reliure_core::reading::{self, ReadingState};
use reliure_core::search::{self, Scope};
use reliure_core::snapshot::{Library, SortBy};

const AUTHORS: u64 = 2_000;
const SERIES: u64 = 300;
const WORDS: [&str; 16] = [
    "nuit", "royaume", "dernier", "ombre", "voyage", "cité", "oubli", "étoile", "forêt", "marée",
    "silence", "empire", "mémoire", "chemin", "cendre", "lumière",
];

/// A small deterministic generator (no dependency, same library every run).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn title(rng: &mut Rng) -> String {
    format!(
        "Le {} du {} {}",
        WORDS[rng.below(16) as usize],
        WORDS[rng.below(16) as usize],
        rng.below(1000)
    )
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let count: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(10_000);
    let dir = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("reliure-synthetic"));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("library.db");
    let _ = std::fs::remove_file(&path);
    let db = Db::open(&path)?;

    let started = Instant::now();
    let mut rng = Rng(42);
    db.write(|tx| {
        for n in 0..count {
            let series = (rng.below(3) == 0).then(|| Series {
                name: format!("Cycle {}", rng.below(SERIES)),
                ..Series::default()
            });
            let book = Book {
                title: title(&mut rng),
                language: ["fr", "en", "de"][rng.below(3) as usize].into(),
                description: format!("Un roman {} {}", WORDS[rng.below(16) as usize], n),
                series_index: series.as_ref().map(|_| rng.below(12) as f64 + 1.0),
                series,
                authors: vec![Contribution {
                    author: Author {
                        name: format!("Auteur {}", rng.below(AUTHORS)),
                        ..Author::default()
                    },
                    role: "aut".into(),
                    position: 0,
                }],
                tags: (0..rng.below(4))
                    .map(|_| Tag {
                        name: format!("tag-{}", WORDS[rng.below(16) as usize]),
                        ..Tag::default()
                    })
                    .collect(),
                files: vec![BookFile {
                    path: format!("/synthetic/{n}.epub"),
                    format: "epub".into(),
                    size: 100_000 + rng.below(900_000) as i64,
                    sha256: format!("{n:064x}"),
                    ..BookFile::default()
                }],
                ..Book::default()
            };
            let id = books::create(tx, &book)?;
            if rng.below(3) == 0 {
                reading::upsert_state(
                    tx,
                    &ReadingState {
                        book_id: id,
                        percent: rng.below(100) as f64 / 100.0,
                        status: ["reading", "complete", "abandoned"][rng.below(3) as usize].into(),
                        rating: rng.below(6) as i64,
                        ..ReadingState::default()
                    },
                )?;
            }
        }
        Ok(())
    })?;
    println!(
        "generated {count} books in {:?} → {}",
        started.elapsed(),
        path.display()
    );

    // What the interface does.
    let time = |label: &str, budget_ms: u128, mut run: Box<dyn FnMut() -> usize>| {
        let started = Instant::now();
        let size = run();
        let took = started.elapsed();
        let verdict = if took.as_millis() <= budget_ms {
            "ok"
        } else {
            "OVER"
        };
        println!("{label:<28} {took:>10.2?}  (budget {budget_ms} ms, {size} items) {verdict}");
    };
    let library = std::sync::Arc::new(db.read(Library::load)?);
    time(
        "Library::load",
        50,
        Box::new(|| {
            db.read(Library::load)
                .map_or(0, |l| l.all(SortBy::Title).len())
        }),
    );
    let by = |sort| {
        let library = library.clone();
        Box::new(move || library.all(sort).len()) as Box<dyn FnMut() -> usize>
    };
    time("sort by title", 16, by(SortBy::Title));
    time("sort by author", 16, by(SortBy::Author));
    time("sort by date added", 16, by(SortBy::Added));
    let one = library.clone();
    time(
        "filter: one author",
        16,
        Box::new(move || {
            let ids = one.by_author(
                one.all(SortBy::Title)
                    .first()
                    .and_then(|id| one.book(*id))
                    .and_then(|b| b.authors.first().map(|c| c.author.id))
                    .unwrap_or(0),
            );
            one.sorted(&ids, SortBy::Title).len()
        }),
    );
    let reading = library.clone();
    time(
        "filter: status reading",
        16,
        Box::new(move || reading.by_status("reading").len()),
    );
    for query in ["ombre", "le silence du", "auteur 12"] {
        time(
            &format!("search {query:?}"),
            30,
            Box::new(|| {
                db.read(|conn| search::search(conn, query, Scope::All, 0))
                    .map_or(0, |ids| ids.len())
            }),
        );
    }
    Ok(())
}
