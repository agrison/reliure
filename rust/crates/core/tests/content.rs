//! Port of `content_repo_test.go` and `extract_test.go`, plus accents, emoji, deleted books and
//! the indexer.

mod common;

use std::path::Path;
use std::sync::atomic::AtomicBool;

use reliure_core::books;
use reliure_core::content::extract::{self, Fragment};
use reliure_core::content::{self, Context, IndexOutcome, occurrences, snippets};
use reliure_core::db::Db;
use reliure_core::models::{Book, BookFile};
use reliure_core::search::Scope;

fn fragment(page: i64, text: &str) -> Fragment {
    Fragment {
        page,
        text: text.into(),
    }
}

/// A book with a file at `path` (which need not exist) and the given fragments in the index.
fn indexed(db: &Db, book: Book, fragments: &[(i64, &str)]) -> i64 {
    let id = common::add(db, &book);
    db.write(|tx| {
        let mut file_id = None;
        if file_id.is_none() {
            tx.execute("INSERT INTO file (book_id, path, format, size, sha256, added_at) VALUES (?1, ?3, 'epub', 1, ?2, '2026-01-01T00:00:00Z')", (id, format!("sha{id}"), format!("/x{id}.epub")))?;
            file_id = Some(tx.last_insert_rowid());
        }
        for (i, (page, text)) in fragments.iter().enumerate() {
            tx.execute("INSERT INTO content_fts (book_id, ordinal, page, body) VALUES (?1, ?2, ?3, ?4)", (id, i as i64 + 1, page, text))?;
        }
        tx.execute("INSERT INTO content_index (book_id, file_id, status, chars, indexed_at) VALUES (?1, ?2, 'indexed', 0, '2026-01-01T00:00:00Z')", (id, file_id))?;
        Ok(())
    })
    .unwrap();
    id
}

fn shown(hit: &content::Hit) -> Vec<&str> {
    hit.excerpt
        .highlights
        .iter()
        .map(|r| &hit.excerpt.text[r.clone()])
        .collect()
}

#[test]
fn snippets_return_highlighted_fragments() {
    let db = common::db();
    let id = indexed(
        &db,
        common::titled("Livre source"),
        &[
            (2, "Premier passage avec une aiguille dans la botte."),
            (4, "Deuxieme passage avec une autre aiguille visible."),
        ],
    );
    let hits = db
        .read(|c| snippets(c, "aiguille", Scope::All, 10, 2, Context::Minimal))
        .unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!((hits[0].book_id, hits[0].page), (id, 2));
    assert_eq!(shown(&hits[0]), ["aiguille"]);
    assert_eq!(hits[0].more, 1);
    assert_eq!(hits[1].more, 0);
}

#[test]
fn html_text_can_start_with_a_multibyte_character() {
    let html = "<p>📚 Élégance</p><p>&amp;éclat</p><p>&amp;abcdefé</p>";
    assert_eq!(
        extract::html_to_text(html.as_bytes()),
        "📚 Élégance &éclat &abcdefé"
    );
}

#[test]
fn occurrences_expand_several_mentions_in_one_fragment() {
    let db = common::db();
    indexed(
        &db,
        common::titled("Fragment dense"),
        &[(
            1,
            "Burrich arrive. Puis Burrich repart. Enfin Burrich revient.",
        )],
    );
    let page = db
        .read(|c| occurrences(c, "Burrich", Scope::All, 1, 10, Context::Minimal))
        .unwrap();
    assert_eq!((page.total, page.hits.len()), (3, 3));
    for hit in &page.hits {
        assert!(shown(hit).iter().all(|w| *w == "Burrich"));
        assert!(!hit.excerpt.highlights.is_empty());
    }
}

#[test]
fn occurrences_are_ordered_by_series_then_index_and_paged() {
    let db = common::db();
    let cycle = |title: &str, index: f64| Book {
        series: Some(common::series("Cycle")),
        series_index: Some(index),
        ..common::titled(title)
    };
    indexed(&db, cycle("Deux", 2.0), &[(1, "motif commun")]);
    indexed(&db, cycle("Un", 1.0), &[(1, "motif commun")]);
    let page = db
        .read(|c| occurrences(c, "motif", Scope::All, 1, 10, Context::Minimal))
        .unwrap();
    let titles: Vec<_> = page.hits.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(titles, ["Un", "Deux"]);
    assert_eq!(
        (page.hits[0].series.as_str(), page.hits[0].series_index),
        ("Cycle", 1.0)
    );
    let second = db
        .read(|c| occurrences(c, "motif", Scope::All, 2, 1, Context::Minimal))
        .unwrap();
    assert_eq!(
        (
            second.total,
            second.hits.len(),
            second.hits[0].title.as_str()
        ),
        (2, 1, "Deux")
    );
    let beyond = db
        .read(|c| occurrences(c, "motif", Scope::All, 9, 1, Context::Minimal))
        .unwrap();
    assert!(beyond.hits.is_empty() && beyond.total == 2);
}

