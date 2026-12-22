//! A deterministic HTTP/1.1 service on this machine's loopback, for tests of what leaves a vault through the base
//! host's outside port (the design, chapter 2, "Ports the core declares and works without").
//!
//! A test hands [`Service::start`] its routes as values (a method, a path pattern, a function from the request to a
//! status and a body). The service listens on a loopback port the system picks, on one thread of its own, takes one
//! request per connection, answers it from the first route that matches (no route: 404), and records every request
//! it saw ([`Service::seen`]). A route that answers [`Answer::as_written`] has its bytes written to the connection as
//! they are, so a test can be a far side that breaks the rules of an answer. It reads no clock and sleeps nowhere: where it waits, it waits for the client's side
//! of the connection to close. A test tells it to fail in three ways: [`Service::refuse_connections`],
//! [`Mode::NeverAnswer`] and [`Mode::AnswerTooLate`], for every request from now on ([`Service::set`]) or for the
//! next one alone ([`Service::set_for_next`]).
//!
//! The same service answers over TLS ([`Service::start_over_tls`]) with a certificate of a throw-away authority
//! made at test time ([`Authority`]): no key and no certificate is a file, and none outlives the test. A test
//! hands the host the authority's own certificate as one more trusted root, or does not, and gives the service a
//! certificate for the destination's name, for another name, or one out of its time. A connection whose handshake
//! does not end well is recorded by the raw bytes the client wrote ([`Service::heard_without_a_session`]), and a
//! fourth way to fail is [`Mode::CloseInTheHandshake`].

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// One request as the service saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub method: String,
    /// The path as it was sent, with its query.
    pub path: String,
    /// Every header, in the order sent; the names as sent.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Seen {
    /// The value of the first header of this name (any case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// What a route answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    /// True: `body` is the whole answer, written as it is, and the service writes no head of its own.
    as_written: bool,
}

impl Answer {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Answer {
        Answer { status, body: body.into(), as_written: false }
    }
    /// An answer whose bytes are written to the connection as they are, head and all, before the service closes
    /// it: a length that is not the body's, a transfer coding, no length at all, a body cut short.
    pub fn as_written(bytes: impl Into<Vec<u8>>) -> Answer {
        Answer { status: 0, body: bytes.into(), as_written: true }
    }
}

/// One route: a method, a path pattern and the function that answers. The pattern is the whole path (the query
/// apart), or a prefix when it ends in `*`.
pub struct Route {
    method: String,
    path: String,
    answer: Box<dyn Fn(&Seen) -> Answer + Send>,
}

impl Route {
    pub fn new(method: &str, path: &str, answer: impl Fn(&Seen) -> Answer + Send + 'static) -> Route {
        Route { method: method.to_string(), path: path.to_string(), answer: Box::new(answer) }
    }
    fn takes(&self, seen: &Seen) -> bool {
        let path = seen.path.split('?').next().unwrap_or_default();
        let fits = match self.path.strip_suffix('*') {
            Some(prefix) => path.starts_with(prefix),
            None => path == self.path,
        };
        fits && self.method.eq_ignore_ascii_case(&seen.method)
    }
}

/// How the service treats the requests it takes from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The route answers.
    Answer,
    /// The request is taken and recorded, no route runs, and no answer is ever written: the connection is held
    /// until the client gives up.
    NeverAnswer,
    /// The request is taken and recorded and its route runs (what the far side does is done), but the answer is
    /// written only after the client gave up: the client never reads it.
    AnswerTooLate,
    /// A service over TLS alone: the connection is taken, the client's first bytes are read, and the service
    /// closes with no byte of its own, in the middle of the handshake. No request is read or recorded.
    CloseInTheHandshake,
}

/// A throw-away certificate authority, made new by each test that asks for one and kept in memory alone.
pub struct Authority {
    issuer: Issuer<'static, KeyPair>,
    root: Vec<u8>,
}

/// A certificate with its key, in memory: what a service over TLS shows a client.
#[derive(Clone)]
pub struct Certified {
    certificate: Vec<u8>,
    key: Vec<u8>,
}

