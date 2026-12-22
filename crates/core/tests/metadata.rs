//! The three sources and the merge, against a local server: no test touches the Internet.

use std::sync::{Arc, Mutex};
use std::thread;

use reliure_core::catalog::{BookUpdate, Catalog, apply_online_metadata};
use reliure_core::metadata::{Client, Query, Source};
use reliure_core::{books, models::Book, settings::Settings};
use tiny_http::{Header, Response, Server};

/// Serves `route(path_and_query)` → `(status, body)` until dropped; records every request.
struct Fake {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn serve(route: impl Fn(&str) -> (u16, Vec<u8>) + Send + 'static) -> Fake {
    let server = Server::http("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", server.server_addr().to_ip().expect("ip"));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    thread::spawn(move || {
        for request in server.incoming_requests() {
            let target = request.url().to_owned();
            seen.lock().expect("lock").push(target.clone());
            let (status, body) = route(&target);
            let header = Header::from_bytes("Content-Type", "text/plain").expect("header");
            let _ = request.respond(
                Response::from_data(body)
                    .with_status_code(status)
                    .with_header(header),
            );
        }
    });
    Fake { url, requests }
}

fn query(title: &str) -> Query {
    Query {
        title: title.into(),
        authors: vec!["Robin Hobb".into()],
        ..Query::default()
    }
}

const GOOGLE: &str = r#"{"items":[{"id":"g1","volumeInfo":{
    "title":"L'assassin royal","authors":["Robin Hobb"],"publisher":"Pygmalion",
    "publishedDate":"1998","language":"fr","description":"<p>Fitz&nbsp;grandit</p>",
    "categories":["Fantasy"],
    "industryIdentifiers":[{"type":"ISBN_10","identifier":"2857046782"},{"type":"ISBN_13","identifier":"9782857046783"}],
    "imageLinks":{"thumbnail":"http://books.google.com/books/content?id=x&zoom=1&edge=curl"}}}]}"#;

const OPEN_LIBRARY_TEXT: &str = r#"{"docs":[{"key":"/works/OL1W","title":"Assassin's Apprentice",
    "author_name":["Robin Hobb"],"first_publish_year":1995,"isbn":["0553573403","9780553573404"],
    "language":["eng"],"cover_i":42,"publisher":["Bantam"],"subject":["Fantasy","Magic"]}]}"#;

const BNF: &str = r#"<srw:searchRetrieveResponse xmlns:srw="http://www.loc.gov/zing/srw/"><srw:records><srw:record>
<srw:recordData><oai_dc:dc xmlns:oai_dc="http://www.openarchives.org/OAI/2.0/oai_dc/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier>http://catalogue.bnf.fr/ark:/12148/cb412481349</dc:identifier>
<dc:title>L'assassin royal / Robin Hobb</dc:title>
<dc:creator>Hobb, Robin (1952-....). Auteur du texte</dc:creator>
<dc:publisher>J'ai lu (Paris)</dc:publisher><dc:date>2008</dc:date><dc:language>fre</dc:language>
</oai_dc:dc></srw:recordData></srw:record></srw:records></srw:searchRetrieveResponse>"#;

/// A client whose three sources answer with `google`, `openlibrary` and `bnf`.
fn client(google: &Fake, openlibrary: &Fake, bnf: &Fake) -> Client {
    let mut client = Client::new();
    client.google_url = google.url.clone();
    client.openlibrary_url = openlibrary.url.clone();
    client.bnf_url = bnf.url.clone();
    client
}

