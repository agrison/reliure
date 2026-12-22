mod common;

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use reliure_core::db::Db;
use reliure_core::models::{Author, Book, BookFile, Contribution, Series};
use reliure_core::opds::OpdsServer;

const TITLE: &str = "Étoiles & <Lune> \"Bleue\"";
const EPUB: &[u8] = b"epub bytes";

struct Fixture {
    dir: tempfile::TempDir,
    db: Arc<Db>,
    book_path: String,
    author_path: String,
    series_path: String,
    pdf_path: String,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let covers = dir.path().join("covers");
        std::fs::create_dir(&covers).unwrap();
        std::fs::write(covers.join("1.jpg"), b"jpg").unwrap();
        std::fs::write(dir.path().join("private.jpg"), b"private").unwrap();
        let epub = dir.path().join("book.epub");
        let pdf = dir.path().join("book.pdf");
        std::fs::write(&epub, EPUB).unwrap();
        std::fs::write(&pdf, b"pdf").unwrap();
        let db = Arc::new(common::db());
        let book = common::add(
            &db,
            &Book {
                description: "Une histoire & sa suite.".into(),
                cover_path: "1.jpg".into(),
                series: Some(Series {
                    name: "Cycle".into(),
                    ..Series::default()
                }),
                series_index: Some(4.0),
                authors: vec![Contribution {
                    author: Author {
                        name: "Ursula K. Le Guin".into(),
                        ..Author::default()
                    },
                    role: "aut".into(),
                    ..Contribution::default()
                }],
                files: vec![BookFile {
                    path: epub.display().to_string(),
                    format: "epub".into(),
                    size: EPUB.len() as i64,
                    ..BookFile::default()
                }],
                ..common::titled(TITLE)
            },
        );
        let pdf_id = common::add(
            &db,
            &Book {
                files: vec![BookFile {
                    path: pdf.display().to_string(),
                    format: "pdf".into(),
                    ..BookFile::default()
                }],
                ..common::titled("PDF seulement")
            },
        );
        let library = common::load_library(&db);
        let entry = library.book(book).unwrap();
        let ebook_id = entry.files[0].id;
        let author = entry.authors[0].author.id;
        let series = entry.series.as_ref().unwrap().id;
        let pdf_file = library.book(pdf_id).unwrap().files[0].id;
        Self {
            dir,
            db,
            book_path: format!("/books/{book}/files/{ebook_id}"),
            author_path: format!("/authors/{author}"),
            series_path: format!("/series/{series}"),
            pdf_path: format!("/books/{pdf_id}/files/{pdf_file}"),
        }
    }

    fn covers(&self) -> PathBuf {
        self.dir.path().join("covers")
    }

    fn listen(&self, port: u16) -> OpdsServer {
        OpdsServer::listen(
            self.db.clone(),
            self.covers(),
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        )
        .unwrap()
    }
}

struct Reply {
    headers: String,
    body: Vec<u8>,
}

impl Reply {
    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).unwrap()
    }
}

fn request(server: &OpdsServer, method: &str, path: &str, headers: &str) -> Reply {
    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        socket,
        "{method} {path} HTTP/1.1\r\nHost: reliure.local\r\nConnection: close\r\n{headers}\r\n"
    )
    .unwrap();
    let mut bytes = Vec::new();
    socket.read_to_end(&mut bytes).unwrap();
    let split = bytes
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .unwrap();
    Reply {
        headers: String::from_utf8(bytes[..split].to_vec())
            .unwrap()
            .to_ascii_lowercase(),
        body: bytes[split + 4..].to_vec(),
    }
}

#[test]
fn navigation_and_open_search_match_the_go_catalog() {
    let fixture = Fixture::new();
    let server = fixture.listen(0);
    let root = request(&server, "GET", "/", "");
    assert!(
        root.headers
            .contains("application/atom+xml;profile=opds-catalog;kind=navigation")
    );
    for wanted in [
        ">Ajouts récents<",
        "href=\"http://reliure.local/authors\"",
        "opensearch.xml",
    ] {
        assert!(root.text().contains(wanted));
    }
    let authors = request(&server, "GET", "/authors", "");
    assert!(authors.text().contains(">Ursula K. Le Guin (1)<"));
    assert!(authors.text().contains(&fixture.author_path));
    let groups = request(&server, "GET", "/series", "");
    assert!(groups.text().contains(">Cycle (1)<"));
    assert!(groups.text().contains(&fixture.series_path));
    let open = request(
        &server,
        "GET",
        "/opensearch.xml",
        "X-Forwarded-Proto: https\r\n",
    );
    assert!(
        open.headers
            .contains("application/opensearchdescription+xml")
    );
    assert!(
        open.text()
            .contains("https://reliure.local/search?q={searchTerms}")
    );
}

