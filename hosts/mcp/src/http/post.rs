//! Narrow loopback HTTP/1.1 single-POST MCP server (`mcp-loopback-post-at-one-address`):
//! serves host-supplied loopback TCP listeners only (no automatic bind), reads per-request
//! `talk.lead.defaults` (`mcp.http_*`) limits before any vault or token lookup. Header and body
//! byte limits left out of the map are [`DEFAULT_HTTP_HEADER_BYTES`] (64 KiB) and
//! [`DEFAULT_HTTP_BODY_BYTES`] (32 MiB); an explicit `Absent` is the Owner's "no cap" (good
//! defaults B16, 28 Dec 2026). When `mcp.http_io_ms` is unset, the server uses
//! [`DEFAULT_HTTP_IO_TIMEOUT`] (5 seconds). It validates strict HTTP/1.1 framing, delegates every
//! request through `mcp-http-protected-resource` (`routes` + `access`), closes after one response,
//! and never dispatches a pipelined second request or retries a lost reply.
//!
//! A binary upload (`POST /media/v1/artifacts`, `POST /media/v1/uploads`,
//! `PATCH /media/v1/uploads/<id>`) is admitted by its head alone: books, token, seat and grant are
//! judged before one byte of its body is read. Its body is then read through [`BodyStream`] a piece
//! at a time, within [`MAX_MEDIA_UPLOAD_BYTES`] in place of `mcp.http_body_bytes`, and the I/O
//! timeout bounds each wait for more bytes, not the whole transfer.

use super::access::{Access, Configured, Denied, Resource, trim_ows};
use super::media::{MAX_MEDIA_UPLOAD_BYTES, MEDIA_UPLOADS_PATH, UploadRoute};
use super::routes::{
    Mode, denied_response, handle_configured_upload, handle_configured_wire, is_tchar,
    parse_content_length, valid_header_name, valid_header_value,
};
use super::{WireRequest, WireResponse};
use serde_json::Value;
use std::borrow::Cow;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";
const ACCEPT_POLL_MS: u64 = 5;
const STOP_POLL: Duration = Duration::from_millis(20);
const READ_CHUNK_BYTES: usize = 8_192;
const MAX_CHUNK_LINE_BYTES: usize = 128;

/// How long the unread rest of a refused upload is taken and dropped once its answer is sent. A close
/// with unread bytes resets the connection, and a caller still sending could lose the answer.
const UNREAD_BODY_LINGER: Duration = Duration::from_secs(1);

/// Default read/write I/O bound enforced when `talk.lead.defaults` leaves `mcp.http_io_ms` unset.
/// Loopback HTTP requests complete in milliseconds, so 5 seconds gives ample headroom for local
/// callers (matching `mcp.poll_ms` = 5_000 ms) while ensuring unread or stalled connections are
/// dropped promptly instead of remaining open unboundedly.
pub const DEFAULT_HTTP_IO_TIMEOUT: Duration = Duration::from_secs(5);

/// The header cap when `talk.lead.defaults` leaves `mcp.http_header_bytes` out (good defaults B16): 64 KiB, far past
/// any MCP request's head, so a peer cannot make the server hold an endless head before the token is checked.
pub const DEFAULT_HTTP_HEADER_BYTES: usize = 65_536;

/// The body cap when `talk.lead.defaults` leaves `mcp.http_body_bytes` out (B16): 32 MiB. The body is read before the
/// token is checked, so with no cap one request could fill the host's memory.
pub const DEFAULT_HTTP_BODY_BYTES: usize = 33_554_432;

/// Per-request HTTP ingress limits from the trusted host's `talk.lead.defaults` (`mcp` group).
/// The server enforces the Owner's positive values. A header or body byte limit left out of the map
/// is [`DEFAULT_HTTP_HEADER_BYTES`] or [`DEFAULT_HTTP_BODY_BYTES`]; one set `Absent` (or null) is no
/// cap, the Owner's explicit word. An unset `mcp.http_io_ms` means [`DEFAULT_HTTP_IO_TIMEOUT`]
/// (5 seconds) when serving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    header_bytes: Option<usize>,
    body_bytes: Option<usize>,
    io_ms: Option<u64>,
}

impl Limits {
    /// No byte caps or explicit timeout. The server still applies [`DEFAULT_HTTP_IO_TIMEOUT`].
    pub fn unbounded() -> Self {
        Self::default()
    }

    /// Parse optional `http_header_bytes`, `http_body_bytes`, and `http_io_ms` from a
    /// `talk.lead.defaults` Setting snapshot (either the `setting.read` output object carrying
    /// `"value"` or the raw `Setting::Map` JSON value `{"Map": {"mcp": {"Map": ...}}}`).
    /// A byte cap left out of the map is its default (B16); an `"Absent"` (or null) member is
    /// `None`, no cap; `http_io_ms` left out or `"Absent"` is `None`. Invalid or non-positive
    /// present values or a missing `mcp` group fail closed.
    pub fn from_lead_defaults(snapshot: &Value) -> io::Result<Self> {
        let root = if let Some(inner) = snapshot.get("value") {
            if let Some(key) = snapshot.get("key")
                && key.as_str() != Some(LEAD_DEFAULTS_KEY)
            {
                return Err(invalid_input(format!(
                    "expected Setting snapshot for {LEAD_DEFAULTS_KEY}"
                )));
            }
            inner
        } else {
            snapshot
        };
        let mcp = root
            .pointer("/Map/mcp/Map")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                invalid_input("talk.lead.defaults snapshot is missing the mcp group map")
            })?;
        let capped = |field: &str, default: usize| -> io::Result<Option<usize>> {
            match mcp.get(field) {
                None => Ok(Some(default)),
                Some(_) => optional_positive_usize(mcp, field),
            }
        };
        let header_bytes = capped("http_header_bytes", DEFAULT_HTTP_HEADER_BYTES)?;
        let body_bytes = capped("http_body_bytes", DEFAULT_HTTP_BODY_BYTES)?;
        let io_ms = optional_positive_u64(mcp, "http_io_ms")?;
        Ok(Self {
            header_bytes,
            body_bytes,
            io_ms,
        })
    }

    pub fn header_bytes(&self) -> Option<usize> {
        self.header_bytes
    }

    pub fn body_bytes(&self) -> Option<usize> {
        self.body_bytes
    }

    pub fn io_ms(&self) -> Option<u64> {
        self.io_ms
    }

    pub fn io_timeout(&self) -> Option<Duration> {
        self.io_ms.map(Duration::from_millis)
    }
}