impl Default for Authority {
    fn default() -> Authority {
        Authority::new()
    }
}

impl Authority {
    /// A new authority with a new key.
    pub fn new() -> Authority {
        let key = KeyPair::generate().expect("a new key");
        let mut authority = CertificateParams::new(Vec::<String>::new()).expect("an authority names no host");
        authority.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        authority.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::DigitalSignature];
        authority.distinguished_name.push(DnType::CommonName, "the throw-away authority of one test");
        let root = authority.self_signed(&key).expect("the authority signs its own certificate").der().to_vec();
        Authority { issuer: Issuer::new(authority, key), root }
    }

    /// The authority's own certificate, in DER: what a test hands a host as one more trusted root.
    pub fn root(&self) -> Vec<u8> {
        self.root.clone()
    }

    /// A certificate for the host name `name` with a new key, signed by this authority and in its time.
    pub fn certificate_for(&self, name: &str) -> Certified {
        self.certified(name, false)
    }

    /// The same, out of its time: it was good for the year 2020 alone.
    pub fn expired_certificate_for(&self, name: &str) -> Certified {
        self.certified(name, true)
    }

    fn certified(&self, name: &str, expired: bool) -> Certified {
        let key = KeyPair::generate().expect("a new key");
        let mut certificate = CertificateParams::new(vec![name.to_string()]).expect("a host's name");
        if expired {
            (certificate.not_before, certificate.not_after) = (rcgen::date_time_ymd(2020, 1, 1), rcgen::date_time_ymd(2021, 1, 1));
        }
        let signed = certificate.signed_by(&key, &self.issuer).expect("the authority signs");
        Certified { certificate: signed.der().to_vec(), key: key.serialize_der() }
    }
}

struct Shared {
    seen: Mutex<Vec<Seen>>,
    /// The mode in force, and the mode of the next request alone when a test set one.
    mode: Mutex<(Mode, Option<Mode>)>,
    closed: AtomicBool,
    /// The raw bytes of each connection over TLS whose handshake did not end well. The service's thread holds
    /// this from the moment it takes such a connection until it let it go.
    without_a_session: Mutex<Vec<Vec<u8>>>,
    /// The connection the service's thread took last, kept where stopping finds it: stopping shuts it down, so
    /// that a client that is still connected holds no stop.
    taken: Mutex<Option<TcpStream>>,
}

/// The running service. Dropping it stops the thread and frees the port.
pub struct Service {
    address: SocketAddr,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    over_tls: bool,
}

impl Service {
    /// Starts the service on a loopback port the system picks. It answers in the clear.
    pub fn start(routes: Vec<Route>) -> Service {
        Service::start_on(Ipv4Addr::LOCALHOST, routes)
    }

    /// Listens on a particular loopback address so two services can be distinguished by IP alone.
    pub fn start_on(loopback: Ipv4Addr, routes: Vec<Route>) -> Service {
        assert!(loopback.is_loopback());
        Service::listen(loopback, routes, None)
    }