fn decoded(target: &str) -> String {
    percent_encoding::percent_decode_str(&target.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

#[test]
fn the_three_sources_are_queried_merged_and_ranked() {
    let google = serve(|_| (200, GOOGLE.into()));
    let openlibrary = serve(|_| (200, OPEN_LIBRARY_TEXT.into()));
    let bnf = serve(|_| (200, BNF.into()));
    let client = client(&google, &openlibrary, &bnf);

    let found = client
        .search(&Query {
            language: "fr".into(),
            ..query("L'assassin royal")
        })
        .expect("search");
    assert!(found.failed.is_empty());

    let google_request = decoded(&google.requests.lock().expect("lock")[0]);
    assert!(
        google_request.contains("q=intitle:L'assassin royal inauthor:Robin Hobb"),
        "{google_request}"
    );
    let bnf_request = decoded(&bnf.requests.lock().expect("lock")[0]);
    assert!(
        bnf_request.contains("recordSchema=dublincore"),
        "{bnf_request}"
    );

    // Google (fr, cover, description, ISBN) first; the BnF edition has the same title, author
    // and language: merged into it later or listed after, never before.
    let first = &found.candidates[0];
    assert_eq!(first.source, Source::GoogleBooks);
    assert_eq!(first.isbn, "9782857046783");
    assert_eq!(first.language, "fr");
    assert_eq!(first.description, "Fitz grandit");
    assert_eq!(
        first.cover_url,
        "https://books.google.com/books/content?id=x&zoom=1"
    );
    // The BnF record has the same title, first author "Hobb, Robin" ≠ "Robin Hobb": it stays apart.
    let bnf_edition = found
        .candidates
        .iter()
        .find(|c| c.source == Source::Bnf)
        .expect("bnf");
    assert_eq!(bnf_edition.title, "L'assassin royal");
    assert_eq!(bnf_edition.authors, ["Hobb, Robin"]);
    assert_eq!(bnf_edition.publisher, "J'ai lu");
    assert_eq!(
        (
            bnf_edition.published.as_str(),
            bnf_edition.language.as_str()
        ),
        ("2008", "fr")
    );
    let english = found
        .candidates
        .iter()
        .find(|c| c.source == Source::OpenLibrary)
        .expect("ol");
    assert_eq!(english.isbn, "9780553573404");
    assert_eq!(english.language, "en");
    assert_eq!(
        english.cover_url,
        "https://covers.openlibrary.org/b/id/42-L.jpg"
    );
    assert_eq!(
        found.candidates.last().map(|c| c.source),
        Some(Source::OpenLibrary),
        "English last for fr"
    );
}

#[test]
fn an_isbn_uses_the_edition_api_of_open_library() {
    let openlibrary = serve(|_| {
        (
            200,
            r#"{"ISBN:9780141439600":{"key":"/books/OL3703019M","title":"A Tale of Two Cities",
            "authors":[{"name":"Charles Dickens"}],"publishers":[{"name":"Penguin Books"}],"publish_date":"2003",
            "cover":{"large":"https://covers.openlibrary.org/b/id/8493695-L.jpg"},
            "identifiers":{"isbn_13":["9780141439600"],"isbn_10":["0141439602"]},
            "subjects":[{"name":"English fiction"}],"number_of_pages":488}}"#
                .into(),
        )
    });
    let nothing = serve(|_| (200, "{}".into()));
    let client = client(&nothing, &openlibrary, &nothing);
    let found = client
        .search(&Query {
            isbn: "978-0-14-143960-0".into(),
            ..Query::default()
        })
        .expect("search");
    let request = decoded(&openlibrary.requests.lock().expect("lock")[0]);
    assert!(
        request.starts_with("/api/books?") && request.contains("bibkeys=ISBN:9780141439600"),
        "{request}"
    );
    let edition = found
        .candidates
        .iter()
        .find(|c| c.source == Source::OpenLibrary)
        .expect("edition");
    assert_eq!(edition.isbn, "9780141439600");
    assert_eq!(
        edition.cover_url,
        "https://covers.openlibrary.org/b/id/8493695-L.jpg"
    );
    assert_eq!(
        (edition.publisher.as_str(), edition.page_count),
        ("Penguin Books", 488)
    );
}

#[test]
fn one_source_failing_is_reported_not_fatal() {
    let google = serve(|_| (429, Vec::new()));
    let openlibrary = serve(|_| (200, OPEN_LIBRARY_TEXT.into()));
    let bnf = serve(|_| (200, "<not-xml".into()));
    let found = client(&google, &openlibrary, &bnf)
        .search(&query("Assassin"))
        .expect("partial answer");
    assert_eq!(found.candidates.len(), 1);
    let mut failed: Vec<Source> = found.failed.iter().map(|(source, _)| *source).collect();
    failed.sort_by_key(|s| s.name());
    assert_eq!(failed, [Source::Bnf, Source::GoogleBooks]);
}