#[test]
fn acquisition_feeds_escape_xml_and_exclude_pdf_only_books() {
    let fixture = Fixture::new();
    let server = fixture.listen(0);
    for path in [
        "/recent",
        &fixture.author_path,
        &fixture.series_path,
        "/search?q=etoiles",
    ] {
        let reply = request(&server, "GET", path, "");
        assert!(
            reply
                .headers
                .contains("application/atom+xml;profile=opds-catalog;kind=acquisition")
        );
        let xml = reply.text();
        assert!(xml.contains("Étoiles &amp; &lt;Lune&gt;"));
        assert!(xml.contains("Bleue"));
        assert!(!xml.contains("PDF seulement"));
        assert!(xml.contains("application/epub+zip") && xml.contains(&fixture.book_path));
        assert!(xml.contains("href=\"http://reliure.local/covers/1.jpg\""));
        assert!(xml.contains(">Cycle #4<"));
    }
    let reply = request(&server, "GET", "/search?q=%C3%A9toiles+%26+%22", "");
    assert!(reply.text().contains("/search?q=%C3%A9toiles%20%26%20%22"));
    assert!(reply.text().contains("Recherche: étoiles &amp;"));
}

#[test]
fn download_supports_get_head_ranges_and_utf8_names() {
    let fixture = Fixture::new();
    let server = fixture.listen(0);
    let reply = request(&server, "GET", &fixture.book_path, "");
    assert!(reply.headers.starts_with("http/1.1 200"));
    assert!(reply.headers.contains("content-type: application/epub+zip"));
    assert!(reply.headers.contains("filename*=utf-8''%c3%89toiles"));
    assert_eq!(reply.body, EPUB);
    let head = request(&server, "HEAD", &fixture.book_path, "");
    assert!(head.headers.contains("content-length: 10"));
    assert!(head.body.is_empty());
    for (range, expected, bytes) in [
        ("0-3", "0-3/10", &EPUB[..4]),
        ("7-", "7-9/10", &EPUB[7..]),
        ("-3", "7-9/10", &EPUB[7..]),
        ("8-100", "8-9/10", &EPUB[8..]),
    ] {
        let reply = request(
            &server,
            "GET",
            &fixture.book_path,
            &format!("Range: bytes={range}\r\n"),
        );
        assert!(reply.headers.starts_with("http/1.1 206"));
        assert!(
            reply
                .headers
                .contains(&format!("content-range: bytes {expected}"))
        );
        assert_eq!(reply.body, bytes);
    }
    for range in ["10-", "3-2", "-0", "bogus"] {
        let reply = request(
            &server,
            "GET",
            &fixture.book_path,
            &format!("Range: bytes={range}\r\n"),
        );
        assert!(reply.headers.starts_with("http/1.1 416"));
        assert!(reply.headers.contains("content-range: bytes */10"));
    }
    assert!(
        request(&server, "GET", &fixture.pdf_path, "")
            .headers
            .starts_with("http/1.1 404")
    );
}

#[test]
fn covers_are_regular_files_inside_the_cache() {
    let fixture = Fixture::new();
    let server = fixture.listen(0);
    let cover = request(&server, "GET", "/covers/1.jpg", "");
    assert!(cover.headers.contains("image/jpeg"));
    assert_eq!(cover.body, b"jpg");
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        fixture.dir.path().join("private.jpg"),
        fixture.covers().join("link.jpg"),
    )
    .unwrap();
    for path in [
        "/covers/%2e%2e%2fprivate.jpg",
        "/covers/%2e%2e%5cprivate.jpg",
        "/covers/link.jpg",
        "/covers/%ff",
        "/books/0/files/1",
    ] {
        assert!(
            request(&server, "GET", path, "")
                .headers
                .starts_with("http/1.1 404"),
            "{path}"
        );
    }
}

#[test]
fn can_stop_and_restart_on_the_same_port() {
    let fixture = Fixture::new();
    let first = fixture.listen(0);
    let port = first.port();
    assert!(
        request(&first, "GET", "/", "")
            .headers
            .starts_with("http/1.1 200")
    );
    first.stop();
    let second = fixture.listen(port);
    assert!(
        request(&second, "GET", "/", "")
            .headers
            .starts_with("http/1.1 200")
    );
    second.stop();
}