fn optional_positive_i64(
    mcp: &serde_json::Map<String, Value>,
    field: &str,
) -> io::Result<Option<i64>> {
    let Some(entry) = mcp.get(field) else {
        return Ok(None);
    };
    if entry.is_null() || entry.as_str() == Some("Absent") {
        return Ok(None);
    }
    let raw = entry
        .get("Int")
        .and_then(Value::as_i64)
        .ok_or_else(|| invalid_input(format!("talk.lead.defaults mcp.{field} is not an Int")))?;
    if raw <= 0 {
        return Err(invalid_input(format!(
            "talk.lead.defaults mcp.{field} must be positive, got {raw}"
        )));
    }
    Ok(Some(raw))
}

fn optional_positive_usize(
    mcp: &serde_json::Map<String, Value>,
    field: &str,
) -> io::Result<Option<usize>> {
    let Some(raw) = optional_positive_i64(mcp, field)? else {
        return Ok(None);
    };
    usize::try_from(raw).map(Some).map_err(|_| {
        invalid_input(format!(
            "talk.lead.defaults mcp.{field} does not fit in usize"
        ))
    })
}

fn optional_positive_u64(
    mcp: &serde_json::Map<String, Value>,
    field: &str,
) -> io::Result<Option<u64>> {
    let Some(raw) = optional_positive_i64(mcp, field)? else {
        return Ok(None);
    };
    Ok(Some(raw as u64))
}

/// Narrow loopback HTTP/1.1 MCP server bound strictly to one host-supplied loopback listener.
/// Never calls `TcpListener::bind`.
pub struct LoopbackServer {
    configured: SocketAddr,
    listener: TcpListener,
    resource: Resource,
}

