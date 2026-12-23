use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use percent_encoding::percent_decode_str;
use rusqlite::OptionalExtension as _;
use tiny_http::{Method, Request, Response, ResponseBox, Server};

use super::{catalog, feed, files, valid_cover_name};
use crate::db::Db;

const WORKERS: usize = 4;
const RETRY_DELAY: Duration = Duration::from_millis(40);
const STOP_TIMEOUT: Duration = Duration::from_secs(2);
const RECV_TIMEOUT: Duration = Duration::from_millis(200);

pub struct OpdsServer {
    port: u16,
    server: Arc<Server>,
    stopping: Arc<AtomicBool>,
    workers: Vec<JoinHandle<()>>,
}

impl OpdsServer {
    pub fn start(db: Arc<Db>, covers: PathBuf, port: u16) -> Result<Self> {
        Self::listen(db, covers, SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port))
    }

    /// Binding to loopback or passing port zero is useful for local integration tests.
    pub fn listen(db: Arc<Db>, covers: PathBuf, addr: SocketAddrV4) -> Result<Self> {
        let listener = bind(addr).with_context(|| format!("listening on port {}", addr.port()))?;
        let port = listener.local_addr()?.port();
        let server =
            Arc::new(Server::from_listener(listener, None).map_err(anyhow::Error::from_boxed)?);
        let mut opds = Self {
            port,
            server,
            stopping: Arc::default(),
            workers: Vec::new(),
        };
        let catalog = Arc::new(Catalog { db, covers, port });
        for _ in 0..WORKERS {
            let server = Arc::downgrade(&opds.server);
            let stopping = opds.stopping.clone();
            let catalog = catalog.clone();
            opds.workers
                .push(thread::Builder::new().name("opds".into()).spawn(move || {
                    while !stopping.load(Ordering::Acquire) {
                        let Some(server) = server.upgrade() else {
                            break;
                        };
                        let request = server.recv_timeout(RECV_TIMEOUT);
                        // A client still downloading should not hold the listening socket open.
                        drop(server);
                        match request {
                            Ok(Some(request)) => catalog.respond(request),
                            Ok(None) => {}
                            Err(error) => {
                                log::debug!("OPDS receive failed: {error}");
                                thread::sleep(RETRY_DELAY);
                            }
                        }
                    }
                })?);
        }
        Ok(opds)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Give requests in progress time to finish. A slow client must not hold up the app.
    pub fn stop(mut self) {
        self.signal_stop();
        let workers = std::mem::take(&mut self.workers);
        drop(self);
        let deadline = Instant::now() + STOP_TIMEOUT;
        while workers.iter().any(|worker| !worker.is_finished()) && Instant::now() < deadline {
            thread::sleep(RETRY_DELAY);
        }
        for worker in workers {
            if worker.is_finished() && worker.join().is_err() {
                log::warn!("an OPDS worker stopped unexpectedly");
            }
        }
    }

    fn signal_stop(&self) {
        self.stopping.store(true, Ordering::Release);
        for _ in &self.workers {
            self.server.unblock();
        }
    }
}

impl Drop for OpdsServer {
    fn drop(&mut self) {
        self.signal_stop();
    }
}

fn bind(addr: SocketAddrV4) -> io::Result<TcpListener> {
    let deadline = Instant::now() + STOP_TIMEOUT;
    loop {
        match TcpListener::bind(addr) {
            Err(error) if error.kind() == io::ErrorKind::AddrInUse && Instant::now() < deadline => {
                thread::sleep(RETRY_DELAY);
            }
            result => return result,
        }
    }
}

struct Catalog {
    db: Arc<Db>,
    covers: PathBuf,
    port: u16,
}

impl Catalog {
    fn respond(&self, request: Request) {
        let response = match self.reply(&request) {
            Ok(response) => response,
            Err(error) => {
                log::debug!("OPDS request failed: {error:#}");
                error_reply(500, "Internal Server Error")
            }
        };
        if let Err(error) = request.respond(response) {
            log::debug!("OPDS response failed: {error}");
        }
    }

