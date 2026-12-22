//! Calibre frames: ASCII decimal byte length followed by a JSON array.

use std::io::{BufRead, Write};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value};

pub type Opcode = i64;
pub type Payload = Map<String, Value>;

pub mod op {
    use super::Opcode;

    pub const OK: Opcode = 0;
    pub const SET_CALIBRE_DEVICE_INFO: Opcode = 1;
    pub const SET_CALIBRE_DEVICE_NAME: Opcode = 2;
    pub const GET_DEVICE_INFORMATION: Opcode = 3;
    pub const TOTAL_SPACE: Opcode = 4;
    pub const FREE_SPACE: Opcode = 5;
    pub const GET_BOOK_COUNT: Opcode = 6;
    pub const SEND_BOOKLISTS: Opcode = 7;
    pub const SEND_BOOK: Opcode = 8;
    pub const GET_INITIALIZATION_INFO: Opcode = 9;
    pub const BOOK_DONE: Opcode = 11;
    pub const NOOP: Opcode = 12;
    pub const DELETE_BOOK: Opcode = 13;
    pub const GET_BOOK_FILE_SEGMENT: Opcode = 14;
    pub const GET_BOOK_METADATA: Opcode = 15;
    pub const SEND_BOOK_METADATA: Opcode = 16;
    pub const DISPLAY_MESSAGE: Opcode = 17;
    pub const CALIBRE_BUSY: Opcode = 18;
    pub const SET_LIBRARY_INFO: Opcode = 19;
    pub const ERROR: Opcode = 20;
}

/// File content travels outside the JSON frame.
const MAX_FRAME: usize = 16 << 20;
const MAX_DIGITS: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub struct Message {
    pub op: Opcode,
    pub payload: Payload,
}

pub fn write_message(writer: &mut impl Write, op: Opcode, payload: &Payload) -> Result<()> {
    let body = serde_json::to_vec(&(op, payload)).context("encoding Calibre JSON message")?;
    ensure!(body.len() <= MAX_FRAME, "Calibre JSON frame is too large");
    writer.write_all(body.len().to_string().as_bytes())?;
    writer.write_all(&body)?;
    Ok(())
}

pub fn read_message(reader: &mut impl BufRead) -> Result<Message> {
    let mut length = 0;
    for digits in 0..=MAX_DIGITS {
        let next = *reader
            .fill_buf()?
            .first()
            .context("Calibre stream ended before the frame")?;
        if next == b'[' {
            ensure!(
                (2..=MAX_FRAME).contains(&length),
                "invalid Calibre frame length"
            );
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            let (op, payload): (Opcode, Option<Payload>) =
                serde_json::from_slice(&body).context("decoding Calibre JSON message")?;
            return Ok(Message {
                op,
                payload: payload.unwrap_or_default(),
            });
        }
        ensure!(
            next.is_ascii_digit(),
            "invalid byte in Calibre frame length"
        );
        ensure!(
            digits < MAX_DIGITS,
            "Calibre frame length has too many digits"
        );
        length = length * 10 + usize::from(next - b'0');
        reader.consume(1);
    }
    bail!("missing Calibre JSON frame")
}