impl LoopbackServer {
    /// Wrap one host-supplied already-bound loopback [`TcpListener`] for `configured`, verifying
    /// actual bound socket address, loopback-only IP, non-zero port, and strict protected-resource
    /// URLs/origins before accepting any connection.
    pub fn new(
        configured: SocketAddr,
        listener: TcpListener,
        resource: Resource,
    ) -> io::Result<Self> {
        if !configured.ip().is_loopback() || configured.port() == 0 {
            return Err(invalid_input(format!(
                "configured address {configured} must be loopback with a non-zero port"
            )));
        }
        let actual = listener.local_addr()?;
        if !actual.ip().is_loopback() || actual != configured {
            return Err(invalid_input(format!(
                "supplied listener is bound to {actual}, expected loopback {configured}"
            )));
        }
        Configured::parse_strict_loopback(&resource, configured).map_err(invalid_input)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            configured,
            listener,
            resource,
        })
    }

    /// Host-supplied-listener set constructor (mirroring `hosts/node/src/door.rs:284`): requires
    /// exactly one already-bound loopback listener at `configured`, refusing empty or extra sets.
    pub fn from_listeners(
        configured: SocketAddr,
        mut listeners: Vec<TcpListener>,
        resource: Resource,
    ) -> io::Result<Self> {
        if listeners.len() != 1 {
            return Err(invalid_input(format!(
                "expected exactly 1 host-supplied loopback listener, got {}",
                listeners.len()
            )));
        }
        Self::new(configured, listeners.remove(0), resource)
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.configured
    }

    pub fn resource(&self) -> &Resource {
        &self.resource
    }

    /// Serve accepted connections on the host-supplied listener until `stop` becomes `true`.
    /// Reads fresh [`Limits`] via `read_limits` on every request; each connection serves at most
    /// one HTTP request and closes immediately afterwards.
    pub fn serve_until(
        &self,
        stop: &AtomicBool,
        mut read_limits: impl FnMut() -> io::Result<Limits>,
        mut now: impl FnMut() -> u64,
        access: &mut dyn Access,
    ) -> io::Result<()> {
        while !stop.load(Ordering::Acquire) {
            match self.listener.accept() {
                Ok((stream, peer)) => {
                    if !peer_allowed(&stream, Some(peer), self.configured) {
                        close_stream(stream);
                        continue;
                    }
                    let limits = read_limits();
                    let request_access = &mut *access;
                    handle_stream_with_resource(
                        self.configured,
                        move || Ok((Cow::Borrowed(&self.resource), request_access)),
                        stream,
                        limits,
                        &mut now,
                        Some(stop),
                    );
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(ACCEPT_POLL_MS));
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Serve one already-accepted TCP stream after verifying actual bound and peer loopback
    /// addresses. Always closes the stream before returning.
    pub fn serve_stream(
        &self,
        stream: TcpStream,
        limits: Limits,
        now: u64,
        access: &mut dyn Access,
    ) -> io::Result<()> {
        if !peer_allowed(&stream, None, self.configured) {
            close_stream(stream);
            return Err(invalid_input(
                "refused socket whose local or peer address is not the configured loopback socket",
            ));
        }
        handle_stream_with_resource(
            self.configured,
            move || Ok((Cow::Borrowed(&self.resource), access)),
            stream,
            Ok(limits),
            || now,
            None,
        );
        Ok(())
    }
}

/// Serve one already-accepted loopback TCP stream using per-request [`Limits`] and fresh
/// [`Resource`] and clock closures evaluated AFTER the HTTP request is read (for a binary upload:
/// after its head, before its body; e.g., from
/// `<keys>/mcp-books.json` and the current system clock). Verifies both local and peer loopback
/// addresses, enforces `limits.io_timeout()` or [`DEFAULT_HTTP_IO_TIMEOUT`] when unset, fails
/// closed with HTTP 500 when either limits or resource fail validation, serves at most one
/// HTTP/1.1 request, and closes the socket.
pub fn serve_verified_stream(
    configured: SocketAddr,
    load_resource: impl FnOnce() -> io::Result<Resource>,
    stream: TcpStream,
    limits: io::Result<Limits>,
    now: impl FnOnce() -> u64,
    access: &mut dyn Access,
    stop: Option<&AtomicBool>,
) {
    if !configured.ip().is_loopback()
        || configured.port() == 0
        || !peer_allowed(&stream, None, configured)
    {
        close_stream(stream);
        return;
    }
    handle_stream_with_resource(
        configured,
        move || Ok((Cow::Owned(load_resource().map_err(|_| ())?), access)),
        stream,
        limits,
        now,
        stop,
    );
}

/// Like [`serve_verified_stream`], backed by [`super::books::BooksAccess`]: loads
/// `<keys>/mcp-books.json` freshly from disk **exactly once** AFTER reading the complete HTTP
/// request (for a binary upload: its complete head), derives the [`Resource`] from that snapshot,
/// and seeds `access` for that single request only (eliminating 2 redundant disk reads + JSON parses + validations per request
/// while preserving zero cross-request credential/revocation caching).
pub fn serve_verified_books_stream(
    configured: SocketAddr,
    stream: TcpStream,
    limits: io::Result<Limits>,
    now: impl FnOnce() -> u64,
    access: &mut super::books::BooksAccess,
    stop: Option<&AtomicBool>,
) {
    if !configured.ip().is_loopback()
        || configured.port() == 0
        || !peer_allowed(&stream, None, configured)
    {
        close_stream(stream);
        return;
    }
    let books_access = &mut *access;
    handle_stream_with_resource(
        configured,
        move || {
            let loaded = super::books::Books::load(books_access.books_path()).map_err(|_| ())?;
            let resource = loaded.resource_for(configured).map_err(|_| ())?;
            books_access.seed_request_books(loaded);
            Ok((Cow::Owned(resource), books_access as &mut dyn Access))
        },
        stream,
        limits,
        now,
        stop,
    );
    access.finish_request();
}

fn handle_stream_with_resource<'a>(
    configured_addr: SocketAddr,
    load_resource: impl FnOnce() -> Result<(Cow<'a, Resource>, &'a mut dyn Access), ()>,
    mut stream: TcpStream,
    limits: io::Result<Limits>,
    now: impl FnOnce() -> u64,
    stop: Option<&AtomicBool>,
) {
    if stream.set_nonblocking(false).is_err() {
        close_stream(stream);
        return;
    }
    let _ = stream.set_nodelay(true);
    let limits = match limits {
        Ok(limits) => limits,
        Err(_) => {
            // Fail closed if the Setting snapshot cannot be parsed; never fall back to
            // hardcoded limits and never touch access or vault state.
            let response = WireResponse::from(denied_response(None, Denied::InternalError));
            let _ = write_http_wire_response(
                &mut stream,
                &response,
                None,
                Some(DEFAULT_HTTP_IO_TIMEOUT),
                stop,
            );
            close_stream(stream);
            return;
        }
    };
    let io_timeout = limits.io_timeout().unwrap_or(DEFAULT_HTTP_IO_TIMEOUT);
    let deadline = Some(Instant::now() + io_timeout);
    let outcome = match read_request_head(&mut stream, limits, deadline, stop) {
        Ok(head) if UploadRoute::reads_body(&head.method, &head.target) => {
            serve_upload_stream(
                configured_addr,
                load_resource,
                stream,
                head,
                io_timeout,
                now,
                stop,
            );
            return;
        }
        Ok(head) => read_request_body(&mut stream, head, limits, deadline, stop),
        Err(outcome) => outcome,
    };
    let response = match outcome {
        WireOutcome::Closed => {
            close_stream(stream);
            return;
        }
        WireOutcome::Error(denied) => WireResponse::from(denied_response(None, denied)),
        WireOutcome::Request(owned) => {
            // Evaluate books/resource and clock only AFTER the request has been completely read so
            // every request is judged against the books and time as they are at that moment.
            let Ok((resource, access)) = load_resource() else {
                let response = WireResponse::from(denied_response(None, Denied::InternalError));
                let _ = write_http_wire_response(
                    &mut stream,
                    &response,
                    deadline,
                    Some(io_timeout),
                    stop,
                );
                close_stream(stream);
                return;
            };
            let Ok(configured) = Configured::parse_strict_loopback(&resource, configured_addr)
            else {
                let response = WireResponse::from(denied_response(None, Denied::InternalError));
                let _ = write_http_wire_response(
                    &mut stream,
                    &response,
                    deadline,
                    Some(io_timeout),
                    stop,
                );
                close_stream(stream);
                return;
            };
            let request_now = now();
            let header_refs = header_refs(&owned.headers);
            let req = WireRequest {
                method: &owned.method,
                target: &owned.target,
                headers: &header_refs,
                body: &owned.body,
            };
            handle_configured_wire(&configured, req, request_now, access, Mode::LoopbackPost)
        }
    };
    // Write once and close immediately. A lost reply (peer disconnect/write error) is never
    // interpreted as permission to retry dispatch.
    let _ = write_http_wire_response(&mut stream, &response, deadline, Some(io_timeout), stop);
    close_stream(stream);
}

/// Serve one binary upload whose head was read: admit it, then read its body as the route asks for
/// it. Always closes the stream.
fn serve_upload_stream<'a>(
    configured_addr: SocketAddr,
    load_resource: impl FnOnce() -> Result<(Cow<'a, Resource>, &'a mut dyn Access), ()>,
    mut stream: TcpStream,
    head: RequestHead,
    io_timeout: Duration,
    now: impl FnOnce() -> u64,
    stop: Option<&AtomicBool>,
) {
    // Each read has the whole timeout: a long upload goes on while bytes come.
    let mut fill = |dst: &mut [u8]| {
        read_stream_once(&mut stream, dst, Some(Instant::now() + io_timeout), stop)
    };
    let mut body = BodyStream::new(
        &head.leftover,
        head.framing,
        MAX_MEDIA_UPLOAD_BYTES,
        &mut fill,
    );
    let response = match load_resource() {
        Err(()) => WireResponse::from(denied_response(None, Denied::InternalError)),
        Ok((resource, access)) => {
            match Configured::parse_strict_loopback(&resource, configured_addr) {
                Err(_) => WireResponse::from(denied_response(None, Denied::InternalError)),
                Ok(configured) => {
                    let request = WireRequest {
                        method: &head.method,
                        target: &head.target,
                        headers: &header_refs(&head.headers),
                        body: &[],
                    };
                    handle_configured_upload(&configured, request, &mut body, now(), access)
                }
            }
        }
    };
    let (is_closed, is_complete) = (body.is_closed(), body.is_complete());
    if !is_closed {
        let sent = write_http_wire_response(&mut stream, &response, None, Some(io_timeout), stop);
        if sent.is_ok() && !is_complete {
            drop_unread_body(&mut stream, io_timeout.min(UNREAD_BODY_LINGER), stop);
        }
    }
    close_stream(stream);
}