#[test]
fn accents_and_case_are_ignored_and_positions_are_the_originals() {
    let db = common::db();
    indexed(
        &db,
        common::titled("Style"),
        &[(1, "Quelle ÉLÉGANCE dans ce geste, quelle élégance.")],
    );
    let hits = db
        .read(|c| snippets(c, "elegance", Scope::All, 5, 5, Context::Minimal))
        .unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(shown(&hits[0]), ["ÉLÉGANCE", "élégance"]);
    let query_with_accents = db
        .read(|c| snippets(c, "ÉLÉGANCE", Scope::All, 5, 5, Context::Minimal))
        .unwrap();
    assert_eq!(query_with_accents.len(), 2);
}

#[test]
fn unusual_characters_do_not_break_the_positions() {
    let db = common::db();
    indexed(
        &db,
        common::titled("Bizarre"),
        &[(1, "İstanbul 😀😀 café 😀 œuvre cache œuvre. Straße")],
    );
    for (query, expected) in [
        ("istanbul", "İstanbul"),
        ("œuvre", "œuvre"),
        ("cafe", "café"),
        ("STRAßE", "Straße"),
    ] {
        let hits = db
            .read(|c| snippets(c, query, Scope::All, 5, 5, Context::Minimal))
            .unwrap();
        assert!(!hits.is_empty(), "{query}");
        assert!(
            shown(&hits[0]).contains(&expected),
            "{query}: {:?}",
            shown(&hits[0])
        );
    }
}

#[test]
fn a_word_inside_another_is_not_a_match() {
    let db = common::db();
    indexed(
        &db,
        common::titled("Mots"),
        &[(1, "un chat-chien et des chats et le chat")],
    );
    let page = db
        .read(|c| occurrences(c, "chat", Scope::All, 1, 10, Context::Minimal))
        .unwrap();
    assert_eq!(page.total, 1);
}

#[test]
fn context_modes_cut_around_the_word() {
    let db = common::db();
    let words: Vec<String> = (1..=30).map(|n| format!("mot{n}")).collect();
    let text = format!(
        "{} cible {}. Autre phrase.",
        words[..15].join(" "),
        words[15..].join(" ")
    );
    indexed(&db, common::titled("Contexte"), &[(1, &text)]);
    let excerpt = |context| {
        db.read(|c| snippets(c, "cible", Scope::All, 1, 1, context))
            .unwrap()
            .remove(0)
            .excerpt
            .text
    };
    let minimal = excerpt(Context::Minimal);
    assert_eq!(minimal.split(' ').count(), 19);
    assert!(
        minimal.starts_with("mot7 ") && minimal.ends_with("mot24"),
        "{minimal}"
    );
    let phrase = excerpt(Context::Phrase);
    assert!(
        phrase.starts_with("mot1 ") && phrase.ends_with("mot30."),
        "{phrase}"
    );
    assert!(excerpt(Context::Paragraph).len() > minimal.len());
}

#[test]
fn scope_limits_the_search() {
    let db = common::db();
    let first = indexed(&db, common::authored("A", "Ada"), &[(1, "le trésor")]);
    indexed(&db, common::authored("B", "Bob"), &[(1, "le trésor")]);
    let all = db
        .read(|c| content::search::books(c, "tresor", Scope::All, 10))
        .unwrap();
    assert_eq!(all.len(), 2);
    let only = db
        .read(|c| content::search::books(c, "tresor", Scope::Book(first), 10))
        .unwrap();
    assert_eq!(only, [first]);
    let library = common::load_library(&db);
    let ada = library.book(first).unwrap().authors[0].author.id;
    let by_author = db
        .read(|c| content::search::books(c, "tresor", Scope::Author(ada), 10))
        .unwrap();
    assert_eq!(by_author, [first]);
}

#[test]
fn a_deleted_book_is_gone_from_the_results() {
    let db = common::db();
    let id = indexed(&db, common::titled("Éphémère"), &[(1, "souvenir")]);
    db.write(|tx| books::delete(tx, id)).unwrap();
    let hits = db
        .read(|c| snippets(c, "souvenir", Scope::All, 5, 5, Context::Minimal))
        .unwrap();
    assert!(hits.is_empty());
    assert_eq!(common::count(&db, "content_fts"), 0);
}

#[test]
fn queries_with_only_punctuation_find_nothing() {
    let db = common::db();
    indexed(&db, common::titled("X"), &[(1, "texte")]);
    for query in ["", "   ", "\"\"", "...", "AND OR (", "\0"] {
        let hits = db
            .read(|c| snippets(c, query, Scope::All, 5, 5, Context::Minimal))
            .unwrap();
        assert!(hits.is_empty(), "{query:?}");
    }
}

// ----- Extraction and indexer -----

fn epub_with(dir: &Path, chapters: &[(&str, &str)]) -> std::path::PathBuf {
    let extra: Vec<(&str, &[u8])> = chapters.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
    common::epub::build_epub(dir, "", "", &extra, false)
}

