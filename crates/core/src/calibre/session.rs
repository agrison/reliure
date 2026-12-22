use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use serde_json::{Value, json};

use super::metadata;
use super::protocol::{Message, Opcode, Payload, op, read_message, write_message};
use crate::library::remote_path::{is_inbox_path, is_relative_path};
use crate::models::Book;

const BUFFER: usize = 64 * 1024;
const MAX_FILE_FETCH: u64 = 16 << 20;
const MAX_DRAIN_BYTES: u64 = 64 << 20;
const EJECT_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub struct DeviceInfo {
    pub name: String,
    pub max_packet: u64,
    pub can_acknowledge_send: bool,
}

/// All commands hold the same lock from the first frame to the last byte.
pub struct Session {
    inner: Mutex<Inner>,
    socket: TcpStream,
    open: AtomicBool,
    info: OnceLock<DeviceInfo>,
}

struct Inner {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
    timeout: Duration,
}

enum ExchangeError {
    /// There is no longer a known message boundary on the connection.
    Broken(anyhow::Error),
    /// The peer declined a command or sent too much data, but the reply is fully consumed.
    Rejected(anyhow::Error),
}

impl From<anyhow::Error> for ExchangeError {
    fn from(error: anyhow::Error) -> Self {
        Self::Broken(error)
    }
}

impl From<io::Error> for ExchangeError {
    fn from(error: io::Error) -> Self {
        Self::Broken(error.into())
    }
}

impl Session {
    pub fn handshake(socket: TcpStream, name: &str, uuid: &str, timeout: Duration) -> Result<Self> {
        let session = Self::new(socket, timeout)?;
        session.negotiate(name, uuid)?;
        Ok(session)
    }

    pub(super) fn new(socket: TcpStream, timeout: Duration) -> Result<Self> {
        socket.set_nonblocking(false)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
        let writer = socket.try_clone()?;
        let reader = BufReader::new(socket.try_clone()?);
        Ok(Self {
            socket,
            inner: Mutex::new(Inner {
                writer,
                reader,
                timeout,
            }),
            open: AtomicBool::new(true),
            info: OnceLock::new(),
        })
    }