/// Take and drop what the peer still sends, until it ends or `longest` is over.
fn drop_unread_body(stream: &mut TcpStream, longest: Duration, stop: Option<&AtomicBool>) {
    if stream.shutdown(Shutdown::Write).is_err() {
        return;
    }
    let deadline = Some(Instant::now() + longest);
    let mut dropped = [0u8; READ_CHUNK_BYTES];
    while matches!(read_stream_once(stream, &mut dropped, deadline, stop), Ok(n) if n > 0) {}
}

fn header_refs(headers: &[(String, String)]) -> Vec<(&str, &str)> {
    headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect()
}

fn peer_allowed(
    stream: &TcpStream,
    accepted_peer: Option<SocketAddr>,
    configured: SocketAddr,
) -> bool {
    let Ok(local) = stream.local_addr() else {
        return false;
    };
    if !local.ip().is_loopback() || local != configured {
        return false;
    }
    let Ok(peer) = stream.peer_addr() else {
        return false;
    };
    if !peer.ip().is_loopback() {
        return false;
    }
    if let Some(expected) = accepted_peer
        && expected != peer
    {
        return false;
    }
    true
}

fn close_stream(stream: TcpStream) {
    let _ = stream.shutdown(Shutdown::Both);
    drop(stream);
}

fn invalid_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, msg.into())
}

/// Validated request-body framing returned by [`parse_wire_head`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BodyFraming {
    Fixed(u64),
    Chunked,
}

