//! Catalogues, search and download against a local server: no test touches the Internet.

use std::sync::{Arc, Mutex};
use std::thread;

use reliure_core::discover::{Discover, MAX_EPUB_BYTES, Origin, Query, Source, Urls};
use tiny_http::{Response, Server};

struct Fake {
    url: String,
    hits: Arc<Mutex<Vec<String>>>,
}

fn serve(route: impl Fn(&str) -> (u16, Vec<u8>) + Send + 'static) -> Fake {
    let server = Server::http("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", server.server_addr().to_ip().expect("ip"));
    let hits = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&hits);
    thread::spawn(move || {
        for request in server.incoming_requests() {
            let target = request.url().to_owned();
            seen.lock().expect("lock").push(target.clone());
            let (status, body) = route(&target);
            let _ = request.respond(Response::from_data(body).with_status_code(status));
        }
    });
    Fake { url, hits }
}

const CSV: &str = "Text#,Type,Issued,Title,Language,Authors,Subjects,LoCC,Bookshelves
796,Text,1998-05-01,La Chartreuse de Parme,fr,\"Stendhal, 1783-1842\",\"Love stories; Italy -- Fiction\",PQ,
164,Text,1994-09-01,Twenty Thousand Leagues under the Sea,en,\"Verne, Jules, 1828-1905\",\"Science fiction; Adventure\",PQ,
14287,Text,2004-12-01,L'île mystérieuse,fr,\"Verne, Jules, 1828-1905\",Adventure stories,PQ,
9999,Sound,2010-01-01,An Audiobook,en,\"Reader, A.\",Spoken,PQ,
2000,Text,2000-01-01,Don Quijote,es,\"Cervantes Saavedra, Miguel de, 1547-1616\",Fiction,PQ,
";

const REPOS: &str = r#"[
 {"name":"jane-austen_pride-and-prejudice","full_name":"standardebooks/jane-austen_pride-and-prejudice","description":"Pride and Prejudice, by Jane Austen.","fork":false,"archived":false},
 {"name":"jules-verne_twenty-thousand-leagues-under-the-sea_f-p-walter","full_name":"standardebooks/jules-verne_twenty-thousand-leagues-under-the-sea_f-p-walter","description":"By Jules Verne, translated by F. P. Walter.","fork":false,"archived":false},
 {"name":"website","full_name":"standardebooks/website","description":"The website.","fork":false,"archived":false},
 {"name":"old_book","full_name":"standardebooks/old_book","description":"","fork":false,"archived":true}
]"#;

fn urls(server: &Fake) -> Urls {
    Urls {
        gutenberg_catalog: format!("{}/pg_catalog.csv", server.url),
        gutenberg_site: server.url.clone(),
        github_repos: format!("{}/repos", server.url),
        standard_site: format!("{}/ebooks/", server.url),
    }
}

fn catalogues() -> Fake {
    serve(|path| {
        if path.starts_with("/pg_catalog.csv") {
            (200, CSV.as_bytes().to_vec())
        } else if path.starts_with("/repos") {
            (200, REPOS.as_bytes().to_vec())
        } else {
            (404, Vec::new())
        }
    })
}

fn query(source: Source, search: &str, languages: &[&str]) -> Query {
    Query {
        source,
        search: search.into(),
        languages: languages.iter().map(|l| (*l).into()).collect(),
        page: 1,
    }
}

#[test]
fn gutenberg_keeps_text_books_and_cleans_authors() {
    let server = catalogues();
    let dir = tempfile::tempdir().expect("dir");
    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    let page = discover
        .search(&query(Source::Gutenberg, "", &[]))
        .expect("search");
    assert_eq!(
        (page.count, page.has_next, page.has_prev),
        (4, false, false)
    );
    let book = discover
        .book(Origin::Gutenberg, "164")
        .expect("book")
        .expect("found");
    assert_eq!(book.authors, ["Verne, Jules"]);
    assert_eq!(
        book.cover_url,
        format!("{}/cache/epub/164/pg164.cover.medium.jpg", server.url)
    );
    assert_eq!(
        book.epub_urls[0],
        format!("{}/ebooks/164.epub3.images", server.url)
    );
    assert!(
        discover
            .book(Origin::Gutenberg, "111111")
            .expect("ok")
            .is_none()
    );
}

#[test]
fn search_words_and_language_filter() {
    let server = catalogues();
    let dir = tempfile::tempdir().expect("dir");
    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    let french = discover
        .search(&query(Source::Gutenberg, "verne", &["fr"]))
        .expect("search");
    assert_eq!((french.count, french.books[0].id.as_str()), (1, "14287"));
    let any = discover
        .search(&query(Source::Gutenberg, "verne", &[]))
        .expect("search");
    assert_eq!(any.count, 2);
    let title = discover
        .search(&query(Source::Gutenberg, "chartreuse", &[]))
        .expect("search");
    assert_eq!(title.books[0].id, "796");
}

