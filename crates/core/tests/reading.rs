//! Reading state and annotations imported from KOReader.

mod common;

use common::*;
use reliure_core::db::Db;
use reliure_core::reading::{
    self, Annotation, ReadingState, merge, merge_device_state, set_rating,
};

fn book(db: &Db) -> i64 {
    add(db, &authored("Book", "Author"))
}

fn state_of(db: &Db, id: i64) -> ReadingState {
    db.read(|c| reading::state(c, id))
        .unwrap()
        .expect("a state")
}

fn device(id: i64, percent: f64, status: &str) -> ReadingState {
    ReadingState {
        book_id: id,
        percent,
        status: status.into(),
        ..Default::default()
    }
}

fn merged(db: &Db, state: &ReadingState) -> reading::MergeOutcome {
    db.write(|tx| merge_device_state(tx, state)).unwrap()
}

#[test]
fn upsert_overwrites_instead_of_duplicating() {
    let db = db();
    let id = book(&db);
    let first = ReadingState {
        last_read_at: "2026-07-10".into(),
        ..device(id, 0.3, "reading")
    };
    db.write(|tx| reading::upsert_state(tx, &first)).unwrap();
    db.write(|tx| reading::upsert_state(tx, &device(id, 0.8, "reading")))
        .unwrap();
    assert_eq!(state_of(&db, id).percent, 0.8);
    assert_eq!(count(&db, "reading_state"), 1);
    // `synced_at` is written in whole seconds.
    let stored: String = db
        .read(|c| Ok(c.query_row("SELECT synced_at FROM reading_state", [], |r| r.get(0))?))
        .unwrap();
    assert!(stored.ends_with('Z') && !stored.contains('.'), "{stored}");
}

#[test]
fn statuses_pages_and_lists_come_through_the_library() {
    let db = db();
    let (reading_id, done) = (book(&db), book(&db));
    let state = ReadingState {
        pages: 200,
        ..device(reading_id, 0.3, "reading")
    };
    db.write(|tx| {
        reading::upsert_state(tx, &state)?;
        reading::upsert_state(tx, &device(done, 1.0, "complete"))
    })
    .unwrap();
    let library = load_library(&db);
    let counts = library.status_counts();
    assert_eq!(
        (
            counts["reading"],
            counts["complete"],
            counts.get("abandoned")
        ),
        (1, 1, None)
    );
    assert_eq!(library.reading[&reading_id].pages, 200);
    assert_eq!(library.by_status("reading"), [reading_id]);
}

#[test]
fn a_manual_rating_is_never_overwritten_by_the_device() {
    let db = db();
    let id = book(&db);

    // No manual rating: the device rating is mirrored.
    merged(
        &db,
        &ReadingState {
            rating: 4,
            ..device(id, 0.2, "reading")
        },
    );
    let st = state_of(&db, id);
    assert_eq!((st.rating, st.rating_manual), (4, false));

    // The user rates by hand: protected.
    db.write(|tx| set_rating(tx, id, 5)).unwrap();
    let st = state_of(&db, id);
    assert_eq!((st.rating, st.rating_manual), (5, true));

    // A later sync does not overwrite it, even with a lower one, while progress still advances.
    merged(
        &db,
        &ReadingState {
            rating: 2,
            ..device(id, 0.6, "reading")
        },
    );
    let st = state_of(&db, id);
    assert_eq!((st.rating, st.percent), (5, 0.6));

    // Clearing the rating gives it back to the device.
    db.write(|tx| set_rating(tx, id, 0)).unwrap();
    let st = state_of(&db, id);
    assert_eq!((st.rating, st.rating_manual), (0, false));
    merged(
        &db,
        &ReadingState {
            rating: 3,
            ..device(id, 0.6, "reading")
        },
    );
    assert_eq!(state_of(&db, id).rating, 3);
}

#[test]
fn the_rating_is_kept_between_0_and_5() {
    let db = db();
    let id = book(&db);
    db.write(|tx| set_rating(tx, id, 9)).unwrap();
    assert_eq!(state_of(&db, id).rating, 5);
    db.write(|tx| set_rating(tx, id, -3)).unwrap();
    assert_eq!(state_of(&db, id).rating, 0);
}

#[test]
fn the_merge_only_moves_forward() {
    let db = db();
    let id = book(&db);

    // Empty: the device state is taken.
    let first = merged(
        &db,
        &ReadingState {
            pages: 300,
            ..device(id, 0.3, "reading")
        },
    );
    assert!(first.created && first.changed);
    assert_eq!(state_of(&db, id).percent, 0.3);

    merged(&db, &device(id, 0.7, "reading"));
    assert_eq!(state_of(&db, id).percent, 0.7);

    // A lower device state does not roll back, and says why.
    let lower = merged(&db, &device(id, 0.2, "reading"));
    assert!(!lower.changed);
    assert_eq!(lower.reason, "local progress is further along");
    assert_eq!(state_of(&db, id).percent, 0.7);

    // A manual "complete" outranks any partial device percentage.
    db.write(|tx| reading::upsert_state(tx, &device(id, 1.0, "complete")))
        .unwrap();
    merged(&db, &device(id, 0.9, "reading"));
    assert_eq!(state_of(&db, id).status, "complete");

    // Even when not more advanced, the device teaches the page count.
    let other = book(&db);
    db.write(|tx| reading::upsert_state(tx, &device(other, 0.5, "reading")))
        .unwrap();
    merged(
        &db,
        &ReadingState {
            pages: 250,
            ..device(other, 0.4, "reading")
        },
    );
    let st = state_of(&db, other);
    assert_eq!((st.pages, st.percent), (250, 0.5));
}