    fn reply(&self, request: &Request) -> Result<ResponseBox> {
        if !matches!(request.method(), Method::Get | Method::Head) {
            return Ok(error_reply(405, "Method Not Allowed")
                .with_header(files::header("Allow", "GET, HEAD")?));
        }
        let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
        let Ok(path) = percent_decode_str(path).decode_utf8() else {
            return Ok(not_found());
        };
        let base = base_url(request, self.port);
        let now = jiff::Timestamp::now();
        let document = match path.as_ref() {
            "/" => feed::root(&base, now)?,
            "/opensearch.xml" => feed::open_search(&base)?,
            "/recent" => catalog::render(&self.db, &base, catalog::Page::Recent, now)?,
            "/authors" | "/series" => catalog::groups(&self.db, &base, group(&path), now)?,
            "/search" => {
                let query = search_query(query);
                catalog::render(&self.db, &base, catalog::Page::Search(query), now)?
            }
            path => {
                let segments: Vec<_> = path.trim_end_matches('/').split('/').collect();
                match segments.as_slice() {
                    ["", "authors" | "series", raw_id] => {
                        let Some(id) = positive_id(raw_id) else {
                            return Ok(not_found());
                        };
                        catalog::render(
                            &self.db,
                            &base,
                            catalog::Page::GroupBooks(group(path), id, path.to_owned()),
                            now,
                        )?
                    }
                    ["", "books", raw_book, "files", raw_file] => {
                        if let (Some(book), Some(file)) =
                            (positive_id(raw_book), positive_id(raw_file))
                        {
                            return self.download(request, book, file);
                        }
                        return Ok(not_found());
                    }
                    ["", "covers", _] => {
                        let name = path.strip_prefix("/covers/").unwrap_or_default();
                        return self.cover(request, name);
                    }
                    _ => return Ok(not_found()),
                }
            }
        };
        let mime = format!("{}; charset=utf-8", document.content_type);
        Ok(Response::from_data(document.body)
            .with_header(files::header("Content-Type", &mime)?)
            .boxed())
    }

    fn download(&self, request: &Request, book: i64, file: i64) -> Result<ResponseBox> {
        let record = self.db.read(|conn| {
            let title: Option<String> = conn
                .query_row(
                    "SELECT b.title FROM file f JOIN book b ON b.id = f.book_id
                 WHERE b.id = ?1 AND f.id = ?2 AND f.format = 'epub' COLLATE NOCASE",
                    (book, file),
                    |row| row.get(0),
                )
                .optional()?;
            Ok(match title {
                Some(title) => crate::books::file(conn, file)?.map(|f| (title, f)),
                None => None,
            })
        })?;
        let Some((title, file)) = record else {
            return Ok(not_found());
        };
        let path = crate::embedded::local_path(&self.db, &file)?;
        serve_file(&path, feed::EPUB, Some(&title), request)
    }

    fn cover(&self, request: &Request, name: &str) -> Result<ResponseBox> {
        if !valid_cover_name(name) {
            return Ok(not_found());
        }
        let path = self.covers.join(name);
        // A symlink in the covers directory must not expose another local file.
        if !path
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_file())
        {
            return Ok(not_found());
        }
        serve_file(&path, files::cover_type(&path), None, request)
    }
}

fn serve_file(
    path: &Path,
    mime: &str,
    title: Option<&str>,
    request: &Request,
) -> Result<ResponseBox> {
    match files::serve(path, mime, title, header(request, "Range")) {
        Ok(response) => Ok(response),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            Ok(not_found())
        }
        Err(error) => Err(error.into()),
    }
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

fn base_url(request: &Request, port: u16) -> String {
    let scheme = match header(request, "X-Forwarded-Proto") {
        Some("https") => "https",
        _ => "http",
    };
    match header(request, "Host").filter(|host| {
        !host.is_empty()
            && !host.contains(['/', '\\', '?', '#', '@'])
            && !host.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    }) {
        Some(host) => format!("{scheme}://{host}"),
        None => format!("{scheme}://127.0.0.1:{port}"),
    }
}

fn positive_id(raw: &str) -> Option<i64> {
    raw.parse().ok().filter(|id| *id > 0)
}

fn group(path: &str) -> catalog::Group {
    if path.starts_with("/authors") {
        catalog::Group::Author
    } else {
        catalog::Group::Series
    }
}

fn search_query(raw: &str) -> String {
    for (key, value) in raw
        .split('&')
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
    {
        if percent_decode_str(key)
            .decode_utf8()
            .is_ok_and(|key| key == "q")
        {
            let value = value.replace('+', " ");
            if let Ok(value) = percent_decode_str(&value).decode_utf8() {
                return value.trim().to_owned();
            }
        }
    }
    String::new()
}

fn not_found() -> ResponseBox {
    error_reply(404, "404 page not found")
}

fn error_reply(status: u16, text: &str) -> ResponseBox {
    Response::from_string(format!("{text}\n"))
        .with_status_code(status)
        .boxed()
}