#[test]
fn standard_ebooks_names_become_titles_and_addresses() {
    let server = catalogues();
    let dir = tempfile::tempdir().expect("dir");
    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    let page = discover
        .search(&query(Source::StandardEbooks, "", &[]))
        .expect("search");
    assert_eq!(
        page.count, 2,
        "the website and the archived repository are not books"
    );
    let book = discover
        .book(Origin::StandardEbooks, "jane-austen_pride-and-prejudice")
        .expect("ok")
        .expect("found");
    assert_eq!(
        (book.title.as_str(), book.authors[0].as_str()),
        ("Pride and Prejudice", "Jane Austen")
    );
    assert_eq!(
        book.cover_url,
        format!(
            "{}/ebooks/jane-austen/pride-and-prejudice/downloads/cover.jpg",
            server.url
        )
    );
    assert_eq!(
        book.epub_urls,
        [format!(
            "{}/ebooks/jane-austen/pride-and-prejudice/downloads/jane-austen_pride-and-prejudice.epub",
            server.url
        )]
    );
    let verne = discover
        .search(&query(Source::StandardEbooks, "verne walter", &["en"]))
        .expect("search");
    assert_eq!(verne.count, 1);
}

#[test]
fn all_sources_add_up() {
    let server = catalogues();
    let dir = tempfile::tempdir().expect("dir");
    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    let page = discover
        .search(&query(Source::All, "verne", &[]))
        .expect("search");
    assert_eq!(page.count, 3);
    assert_eq!(page.books.len(), 3);
}

#[test]
fn the_catalogue_is_downloaded_once_then_read_from_the_cache() {
    let server = catalogues();
    let dir = tempfile::tempdir().expect("dir");
    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    discover
        .search(&query(Source::Gutenberg, "", &[]))
        .expect("first");
    discover
        .search(&query(Source::Gutenberg, "verne", &[]))
        .expect("second");
    assert_eq!(server.hits.lock().expect("lock").len(), 1);

    // Another run (nothing in memory) reads the file: still no request.
    discover.release();
    discover
        .search(&query(Source::Gutenberg, "", &[]))
        .expect("from disk");
    let again = Discover::with_urls(dir.path().into(), urls(&server));
    again
        .search(&query(Source::Gutenberg, "", &[]))
        .expect("new instance");
    assert_eq!(server.hits.lock().expect("lock").len(), 1);
    assert!(dir.path().join("pg_catalog.csv").is_file());
}

#[test]
fn an_old_catalogue_is_used_when_the_refresh_fails_and_stays_intact() {
    let server = serve(|_| (503, Vec::new()));
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("pg_catalog.csv");
    std::fs::write(&path, CSV).expect("cache");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 24 * 3600);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .expect("open")
        .set_modified(old)
        .expect("mtime");

    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    let page = discover
        .search(&query(Source::Gutenberg, "", &[]))
        .expect("old cache");
    assert_eq!(page.count, 4);
    assert_eq!(std::fs::read_to_string(&path).expect("read"), CSV);
    assert_eq!(
        server.hits.lock().expect("lock").len(),
        1,
        "a refresh was tried"
    );
    let leftovers = std::fs::read_dir(dir.path()).expect("dir").count();
    assert_eq!(leftovers, 1, "no temporary file left behind");
}

#[test]
fn without_a_cache_and_without_network_it_is_an_error() {
    let server = serve(|_| (503, Vec::new()));
    let dir = tempfile::tempdir().expect("dir");
    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    assert!(discover.search(&query(Source::Gutenberg, "", &[])).is_err());
    assert!(!dir.path().join("pg_catalog.csv").exists());
}

#[test]
fn paging_cuts_at_36() {
    let mut csv = String::from("Text#,Type,Title,Language,Authors,Subjects\n");
    for id in 1..=80 {
        csv.push_str(&format!("{id},Text,Book {id},en,Someone,\n"));
    }
    let server = serve(move |_| (200, csv.clone().into_bytes()));
    let dir = tempfile::tempdir().expect("dir");
    let discover = Discover::with_urls(dir.path().into(), urls(&server));
    let mut q = query(Source::Gutenberg, "", &[]);
    let first = discover.search(&q).expect("page 1");
    assert_eq!(
        (
            first.books.len(),
            first.count,
            first.has_next,
            first.has_prev
        ),
        (36, 80, true, false)
    );
    q.page = 3;
    let last = discover.search(&q).expect("page 3");
    assert_eq!(
        (last.books.len(), last.has_next, last.has_prev),
        (8, false, true)
    );
    assert_eq!(last.books[0].id, "73");
}

fn book_at(urls: Vec<String>) -> reliure_core::discover::Book {
    reliure_core::discover::Book {
        title: "T".into(),
        epub_urls: urls,
        ..Default::default()
    }
}

#[test]
fn download_tries_the_next_address() {
    let server = serve(|path| {
        if path == "/b.epub" {
            (200, b"PK-fake".to_vec())
        } else {
            (404, Vec::new())
        }
    });
    let discover = Discover::new(tempfile::tempdir().expect("dir").path().into());
    let file = discover
        .download(&book_at(vec![
            format!("{}/a.epub", server.url),
            format!("{}/b.epub", server.url),
        ]))
        .expect("second address");
    assert_eq!(std::fs::read(file.path()).expect("read"), b"PK-fake");
    let path = file.path().to_owned();
    drop(file);
    assert!(!path.exists(), "the temporary file goes away");
}

#[test]
fn an_empty_or_huge_download_is_refused() {
    let server = serve(|path| match path {
        "/empty.epub" => (200, Vec::new()),
        "/huge.epub" => (200, vec![0; MAX_EPUB_BYTES as usize + 1]),
        _ => (404, Vec::new()),
    });
    let discover = Discover::new(tempfile::tempdir().expect("dir").path().into());
    for name in ["empty", "huge", "missing"] {
        let url = format!("{}/{name}.epub", server.url);
        assert!(discover.download(&book_at(vec![url])).is_err(), "{name}");
    }
    assert!(discover.download(&book_at(Vec::new())).is_err());
}