/// One request head, validated, and the bytes of the body that were read with it.
struct RequestHead {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    framing: BodyFraming,
    leftover: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct OwnedRequest {
    pub(super) method: String,
    pub(super) target: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum WireOutcome {
    Closed,
    Error(Denied),
    Request(OwnedRequest),
}

fn next_read_timeout(
    deadline: Option<Instant>,
    stop: Option<&AtomicBool>,
) -> Result<Option<Duration>, Denied> {
    if let Some(deadline) = deadline {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err(Denied::RequestTimeout);
        };
        if remaining.is_zero() {
            return Err(Denied::RequestTimeout);
        }
        Ok(Some(if stop.is_some() {
            remaining.min(STOP_POLL)
        } else {
            remaining
        }))
    } else if stop.is_some() {
        Ok(Some(STOP_POLL))
    } else {
        Ok(None)
    }
}

fn read_request_head(
    stream: &mut TcpStream,
    limits: Limits,
    deadline: Option<Instant>,
    stop: Option<&AtomicBool>,
) -> Result<RequestHead, WireOutcome> {
    let max_head = limits.header_bytes();
    let mut buf = Vec::with_capacity(max_head.map_or(1_024, |m| m.min(1_024)));
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    let mut scan_from = 0usize;
    let head_end = loop {
        if let Some(rel) = find_header_end(&buf[scan_from..]) {
            let end = scan_from + rel;
            if max_head.is_some_and(|max| end > max) {
                return Err(WireOutcome::Error(Denied::HeadersTooLarge));
            }
            break end;
        }
        scan_from = buf.len().saturating_sub(3);
        if max_head.is_some_and(|max| buf.len() >= max) {
            return Err(WireOutcome::Error(Denied::HeadersTooLarge));
        }
        let cap = match max_head {
            Some(max) => (max - buf.len() + 1).min(chunk.len()),
            None => chunk.len(),
        };
        match read_stream_once(stream, &mut chunk[..cap], deadline, stop)? {
            0 if buf.is_empty() => return Err(WireOutcome::Closed),
            0 => return Err(WireOutcome::Error(Denied::BadRequest)),
            n => buf.extend_from_slice(&chunk[..n]),
        }
    };

    let leftover = buf.split_off(head_end);
    let max_body_bytes = if head_names_an_upload(&buf) {
        Some(MAX_MEDIA_UPLOAD_BYTES)
    } else {
        limits.body_bytes().map(|max| max as u64)
    };
    let (method, target, headers, framing) =
        parse_wire_head(&buf, max_body_bytes).map_err(WireOutcome::Error)?;
    Ok(RequestHead {
        method,
        target,
        headers,
        framing,
        leftover,
    })
}

/// Whether the request line names a route whose body is streamed. A line that is not well formed is
/// refused by [`parse_wire_head`] whatever this says.
fn head_names_an_upload(head: &[u8]) -> bool {
    let line = head.split(|b| *b == b'\r').next().unwrap_or_default();
    let mut parts = line.split(|b| *b == b' ').map(std::str::from_utf8);
    matches!((parts.next(), parts.next()), (Some(Ok(method)), Some(Ok(target)))
        if UploadRoute::reads_body(method, target))
}

fn read_request_body(
    stream: &mut TcpStream,
    head: RequestHead,
    limits: Limits,
    deadline: Option<Instant>,
    stop: Option<&AtomicBool>,
) -> WireOutcome {
    let RequestHead {
        method,
        target,
        headers,
        framing,
        leftover,
    } = head;
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    let body = match framing {
        BodyFraming::Fixed(body_len) => {
            let Ok(body_len) = usize::try_from(body_len) else {
                return WireOutcome::Error(Denied::PayloadTooLarge);
            };
            let take_initial = leftover.len().min(body_len);
            let mut body_bytes = Vec::with_capacity(body_len.min(READ_CHUNK_BYTES));
            body_bytes.extend_from_slice(&leftover[..take_initial]);

            while body_bytes.len() < body_len {
                let want = (body_len - body_bytes.len()).min(chunk.len());
                match read_stream_once(stream, &mut chunk[..want], deadline, stop) {
                    Ok(0) => return WireOutcome::Error(Denied::BadRequest),
                    Ok(n) => body_bytes.extend_from_slice(&chunk[..n]),
                    Err(outcome) => return outcome,
                }
            }
            body_bytes
        }
        BodyFraming::Chunked => match decode_chunked_body(&leftover, limits.body_bytes(), |dst| {
            read_stream_once(stream, dst, deadline, stop)
        }) {
            Ok(bytes) => bytes,
            Err(outcome) => return outcome,
        },
    };

    // An upload path answers a method or an id it does not serve, whatever bytes came with it.
    if UploadRoute::of_target(&target).is_none() && std::str::from_utf8(&body).is_err() {
        return WireOutcome::Error(Denied::BadRequest);
    }

    WireOutcome::Request(OwnedRequest {
        method,
        target,
        headers,
        body,
    })
}

pub(super) fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn read_stream_once(
    stream: &mut TcpStream,
    dst: &mut [u8],
    deadline: Option<Instant>,
    stop: Option<&AtomicBool>,
) -> Result<usize, WireOutcome> {
    loop {
        if stop.is_some_and(|s| s.load(Ordering::Acquire)) {
            return Err(WireOutcome::Closed);
        }
        let timeout = match next_read_timeout(deadline, stop) {
            Ok(t) => t,
            Err(denied) => return Err(WireOutcome::Error(denied)),
        };
        if stream.set_read_timeout(timeout).is_err() {
            return Err(WireOutcome::Closed);
        }
        match stream.read(dst) {
            Ok(n) => return Ok(n),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                if deadline.is_some_and(|d| Instant::now() >= d) {
                    return Err(WireOutcome::Error(Denied::RequestTimeout));
                }
                continue;
            }
            Err(_) => return Err(WireOutcome::Closed),
        }
    }
}

struct ChunkReader<'a, F> {
    leftover: &'a [u8],
    buf: [u8; READ_CHUNK_BYTES],
    pos: usize,
    len: usize,
    fill: F,
}

impl<'a, F> ChunkReader<'a, F>
where
    F: FnMut(&mut [u8]) -> Result<usize, WireOutcome>,
{
    fn new(leftover: &'a [u8], fill: F) -> Self {
        Self {
            leftover,
            buf: [0u8; READ_CHUNK_BYTES],
            pos: 0,
            len: 0,
            fill,
        }
    }

    fn read_byte(&mut self) -> Result<u8, WireOutcome> {
        if let Some((&first, rest)) = self.leftover.split_first() {
            self.leftover = rest;
            return Ok(first);
        }
        if self.pos < self.len {
            let b = self.buf[self.pos];
            self.pos += 1;
            return Ok(b);
        }
        let n = (self.fill)(&mut self.buf)?;
        if n == 0 {
            return Err(WireOutcome::Error(Denied::BadRequest));
        }
        self.pos = 1;
        self.len = n;
        Ok(self.buf[0])
    }

    fn read_crlf(&mut self) -> Result<(), WireOutcome> {
        if self.read_byte()? != b'\r' {
            return Err(WireOutcome::Error(Denied::BadRequest));
        }
        if self.read_byte()? != b'\n' {
            return Err(WireOutcome::Error(Denied::BadRequest));
        }
        Ok(())
    }

    fn read_chunk_size_line(
        &mut self,
        line_buf: &mut [u8; MAX_CHUNK_LINE_BYTES],
    ) -> Result<usize, WireOutcome> {
        let mut line_len = 0usize;
        loop {
            let b = self.read_byte()?;
            if b == b'\r' {
                if self.read_byte()? != b'\n' {
                    return Err(WireOutcome::Error(Denied::BadRequest));
                }
                return Ok(line_len);
            }
            if b == b'\n' || b == 0 || (b < 0x20 && b != b'\t') || b == 0x7f {
                return Err(WireOutcome::Error(Denied::BadRequest));
            }
            if line_len >= line_buf.len() {
                return Err(WireOutcome::Error(Denied::BadRequest));
            }
            line_buf[line_len] = b;
            line_len += 1;
        }
    }

    fn read_exact_into(
        &mut self,
        dst: &mut Vec<u8>,
        mut remaining: usize,
    ) -> Result<(), WireOutcome> {
        if !self.leftover.is_empty() && remaining > 0 {
            let take = self.leftover.len().min(remaining);
            dst.extend_from_slice(&self.leftover[..take]);
            self.leftover = &self.leftover[take..];
            remaining -= take;
        }
        if self.pos < self.len && remaining > 0 {
            let take = (self.len - self.pos).min(remaining);
            dst.extend_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            remaining -= take;
        }
        while remaining > 0 {
            let n = (self.fill)(&mut self.buf)?;
            if n == 0 {
                return Err(WireOutcome::Error(Denied::BadRequest));
            }
            let take = n.min(remaining);
            dst.extend_from_slice(&self.buf[..take]);
            remaining -= take;
            self.pos = take;
            self.len = n;
        }
        Ok(())
    }
}