    pub fn device_info(&self) -> Option<&DeviceInfo> {
        self.info.get()
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    pub(super) fn negotiate(&self, name: &str, uuid: &str) -> Result<()> {
        self.exchange(|inner| {
            let reply = inner.call(
                op::GET_INITIALIZATION_INFO,
                &payload(json!({
                    "serverProtocolVersion": 1,
                    "validExtensions": ["epub", "pdf"],
                    "passwordChallenge": "",
                    "currentLibraryName": name,
                    "currentLibraryUUID": uuid,
                    "pubdateFormat": "",
                    "timestampFormat": "",
                    "lastModifiedFormat": "",
                    "calibre_version": [7, 0, 0],
                    "canSupportUpdateBooks": true,
                    "canSupportLpathChanges": true
                })),
            )?;
            if reply.op != op::OK {
                return Err(
                    anyhow!("Calibre initialization rejected (opcode {})", reply.op).into(),
                );
            }
            if reply.payload.get("versionOK").and_then(Value::as_bool) != Some(true) {
                return Err(anyhow!("Calibre protocol version mismatch").into());
            }
            let max_packet = reply
                .payload
                .get("maxBookContentPacketLen")
                .and_then(unsigned)
                .filter(|length| *length > 0)
                .unwrap_or(4096);
            let can_acknowledge_send = reply
                .payload
                .get("canSendOkToSendbook")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let info = inner.call(op::GET_DEVICE_INFORMATION, &Payload::new())?;
            let mut device_name = "Liseuse".to_owned();
            if info.op == op::OK
                && let Some(data) = info.payload.get("device_info").and_then(Value::as_object)
            {
                if let Some(name) = data
                    .get("device_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                {
                    device_name = name.to_owned();
                }
                inner.call(op::SET_CALIBRE_DEVICE_INFO, data)?;
            }
            self.info
                .set(DeviceInfo {
                    name: device_name,
                    max_packet,
                    can_acknowledge_send,
                })
                .map_err(|_| anyhow!("Calibre session already negotiated"))?;
            Ok(())
        })
    }

    pub fn send_book(
        &self,
        book: &Book,
        file: &Path,
        lpath: &str,
        this_book: usize,
        total_books: usize,
    ) -> Result<String> {
        self.send_book_receipt(book, file, lpath, this_book, total_books)
            .map(|(path, _)| path)
    }

    pub(crate) fn send_book_receipt(
        &self,
        book: &Book,
        file: &Path,
        lpath: &str,
        this_book: usize,
        total_books: usize,
    ) -> Result<(String, u64)> {
        self.send(
            file,
            lpath,
            Some(metadata::book(book)),
            this_book,
            total_books,
        )
    }

    pub fn send_file(
        &self,
        path: &Path,
        lpath: &str,
        metadata: Option<Payload>,
        this_book: usize,
        total_books: usize,
    ) -> Result<String> {
        self.send(path, lpath, metadata, this_book, total_books)
            .map(|(path, _)| path)
    }

    fn send(
        &self,
        path: &Path,
        lpath: &str,
        metadata: Option<Payload>,
        this_book: usize,
        total_books: usize,
    ) -> Result<(String, u64)> {
        validate_path(lpath)?;
        let info = self
            .device_info()
            .context("Calibre handshake not complete")?;
        ensure!(path.metadata()?.is_file(), "not a regular file");
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let mut metadata = metadata.unwrap_or_else(|| metadata::file(lpath));
        metadata.insert("lpath".into(), json!(lpath));
        metadata.insert("size".into(), json!(length));
        let command = payload(json!({
            "lpath": lpath,
            "length": length,
            "metadata": metadata,
            "thisBook": this_book,
            "totalBooks": total_books,
            "willStreamBooks": true,
            "willStreamBinary": true,
            "wantsSendOkToSendbook": info.can_acknowledge_send,
            "canSupportLpathChanges": true
        }));

        self.exchange(|inner| {
            let mut effective = lpath.to_owned();
            if info.can_acknowledge_send {
                let reply = inner.call(op::SEND_BOOK, &command)?;
                match reply.op {
                    op::ERROR => {
                        let reason = reply
                            .payload
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("no message");
                        return Err(ExchangeError::Rejected(anyhow!(
                            "Calibre device rejected the file: {reason}"
                        )));
                    }
                    op::OK => {}
                    other => {
                        return Err(anyhow!("unexpected Calibre SEND_BOOK reply: {other}").into());
                    }
                }
                if let Some(path) = reply
                    .payload
                    .get("lpath")
                    .and_then(Value::as_str)
                    .filter(|path| !path.is_empty())
                {
                    validate_path(path)?;
                    effective = path.to_owned();
                }
            } else {
                write_message(&mut inner.writer, op::SEND_BOOK, &command)?;
            }
            copy_exact(&mut file, &mut inner.writer, length).context("streaming Calibre file")?;
            if file.metadata()?.len() != length {
                return Err(anyhow!("file size changed during Calibre transfer").into());
            }
            Ok((effective, length))
        })
    }

    /// Reads a file inside the reader's configured Calibre inbox.
    pub fn get_file(&self, lpath: &str) -> Result<Option<Vec<u8>>> {
        validate_path(lpath)?;
        self.fetch_file(lpath)
    }

    /// Like `get_file`, but `..` segments are allowed: KOReader's statistics database lives in
    /// `koreader/settings/`, next to or above the inbox. Read-only; the reader resolves the path.
    pub fn get_file_above_inbox(&self, lpath: &str) -> Result<Option<Vec<u8>>> {
        ensure!(
            is_relative_path(lpath),
            "Calibre path must be relative to the device"
        );
        self.fetch_file(lpath)
    }

    fn fetch_file(&self, lpath: &str) -> Result<Option<Vec<u8>>> {
        self.exchange(|inner| {
            let reply = inner.call(
                op::GET_BOOK_FILE_SEGMENT,
                &payload(json!({
                    "lpath": lpath,
                    "position": 0,
                    "thisBook": 0,
                    "totalBooks": 1,
                    "canStream": true,
                    "canStreamBinary": true
                })),
            )?;
            match reply.op {
                op::NOOP => return Ok(None),
                op::OK => {}
                other => return Err(anyhow!("unexpected Calibre file reply: {other}").into()),
            }
            let length = match reply.payload.get("fileLength") {
                None | Some(Value::Null) => 0,
                Some(value) => unsigned(value).context("invalid Calibre file length")?,
            };
            if length == 0 {
                return Ok(None);
            }
            if length > MAX_FILE_FETCH {
                let error = anyhow!("Calibre file exceeds the 16 MiB limit ({length} bytes)");
                if length > MAX_DRAIN_BYTES {
                    return Err(error.into());
                }
                inner
                    .drain(length)
                    .context("discarding oversized Calibre file")?;
                return Err(ExchangeError::Rejected(error));
            }
            let mut data = vec![0; length as usize];
            inner.reader.read_exact(&mut data)?;
            Ok(Some(data))
        })
    }

    pub fn noop(&self) -> Result<()> {
        self.exchange(|inner| {
            inner.call(op::NOOP, &Payload::new())?;
            Ok(())
        })
    }

    /// Eject an idle device. An in-progress exchange is cancelled without injecting a frame.
    pub fn close(&self) {
        if !self.open.swap(false, Ordering::AcqRel) {
            return;
        }
        if self.device_info().is_some()
            && let Ok(mut inner) = self.inner.try_lock()
            && inner.writer.set_write_timeout(Some(EJECT_TIMEOUT)).is_ok()
        {
            let _ = write_message(
                &mut inner.writer,
                op::NOOP,
                &payload(json!({"ejecting": true})),
            );
        }
        let _ = self.socket.shutdown(Shutdown::Both);
    }

    pub(super) fn abort(&self) {
        self.open.store(false, Ordering::Release);
        let _ = self.socket.shutdown(Shutdown::Both);
    }

    fn exchange<T>(
        &self,
        action: impl FnOnce(&mut Inner) -> std::result::Result<T, ExchangeError>,
    ) -> Result<T> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| anyhow!("Calibre session lock poisoned"))?;
        ensure!(self.is_open(), "Calibre session closed");
        match action(&mut inner) {
            Ok(value) => Ok(value),
            Err(ExchangeError::Rejected(error)) => Err(error),
            Err(ExchangeError::Broken(error)) => {
                self.abort();
                Err(error)
            }
        }
    }
}

