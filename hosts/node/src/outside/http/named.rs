//! A named send through the base host's HTTP port (`OutsidePort::start_named`, the contract of
//! `core_pack_api::outside::named`): ONE request to the endpoint an Owner entry of a wire's map of
//! servers names, and its answer handed back as it comes, by a worker of its own beside the
//! caller's loop.
//!
//! Where the request goes is said by the checked endpoint and by nothing else: the name and the
//! port of its host, the portless name TLS checks the far side's certificate against, and whether
//! it is reached over TLS. The opener's network table is neither read nor written for it, and a
//! name the resolver does not know is never looked up there in its place: the port's resolver is
//! asked for the endpoint's name at the endpoint's port (a literal address is asked of nobody).
//! The trusted roots, the TLS settings, the deadline and the largest answer are the port's, as for
//! every request. In the clear a named send reaches a literal loopback address alone. What leaves
//! is the checked, placed wire request: the endpoint's base and the request's suffix as its target,
//! the act's id, the request's own headers, the login the broker placed and the payload, written
//! by the one writer of requests (`head_of`) under the `Host` of the endpoint's URL.
//!
//! Refused before anything leaves (the job ends `BeforeBytes`, and nobody is connected to): bytes
//! that are no wire request; an endpoint and a request that do not name one reach (a host that is
//! not the endpoint's name at its port, a name in the clear, a request for another host or for a
//! path outside the endpoint's base: each an alias of another reach); a request whose own headers
//! name one this host or the broker writes; a part that is not one line of HTTP. A TLS session not
//! made (`NO_TLS_SESSION`), a certificate refused (`CERTIFICATE_REFUSED`: no trusted root signed
//! it, or it is not for the endpoint's name), a name with no address (`NAME_NOT_RESOLVED`), a
//! refused connection and a deadline that ran out before the first write end the same way: no byte
//! of the request left. From the first write on, an answer that is not whole ends `Unknown`.
//!
//! The job is drained without waiting: ONE head (an interim answer, 1xx, is passed over), the
//! entity's bytes in order as they come (a chunked body is decoded as it comes: no size line,
//! extension, line end or trailer reaches the caller), then ONE end, and nothing after it. Where
//! an answer ends is read as for every request, and more strictly in one place: a head that names a
//! length beside the transfer coding "chunked" is no answer (RFC 9112, 6.3 asks a reader to handle
//! it as an error). A body cut short, a malformed chunk or trailer, a coding this port does not
//! read, an answer beyond the largest answer and a deadline that ran out are `Unknown`, never a
//! whole answer. A redirect is an answer like any other: nothing is followed, nothing sent again.
//!
//! The worker holds at most [`HELD_AT_MOST`] bytes of the entity its caller has not drained: then
//! it reads nothing more until the caller drains, and the far side waits on its own writes.
//! Dropping the job stops the worker: its connection is shut at once, and nothing is sent again.
//! The request's head and payload, which carry the login, are wiped once written and on every other
//! way out; so is every buffer of the answer this port keeps.

use super::{
    ACT_HEADER, AnswerHead, Bounded, CHUNK_BEYOND_THE_BOUND, CHUNK_LIES, Ends, HttpPort, Lost,
    NAME_NOT_RESOLVED, Resolver, TRAILER_IS_NO_FIELD, a_header_written_for_it, chunk_size, field,
    handed_headers, head_of, host_header, left, lines, no_session, placed, wipe,
};
use core_base::fingerprint::Id;
use core_gate::effect::WireRequest;
use core_gate::host::named::{End, Event, Job};
use core_pack_api::outside::named::Endpoint;
use core_pack_api::runner::limit_wait;
use rustls::ClientConnection;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use zeroize::{Zeroize, Zeroizing};

/// The most bytes of the entity a job holds that its caller has not drained: past them its worker
/// reads nothing more of the far side (one read takes at most 8 KiB) until the caller drains.
const HELD_AT_MOST: usize = 256 * 1024;

/// The why of a send whose first byte the deadline kept from being written, as the ordinary send
/// says it.
const NOT_WRITTEN: &str =
    "the deadline handed to this host ran out before the first byte of the request was written";

/// The why of a send whose job was dropped before its connection was made or handed over.
const STOPPED_BEFORE_CONNECT: &str = "the send was stopped before it connected";

/// Starts the named send of `wire_bytes` to `endpoint` under `sent_under`: the request is checked
/// and written here, and handed to a worker of its own, which connects, sends and reads. Answers at
/// once with the send's job, which has its end already when the request was refused.
pub(super) fn start(
    port: &HttpPort,
    endpoint: &Endpoint,
    sent_under: Id,
    wire_bytes: &[u8],
) -> Box<dyn Job> {
    let line = Arc::new(Line::default());
    match leaving(port, endpoint, sent_under, wire_bytes) {
        Ok(leaving) => spawn(leaving, Bounds::of(port), line.clone()),
        Err(why) => line.end(End::BeforeBytes { why }),
    }
    Box::new(Live(line))
}

/// [`start`] for a native builder's send: it is asked again under `permit` before each step and while it waits, and
/// ends at the instant the permit gives at the latest.
pub(super) fn start_under(
    permit: Permit,
    port: &HttpPort,
    endpoint: &Endpoint,
    sent_under: Id,
    wire_bytes: &[u8],
) -> Box<dyn Job> {
    let until = permit();
    let line = Arc::new(Line {
        under: Some(Under::new(permit)),
        ..Line::default()
    });
    match leaving(port, endpoint, sent_under, wire_bytes) {
        Ok(mut leaving) if watched(&line) => {
            leaving.until = until.map_or(leaving.until, |end| leaving.until.min(end));
            spawn(leaving, Bounds::of(port), line.clone());
        }
        Ok(_) => line.end(End::BeforeBytes {
            why: NOT_WATCHED.to_string(),
        }),
        Err(why) => line.end(End::BeforeBytes { why }),
    }
    Box::new(Live(line))
}

/// The job of a named send that may not leave: it has its end already, and no byte left.
pub(super) fn refused(why: &str) -> Box<dyn Job> {
    let line = Arc::new(Line::default());
    line.end(End::BeforeBytes {
        why: why.to_string(),
    });
    Box::new(Live(line))
}

/// What a native builder's send is asked again under: `None` stops it.
type Permit = Arc<dyn Fn() -> Option<Instant> + Send + Sync>;

/// The permit of a send, and whether it went.
struct Under {
    permit: Permit,
    gone: std::sync::OnceLock<()>,
}

impl Under {
    fn new(permit: Permit) -> Under {
        let gone = std::sync::OnceLock::new();
        Under { permit, gone }
    }
}

/// The why of a native builder's send whose permit went before its first byte.
const PERMIT_GONE: &str = "the native builder's win ended before the first byte of the request";

/// The why of a native builder's send that nothing could watch.
const NOT_WATCHED: &str = "no watcher was started for the native builder's send";

/// How often a send that waits is asked again under its permit.
const ASKED_AGAIN: Duration = Duration::from_millis(20);

/// Asks `line` again under its permit until it is over. False: no watcher could be started, and nothing may be sent.
fn watched(line: &Arc<Line>) -> bool {
    let watched = line.clone();
    std::thread::Builder::new()
        .name("native-send-watch".to_string())
        .spawn(move || {
            while !watched.over() {
                watched.ask_again();
                std::thread::sleep(ASKED_AGAIN);
            }
        })
        .is_ok()
}