    /// Starts the service on a loopback port the system picks. It answers over TLS alone and shows `shows`.
    pub fn start_over_tls(routes: Vec<Route>, shows: Certified) -> Service {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions().expect("the provider's protocol versions");
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(shows.key));
        let settings = builder.with_no_client_auth().with_single_cert(vec![CertificateDer::from(shows.certificate)], key).expect("the certificate and its key");
        Service::listen(Ipv4Addr::LOCALHOST, routes, Some(Arc::new(settings)))
    }

    fn listen(loopback: Ipv4Addr, routes: Vec<Route>, tls: Option<Arc<ServerConfig>>) -> Service {
        let listener = TcpListener::bind((loopback, 0)).expect("a loopback port");
        let address = listener.local_addr().expect("the port the system picked");
        let shared = Arc::new(Shared { seen: Mutex::new(Vec::new()), mode: Mutex::new((Mode::Answer, None)), closed: AtomicBool::new(false), without_a_session: Mutex::new(Vec::new()), taken: Mutex::new(None) });
        let (theirs, over_tls) = (shared.clone(), tls.is_some());
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                // The connection is kept for a stop BEFORE the look at `closed`: a stop that did not find it
                // there has set `closed` already.
                *theirs.taken.lock().unwrap_or_else(PoisonError::into_inner) = stream.as_ref().ok().and_then(|stream| stream.try_clone().ok());
                if theirs.closed.load(Ordering::SeqCst) {
                    // The stop may have looked before this connection was kept: it is let go here, so that no
                    // handle of it outlives the thread.
                    theirs.taken.lock().unwrap_or_else(PoisonError::into_inner).take();
                    return;
                }
                match (stream, &tls) {
                    (Ok(mut stream), None) => {
                        serve(&mut stream, &routes, &theirs);
                        let _ = stream.shutdown(Shutdown::Both);
                    }
                    (Ok(stream), Some(settings)) => serve_over_tls(stream, settings, &routes, &theirs),
                    (Err(_), _) => {}
                }
                // The connection is let go: no second handle keeps it open towards the client.
                theirs.taken.lock().unwrap_or_else(PoisonError::into_inner).take();
            }
        });
        Service { address, shared, thread: Some(thread), over_tls }
    }

    /// Where the service listens: the address a test hands the host for a destination's name.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Every request seen so far, in the order taken.
    pub fn seen(&self) -> Vec<Seen> {
        self.shared.seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The raw bytes, as they came off the socket, of every connection over TLS whose handshake did not end
    /// well, in the order taken: what a client wrote to a far side it then refused, or that closed on it. A test
    /// reads them to prove that no byte of a request and no login was written. It waits until the service let go
    /// of the connection it is serving.
    pub fn heard_without_a_session(&self) -> Vec<Vec<u8>> {
        self.shared.without_a_session.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Sets how the requests taken from now on are treated.
    pub fn set(&self, mode: Mode) {
        *self.shared.mode.lock().unwrap_or_else(PoisonError::into_inner) = (self.known(mode), None);
    }

    /// Sets how the next request alone is treated; the ones after it are treated as before.
    /// [`Mode::CloseInTheHandshake`] is the mode of the next handshake alone: a request of a session that is
    /// already made does not spend it.
    pub fn set_for_next(&self, mode: Mode) {
        self.shared.mode.lock().unwrap_or_else(PoisonError::into_inner).1 = Some(self.known(mode));
    }

    /// `mode`, when this service can fail that way: a service in the clear has no handshake to close in.
    fn known(&self, mode: Mode) -> Mode {
        assert!(self.over_tls || mode != Mode::CloseInTheHandshake, "a service in the clear has no handshake: start it over TLS");
        mode
    }

    /// Stops listening: from now on a connection to [`Service::address`] is refused. What was seen stays readable.
    /// A client that is still connected is cut off, also one the service had not begun to serve: stopping waits
    /// for no client's bytes, and no connection stays open behind it when this returns. Only the one connection
    /// being served is shut down at the start; a client that waits behind it is closed when this returns, not
    /// before. A route that runs is waited for: it is called on the service's own thread, which stopping joins,
    /// so this returns after the route has returned. A route that waits for its client holds the stop, and the
    /// close of every client that waits, for as long.
    /// The port is free again, and the system may hand it to another socket of this machine (another test's
    /// service) before a test connects: a test whose promise is "a refused connection" leads its destination to
    /// [`an_address_that_refuses`].
    pub fn refuse_connections(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        self.shared.closed.store(true, Ordering::SeqCst);
        if let Some(taken) = self.shared.taken.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = taken.shutdown(Shutdown::Both);
        }
        // The thread waits in `accept`: one connection of our own wakes it, and it lets the listener go.
        drop(TcpStream::connect(self.address));
        thread.join().expect("the service's thread ends");
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.refuse_connections();
    }
}

/// An address on this machine's loopback where a connection is refused: port 1, below the ports the system hands
/// out, so that no test's service is ever given it. (A machine that runs a service on that port fails the test.)
pub fn an_address_that_refuses() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, 1))
}