impl Inner {
    fn call(&mut self, opcode: Opcode, payload: &Payload) -> Result<Message> {
        write_message(&mut self.writer, opcode, payload)?;
        read_message(&mut self.reader)
    }

    fn drain(&mut self, mut length: u64) -> io::Result<()> {
        let start = Instant::now();
        let mut buffer = vec![0; BUFFER];
        while length > 0 {
            let remaining = self.timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
            self.reader.get_ref().set_read_timeout(Some(remaining))?;
            let chunk = length.min(BUFFER as u64) as usize;
            let read = self.reader.read(&mut buffer[..chunk])?;
            if read == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            length -= read as u64;
        }
        self.reader.get_ref().set_read_timeout(Some(self.timeout))
    }
}

fn copy_exact(reader: &mut impl Read, writer: &mut impl Write, mut length: u64) -> io::Result<()> {
    let mut buffer = vec![0; BUFFER];
    while length > 0 {
        let chunk = length.min(BUFFER as u64) as usize;
        reader.read_exact(&mut buffer[..chunk])?;
        writer.write_all(&buffer[..chunk])?;
        length -= chunk as u64;
    }
    Ok(())
}

fn validate_path(path: &str) -> Result<()> {
    ensure!(
        is_inbox_path(path),
        "Calibre path must be relative to the device inbox"
    );
    Ok(())
}

fn unsigned(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let number = value.as_f64()?;
        (number >= 0. && number < u64::MAX as f64 && number.fract() == 0.).then_some(number as u64)
    })
}

fn payload(value: Value) -> Payload {
    match value {
        Value::Object(payload) => payload,
        _ => Payload::new(),
    }
}