impl Line {
    /// Asks a native builder's permit again. When it went, the worker is stopped as by the job's drop: any connect is
    /// woken, the connection is shut at once, and nothing more is read or sent. The job is still there and hears its
    /// end ([`Line::after_the_permit`]).
    fn ask_again(&self) {
        let Some(under) = &self.under else { return };
        if (under.permit)().is_some() {
            return;
        }
        let _ = under.gone.set(());
        self.cancel();
    }

    fn cancel(&self) {
        let mut shared = self.shared();
        shared.dropped = true;
        let (socket, wake) = (shared.socket.take(), shared.wake.take());
        drop(shared);
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
        drop(wake);
        self.drained.notify_all();
    }

    /// True once nothing more is handed to the job.
    fn over(&self) -> bool {
        let shared = self.shared();
        shared.ended || shared.dropped
    }

    /// Whether the permit went, and what of `event` the job still hears then: nothing of the answer, and one end. An
    /// answer that came whole all the same is an end nobody read, so what it cost stays open.
    fn after_the_permit(&self, shared: &mut Shared, event: &Event) -> bool {
        let gone = self.under.as_ref().and_then(|under| under.gone.get());
        if gone.is_none() {
            return false;
        }
        if let Event::End(end) = event
            && !std::mem::replace(&mut shared.ended, true)
        {
            shared.events.push(Event::End(match end {
                End::BeforeBytes { .. } => End::BeforeBytes {
                    why: PERMIT_GONE.to_string(),
                },
                _ => End::Unknown,
            }));
        }
        true
    }
}

/// What of the port a named send is made with beside its TLS session and its deadline: the
/// resolver and the largest answer. Never the network table.
struct Bounds {
    resolver: Resolver,
    largest_answer: usize,
}

impl Bounds {
    fn of(port: &HttpPort) -> Bounds {
        let network = &port.network;
        let resolver = network.resolver.clone();
        Bounds {
            resolver,
            largest_answer: network.largest_answer,
        }
    }
}

/// One named request, checked and written, as its worker sends it.
struct Leaving {
    /// The endpoint's name with no port: the one TLS checks the certificate against and the one the
    /// resolver is asked for, or a literal address.
    server_name: String,
    port: u16,
    /// This host's side of the request's own TLS session, when the endpoint says TLS. Nothing of it
    /// is sent yet.
    session: Option<ClientConnection>,
    /// The request's method: with the status it says whether the answer has a body.
    method: String,
    /// When the send must have ended: the port's deadline, or the time an awaited send has left
    /// (MW-1) in its place, from the start, and never after the end of the run that started it.
    until: Instant,
    request: Request,
}

/// The bytes of a request, the login among them: wiped when they are dropped, once written or on
/// any way out before.
struct Request {
    head: Zeroizing<Vec<u8>>,
    payload: Zeroizing<Vec<u8>>,
}

/// The request `wire_bytes` hold, checked against `endpoint` and written. `Err`: why nothing may
/// leave.
fn leaving(
    port: &HttpPort,
    endpoint: &Endpoint,
    sent_under: Id,
    wire_bytes: &[u8],
) -> Result<Leaving, String> {
    let mut wire = WireRequest::read(wire_bytes).ok_or("the port was handed no wire request")?;
    checked(port, endpoint, sent_under, &mut wire)
}

/// `wire`'s request to `endpoint`, checked and written; the login and the payload `wire` holds are
/// wiped whatever comes of it. `Err`: why nothing may leave.
fn checked(
    port: &HttpPort,
    endpoint: &Endpoint,
    sent_under: Id,
    wire: &mut WireRequest,
) -> Result<Leaving, String> {
    let payload = Zeroizing::new(std::mem::take(&mut wire.payload));
    let head = written(endpoint, sent_under, wire, payload.len());
    wipe(wire);
    let request = Request {
        head: head?,
        payload,
    };
    // A session that cannot be made connects nowhere: its why comes before any connect.
    let session = match endpoint.tls {
        true => Some(port.session(&endpoint.server_name)?),
        false => None,
    };
    let timeout = wire
        .within_ms
        .map_or(port.network.deadline, Duration::from_millis);
    let method = std::mem::take(&mut wire.method);
    Ok(Leaving {
        server_name: endpoint.server_name.clone(),
        port: endpoint.port,
        session,
        method,
        until: Instant::now() + limit_wait(timeout),
        request,
    })
}

/// The head of `wire`'s request to `endpoint`: the act's id, the request's own headers and the
/// placed login, under the `Host` of the endpoint's URL. `Err`: why nothing may leave.
fn written(
    endpoint: &Endpoint,
    sent_under: Id,
    wire: &WireRequest,
    length: usize,
) -> Result<Zeroizing<Vec<u8>>, String> {
    if let Some(why) = another_reach(endpoint, wire) {
        return Err(why.to_string());
    }
    if let Some(name) = a_header_written_for_it(wire) {
        return Err(format!(
            "the request's own headers name {name:?}, a header this host or the broker writes"
        ));
    }
    let act_id = sent_under.to_hex();
    let own = wire
        .headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_bytes()));
    let act = [(ACT_HEADER, act_id.as_bytes())].into_iter();
    let headers: Vec<(&str, &[u8])> = act.chain(own).chain(placed(wire)).collect();
    let host = host_header(endpoint);
    let head = head_of(
        &wire.method,
        &host,
        &wire.path,
        &wire.query,
        &headers,
        length,
    );
    head.ok_or_else(|| "the request's method, path or a header is not one line of HTTP".to_string())
}

/// Why `endpoint` and `wire` do not name one reach, when they do not: the endpoint's host is its
/// name at its port, an endpoint in the clear names a literal loopback address, and the request is
/// for the endpoint's host, at the endpoint's base and a plain suffix. Anything else is an alias of
/// another reach, which no check of the endpoint saw.
fn another_reach(endpoint: &Endpoint, wire: &WireRequest) -> Option<&'static str> {
    if endpoint.host != with_port(&endpoint.server_name, endpoint.port) {
        Some("the endpoint's host is not its server name at its port")
    } else if !endpoint.tls && !a_loopback_address(&endpoint.server_name) {
        Some("an endpoint in the clear reaches a literal loopback address alone, never a name")
    } else if wire.destination != endpoint.host {
        Some("the request is for another host than its endpoint's")
    } else if !under_the_base(endpoint, &wire.path) {
        Some("the request's path is not its endpoint's base and a plain suffix")
    } else {
        None
    }
}

/// `name` at `port`, as an endpoint's host is written: an IPv6 address in brackets.
fn with_port(name: &str, port: u16) -> String {
    match name.contains(':') {
        true => format!("[{name}]:{port}"),
        false => format!("{name}:{port}"),
    }
}