#[test]
fn an_epub_gives_visible_text_by_chapter() {
    let dir = tempfile::tempdir().unwrap();
    let path = epub_with(
        dir.path(),
        &[
            (
                "OEBPS/one.xhtml",
                "<html><body><h1>Titre</h1><p>Un passage vraiment unique.</p><script>cache</script></body></html>",
            ),
            ("OEBPS/style.css", "p { color: red }"),
            ("OEBPS/two.html", "<p>Second&nbsp;chapitre</p>"),
        ],
    );
    let fragments = extract::extract(&path, "epub").unwrap();
    assert_eq!(
        fragments,
        [
            fragment(1, "Titre Un passage vraiment unique."),
            fragment(2, "Second chapitre")
        ]
    );
}

#[test]
fn the_indexer_stores_failures_and_empty_books() {
    let db = common::db();
    let dir = tempfile::tempdir().unwrap();
    let sub = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    };
    let good = epub_with(&sub("good"), &[("a.xhtml", "<p>aiguille</p>")]);
    let add_with_file = |title: &str, path: &Path, format: &str| {
        let book = Book {
            files: vec![BookFile {
                path: path.to_string_lossy().into(),
                format: format.into(),
                size: 1,
                sha256: title.into(),
                ..BookFile::default()
            }],
            ..common::titled(title)
        };
        common::add(&db, &book)
    };
    let ok = add_with_file("Bon", &good, "epub");
    let empty_path = dir.path().join("empty.epub");
    std::fs::copy(epub_with(&sub("css"), &[("a.css", "x")]), &empty_path).unwrap();
    let empty = add_with_file("Vide", &empty_path, "epub");
    let broken_path = dir.path().join("broken.epub");
    std::fs::write(&broken_path, "not a zip").unwrap();
    let broken = add_with_file("Cassé", &broken_path, "epub");
    let missing = add_with_file("Absent", &dir.path().join("none.epub"), "epub");

    assert_eq!(content::index_book(&db, ok).unwrap(), IndexOutcome::Indexed);
    assert_eq!(
        content::index_book(&db, empty).unwrap(),
        IndexOutcome::Empty
    );
    assert!(matches!(
        content::index_book(&db, broken).unwrap(),
        IndexOutcome::Failed(_)
    ));
    assert!(
        matches!(content::index_book(&db, missing).unwrap(), IndexOutcome::Failed(m) if m == "no readable file")
    );
    let stats = content::stats(&db).unwrap();
    assert_eq!(
        (stats.indexed_books, stats.empty_books, stats.failed_books),
        (1, 1, 2)
    );
    assert!(stats.indexed_chars > 0);

    // Indexing again replaces, never duplicates.
    content::index_book(&db, ok).unwrap();
    assert_eq!(common::count(&db, "content_fts"), 1);
}

#[test]
fn reindex_all_runs_on_every_book_and_can_be_cancelled() {
    let db = common::db();
    let dir = tempfile::tempdir().unwrap();
    for n in 0..12 {
        let sub = dir.path().join(n.to_string());
        std::fs::create_dir_all(&sub).unwrap();
        let path = epub_with(&sub, &[("a.xhtml", &format!("<p>texte numéro {n}</p>"))]);
        let book = Book {
            files: vec![BookFile {
                path: path.to_string_lossy().into(),
                format: "epub".into(),
                size: 1,
                sha256: n.to_string(),
                ..BookFile::default()
            }],
            ..common::titled(&format!("Livre {n}"))
        };
        common::add(&db, &book);
    }
    let mut last = (0, 0);
    let summary = content::reindex_all(&db, None, &AtomicBool::new(false), |done, total| {
        last = (done, total)
    })
    .unwrap();
    assert_eq!(
        (
            summary.total,
            summary.indexed,
            summary.failed,
            summary.cancelled
        ),
        (12, 12, 0, false)
    );
    assert_eq!(last, (12, 12));
    let hits = db
        .read(|c| content::search::books(c, "numero", Scope::All, 50))
        .unwrap();
    assert_eq!(hits.len(), 12);

    content::clear(&db).unwrap();
    let cancelled = content::reindex_all(&db, None, &AtomicBool::new(true), |_, _| {}).unwrap();
    assert!(cancelled.indexed < 12);
}

#[test]
fn reindex_skips_a_book_deleted_after_listing() {
    let db = common::db();
    let gone = common::add(&db, &common::titled("Deleted book"));
    let still_here = common::add(&db, &common::titled("Kept book"));
    db.write(|tx| books::delete(tx, gone)).unwrap();
    let summary = content::reindex_all(
        &db,
        Some(vec![gone, still_here]),
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    assert_eq!(summary.total, 2);
    assert_eq!(summary.failed, 1, "only the existing book has no file");
    assert_eq!(common::count(&db, "content_index"), 1);
}