#[test]
fn it_is_an_error_only_when_every_source_fails() {
    let broken = serve(|_| (500, Vec::new()));
    let error = client(&broken, &broken, &broken)
        .search(&query("Dune"))
        .expect_err("all failed");
    assert!(format!("{error:#}").contains("all metadata sources failed"));
}

#[test]
fn nothing_to_search_asks_nobody() {
    let silent = serve(|_| (500, Vec::new()));
    let found = client(&silent, &silent, &silent)
        .search(&Query::default())
        .expect("empty is fine");
    assert!(found.candidates.is_empty() && found.failed.is_empty());
    assert!(silent.requests.lock().expect("lock").is_empty());
}

#[test]
fn covers_are_downloaded_up_to_the_limit() {
    let server = serve(|path| match path {
        "/ok.jpg" => (200, "x".repeat(2_000_000).into_bytes()),
        "/huge.jpg" => (200, "x".repeat(13 << 20).into_bytes()),
        _ => (404, Vec::new()),
    });
    let client = Client::new();
    assert_eq!(
        client
            .fetch_image(&format!("{}/ok.jpg", server.url))
            .expect("ok")
            .len(),
        2_000_000
    );
    assert!(
        client
            .fetch_image(&format!("{}/huge.jpg", server.url))
            .is_err()
    );
    assert!(
        client
            .fetch_image(&format!("{}/missing.jpg", server.url))
            .is_err()
    );
    assert!(client.fetch_image("").is_err());
}

fn png() -> Vec<u8> {
    let image = image::RgbImage::from_fn(60, 90, |x, y| {
        image::Rgb([(x * 4) as u8, (y * 2) as u8, 200])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("png");
    out.into_inner()
}

fn catalog_with_a_book(dir: &std::path::Path) -> (Catalog, i64) {
    let db = Arc::new(reliure_core::db::Db::open_in_memory().expect("db"));
    let book = Book {
        title: "Old title".into(),
        ..Book::default()
    };
    let id = db.write(|tx| books::create(tx, &book)).expect("create");
    (
        Catalog::new(db, Settings::default(), dir.join("covers")),
        id,
    )
}

#[test]
fn applying_saves_the_fields_and_replaces_the_cover() {
    let server = serve(|path| {
        if path == "/cover.png" {
            (200, png())
        } else {
            (404, Vec::new())
        }
    });
    let dir = tempfile::tempdir().expect("dir");
    let (catalog, id) = catalog_with_a_book(dir.path());
    let update = BookUpdate {
        id,
        title: "New title".into(),
        authors: vec!["Ada".into()],
        ..BookUpdate::default()
    };

    let applied = apply_online_metadata(
        &catalog,
        &Client::new(),
        &update,
        &format!("{}/cover.png", server.url),
    )
    .expect("apply");
    assert_eq!(applied.cover, Some(format!("{id}.jpg")));
    assert!(applied.cover_warning.is_none());
    assert!(
        dir.path()
            .join("covers")
            .join(format!("{id}.jpg"))
            .is_file()
    );
    let book = catalog
        .db
        .read(|c| books::load(c, id))
        .expect("read")
        .expect("book");
    assert_eq!(
        (book.title.as_str(), book.cover_path.as_str()),
        ("New title", format!("{id}.jpg").as_str())
    );
}

#[test]
fn a_cover_that_fails_is_a_warning_not_an_error() {
    let server = serve(|_| (404, Vec::new()));
    let dir = tempfile::tempdir().expect("dir");
    let (catalog, id) = catalog_with_a_book(dir.path());
    let update = BookUpdate {
        id,
        title: "New title".into(),
        ..BookUpdate::default()
    };
    let applied = apply_online_metadata(
        &catalog,
        &Client::new(),
        &update,
        &format!("{}/x.png", server.url),
    )
    .expect("metadata saved");
    assert!(applied.cover.is_none() && applied.cover_warning.is_some());
    let book = catalog
        .db
        .read(|c| books::load(c, id))
        .expect("read")
        .expect("book");
    assert_eq!(
        (book.title.as_str(), book.cover_path.as_str()),
        ("New title", "")
    );
}