/// Where more bytes of a request come from: how many it put at the start of the buffer, 0 at the
/// end of the connection.
pub(super) type Fill<'a> = &'a mut dyn FnMut(&mut [u8]) -> Result<usize, WireOutcome>;

/// A request body read a piece at a time, so that an upload of gigabytes is never whole in memory.
pub(super) struct BodyStream<'a> {
    reader: ChunkReader<'a, Fill<'a>>,
    framing: BodyFraming,
    /// The bytes of this body ([`BodyFraming::Fixed`]) or of the chunk being read
    /// ([`BodyFraming::Chunked`]) that are not read yet.
    remaining: u64,
    /// The most bytes a chunked body may still announce.
    allowance: u64,
    is_complete: bool,
    is_closed: bool,
}

impl<'a> BodyStream<'a> {
    pub(super) fn new(
        leftover: &'a [u8],
        framing: BodyFraming,
        max_bytes: u64,
        fill: Fill<'a>,
    ) -> Self {
        let remaining = match framing {
            BodyFraming::Fixed(len) => len,
            BodyFraming::Chunked => 0,
        };
        Self {
            reader: ChunkReader::new(leftover, fill),
            framing,
            remaining,
            allowance: max_bytes,
            is_complete: framing == BodyFraming::Fixed(0),
            is_closed: false,
        }
    }

    /// The length of the whole body, when its head gave it.
    pub(super) fn declared_len(&self) -> Option<u64> {
        match self.framing {
            BodyFraming::Fixed(len) => Some(len),
            BodyFraming::Chunked => None,
        }
    }

    /// Whether the whole body was read, with the end of its framing.
    pub(super) fn is_complete(&self) -> bool {
        self.is_complete
    }

    /// Whether the connection was lost or the server stops: nobody is left to answer.
    pub(super) fn is_closed(&self) -> bool {
        self.is_closed
    }

    /// Put the next bytes of the body in `piece`, in place of what it held: `max_bytes` of them, or
    /// fewer when the body ends with them. A chunked body that ends with a full piece is known to
    /// be complete only after one more read, which gives an empty piece.
    pub(super) fn read_piece(
        &mut self,
        piece: &mut Vec<u8>,
        max_bytes: usize,
    ) -> Result<(), Denied> {
        piece.clear();
        self.fill_piece(piece, max_bytes)
            .map_err(|outcome| match outcome {
                WireOutcome::Error(denied) => denied,
                WireOutcome::Closed | WireOutcome::Request(_) => {
                    self.is_closed = true;
                    Denied::BadRequest
                }
            })
    }

    fn fill_piece(&mut self, piece: &mut Vec<u8>, max_bytes: usize) -> Result<(), WireOutcome> {
        while !self.is_complete && piece.len() < max_bytes {
            if self.remaining == 0 {
                self.start_chunk()?;
                continue;
            }
            let room = max_bytes - piece.len();
            let take = usize::try_from(self.remaining).map_or(room, |left| left.min(room));
            self.reader.read_exact_into(piece, take)?;
            self.remaining -= take as u64;
            if self.remaining == 0 {
                match self.framing {
                    BodyFraming::Fixed(_) => self.is_complete = true,
                    BodyFraming::Chunked => self.reader.read_crlf()?,
                }
            }
        }
        Ok(())
    }

    fn start_chunk(&mut self) -> Result<(), WireOutcome> {
        let mut line = [0u8; MAX_CHUNK_LINE_BYTES];
        let line_len = self.reader.read_chunk_size_line(&mut line)?;
        let size = parse_chunk_size_line(&line[..line_len]).map_err(WireOutcome::Error)? as u64;
        if size == 0 {
            // No trailer section is taken, as in `decode_chunked_body`.
            self.reader.read_crlf()?;
            self.is_complete = true;
            return Ok(());
        }
        let left = self.allowance.checked_sub(size);
        self.allowance = left.ok_or(WireOutcome::Error(Denied::PayloadTooLarge))?;
        self.remaining = size;
        Ok(())
    }
}

