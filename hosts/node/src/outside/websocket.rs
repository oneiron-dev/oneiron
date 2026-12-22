// RFC 6455 client on an already connected, bounded stream. No extensions or subprotocols.

use base64::{Engine, engine::general_purpose::STANDARD};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Message {
    Text(String),
    Binary(Vec<u8>),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReadStep {
    Message(Message),
    Control,
    Closed,
}

/// No peer text, broker bytes or underlying error messages escape the stream.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Upgrade,
    Protocol,
    Utf8,
    TooLarge,
    Eof,
    Truncated,
    CloseDuringMessage,
    Cancelled,
    Deadline,
    Closed,
    Random,
    Io(ErrorKind),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            ErrorKind::Interrupted => Self::Cancelled,
            ErrorKind::TimedOut | ErrorKind::WouldBlock => Self::Deadline,
            ErrorKind::UnexpectedEof => Self::Truncated,
            kind => Self::Io(kind),
        }
    }
}

pub(crate) struct Duplex<S> {
    state: State<S>,
    limit: usize,
}

enum State<S> {
    Open(Wire<S>),
    Closed,
    Failed,
}

impl<S: Read + Write> Duplex<S> {
    /// The caller validates the authority and origin-form target and supplies a stream that
    /// wakes blocked I/O on cancellation or deadline. Share its flag and deadline so neither
    /// buffered data nor a shutdown that looks like EOF can hide cancellation. The broker's
    /// borrowed login header is used only for the request, never stored in the duplex.
    pub(crate) fn upgrade(
        stream: S,
        authority: &str,
        target: &str,
        broker_header: Option<(&str, &[u8])>,
        limit: usize,
        cancelled: Arc<AtomicBool>,
        deadline: Instant,
    ) -> Result<Self, Error> {
        let mut wire = Wire {
            reader: BufReader::new(stream),
            cancelled,
            deadline,
        };
        let key = STANDARD.encode(random::<16>()?);
        wire.send(&request(authority, target, broker_header, &key)?)?;
        wire.flush()?;
        let login_name = broker_header.map(|(name, _)| name);
        verify(&wire.head()?, &accept(&key), login_name)?;
        wire.check()?;
        Ok(Self {
            state: State::Open(wire),
            limit,
        })
    }

    /// Only a complete message keeps the reader. A valid Close between messages gives
    /// Ok(None); any other end is an error. Either way the stream is dropped immediately.
    #[cfg(test)]
    pub(crate) fn read(&mut self) -> Result<Option<Message>, Error> {
        loop {
            match self.read_step()? {
                ReadStep::Message(msg) => return Ok(Some(msg)),
                ReadStep::Control => continue,
                ReadStep::Closed => return Ok(None),
            }
        }
    }

    /// Reads one WebSocket message or yields immediately after handling an inter-message
    /// Ping/Pong control frame (`ReadStep::Control`) so a single-reader event loop can flush
    /// queued outbound writes without waiting for the next peer data message.
    pub(crate) fn read_step(&mut self) -> Result<ReadStep, Error> {
        let wire = match &mut self.state {
            State::Open(wire) => wire,
            State::Closed => return Ok(ReadStep::Closed),
            State::Failed => return Err(Error::Closed),
        };
        let result = wire.step(self.limit);
        match result {
            Ok(ReadStep::Message(_) | ReadStep::Control) => (),
            Ok(ReadStep::Closed) => self.state = State::Closed,
            Err(_) => self.state = State::Failed,
        }
        result
    }

    pub(crate) fn write_text(&mut self, text: &str) -> Result<(), Error> {
        self.write_data(TEXT, text.as_bytes())
    }

    pub(crate) fn write_binary(&mut self, data: &[u8]) -> Result<(), Error> {
        self.write_data(BINARY, data)
    }

    pub(crate) fn has_buffered(&self) -> bool {
        matches!(&self.state, State::Open(wire) if !wire.reader.buffer().is_empty())
    }