/// True when `name` is an address of this machine's loopback, written as an address.
fn a_loopback_address(name: &str) -> bool {
    name.parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

/// True when `path` is the endpoint's base and a suffix the endpoint's own join takes.
fn under_the_base(endpoint: &Endpoint, path: &str) -> bool {
    let suffix = path.strip_prefix(endpoint.base.as_str());
    suffix.is_some_and(|suffix| endpoint.path(suffix).is_ok())
}

/// HTTP requests (including plain reads and renewals) keep the same cancellation
/// handle from the first connect attempt to the final read of the response.
pub(super) fn connected(
    permit: &super::WorkerPermit,
    destination: &str,
    addresses: &[SocketAddr],
    until: Instant,
) -> Result<(TcpStream, impl Drop + use<>), Lost> {
    let line = Arc::new(Line::default());
    line.watch(permit);
    let socket = connect_to(destination, addresses, until, &line)?;
    line.hold(&socket)?;
    Ok((socket, Live(line)))
}

/// Hands `leaving` to a worker of its own, which ends the job with what became of the send. A
/// worker that could not be started has sent nothing.
fn spawn(leaving: Leaving, bounds: Bounds, line: Arc<Line>) {
    let permit = super::WorkerPermit::capture();
    line.watch(&permit);
    if !permit.live() {
        line.end(End::Unknown);
        return;
    }
    let theirs = line.clone();
    let started = std::thread::Builder::new()
        .name("named-send".to_string())
        .spawn(move || {
            let worker = Worker(theirs);
            let result = permit.run(|| exchange(leaving, &bounds, &worker.0));
            worker.end(result.unwrap_or(Err(Lost::AfterBytesLeft)));
        });
    if let Err(e) = started {
        let why = format!("no worker was started for the send ({})", e.kind());
        line.end(End::BeforeBytes { why });
    }
}

/// A worker's hold on its job. When the worker returns, or unwinds, the job has an end (a worker
/// that stopped half way told none: nobody can tell what it sent) and its connection is let go.
struct Worker(Arc<Line>);

impl Worker {
    /// Ends the job with what became of the send.
    fn end(&self, sent: Result<(), Lost>) {
        self.0.end(match sent {
            Ok(()) => End::Answered,
            Err(Lost::BeforeAnyByte(why)) => End::BeforeBytes { why },
            Err(Lost::AfterBytesLeft) => End::Unknown,
            // The floor of a plain read of any host: no named send is judged by one.
            Err(Lost::InTheFloor(refusal)) => End::BeforeBytes {
                why: refusal.to_string(),
            },
        });
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.0.end(End::Unknown);
        self.0.let_go();
    }
}

/// The named request sent and its answer handed to `line` as it comes, inside the deadline: to the
/// endpoint's literal address, or to the addresses the port's resolver gives its name, at its port;
/// inside the request's own TLS session when the endpoint says TLS.
fn exchange(leaving: Leaving, bounds: &Bounds, line: &Line) -> Result<(), Lost> {
    let Leaving {
        server_name,
        port,
        session,
        method,
        until,
        request,
    } = leaving;
    line.active()?;
    let addresses = match server_name.parse::<IpAddr>() {
        Ok(address) => vec![SocketAddr::new(address, port)],
        Err(_) => bounds.resolver.addresses(&server_name, port),
    };
    line.active()?;
    let socket = connect_to(&server_name, &addresses, until, line)?;
    line.hold(&socket)?;
    let mut socket = Bounded {
        socket,
        until,
        wrote: false,
    };
    let reading = Reading {
        method: &method,
        largest: bounds.largest_answer,
        line,
        until,
    };
    let Some(mut session) = session else {
        line.active()?;
        return dispatch(&mut socket, None, request, &reading);
    };
    // The far side's certificate is checked inside the handshake, against the endpoint's name. The
    // request is handed to the session only after the handshake ended well.
    while session.is_handshaking() {
        line.active()?;
        let made = session.complete_io(&mut socket);
        made.map_err(|e| Lost::BeforeAnyByte(no_session(&server_name, &e)))?;
    }
    line.active()?;
    dispatch(&mut socket, Some(&mut session), request, &reading)
}

/// Why one interruptible TCP connect attempt did not produce a socket.
enum ConnectError {
    Cancelled,
    Io(std::io::Error),
}

/// Connects to the first of `addresses` that accepts before `until`, stopping at once if `line` is
/// dropped before or during any connect attempt.
fn connect_to(
    destination: &str,
    addresses: &[SocketAddr],
    until: Instant,
    line: &Line,
) -> Result<TcpStream, Lost> {
    line.active()?;
    if addresses.is_empty() {
        return Err(Lost::BeforeAnyByte(format!(
            "{NAME_NOT_RESOLVED}: the name of the destination {destination:?} has no address when the request leaves"
        )));
    }
    let wake = line.connect_wake()?;
    let mut why = String::new();
    for (tried, &address) in addresses.iter().enumerate() {
        line.active()?;
        let remaining = left(until).ok_or_else(|| {
            Lost::BeforeAnyByte(
                "the deadline handed to this host leaves no time to connect".to_string(),
            )
        })?;
        let still_to_try = u32::try_from(addresses.len() - tried).unwrap_or(u32::MAX);
        let attempt_until = (Instant::now() + remaining / still_to_try).min(until);
        match connect_one(address, attempt_until, &wake) {
            Ok(socket) => return Ok(socket),
            Err(ConnectError::Cancelled) => {
                return Err(Lost::BeforeAnyByte(STOPPED_BEFORE_CONNECT.to_string()));
            }
            Err(ConnectError::Io(e)) => why = format!("no connection: {}", e.kind()),
        }
    }
    Err(Lost::BeforeAnyByte(why))
}

#[cfg(target_os = "linux")]
mod linux_connect {
    use super::{ConnectError, ConnectWake, left};
    use std::ffi::c_ulong;
    use std::io;
    use std::net::{SocketAddr, TcpStream};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::time::{Duration, Instant};

    const AF_INET: i32 = 2;
    const AF_INET6: i32 = 10;
    const SOCK_STREAM: i32 = 1;
    const SOCK_NONBLOCK: i32 = 0o4000;
    const SOCK_CLOEXEC: i32 = 0o2_000_000;
    const POLLIN: i16 = 0x0001;
    const POLLOUT: i16 = 0x0004;
    const POLLERR: i16 = 0x0008;
    const POLLHUP: i16 = 0x0010;
    const POLLNVAL: i16 = 0x0020;
    const EINPROGRESS: i32 = 115;

    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: [u8; 4],
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    struct SockAddrIn6 {
        sin6_family: u16,
        sin6_port: u16,
        sin6_flowinfo: u32,
        sin6_addr: [u8; 16],
        sin6_scope_id: u32,
    }

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    #[allow(unsafe_code)] // C library socket and poll calls: the workspace keeps no libc crate
    unsafe extern "C" {
        fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
        fn connect(fd: i32, addr: *const u8, len: u32) -> i32;
        fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: i32) -> i32;
    }

    /// Connects one non-blocking TCP socket to `address` before `until`, aborting at once when
    /// `wake` is triggered by a job drop, and switches the connected socket back to blocking mode.
    pub(super) fn connect_one(
        address: SocketAddr,
        until: Instant,
        wake: &ConnectWake<'_>,
    ) -> Result<TcpStream, ConnectError> {
        let (socket, ready) = start_connect(address).map_err(ConnectError::Io)?;
        if !ready {
            wait_connect(&socket, wake, until)?;
        }
        if wake.line.dropped() {
            return Err(ConnectError::Cancelled);
        }
        socket.set_nonblocking(false).map_err(ConnectError::Io)?;
        Ok(socket)
    }

    /// Opens one non-blocking close-on-exec TCP socket and starts `connect(2)`. Returns
    /// `(socket, true)` when the handshake completed at once, or `(socket, false)` while pending.
    fn start_connect(address: SocketAddr) -> io::Result<(TcpStream, bool)> {
        let domain = match address {
            SocketAddr::V4(_) => AF_INET,
            SocketAddr::V6(_) => AF_INET6,
        };
        let stream = nonblocking_tcp_socket(domain)?;
        let failure = super::super::at_socket(|| {
            (connect_raw(stream.as_raw_fd(), address) != 0).then(io::Error::last_os_error)
        })?;
        let Some(err) = failure else {
            return Ok((stream, true));
        };
        let pending =
            err.raw_os_error() == Some(EINPROGRESS) || err.kind() == io::ErrorKind::Interrupted;
        match pending {
            true => Ok((stream, false)),
            false => Err(err),
        }
    }

    #[allow(unsafe_code)] // opens one socket fd and transfers ownership to OwnedFd immediately
    fn nonblocking_tcp_socket(domain: i32) -> io::Result<TcpStream> {
        // SAFETY: `socket(2)` takes scalar integers and returns a fresh fd owned here alone.
        let fd = unsafe { socket(domain, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` was just created by `socket(2)` and nothing else owns it.
        let owned = unsafe { OwnedFd::from_raw_fd(fd) };
        Ok(TcpStream::from(owned))
    }

    #[allow(unsafe_code)] // passes a stack sockaddr_in / sockaddr_in6 valid for the connect call
    fn connect_raw(fd: RawFd, address: SocketAddr) -> i32 {
        match address {
            SocketAddr::V4(v4) => {
                let raw = SockAddrIn {
                    sin_family: AF_INET as u16,
                    sin_port: v4.port().to_be(),
                    sin_addr: v4.ip().octets(),
                    sin_zero: [0; 8],
                };
                // SAFETY: `raw` is a valid `sockaddr_in` of exact length across the call.
                unsafe { connect(fd, (&raw const raw).cast(), size_of::<SockAddrIn>() as u32) }
            }
            SocketAddr::V6(v6) => {
                let raw = SockAddrIn6 {
                    sin6_family: AF_INET6 as u16,
                    sin6_port: v6.port().to_be(),
                    sin6_flowinfo: v6.flowinfo().to_be(),
                    sin6_addr: v6.ip().octets(),
                    sin6_scope_id: v6.scope_id(),
                };
                // SAFETY: `raw` is a valid `sockaddr_in6` of exact length across the call.
                unsafe { connect(fd, (&raw const raw).cast(), size_of::<SockAddrIn6>() as u32) }
            }
        }
    }

    /// Waits for `socket`'s in-progress connect to finish, `until` to pass, or `wake` to signal
    /// cancellation.
    fn wait_connect(
        socket: &TcpStream,
        wake: &ConnectWake<'_>,
        until: Instant,
    ) -> Result<(), ConnectError> {
        loop {
            if wake.line.dropped() {
                return Err(ConnectError::Cancelled);
            }
            let Some(wait) = left(until) else {
                return Err(ConnectError::Io(io::ErrorKind::TimedOut.into()));
            };
            let mut fds = [
                PollFd {
                    fd: socket.as_raw_fd(),
                    events: POLLOUT,
                    revents: 0,
                },
                PollFd {
                    fd: wake.reader.as_raw_fd(),
                    events: POLLIN,
                    revents: 0,
                },
            ];
            let ready = poll_once(&mut fds, poll_timeout_ms(wait))?;
            if fds[1].revents != 0 || wake.line.dropped() {
                return Err(ConnectError::Cancelled);
            }
            if ready > 0 && connect_ready(socket, fds[0].revents)? {
                return Ok(());
            }
        }
    }

    fn poll_timeout_ms(wait: Duration) -> i32 {
        let ms = wait.as_millis();
        if ms == 0 {
            1
        } else {
            ms.min(i32::MAX as u128) as i32
        }
    }

    #[allow(unsafe_code)] // calls libc `poll(2)` on two live stack PollFd structs
    fn poll_once(fds: &mut [PollFd; 2], timeout_ms: i32) -> Result<i32, ConnectError> {
        // SAFETY: `fds` points to 2 initialized `PollFd` entries valid across the call.
        let rc = unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, timeout_ms) };
        if rc >= 0 {
            return Ok(rc);
        }
        let err = io::Error::last_os_error();
        match err.kind() == io::ErrorKind::Interrupted {
            true => Ok(0),
            false => Err(ConnectError::Io(err)),
        }
    }

    /// Interprets `poll(2)` readiness on a connecting socket: `Ok(true)` once connected,
    /// `Ok(false)` when no event fired for this socket yet, or `Err` on connect failure.
    fn connect_ready(socket: &TcpStream, revents: i16) -> Result<bool, ConnectError> {
        if revents == 0 {
            return Ok(false);
        }
        if let Some(err) = socket.take_error().map_err(ConnectError::Io)? {
            return Err(ConnectError::Io(err));
        }
        if revents & POLLNVAL != 0 {
            return Err(ConnectError::Io(io::ErrorKind::InvalidInput.into()));
        }
        if revents & (POLLERR | POLLHUP) != 0 {
            socket.peer_addr().map_err(ConnectError::Io)?;
        }
        match revents & POLLOUT != 0 {
            true => Ok(true),
            false => Err(ConnectError::Io(io::Error::other(
                "connection closed before ready",
            ))),
        }
    }
}

#[cfg(target_os = "linux")]
use linux_connect::connect_one;

#[cfg(not(target_os = "linux"))]
fn connect_one(
    address: SocketAddr,
    until: Instant,
    wake: &ConnectWake<'_>,
) -> Result<TcpStream, ConnectError> {
    use std::os::fd::AsFd;
    let dropped = || wake.line.dropped();
    let made = super::connect::connect_one(address, until, wake.reader.as_fd(), dropped);
    match dropped() {
        true => Err(ConnectError::Cancelled),
        false => made.map_err(ConnectError::Io),
    }
}

/// The request written to `socket` and its answer read: inside `session`, whose handshake has
/// ended, when the endpoint says TLS. "Unknown" starts at the first write of the request.
fn dispatch(
    socket: &mut Bounded,
    session: Option<&mut ClientConnection>,
    request: Request,
    reading: &Reading,
) -> Result<(), Lost> {
    socket.wrote = false;
    let sent = match session {
        Some(session) => reading.after(&mut rustls::Stream::new(session, socket), request),
        None => reading.after(socket, request),
    };
    sent.map_err(|lost| match lost {
        Lost::AfterBytesLeft if !socket.wrote => Lost::BeforeAnyByte(NOT_WRITTEN.to_string()),
        lost => lost,
    })
}

/// How the answer to one named request is read: the request's method, the largest answer, the job
/// it is handed to, and the deadline.
struct Reading<'a> {
    method: &'a str,
    largest: usize,
    line: &'a Line,
    until: Instant,
}

impl Reading<'_> {
    /// `request` written whole to `stream`, and wiped; then its answer read.
    fn after(&self, stream: &mut (impl Read + Write), request: Request) -> Result<(), Lost> {
        // From the first write on nobody can tell how much the far side took.
        for mut rest in [request.head.as_slice(), request.payload.as_slice()] {
            while !rest.is_empty() {
                self.line.active().map_err(|_| Lost::AfterBytesLeft)?;
                let written = stream.write(rest).ok().filter(|n| *n > 0);
                rest = &rest[written.ok_or(Lost::AfterBytesLeft)?..];
            }
        }
        stream.flush().map_err(|_| Lost::AfterBytesLeft)?;
        drop(request);
        let mut reads = Reads {
            stream,
            buffer: Zeroizing::new([0; 8192]),
            allowed: self.largest,
            line: self.line,
            until: self.until,
        };
        self.answer(&mut reads)
    }

    /// The answer read from `reads` and handed to the job as it comes: ONE head, then the entity's
    /// bytes until the body is whole.
    fn answer<S: Read>(&self, reads: &mut Reads<'_, S>) -> Result<(), Lost> {
        let (mut body, mut whole) = self.head(reads)?;
        while !whole {
            let read = reads.next(matches!(body, Body::ToTheClose))?;
            if read.is_empty() {
                return body.closed();
            }
            whole = body.take(read, self.line)?;
        }
        Ok(())
    }

    /// The answer's head, read up to its end and handed to the job: the body it announces, and
    /// whether the bytes that came with the head make that body whole.
    fn head<S: Read>(&self, reads: &mut Reads<'_, S>) -> Result<(Body, bool), Lost> {
        // What is read of the head is wiped when this returns: the far side may send a login back.
        // Room for a common head is made at once, so that no copy of it is left behind unwiped.
        let mut bytes = Zeroizing::new(Vec::with_capacity(8192));
        let mut starts_at = 0;
        let head = loop {
            let read = reads.next(false)?;
            if read.is_empty() {
                return Err(Lost::AfterBytesLeft);
            }
            bytes.extend_from_slice(read);
            if let Some(head) = final_head(&bytes, &mut starts_at, self.method, self.largest)? {
                break head;
            }
        };
        let headers = handed_headers(&bytes[starts_at..head.body_at - 4]);
        self.line.push(Event::Head {
            status: head.status,
            headers,
        });
        let mut body = Body::of(head, self.largest);
        let whole = body.take(&bytes[head.body_at..], self.line)?;
        Ok((body, whole))
    }
}

/// The reads of one answer: none asks for more bytes than the largest answer still allows, and
/// none is made while the job holds [`HELD_AT_MOST`] bytes its caller has not drained.
struct Reads<'a, S> {
    stream: &'a mut S,
    /// What one read takes: wiped once the answer is read.
    buffer: Zeroizing<[u8; 8192]>,
    /// The bytes the largest answer still allows.
    allowed: usize,
    line: &'a Line,
    until: Instant,
}

impl<S: Read> Reads<'_, S> {
    /// The next bytes the far side wrote: none when it closed. With nothing allowed, an answer that
    /// ends where the far side closes (`to_the_close`) is asked for one byte, kept nowhere: it is
    /// whole only when the far side closed there. `Err`: the answer reached the bound, the deadline
    /// ran out, the connection broke, or the job was dropped.
    fn next(&mut self, to_the_close: bool) -> Result<&[u8], Lost> {
        self.line.room(self.until)?;
        if self.allowed == 0 && !to_the_close {
            return Err(Lost::AfterBytesLeft);
        }
        let asked = self.allowed.clamp(1, self.buffer.len());
        match self.stream.read(&mut self.buffer[..asked]) {
            Ok(n) if n <= self.allowed => {
                self.allowed -= n;
                Ok(&self.buffer[..n])
            }
            _ => Err(Lost::AfterBytesLeft),
        }
    }
}

/// The answer's head, once it came whole: the first head in `bytes` from `starts_at` on that is no
/// interim answer. Each interim answer (1xx) is passed over, `starts_at` moved behind it, and its
/// bytes stay counted against the largest answer. `None`: it has not come whole yet. `Err`: a head
/// this port does not read, one that names a length beside the transfer coding, or one whose
/// length ends beyond the largest answer (such an answer is never read to its end).
fn final_head(
    bytes: &[u8],
    starts_at: &mut usize,
    method: &str,
    largest: usize,
) -> Result<Option<AnswerHead>, Lost> {
    while let Some(end) = bytes[*starts_at..]
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
    {
        let head_bytes = &bytes[*starts_at..*starts_at + end];
        let head = AnswerHead::read(method, head_bytes, *starts_at + end + 4);
        let head = head.ok_or(Lost::AfterBytesLeft)?;
        if !(100..200).contains(&head.status) {
            let beyond = matches!(head.ends, Ends::At(ends_at) if ends_at > largest);
            return match beyond || a_length_beside_the_coding(head.ends, head_bytes) {
                true => Err(Lost::AfterBytesLeft),
                false => Ok(Some(head)),
            };
        }
        *starts_at = head.body_at;
    }
    Ok(None)
}

/// True when the head of an answer whose body is chunked names a length too. The coding wins over
/// the length (RFC 9112, 6.3), which asks a reader to handle such an answer as an error: it is how
/// a request is smuggled. The ordinary send reads it by the coding; a named send reads no answer.
fn a_length_beside_the_coding(ends: Ends, head: &[u8]) -> bool {
    let a_length = || {
        let mut fields = lines(head).skip(1).filter_map(field);
        fields.any(|(name, _)| name.eq_ignore_ascii_case(b"content-length"))
    };
    matches!(ends, Ends::AfterTheLastChunk) && a_length()
}

/// What comes of an answer's body after its head.
enum Body {
    /// So many more bytes: the head names a length, or the answer has no body.
    Sized(usize),
    /// A body in the transfer coding "chunked".
    Chunked(Dechunk),
    /// A body that ends where the far side closes.
    ToTheClose,
}

impl Body {
    fn of(head: AnswerHead, largest: usize) -> Body {
        match head.ends {
            Ends::At(ends_at) => Body::Sized(ends_at - head.body_at),
            Ends::AfterTheLastChunk => Body::Chunked(Dechunk::new(largest - head.body_at)),
            Ends::WhereTheFarSideCloses => Body::ToTheClose,
        }
    }

    /// Hands `line` the entity's bytes `read` holds. True: the body is whole; what stands behind
    /// its end is dropped.
    fn take(&mut self, read: &[u8], line: &Line) -> Result<bool, Lost> {
        match self {
            Body::Sized(left) => {
                let taken = (*left).min(read.len());
                line.chunk(&read[..taken]);
                *left -= taken;
                Ok(*left == 0)
            }
            Body::Chunked(coded) => {
                let whole = coded.take(read, &mut |data| line.chunk(data));
                whole.map_err(|_| Lost::AfterBytesLeft)
            }
            Body::ToTheClose => {
                line.chunk(read);
                Ok(false)
            }
        }
    }

    /// What the far side's close makes of the body: whole when it ends there (over TLS: where the
    /// far side closed its session), cut short otherwise.
    fn closed(&self) -> Result<(), Lost> {
        match self {
            Body::ToTheClose => Ok(()),
            _ => Err(Lost::AfterBytesLeft),
        }
    }
}

/// A body in the transfer coding "chunked" decoded as it comes, by the grammar `unchunked` reads a
/// whole one with, and under its bound: the data of each chunk is handed on as it comes; the size
/// lines, the extensions, the line ends and the trailers are read and dropped.
struct Dechunk {
    /// The size line or the trailer being read, up to and with its line end.
    line: Zeroizing<Vec<u8>>,
    /// The coded bytes taken so far.
    at: usize,
    /// What the largest answer leaves for the coded body: a chunk whose size line says that it ends
    /// beyond it is refused at its size line.
    room: usize,
    state: Coded,
}

/// Where a chunked body stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Coded {
    /// In a chunk's size line.
    Size,
    /// In a chunk's data, so many of its bytes still to come.
    Data(usize),
    /// In the line end behind a chunk's data, so many of its two bytes come.
    DataEnd(usize),
    /// In a line after the last chunk: a trailer, or the empty line that ends the body.
    Trailer,
    /// The body is whole.
    Whole,
}

impl Dechunk {
    fn new(room: usize) -> Dechunk {
        Dechunk {
            line: Zeroizing::new(Vec::new()),
            at: 0,
            room,
            state: Coded::Size,
        }
    }

    /// Takes `coded`, the next bytes of the body, and hands `data` the data they hold, in order.
    /// True: the body is whole (what stands behind its end is dropped). `Err`: the bytes are no
    /// chunked body, for the reason `unchunked` gives.
    fn take(
        &mut self,
        mut coded: &[u8],
        data: &mut impl FnMut(&[u8]),
    ) -> Result<bool, &'static str> {
        while !coded.is_empty() && self.state != Coded::Whole {
            let taken = self.step(coded, data)?;
            coded = &coded[taken..];
        }
        Ok(self.state == Coded::Whole)
    }

    /// Takes what of `coded` the state reads, and says how many bytes that was.
    fn step(&mut self, coded: &[u8], data: &mut impl FnMut(&[u8])) -> Result<usize, &'static str> {
        let taken = match self.state {
            Coded::Data(left) => {
                let taken = left.min(coded.len());
                data(&coded[..taken]);
                self.state = if taken == left {
                    Coded::DataEnd(0)
                } else {
                    Coded::Data(left - taken)
                };
                taken
            }
            Coded::DataEnd(came) if coded[0] == b"\r\n"[came] => {
                self.state = if came == 0 {
                    Coded::DataEnd(1)
                } else {
                    Coded::Size
                };
                1
            }
            Coded::DataEnd(_) => return Err(CHUNK_LIES),
            Coded::Size | Coded::Trailer => {
                let line_end = coded.iter().position(|b| *b == b'\n');
                let taken = line_end.map_or(coded.len(), |at| at + 1);
                self.line.extend_from_slice(&coded[..taken]);
                taken
            }
            Coded::Whole => coded.len(),
        };
        self.at += taken;
        if self.line.ends_with(b"\r\n") {
            self.line_came()?;
        }
        Ok(taken)
    }

    /// Reads the line that came whole, a size line or a line after the last chunk, and wipes it.
    fn line_came(&mut self) -> Result<(), &'static str> {
        let line = &self.line[..self.line.len() - 2];
        let next = match self.state {
            Coded::Size => self.after_size_line(line),
            _ => after_trailer(line),
        };
        self.line.zeroize();
        self.state = next?;
        Ok(())
    }

    /// What follows the size line `line`: the chunk's data, or the trailers after the last chunk.
    fn after_size_line(&self, line: &[u8]) -> Result<Coded, &'static str> {
        let size = chunk_size(line)?;
        if size == 0 {
            return Ok(Coded::Trailer);
        }
        let room = self.room.checked_sub(2);
        let ends_at = self.at.checked_add(size);
        let within = ends_at.is_some_and(|ends_at| room.is_some_and(|room| ends_at <= room));
        within
            .then_some(Coded::Data(size))
            .ok_or(CHUNK_BEYOND_THE_BOUND)
    }
}

/// What follows `line`, a line after the last chunk: the body is whole at an empty line, and every
/// other line is a field.
fn after_trailer(line: &[u8]) -> Result<Coded, &'static str> {
    match (line.is_empty(), field(line)) {
        (true, _) => Ok(Coded::Whole),
        (false, Some(_)) => Ok(Coded::Trailer),
        (false, None) => Err(TRAILER_IS_NO_FIELD),
    }
}

/// What a worker hands its job, and what the job tells its worker.
#[derive(Default)]
struct Line {
    shared: Mutex<Shared>,
    /// Woken by a drain and by the job's drop: a worker that waits for room reads on, or stops.
    drained: Condvar,
    /// What a native builder's send is asked again under before each step; none: every other send.
    under: Option<Under>,
}

#[derive(Default)]
struct Shared {
    /// What came and was not drained yet, in order.
    events: Vec<Event>,
    /// The bytes of the entity in `events`.
    held: usize,
    /// The job has its end: nothing more is handed to it.
    ended: bool,
    /// The job was dropped: its worker stops, and nothing is kept for it.
    dropped: bool,
    /// The worker's connection while it holds one: the job's drop shuts it.
    socket: Option<TcpStream>,
    /// Write end of the cancel pipe while connecting: the job's drop closes it to wake `poll`.
    wake: Option<PipeWriter>,
}

/// Keeps the cancel pipe's write end registered in `Line` across a connect attempt and removes it
/// on any exit.
struct ConnectWake<'a> {
    line: &'a Line,
    reader: PipeReader,
}

impl Drop for ConnectWake<'_> {
    fn drop(&mut self) {
        self.line.shared().wake.take();
    }
}

impl Line {
    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn watch(self: &Arc<Self>, worker: &super::WorkerPermit) {
        let line = Arc::downgrade(self);
        worker.stop.register(move || {
            if let Some(line) = line.upgrade() {
                line.cancel();
            }
        });
    }

    /// True once the job was dropped.
    fn dropped(&self) -> bool {
        self.shared().dropped
    }

    /// `Err` when the job was dropped before any byte left.
    fn active(&self) -> Result<(), Lost> {
        self.ask_again();
        if core_gate::effect::SendPermit::current().is_some_and(|p| !p.valid()) {
            return Err(Lost::BeforeAnyByte(STOPPED_BEFORE_CONNECT.to_string()));
        }
        match self.dropped() {
            true => Err(Lost::BeforeAnyByte(STOPPED_BEFORE_CONNECT.to_string())),
            false => Ok(()),
        }
    }

    /// Registers a cancel pipe whose write end is closed when the job is dropped. `Err`: the job
    /// was dropped already, or no pipe could be opened.
    fn connect_wake(&self) -> Result<ConnectWake<'_>, Lost> {
        self.active()?;
        let (reader, writer) = std::io::pipe()
            .map_err(|e| Lost::BeforeAnyByte(format!("no connection: {}", e.kind())))?;
        let mut shared = self.shared();
        if shared.dropped {
            return Err(Lost::BeforeAnyByte(STOPPED_BEFORE_CONNECT.to_string()));
        }
        shared.wake = Some(writer);
        drop(shared);
        Ok(ConnectWake { line: self, reader })
    }

    /// Hands the job `event`, unless it has its end or was dropped.
    fn push(&self, event: Event) {
        let mut shared = self.shared();
        if self.after_the_permit(&mut shared, &event) {
            return;
        }
        if shared.ended || shared.dropped {
            return;
        }
        if let Event::Chunk(bytes) = &event {
            shared.held += bytes.len();
        }
        shared.ended = matches!(event, Event::End(_));
        shared.events.push(event);
    }

    /// Hands the job the next bytes of the entity, when there are any.
    fn chunk(&self, data: &[u8]) {
        if !data.is_empty() {
            self.push(Event::Chunk(data.to_vec()));
        }
    }

    /// Hands the job its end: the first end handed is the one, and nothing comes after it.
    fn end(&self, end: End) {
        self.push(Event::End(end));
    }

    /// Keeps a handle of the worker's connection, which the job's drop shuts. `Err`: the job was
    /// dropped already, or no handle could be kept (then a drop could not stop the worker at once,
    /// and nothing is sent).
    fn hold(&self, socket: &TcpStream) -> Result<(), Lost> {
        let mut shared = self.shared();
        let handle = socket.try_clone().ok().filter(|_| !shared.dropped);
        let why = || Lost::BeforeAnyByte(STOPPED_BEFORE_CONNECT.to_string());
        shared.socket = Some(handle.ok_or_else(why)?);
        Ok(())
    }

    /// Lets the worker's connection and any connect cancel pipe go.
    fn let_go(&self) {
        let mut shared = self.shared();
        shared.socket.take();
        shared.wake.take();
    }

    /// Waits while the job holds [`HELD_AT_MOST`] bytes its caller has not drained: until a drain,
    /// the job's drop or `until`. `Err`: the job was dropped, or the deadline ran out.
    fn room(&self, until: Instant) -> Result<(), Lost> {
        let mut shared = self.shared();
        while shared.held >= HELD_AT_MOST && !shared.dropped {
            let wait = left(until).ok_or(Lost::AfterBytesLeft)?;
            let woken = self.drained.wait_timeout(shared, wait);
            shared = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        match shared.dropped {
            true => Err(Lost::AfterBytesLeft),
            false => Ok(()),
        }
    }
}

/// The live job of one named send ([`start`]).
struct Live(Arc<Line>);

impl Job for Live {
    fn drain(&mut self) -> Vec<Event> {
        let mut shared = self.0.shared();
        shared.held = 0;
        let events = std::mem::take(&mut shared.events);
        drop(shared);
        self.0.drained.notify_all();
        events
    }
}

impl Drop for Live {
    /// Stops the send: any in-progress connect is woken to abort at once, its connection is shut at
    /// once (a read or a write the worker waits in ends), the worker reads and sends nothing more,
    /// and what came and was not drained is wiped.
    fn drop(&mut self) {
        let mut shared = self.0.shared();
        shared.dropped = true;
        let socket = shared.socket.take();
        let wake = shared.wake.take();
        for event in &mut shared.events {
            if let Event::Chunk(bytes) = event {
                bytes.zeroize();
            }
        }
        shared.events.clear();
        drop(shared);
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
        drop(wake);
        self.0.drained.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Network, Resolver, unchunked};
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_pack_api::decls::setting::Value;
    use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};

    const ROOM: usize = 1_000;

    fn endpoint(url: &str) -> Endpoint {
        let entry = [("url", url), ("transport", "sse")];
        let entry = entry.map(|(key, text)| (key.to_string(), Value::Text(text.to_string())));
        Endpoint::parse(&Value::Map(entry.into())).unwrap()
    }

    /// Whether the body is whole and the data handed on, or why the bytes are no chunked body.
    fn fed<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> Result<(bool, Vec<u8>), &'static str> {
        let (mut decoder, mut data, mut whole) = (Dechunk::new(ROOM), Vec::new(), false);
        for part in parts {
            whole = decoder.take(part, &mut |bytes| data.extend_from_slice(bytes))?;
        }
        Ok((whole, data))
    }

    /// A chunked body that is read as it comes, split anywhere and byte by byte, is what [`unchunked`] reads of the same
    /// bytes. It may name a fault a byte early: the line end behind a chunk is read a byte at a time.
    #[test]
    fn a_chunked_body_read_as_it_comes_is_read_as_the_whole_reading_reads_it_at_every_split() {
        let queued = |size: &str| format!("{size}\r\nqueued\r\n0\r\n\r\n");
        let bodies = [
            "3\r\nque\r\nb;made-up=1\r\nued as 7 on\r\nA\r\n a Tuesday\r\n0 \t\r\nX-Made-Up: one\r\nX-Second: two\r\n\r\n".to_owned(),
            queued("6;made-up=\"a;b \\\" c\" ; second=2 "),
            "6\r\nqueued\r\n0;made-up=\x01\r\n\r\n".into(),
            "6\r\nqueued\r\n0\r\nnot-a-field\r\n\r\n".into(),
            "6\r\nqueued\r\n0\r\nX-Made-Up: o\x00ne\r\n\r\n".into(),
            "6\r\nqueued\rX0\r\n\r\n".into(),
            "3e1\r\nque".into(),
        ];
        let sizes = [
            "3",
            "7",
            "six",
            " 6",
            "6\n",
            "6 made-up",
            "fffffffffffffffff",
            "fffff",
            "3e9",
        ];
        for body in bodies.into_iter().chain(sizes.map(queued)) {
            let body = body.as_bytes();
            let whole_body = unchunked(body, ROOM);
            for end in 0..=body.len() {
                let prefix = &body[..end];
                let read_whole = unchunked(prefix, ROOM);
                let expected = |fed: Result<(bool, Vec<u8>), &'static str>| match (&read_whole, fed)
                {
                    (Ok(Some(data)), fed) => fed == Ok((true, data.clone())),
                    (Ok(None), Ok((whole, _))) => !whole,
                    (Ok(None), Err(early)) => whole_body == Err(early),
                    (Err(why), fed) => fed == Err(*why),
                };
                let split =
                    (0..=end).all(|split| expected(fed([&prefix[..split], &prefix[split..]])));
                assert!(
                    split && expected(fed(prefix.chunks(1))),
                    "{body:?} cut at {end}"
                );
            }
        }
    }

    /// The request a named send was handed holds neither its login nor its payload once it was checked, whether it leaves
    /// or is refused.
    #[test]
    fn the_placed_login_and_the_payload_are_wiped_whether_the_request_leaves_or_is_refused() {
        let port = HttpPort::new(Network::reaching_nothing());
        let endpoint = endpoint("http://127.0.0.1:8080/infer/v1");
        let login = b"Bearer stand-in-access-0001";
        let act = Id::of(Purpose::new("test.host.named"), &[b"one act"]);
        for (destination, own, leaves) in [
            ("127.0.0.1:8080", None, true),
            ("127.0.0.1:8081", None, false),
            ("127.0.0.1:8080", Some("Host"), false),
        ] {
            let mut wire = WireRequest {
                act,
                number: 0,
                destination: destination.into(),
                method: "POST".into(),
                path: "/infer/v1/chat".into(),
                query: Vec::new(),
                headers: own
                    .map(|name| (name.to_string(), "elsewhere".to_string()))
                    .into_iter()
                    .collect(),
                header: Some(("authorization".into(), login.to_vec())),
                payload: b"refresh_token=stand-in".to_vec(),
                is_look_up: false,
                within_ms: None,
            };
            let checked = checked(&port, &endpoint, act, &mut wire).ok();
            assert!(wire.header.unwrap().1.is_empty() && wire.payload.is_empty());
            let head = checked.map(|leaving| {
                leaving
                    .request
                    .head
                    .windows(login.len())
                    .any(|part| part == login)
            });
            assert_eq!(head, leaves.then_some(true), "{destination} {own:?}");
        }
    }

    /// A job that was dropped before its worker ran connects to nobody.
    #[test]
    fn exchange_exits_before_connect_when_job_is_already_dropped() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let line = Arc::new(Line::default());
        drop(Live(line.clone()));
        let leaving = Leaving {
            server_name: "127.0.0.1".into(),
            port: listener.local_addr().unwrap().port(),
            session: None,
            method: "POST".into(),
            until: Instant::now() + Duration::from_secs(10),
            request: Request {
                head: Zeroizing::new(Vec::new()),
                payload: Zeroizing::new(Vec::new()),
            },
        };
        let bounds = Bounds {
            resolver: Resolver::Fixed(Default::default()),
            largest_answer: 1024,
        };
        let end = exchange(leaving, &bounds, &line);
        assert!(matches!(end, Err(Lost::BeforeAnyByte(why)) if why == STOPPED_BEFORE_CONNECT));
        assert!(listener.accept().is_err());
    }

    /// The addresses of a name are tried in their order, of either family, past one that refuses.
    #[test]
    fn connect_to_supports_ipv4_ipv6_and_multi_address_fallback() {
        let refused = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 1);
        for here in [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ] {
            // A machine may have no IPv6.
            let Ok(listener) = TcpListener::bind((here, 0)) else {
                continue;
            };
            let addresses = [refused, listener.local_addr().unwrap()];
            let until = Instant::now() + Duration::from_secs(5);
            let mut client = connect_to("mail.example", &addresses, until, &Line::default())
                .ok()
                .unwrap();
            client.write_all(b"ping").unwrap();
            let mut heard = [0; 4];
            listener.accept().unwrap().0.read_exact(&mut heard).unwrap();
            assert_eq!(&heard, b"ping");
        }
    }

    /// A request for `listener`, as [`start`] hands it to its worker.
    fn leaving_for(listener: &std::net::TcpListener) -> (Leaving, Bounds) {
        let leaving = Leaving {
            server_name: "127.0.0.1".to_string(),
            port: listener.local_addr().expect("its address").port(),
            session: None,
            method: "POST".to_string(),
            until: Instant::now() + Duration::from_secs(10),
            request: Request {
                head: Zeroizing::new(b"POST / HTTP/1.1\r\n\r\n".to_vec()),
                payload: Zeroizing::new(b"a prompt".to_vec()),
            },
        };
        let bounds = Bounds {
            resolver: Resolver::Fixed(std::collections::BTreeMap::new()),
            largest_answer: 1024,
        };
        (leaving, bounds)
    }

    fn under(permit: impl Fn() -> bool + Send + Sync + 'static) -> Arc<Line> {
        let permit: Permit = Arc::new(move || permit().then_some(Instant::now()));
        Arc::new(Line {
            under: Some(Under::new(permit)),
            ..Line::default()
        })
    }

    fn gone() -> End {
        End::BeforeBytes {
            why: PERMIT_GONE.to_string(),
        }
    }

    /// A native builder's send is asked again before each of its six steps up to the first byte: whichever of them its
    /// permit is gone at, no byte leaves, and the job hears why.
    #[test]
    fn a_permit_gone_before_the_first_byte_lets_no_byte_leave() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        for stands in 0..6 {
            let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
                .expect("a loopback listener");
            let asked = AtomicUsize::new(0);
            let line = under(move || asked.fetch_add(1, Ordering::Relaxed) < stands);
            let (leaving, bounds) = leaving_for(&listener);
            Worker(line.clone()).end(exchange(leaving, &bounds, &line));
            let told = Live(line).drain();
            assert_eq!(told, [Event::End(gone())], "gone at step {stands}");
            listener
                .set_nonblocking(true)
                .expect("a nonblocking listener");
            if let Ok((mut far, _)) = listener.accept() {
                let mut came = Vec::new();
                far.read_to_end(&mut came).expect("the connection is shut");
                assert_eq!(came, b"", "gone at step {stands}");
            }
        }
    }

    /// A permit that goes while the answer is waited for shuts the connection at once, and the send ends as one nobody
    /// can tell of.
    #[test]
    fn a_permit_gone_during_the_wait_shuts_the_connection() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .expect("a loopback listener");
        let stands = Arc::new(AtomicBool::new(true));
        let still = stands.clone();
        let line = under(move || still.load(Ordering::Acquire));
        assert!(watched(&line));
        let (leaving, bounds) = leaving_for(&listener);
        let until = leaving.until;
        spawn(leaving, bounds, line.clone());
        let mut job = Live(line);
        let (mut far, _) = listener.accept().expect("the send connects");
        let mut came = [0; b"POST / HTTP/1.1\r\n\r\na prompt".len()];
        far.read_exact(&mut came).expect("the request leaves whole");
        assert!(job.drain().is_empty(), "it waits for its answer");
        stands.store(false, Ordering::Release);
        let mut more = Vec::new();
        far.read_to_end(&mut more).expect("the connection is shut");
        assert_eq!(more, b"");
        assert!(Instant::now() < until, "by the permit, not by the deadline");
        let mut told = Vec::new();
        while told.is_empty() && Instant::now() < until {
            told = job.drain();
            std::thread::sleep(ASKED_AGAIN);
        }
        assert_eq!(told, [Event::End(End::Unknown)]);
    }

    /// An answer that comes whole all the same after the permit went is handed to nobody, and the send is no answered
    /// one; one of which no byte left still says so. The first end is the one.
    #[test]
    fn an_answer_after_the_permit_went_is_handed_to_nobody() {
        for (end, told) in [
            (End::Answered, End::Unknown),
            (gone(), gone()),
            (End::Unknown, End::Unknown),
        ] {
            let line = under(|| false);
            line.ask_again();
            line.push(Event::Head {
                status: 200,
                headers: vec![],
            });
            line.chunk(b"too late");
            line.end(end);
            line.end(End::Answered);
            assert_eq!(Live(line).drain(), [Event::End(told)]);
        }
    }

    // Guards against the placed login and payload leaving in the clear to a named host.
    #[test]
    fn a_named_send_in_the_clear_reaches_a_literal_loopback_alone_never_a_name() {
        let mut endpoint = endpoint("https://mail.example:8443/infer/v1");
        endpoint.tls = false;
        let act = Id::of(Purpose::new("test.host.named"), &[b"one act"]);
        let request = WireRequest {
            act,
            number: 0,
            destination: endpoint.host.clone(),
            method: "POST".into(),
            path: "/infer/v1/chat".into(),
            query: Vec::new(),
            headers: Vec::new(),
            header: Some(("authorization".into(), b"Bearer stand-in".to_vec())),
            payload: b"payload".to_vec(),
            is_look_up: false,
            within_ms: None,
        };
        let wire = postcard::to_allocvec(&request).unwrap();
        let port = HttpPort::new(Network {
            deadline: Duration::from_secs(5),
            largest_answer: 1_024,
            resolver: Resolver::Fixed(Default::default()),
            ..Network::reaching_nothing()
        });
        let mut job = start(&port, &endpoint, act, &wire);
        let events = job.drain();
        assert!(
            matches!(&events[..], [Event::End(End::BeforeBytes { why })] if why.contains("in the clear") && why.contains("never a name")),
            "{events:?}"
        );
    }
}