/// What a connection over TLS read off its socket, kept beside the socket.
struct Recorded {
    socket: TcpStream,
    read: Vec<u8>,
}

impl Read for Recorded {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let n = self.socket.read(buffer)?;
        self.read.extend_from_slice(&buffer[..n]);
        Ok(n)
    }
}

impl Write for Recorded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.socket.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.socket.flush()
    }
}

/// One connection over TLS: the handshake, then one request as in the clear, then the session's close. A
/// connection whose handshake does not end well is recorded by the bytes the client wrote, before it is let go.
fn serve_over_tls(socket: TcpStream, settings: &Arc<ServerConfig>, routes: &[Route], shared: &Shared) {
    let mut without_a_session = shared.without_a_session.lock().unwrap_or_else(PoisonError::into_inner);
    let mut socket = Recorded { socket, read: Vec::new() };
    let closes = {
        let mut mode = shared.mode.lock().unwrap_or_else(PoisonError::into_inner);
        let closes = mode.1.unwrap_or(mode.0) == Mode::CloseInTheHandshake;
        if closes {
            mode.1 = None;
        }
        closes
    };
    let mut session = ServerConnection::new(settings.clone()).expect("the service's side of a session");
    let mut ended_well = !closes;
    if closes {
        let _ = socket.read(&mut [0u8; 4096]);
    }
    while ended_well && session.is_handshaking() {
        ended_well = session.complete_io(&mut socket).is_ok();
    }
    if !ended_well {
        without_a_session.push(std::mem::take(&mut socket.read));
        return;
    }
    drop(without_a_session);
    let mut stream = StreamOwned::new(session, socket);
    serve(&mut stream, routes, shared);
    stream.conn.send_close_notify();
    let _ = stream.conn.complete_io(&mut stream.sock);
    let _ = stream.sock.socket.shutdown(Shutdown::Both);
}

/// One connection: one request in, at most one answer out.
fn serve(stream: &mut (impl Read + Write), routes: &[Route], shared: &Shared) {
    let Some(seen) = read_request(stream) else { return };
    shared.seen.lock().unwrap_or_else(PoisonError::into_inner).push(seen.clone());
    let mode = {
        let mut mode = shared.mode.lock().unwrap_or_else(PoisonError::into_inner);
        // "Close in the handshake" for the next one alone waits for the next handshake: no request spends it.
        let next = mode.1.filter(|next| *next != Mode::CloseInTheHandshake);
        mode.1 = mode.1.filter(|_| next.is_none());
        next.unwrap_or(mode.0)
    };
    if mode == Mode::NeverAnswer {
        return until_the_client_gives_up(stream);
    }
    let answer = routes.iter().find(|r| r.takes(&seen)).map_or(Answer::new(404, ""), |r| (r.answer)(&seen));
    if mode == Mode::AnswerTooLate {
        until_the_client_gives_up(stream);
    }
    let head = if answer.as_written { String::new() } else { format!("HTTP/1.1 {} -\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", answer.status, answer.body.len()) };
    // A client that gave up took no byte of this; nothing to tell.
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&answer.body));
}

/// Waits, with no clock, until the client closes its side or the connection breaks.
fn until_the_client_gives_up(stream: &mut impl Read) {
    let mut rest = [0u8; 64];
    while matches!(stream.read(&mut rest), Ok(n) if n > 0) {}
}

/// Reads one request: the head up to the empty line, then as many bytes of body as `Content-Length` says. `None`: the
/// connection closed before a whole request came (the wake of [`Service::refuse_connections`] is one such).
fn read_request(stream: &mut impl Read) -> Option<Seen> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => bytes.extend_from_slice(&chunk[..n]),
            _ => return None,
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, path) = (first.next()?.to_string(), first.next()?.to_string());
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(n, v)| (n.trim().to_string(), v.trim().to_string())).collect();
    let mut seen = Seen { method, path, headers, body: bytes.split_off(head_end + 4) };
    let length: usize = seen.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    while seen.body.len() < length {
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => seen.body.extend_from_slice(&chunk[..n]),
            _ => return None,
        }
    }
    Some(seen)
}