/// Decode a strict, bounded RFC 9112 §7.1 `Transfer-Encoding: chunked` body from `leftover` plus
/// additional reads supplied by `fill`. Enforces `max_body_bytes` before reading or allocating any
/// chunk payload and rejects non-empty trailer sections after the terminating `0` chunk.
pub(super) fn decode_chunked_body(
    leftover: &[u8],
    max_body_bytes: Option<usize>,
    fill: impl FnMut(&mut [u8]) -> Result<usize, WireOutcome>,
) -> Result<Vec<u8>, WireOutcome> {
    let mut reader = ChunkReader::new(leftover, fill);
    let mut line_buf = [0u8; MAX_CHUNK_LINE_BYTES];
    let mut body_bytes = Vec::new();
    loop {
        let line_len = reader.read_chunk_size_line(&mut line_buf)?;
        let chunk_size =
            parse_chunk_size_line(&line_buf[..line_len]).map_err(WireOutcome::Error)?;
        if chunk_size == 0 {
            // Require an empty trailer section: the next two bytes MUST be exact `\r\n`.
            reader.read_crlf()?;
            return Ok(body_bytes);
        }
        let Some(new_total) = body_bytes.len().checked_add(chunk_size) else {
            return Err(WireOutcome::Error(Denied::PayloadTooLarge));
        };
        if max_body_bytes.is_some_and(|max| new_total > max) {
            return Err(WireOutcome::Error(Denied::PayloadTooLarge));
        }
        reader.read_exact_into(&mut body_bytes, chunk_size)?;
        reader.read_crlf()?;
    }
}

/// Strictly parse an RFC 9112 §7.1 chunk-size line (without trailing `\r\n`):
/// `1*HEXDIG [ chunk-ext ]`, rejecting any leading whitespace or whitespace before `;` or `\r\n`.
pub(super) fn parse_chunk_size_line(line: &[u8]) -> Result<usize, Denied> {
    let digits_end = line
        .iter()
        .position(|b| !b.is_ascii_hexdigit())
        .unwrap_or(line.len());
    if digits_end == 0 {
        return Err(Denied::BadRequest);
    }
    let digits = std::str::from_utf8(&line[..digits_end]).map_err(|_| Denied::BadRequest)?;
    let size = usize::from_str_radix(digits, 16).map_err(|_| Denied::BadRequest)?;
    let rest = &line[digits_end..];
    if !rest.is_empty() && !valid_chunk_extensions(rest) {
        return Err(Denied::BadRequest);
    }
    Ok(size)
}

fn valid_chunk_extensions(mut rest: &[u8]) -> bool {
    if !rest.starts_with(b";") {
        return false;
    }
    while !rest.is_empty() {
        let Some(after_semi) = rest.strip_prefix(b";") else {
            return false;
        };
        let after_bws = skip_ows(after_semi);
        let Some(after_name) = take_token(after_bws) else {
            return false;
        };
        let after_name_bws = skip_ows(after_name);
        if let Some(after_eq) = after_name_bws.strip_prefix(b"=") {
            let val_start = skip_ows(after_eq);
            let Some(after_val) = take_token(val_start).or_else(|| take_quoted_string(val_start))
            else {
                return false;
            };
            rest = after_val;
        } else {
            rest = after_name;
        }
    }
    true
}

pub(super) fn skip_ows(mut bytes: &[u8]) -> &[u8] {
    while let Some((&b, rest)) = bytes.split_first() {
        if b == b' ' || b == b'\t' {
            bytes = rest;
        } else {
            break;
        }
    }
    bytes
}

pub(super) fn take_token(bytes: &[u8]) -> Option<&[u8]> {
    let end = bytes
        .iter()
        .position(|&b| !is_tchar(b))
        .unwrap_or(bytes.len());
    (end > 0).then(|| &bytes[end..])
}

pub(super) fn take_quoted_string(bytes: &[u8]) -> Option<&[u8]> {
    let mut rest = bytes.strip_prefix(b"\"")?;
    loop {
        rest = match rest {
            [b'"', after @ ..] => return Some(after),
            [b'\\', b, after @ ..] if *b == b'\t' || (*b >= 0x20 && *b != 0x7f) => after,
            [b'\\', ..] => return None,
            [b, after @ ..] if *b == b'\t' || (*b >= 0x20 && *b != 0x7f) => after,
            _ => return None,
        };
    }
}