/// KOReader pins `percent_finished` at 1 at the last page, and the status becomes "complete"
/// only when the book is marked as read, often on a later sync: the status must upgrade
/// although the percentage did not move.
#[test]
fn the_status_upgrades_at_equal_progress() {
    let db = db();
    let id = book(&db);
    merged(&db, &device(id, 1.0, "reading"));
    let out = merged(&db, &device(id, 1.0, "complete"));
    assert!(out.changed && out.status && !out.progress);
    assert_eq!(state_of(&db, id).status, "complete");

    let again = merged(&db, &device(id, 1.0, "complete"));
    assert!(!again.changed);
    assert_eq!(again.reason, "device state identical to the local one");

    // A device that fell back to "reading" does not downgrade a complete book.
    merged(&db, &device(id, 1.0, "reading"));
    assert_eq!(state_of(&db, id).status, "complete");
}

#[test]
fn a_protected_rating_explains_a_skipped_merge() {
    let local = ReadingState {
        rating: 5,
        rating_manual: true,
        ..device(1, 0.5, "reading")
    };
    let out = merge(
        Some(&local),
        &ReadingState {
            rating: 2,
            ..device(1, 0.5, "reading")
        },
    );
    assert!(!out.changed);
    assert_eq!(
        out.reason,
        "identical progress/status; rating protected (set in Reliure)"
    );
}

#[test]
fn status_ranks_order_the_statuses() {
    use reading::{best_status, status_rank};
    assert!(status_rank("complete") > status_rank("abandoned"));
    assert!(status_rank("abandoned") > status_rank("reading"));
    assert!(status_rank("reading") > status_rank("new"));
    assert!(status_rank("new") > status_rank(""));
    assert_eq!(best_status("reading", "complete"), "complete");
    assert_eq!(best_status("complete", "reading"), "complete");
    assert_eq!(best_status("", "weird"), "");
}

#[test]
fn delete_state_forgets_the_book() {
    let db = db();
    let id = book(&db);
    db.write(|tx| reading::upsert_state(tx, &device(id, 0.5, "reading")))
        .unwrap();
    db.write(|tx| reading::delete_state(tx, id)).unwrap();
    assert!(db.read(|c| reading::state(c, id)).unwrap().is_none());
}

#[test]
fn replacing_annotations_is_idempotent() {
    let db = db();
    let id = book(&db);
    let note = |text: &str, chapter: &str, created: &str| Annotation {
        text: text.into(),
        chapter: chapter.into(),
        created_at: created.into(),
        ..Default::default()
    };
    let annotations = vec![
        note("highlight one", "Ch1", "2026-07-09 10:00:00"),
        Annotation {
            note: "a note".into(),
            ..note("highlight two", "", "2026-07-09 11:00:00")
        },
        // An exact duplicate of the first: the key collapses it.
        note("highlight one", "Ch1", "2026-07-09 10:00:00"),
    ];
    db.write(|tx| reading::replace_annotations(tx, id, &annotations))
        .unwrap();
    let got = db.read(|c| reading::annotations(c, id)).unwrap();
    assert_eq!(got.len(), 2, "duplicate collapsed");
    assert_eq!(got[0].text, "highlight two", "newest first");

    // Replacing by a smaller set reflects the device exactly.
    db.write(|tx| reading::replace_annotations(tx, id, &annotations[..1]))
        .unwrap();
    assert_eq!(db.read(|c| reading::annotations(c, id)).unwrap().len(), 1);
    let counts = db.read(reading::annotation_counts).unwrap();
    assert_eq!(counts, [(id, 1)]);
}

/// The dedup key must never change (rows already stored use it): the first 16 bytes of
/// SHA-256("text\0note\0chapter\0date"), as hex. Value computed with `shasum -a 256`.
#[test]
fn the_annotation_key_never_changes() {
    let db = db();
    let id = book(&db);
    let annotation = Annotation {
        text: "t".into(),
        note: "n".into(),
        chapter: "c".into(),
        created_at: "d".into(),
        ..Default::default()
    };
    db.write(|tx| reading::replace_annotations(tx, id, &[annotation]))
        .unwrap();
    let key: String = db
        .read(|c| Ok(c.query_row("SELECT dedup_key FROM annotation", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(key, EXPECTED_KEY);
}

const EXPECTED_KEY: &str = "515c0ac5c09df433ead1c61ff13dcb41";
