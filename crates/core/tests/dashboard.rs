mod common;

use jiff::Timestamp;
use reliure_core::content::Stats;
use reliure_core::dashboard::dashboard;
use reliure_core::models::{Book, BookFile};
use reliure_core::reading::{self, ReadingState};

fn book(title: &str, author: &str, language: &str, format: &str, size: i64) -> Book {
    Book {
        language: language.into(),
        files: vec![BookFile {
            path: format!("/lib/{title}.{format}"),
            format: format.into(),
            size,
            ..BookFile::default()
        }],
        tags: vec![common::tag("sf")],
        ..common::authored(title, author)
    }
}

#[test]
fn counts_tops_reading_ratings_and_content() {
    let db = common::db();
    let a = common::add(&db, &book("A", "Ann", "fr", "epub", 100));
    let b = common::add(&db, &book("B", "Ann", "fr", "pdf", 50));
    let c = common::add(&db, &book("C", "Bob", "en", "epub", 10));
    common::add(&db, &common::titled("D"));
    db.write(|tx| {
        for (id, status, rating) in [(a, "complete", 5), (b, "reading", 0), (c, "abandoned", 3)] {
            reading::upsert_state(
                tx,
                &ReadingState {
                    book_id: id,
                    status: status.into(),
                    rating,
                    ..ReadingState::default()
                },
            )?;
        }
        Ok(())
    })
    .unwrap();
    let library = common::load_library(&db);
    let now: Timestamp = Timestamp::now();
    let stats = Stats {
        indexed_books: 2,
        empty_books: 1,
        ..Stats::default()
    };
    let d = dashboard(&library, 3, Some(stats), now);
    assert_eq!((d.books, d.authors, d.tags, d.files), (4, 2, 1, 3));
    assert_eq!((d.total_size, d.on_device), (160, 3));
    assert_eq!(
        (
            d.reading.complete,
            d.reading.reading,
            d.reading.abandoned,
            d.reading.unread
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(d.top_authors[0].name, "Ann");
    assert_eq!(d.top_authors[0].count, 2);
    assert_eq!(d.formats[0].name, "epub");
    assert_eq!(d.languages[0].name, "fr");
    assert_eq!(d.ratings.len(), 5);
    assert_eq!(d.ratings[0].books, [a]); // 5 stars
    assert!(d.ratings[1].books.is_empty()); // 4 stars
    assert_eq!(d.ratings[2].books, [c]); // 3 stars
    assert_eq!(d.added_by_month.len(), 12);
    assert_eq!(d.added_by_month.last().unwrap().count, 4);
    assert_eq!(d.recent.len(), 4);
    let content = d.content.unwrap();
    assert_eq!((content.indexed_books, content.pending_books), (2, 1));
}

#[test]
fn an_empty_library_has_zero_everywhere() {
    let library = common::load_library(&common::db());
    let d = dashboard(&library, 0, None, Timestamp::now());
    assert_eq!((d.books, d.files, d.reading.unread), (0, 0, 0));
    assert_eq!(d.ratings.len(), 5);
    assert!(d.recent.is_empty() && d.content.is_none());
}