/// Strictly parse an HTTP/1.1 request head (ending in `\r\n\r\n`) and validate framing headers
/// before reading any body bytes.
pub(super) fn parse_wire_head(
    head: &[u8],
    max_body_bytes: Option<u64>,
) -> Result<(String, String, Vec<(String, String)>, BodyFraming), Denied> {
    let raw = head.strip_suffix(b"\r\n\r\n").ok_or(Denied::BadRequest)?;
    if raw.contains(&0) {
        return Err(Denied::BadRequest);
    }
    let text = std::str::from_utf8(raw).map_err(|_| Denied::BadRequest)?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next().ok_or(Denied::BadRequest)?;
    if request_line.contains(['\r', '\n']) {
        return Err(Denied::BadRequest);
    }
    let mut parts = request_line.split(' ');
    let method = parts.next().ok_or(Denied::BadRequest)?;
    let target = parts.next().ok_or(Denied::BadRequest)?;
    let version = parts.next().ok_or(Denied::BadRequest)?;
    if parts.next().is_some() || method.is_empty() || target.is_empty() || version.is_empty() {
        return Err(Denied::BadRequest);
    }
    if !method.bytes().all(is_tchar) {
        return Err(Denied::BadRequest);
    }
    if version != "HTTP/1.1" {
        if is_http_version_syntax(version) {
            return Err(Denied::HttpVersionNotSupported);
        }
        return Err(Denied::BadRequest);
    }
    if !target.starts_with('/') {
        return Err(Denied::BadRequest);
    }

    let mut headers = Vec::new();
    let mut content_length: Option<u64> = None;
    let mut transfer_encoding: Option<&str> = None;
    let mut has_expect = false;
    for line in lines {
        if line.is_empty() || line.contains(['\r', '\n']) {
            return Err(Denied::BadRequest);
        }
        // Reject obs-fold continuation lines (RFC 9112 §5.2).
        if line.starts_with([' ', '\t']) {
            return Err(Denied::BadRequest);
        }
        let (name, value) = line.split_once(':').ok_or(Denied::BadRequest)?;
        // Reject whitespace before colon (RFC 9112 §5.1).
        if !valid_header_name(name) || !valid_header_value(value) {
            return Err(Denied::BadRequest);
        }
        let trimmed = trim_ows(value);
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if transfer_encoding.is_some() {
                return Err(Denied::BadRequest);
            }
            transfer_encoding = Some(trimmed);
            continue;
        } else if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(Denied::BadRequest);
            }
            let parsed = parse_content_length(trimmed).ok_or(Denied::BadRequest)?;
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case("expect") {
            has_expect = true;
        } else if name.eq_ignore_ascii_case("trailer") || name.eq_ignore_ascii_case("upgrade") {
            return Err(Denied::BadRequest);
        }
        headers.push((name.to_string(), trimmed.to_string()));
    }

    let framing = resolve_body_framing(
        method,
        target,
        transfer_encoding,
        content_length,
        has_expect,
        max_body_bytes,
    )?;

    Ok((method.to_string(), target.to_string(), headers, framing))
}

fn resolve_body_framing(
    method: &str,
    target: &str,
    transfer_encoding: Option<&str>,
    content_length: Option<u64>,
    has_expect: bool,
    max_body_bytes: Option<u64>,
) -> Result<BodyFraming, Denied> {
    if transfer_encoding.is_some() && content_length.is_some() {
        return Err(Denied::BadRequest);
    }
    if has_expect {
        return Err(Denied::ExpectationFailed);
    }
    if let Some(te) = transfer_encoding {
        return if te.eq_ignore_ascii_case("chunked") {
            Ok(BodyFraming::Chunked)
        } else {
            Err(Denied::NotImplemented)
        };
    }
    let body_len = match content_length {
        Some(len) => len,
        // An upload may be opened with no body at all.
        None if method == "POST" && path_of(target) != MEDIA_UPLOADS_PATH => {
            return Err(Denied::LengthRequired);
        }
        None => 0,
    };
    if max_body_bytes.is_some_and(|max| body_len > max) {
        return Err(Denied::PayloadTooLarge);
    }
    Ok(BodyFraming::Fixed(body_len))
}

fn path_of(target: &str) -> &str {
    target.split_once('?').map_or(target, |(path, _)| path)
}

fn is_http_version_syntax(version: &str) -> bool {
    let Some(rest) = version.strip_prefix("HTTP/") else {
        return false;
    };
    let bytes = rest.as_bytes();
    bytes.len() == 3 && bytes[0].is_ascii_digit() && bytes[1] == b'.' && bytes[2].is_ascii_digit()
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        417 => "Expectation Failed",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        505 => "HTTP Version Not Supported",
        _ => "Error",
    }
}

fn write_http_wire_response(
    stream: &mut TcpStream,
    response: &WireResponse,
    deadline: Option<Instant>,
    io_timeout: Option<Duration>,
    stop: Option<&AtomicBool>,
) -> io::Result<()> {
    let write_deadline = match (deadline, io_timeout) {
        (Some(d), Some(dur)) => {
            let now = Instant::now();
            Some(if d > now { d } else { now + dur })
        }
        (Some(d), None) => Some(d),
        (None, Some(dur)) => Some(Instant::now() + dur),
        (None, None) => None,
    };
    let body = response.body.as_bytes();
    let mut head = Vec::with_capacity(256);
    let _ = write!(
        head,
        "HTTP/1.1 {} {}\r\n",
        response.status,
        reason_phrase(response.status)
    );
    let mut has_content_length = false;
    for (name, value) in &response.headers {
        if name.eq_ignore_ascii_case("connection") {
            continue;
        }
        if name.eq_ignore_ascii_case("content-length") {
            has_content_length = true;
        }
        let _ = write!(head, "{name}: {value}\r\n");
    }
    if !has_content_length && response.status != 304 {
        let _ = write!(head, "Content-Length: {}\r\n", body.len());
    }
    head.extend_from_slice(b"Connection: close\r\n\r\n");

    write_slice_with_deadline(stream, &head, write_deadline, stop)?;
    if response.status != 304 && !body.is_empty() {
        write_slice_with_deadline(stream, body, write_deadline, stop)?;
    }
    stream.flush()
}

fn write_slice_with_deadline(
    stream: &mut TcpStream,
    data: &[u8],
    write_deadline: Option<Instant>,
    stop: Option<&AtomicBool>,
) -> io::Result<()> {
    let mut written = 0usize;
    while written < data.len() {
        if stop.is_some_and(|s| s.load(Ordering::Acquire)) {
            return Err(io::Error::new(ErrorKind::Interrupted, "server stopping"));
        }
        let timeout = next_read_timeout(write_deadline, stop)
            .map_err(|_| io::Error::new(ErrorKind::TimedOut, "write timed out"))?;
        stream.set_write_timeout(timeout)?;
        match stream.write(&data[written..]) {
            Ok(0) => return Err(io::Error::new(ErrorKind::WriteZero, "write zero")),
            Ok(n) => written += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                if write_deadline.is_some_and(|wd| Instant::now() >= wd) {
                    return Err(e);
                }
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