    pub(crate) fn stream_mut(&mut self) -> Option<&mut S> {
        match &mut self.state {
            State::Open(wire) => Some(wire.reader.get_mut()),
            _ => None,
        }
    }

    pub(crate) fn set_deadline(&mut self, deadline: Instant) {
        if let State::Open(wire) = &mut self.state {
            wire.deadline = deadline;
        }
    }

    fn write_data(&mut self, opcode: u8, data: &[u8]) -> Result<(), Error> {
        let State::Open(wire) = &mut self.state else {
            return Err(Error::Closed);
        };
        let result = if data.len() > self.limit {
            Err(Error::TooLarge)
        } else {
            wire.frame(opcode, data)
        };
        if result.is_err() {
            self.state = State::Failed;
        }
        result
    }
}

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes).map_err(|_| Error::Random)?;
    Ok(bytes)
}

fn accept(key: &str) -> String {
    let challenge = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    STANDARD.encode(digest(&SHA1_FOR_LEGACY_USE_ONLY, challenge.as_bytes()))
}

fn request(
    authority: &str,
    target: &str,
    broker: Option<(&str, &[u8])>,
    key: &str,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    if authority.is_empty()
        || authority.contains(['/', '?', '#', '@'])
        || !target.starts_with('/')
        || target.contains('#')
        || !authority
            .bytes()
            .chain(target.bytes())
            .all(|b| b.is_ascii_graphic())
    {
        return Err(Error::Upgrade);
    }
    let head = format!(
        "GET {target} HTTP/1.1\r\nHost: {authority}\r\n\
         Upgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n"
    );
    let mut bytes = Zeroizing::new(head.into_bytes());
    if let Some((name, value)) = broker {
        let lower = field_name(name)?;
        if reserved(&lower) || value.is_empty() || value.iter().any(u8::is_ascii_control) {
            return Err(Error::Upgrade);
        }
        bytes.reserve(name.len() + value.len() + 6);
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(b": ");
        bytes.extend_from_slice(value);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(b"\r\n");
    Ok(bytes)
}

// Both the broker's single field and the peer's fields must be HTTP tokens, never
// identity, cookie or tracing headers. Do not restrict the broker to one vendor's key name.
fn field_name(name: &str) -> Result<String, Error> {
    let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    if name.is_empty() || !name.bytes().all(token) {
        return Err(Error::Upgrade);
    }
    let name = name.to_ascii_lowercase();
    let identity = matches!(
        name.as_str(),
        "cookie"
            | "set-cookie"
            | "user-agent"
            | "origin"
            | "referer"
            | "from"
            | "forwarded"
            | "via"
            | "x-real-ip"
            | "idempotency-key"
            | "traceparent"
            | "tracestate"
            | "baggage"
    ) || name.starts_with("x-forwarded-")
        || name
            .split('-')
            .any(|part| matches!(part, "identity" | "id" | "user" | "account"));
    if identity {
        return Err(Error::Upgrade);
    }
    Ok(name)
}

fn reserved(name: &str) -> bool {
    name.starts_with("sec-websocket-")
        || matches!(
            name,
            "host"
                | "connection"
                | "upgrade"
                | "content-length"
                | "transfer-encoding"
                | "te"
                | "trailer"
                | "location"
                | "proxy-authorization"
                | "www-authenticate"
        )
}

fn token_in(value: &str, wanted: &str) -> bool {
    value
        .split(',')
        .any(|part| part.trim_matches([' ', '\t']).eq_ignore_ascii_case(wanted))
}

fn verify(head: &[u8], expected: &str, login: Option<&str>) -> Result<(), Error> {
    let mut lines = std::str::from_utf8(head)
        .map_err(|_| Error::Upgrade)?
        .split("\r\n");
    if lines
        .clone()
        .any(|line| line.bytes().any(|b| b.is_ascii_control() && b != b'\t'))
    {
        return Err(Error::Upgrade);
    }
    let status = lines.next().ok_or(Error::Upgrade)?;
    if status != "HTTP/1.1 101" && !status.starts_with("HTTP/1.1 101 ") {
        return Err(Error::Upgrade);
    }
    let (mut connection, mut upgrade, mut accepted) = (false, false, false);
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(Error::Upgrade)?;
        let value = value.trim_matches([' ', '\t']);
        match field_name(name)?.as_str() {
            "connection" => connection |= token_in(value, "upgrade"),
            "upgrade" => upgrade |= token_in(value, "websocket"),
            "sec-websocket-accept" if !accepted && value == expected => accepted = true,
            // A second or bad Accept and any unsolicited negotiation are reserved too.
            "authorization" | "x-api-key" => return Err(Error::Upgrade),
            n if reserved(n) || login.is_some_and(|s| s.eq_ignore_ascii_case(n)) => {
                return Err(Error::Upgrade);
            }
            _ => (), // Other HTTP metadata is not part of the upgrade.
        }
    }
    if connection && upgrade && accepted {
        Ok(())
    } else {
        Err(Error::Upgrade)
    }
}

const HEAD_LIMIT: usize = 16 * 1024;
const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;
const FIN: u8 = 0x80;
const MASK: u8 = 0x80;

// Keep the same buffer across the 101 boundary and every message. Avoid read_exact,
// read_until and write_all: they retry Interrupted even when it means cancellation.
struct Wire<S> {
    reader: BufReader<S>,
    cancelled: Arc<AtomicBool>,
    deadline: Instant,
}

impl<S: Read + Write> Wire<S> {
    fn check(&self) -> Result<(), Error> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if Instant::now() >= self.deadline {
            return Err(Error::Deadline);
        }
        Ok(())
    }

    fn available(&mut self) -> Result<&[u8], Error> {
        self.check()?;
        let filled = self.reader.fill_buf().map(|_| ());
        self.check()?;
        filled?;
        Ok(self.reader.buffer())
    }

    fn byte(&mut self) -> Result<u8, Error> {
        let byte = *self.available()?.first().ok_or(Error::Truncated)?;
        self.reader.consume(1);
        Ok(byte)
    }

    fn head(&mut self) -> Result<Vec<u8>, Error> {
        let mut head = Vec::new();
        while head.len() < HEAD_LIMIT {
            head.push(self.byte()?);
            if head.ends_with(b"\r\n\r\n") {
                head.truncate(head.len() - 4);
                return Ok(head);
            }
        }
        Err(Error::Upgrade)
    }

    fn send(&mut self, mut bytes: &[u8]) -> Result<(), Error> {
        while !bytes.is_empty() {
            self.check()?;
            let sent = self.reader.get_mut().write(bytes);
            self.check()?;
            let n = sent?;
            if n == 0 {
                return Err(Error::Io(ErrorKind::WriteZero));
            }
            bytes = &bytes[n..];
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.check()?;
        let result = self.reader.get_mut().flush();
        self.check()?;
        Ok(result?)
    }

    fn frame(&mut self, opcode: u8, data: &[u8]) -> Result<(), Error> {
        let mask = random::<4>()?;
        // A complete header needs at most 14 bytes. Keep control replies together and
        // mask larger messages in bounded blocks without restarting the mask offset.
        let mut block = Vec::with_capacity((14 + data.len()).min(4096));
        block.push(FIN | opcode);
        match data.len() {
            n @ 0..=125 => block.push(MASK | n as u8),
            n @ 126..=65535 => {
                block.push(MASK | 126);
                block.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                block.push(MASK | 127);
                block.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        block.extend_from_slice(&mask);
        for (i, byte) in data.iter().enumerate() {
            if block.len() == block.capacity() {
                self.send(&block)?;
                block.clear();
            }
            block.push(byte ^ mask[i % 4]);
        }
        self.send(&block)?;
        self.flush()
    }

    fn length(&mut self, indicator: u8) -> Result<usize, Error> {
        let (width, minimum) = match indicator {
            126 => (2, 126),
            127 => (8, 65536),
            n => return Ok(n as usize),
        };
        let mut len = 0u64;
        for _ in 0..width {
            len = (len << 8) | u64::from(self.byte()?);
        }
        if len < minimum || len > i64::MAX as u64 {
            return Err(Error::Protocol);
        }
        usize::try_from(len).map_err(|_| Error::TooLarge)
    }

    fn header(&mut self, fragmented: bool) -> Result<(bool, u8, usize), Error> {
        if !fragmented && self.available()?.is_empty() {
            return Err(Error::Eof);
        }
        let first = self.byte()?;
        let second = self.byte()?;
        if first & 0x70 != 0 || second & MASK != 0 {
            return Err(Error::Protocol);
        }
        let fin = first & FIN != 0;
        let opcode = first & 15;
        match opcode {
            CONTINUATION if fragmented => (),
            TEXT | BINARY if !fragmented => (),
            PING | PONG | CLOSE if fin && second <= 125 => (),
            _ => return Err(Error::Protocol),
        }
        Ok((fin, opcode, self.length(second)?))
    }

    // Check the declaration against remaining room first. Grow only by bytes actually
    // received, not by the size the peer claims, even with a very large host limit.
    fn append(&mut self, bytes: &mut Vec<u8>, mut len: usize, limit: usize) -> Result<(), Error> {
        if len > limit - bytes.len() {
            return Err(Error::TooLarge);
        }
        while len != 0 {
            let available = self.available()?;
            if available.is_empty() {
                return Err(Error::Truncated);
            }
            let n = len.min(available.len());
            bytes.extend_from_slice(&available[..n]);
            self.reader.consume(n);
            len -= n;
        }
        Ok(())
    }

    fn step(&mut self, limit: usize) -> Result<ReadStep, Error> {
        let mut kind = None;
        let mut bytes = Vec::new();
        loop {
            let (fin, opcode, len) = self.header(kind.is_some())?;
            if opcode >= CLOSE {
                self.control(opcode, len)?;
                match (opcode, kind) {
                    (CLOSE, None) => return Ok(ReadStep::Closed),
                    (CLOSE, Some(_)) => return Err(Error::CloseDuringMessage),
                    (_, None) => return Ok(ReadStep::Control),
                    (_, Some(_)) => continue,
                }
            }
            kind.get_or_insert(opcode);
            self.append(&mut bytes, len, limit)?;
            if fin {
                let message = match kind {
                    Some(TEXT) => Message::Text(String::from_utf8(bytes).map_err(|_| Error::Utf8)?),
                    _ => Message::Binary(bytes),
                };
                self.check()?;
                return Ok(ReadStep::Message(message));
            }
        }
    }

    /// Control frames do not consume any of the fragmented message's budget.
    fn control(&mut self, opcode: u8, len: usize) -> Result<(), Error> {
        let mut data = Vec::new();
        self.append(&mut data, len, 125)?;
        match opcode {
            PING => self.frame(PONG, &data),
            CLOSE => {
                validate_close(&data)?;
                self.frame(CLOSE, &data)
            }
            _ => Ok(()), // Pong
        }
    }
}

fn validate_close(data: &[u8]) -> Result<(), Error> {
    match data {
        [] => Ok(()),
        [hi, lo, reason @ ..] => {
            // Wire codes only. 1010 is for clients, not servers.
            let code = u16::from_be_bytes([*hi, *lo]);
            if !matches!(code, 1000..=1003 | 1007..=1009 | 1011..=1014 | 3000..=4999) {
                return Err(Error::Protocol);
            }
            std::str::from_utf8(reason).map_err(|_| Error::Utf8)?;
            Ok(())
        }
        _ => Err(Error::Protocol),
    }
}
