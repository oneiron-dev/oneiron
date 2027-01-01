//! One HTTP/1.1 request per connection on a loopback port. The first matching route answers,
//! defaulting to 404. [Service::seen] includes requests whose routes never ran.
//!
//! Timeout modes wait for the client to close its end of the connection. TLS tests can choose
//! the certificate name, trust root and expiry, and inspect the bytes sent before a failed
//! handshake with [Service::heard_without_a_session].

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub method: String,
    /// Includes the query.
    pub path: String,
    /// Original names in send order.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Seen {
    /// The first value, ignoring case in header names.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    as_written: bool,
}

impl Answer {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Answer {
        Answer { status, body: body.into(), as_written: false }
    }

    /// Supply the whole response verbatim, including any malformed headers or truncated body.
    pub fn as_written(bytes: impl Into<Vec<u8>>) -> Answer {
        Answer { status: 0, body: bytes.into(), as_written: true }
    }

    fn write_to(self, stream: &mut impl Write) -> std::io::Result<()> {
        if !self.as_written {
            let head = format!(
                "HTTP/1.1 {} -\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                self.status, self.body.len()
            );
            stream.write_all(head.as_bytes())?;
        }
        stream.write_all(&self.body)
    }
}

/// Match the path without its query. A trailing `*` matches any suffix.
pub struct Route {
    method: String,
    path: String,
    answer: Box<dyn Fn(&Seen) -> Answer + Send>,
}

impl Route {
    pub fn new(method: &str, path: &str, answer: impl Fn(&Seen) -> Answer + Send + 'static) -> Route {
        Route { method: method.into(), path: path.into(), answer: Box::new(answer) }
    }

    fn takes(&self, seen: &Seen) -> bool {
        let path = seen.path.split_once('?').map_or(seen.path.as_str(), |(path, _)| path);
        self.method.eq_ignore_ascii_case(&seen.method) && match self.path.strip_suffix('*') {
            Some(prefix) => path.starts_with(prefix),
            None => path == self.path,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Answer,
    /// Record the request and hold the connection without running a route.
    NeverAnswer,
    /// Run the route but wait for the client to give up before writing.
    AnswerTooLate,
    /// Read the first TLS bytes and close before sending any reply or recording a request.
    CloseInTheHandshake,
}

/// A fresh in-memory certificate authority per test.
pub struct Authority {
    issuer: Issuer<'static, KeyPair>,
    root: Vec<u8>,
}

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
    pub fn new() -> Authority {
        let key = KeyPair::generate().expect("a new key");
        let mut ca = CertificateParams::new(Vec::<String>::new()).expect("an authority names no host");
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::DigitalSignature];
        ca.distinguished_name.push(DnType::CommonName, "the throw-away authority of one test");
        let root = ca.self_signed(&key).expect("the authority signs its own certificate").der().to_vec();
        Authority { issuer: Issuer::new(ca, key), root }
    }

    /// DER certificate for the client's trust store.
    pub fn root(&self) -> Vec<u8> {
        self.root.clone()
    }

    pub fn certificate_for(&self, name: &str) -> Certified {
        self.certified(name, false)
    }

    /// Valid during 2020 only.
    pub fn expired_certificate_for(&self, name: &str) -> Certified {
        self.certified(name, true)
    }

    fn certified(&self, name: &str, expired: bool) -> Certified {
        let key = KeyPair::generate().expect("a new key");
        let mut certificate = CertificateParams::new(vec![name.to_string()]).expect("a host's name");
        if expired {
            certificate.not_before = rcgen::date_time_ymd(2020, 1, 1);
            certificate.not_after = rcgen::date_time_ymd(2021, 1, 1);
        }
        let signed = certificate.signed_by(&key, &self.issuer).expect("the authority signs");
        Certified { certificate: signed.der().to_vec(), key: key.serialize_der() }
    }
}

struct State {
    seen: Vec<Seen>,
    mode: Mode,
    next: Option<Mode>,
    closed: bool,
    serving: Option<Arc<TcpStream>>,
}

struct Shared {
    state: Mutex<State>,
    // Readers must wait for a handshake in progress. Shutdown must never wait for it.
    failed: Mutex<Vec<Vec<u8>>>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, listener: TcpListener, routes: &[Route], tls: Option<Arc<ServerConfig>>) {
        for incoming in listener.incoming() {
            let socket = {
                let mut state = self.state();
                if state.closed { break }
                let Ok(stream) = incoming else { continue };
                let socket = Arc::new(stream);
                state.serving = Some(socket.clone());
                socket
            };
            match &tls {
                Some(settings) => self.serve_over_tls(&socket, settings, routes),
                None => self.serve(&mut &*socket, routes),
            }
            let _ = socket.shutdown(Shutdown::Both);
            self.state().serving = None;
        }
    }

    fn serve_over_tls(&self, socket: &TcpStream, settings: &Arc<ServerConfig>, routes: &[Route]) {
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        let mut handshake = Recorded { socket, read: Vec::new() };
        {
            let mut state = self.state();
            if state.next.unwrap_or(state.mode) == Mode::CloseInTheHandshake {
                state.next = None;
                drop(state);
                let _ = handshake.read(&mut [0; 4096]);
                failed.push(handshake.read);
                return;
            }
        }
        let mut session = ServerConnection::new(settings.clone()).expect("the service's side of a session");
        while session.is_handshaking() {
            if session.complete_io(&mut handshake).is_err() {
                failed.push(handshake.read);
                return;
            }
        }
        drop(failed);
        let mut stream = StreamOwned::new(session, socket);
        self.serve(&mut stream, routes);
        stream.conn.send_close_notify();
        let _ = stream.conn.complete_io(&mut stream.sock);
    }

    fn serve(&self, stream: &mut (impl Read + Write), routes: &[Route]) {
        let Some(seen) = read_request(stream) else { return };
        let mode = {
            let mut state = self.state();
            state.seen.push(seen.clone());
            // A session already open cannot spend an instruction for the next handshake.
            state.next.take_if(|m| *m != Mode::CloseInTheHandshake).unwrap_or(state.mode)
        };
        let answer = (mode != Mode::NeverAnswer).then(|| {
            routes.iter().find(|r| r.takes(&seen))
                .map_or_else(|| Answer::new(404, ""), |r| (r.answer)(&seen))
        });
        if matches!(mode, Mode::NeverAnswer | Mode::AnswerTooLate) {
            let _ = std::io::copy(stream, &mut std::io::sink());
        }
        if let Some(answer) = answer {
            // A client that already gave up may have closed its socket.
            let _ = answer.write_to(stream);
        }
    }
}

/// Dropping the service stops its thread and frees the port.
pub struct Service {
    address: SocketAddr,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    over_tls: bool,
}

impl Service {
    pub fn start(routes: Vec<Route>) -> Service {
        Service::start_on(Ipv4Addr::LOCALHOST, routes)
    }

    /// Two services can be distinguished by IP alone.
    pub fn start_on(loopback: Ipv4Addr, routes: Vec<Route>) -> Service {
        assert!(loopback.is_loopback());
        Service::listen(loopback, routes, None)
    }

    pub fn start_over_tls(routes: Vec<Route>, shows: Certified) -> Service {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(shows.key));
        let settings = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions().expect("the provider's protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(shows.certificate)], key)
            .expect("the certificate and its key");
        Service::listen(Ipv4Addr::LOCALHOST, routes, Some(Arc::new(settings)))
    }

    fn listen(loopback: Ipv4Addr, routes: Vec<Route>, tls: Option<Arc<ServerConfig>>) -> Service {
        let listener = TcpListener::bind((loopback, 0)).expect("a loopback port");
        let address = listener.local_addr().expect("the port the system picked");
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                seen: Vec::new(), mode: Mode::Answer, next: None, closed: false, serving: None,
            }),
            failed: Mutex::default(),
        });
        let worker = shared.clone();
        let over_tls = tls.is_some();
        let thread = std::thread::spawn(move || worker.run(listener, &routes, tls));
        Service { address, shared, thread: Some(thread), over_tls }
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Every request so far in arrival order.
    pub fn seen(&self) -> Vec<Seen> {
        self.shared.state().seen.clone()
    }

    /// Raw client bytes per failed TLS handshake, waiting for any handshake in progress.
    pub fn heard_without_a_session(&self) -> Vec<Vec<u8>> {
        self.shared.failed.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Replace both the default and any outstanding one-shot instruction.
    pub fn set(&self, mode: Mode) {
        let mut state = self.shared.state();
        state.mode = self.known(mode);
        state.next = None;
    }

    /// Apply once to the next request (or next handshake for [Mode::CloseInTheHandshake]).
    pub fn set_for_next(&self, mode: Mode) {
        self.shared.state().next = Some(self.known(mode));
    }

    fn known(&self, mode: Mode) -> Mode {
        assert!(self.over_tls || mode != Mode::CloseInTheHandshake,
                "a service in the clear has no handshake: start it over TLS");
        mode
    }

    /// Cut off the active client immediately. Wait for any running route and close queued
    /// clients before returning. The OS can reuse the port as soon as the listener drops,
    /// so send refusal tests to [an_address_that_refuses].
    pub fn refuse_connections(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        let mut state = self.shared.state();
        state.closed = true;
        if let Some(stream) = state.serving.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        drop(state);
        // Wake accept even if no client is waiting.
        drop(TcpStream::connect(self.address));
        thread.join().expect("the service's thread ends");
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.refuse_connections();
    }
}

/// Port 1 falls outside the ephemeral range. Tests assume it is unused.
pub fn an_address_that_refuses() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, 1))
}

struct Recorded<'a> {
    socket: &'a TcpStream,
    read: Vec<u8>,
}

impl Read for Recorded<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let n = self.socket.read(buffer)?;
        self.read.extend_from_slice(&buffer[..n]);
        Ok(n)
    }
}

impl Write for Recorded<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.socket.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.socket.flush()
    }
}

fn read_request(stream: &mut impl Read) -> Option<Seen> {
    let mut chunk = [0; 4096];
    let mut receive = |bytes: &mut Vec<u8>| {
        let n = stream.read(&mut chunk).ok()?;
        bytes.extend_from_slice(&chunk[..n]);
        (n != 0).then_some(())
    };
    let mut bytes = Vec::new();
    let end = loop {
        let start = bytes.len().saturating_sub(3);
        receive(&mut bytes)?;
        if let Some(at) = bytes[start..].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + at;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..end]);
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.into();
    let path = first.next()?.into();
    let headers = lines.filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().into(), v.trim().into())).collect();
    let mut seen = Seen { method, path, headers, body: bytes.split_off(end + 4) };
    let length: usize = seen.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    while seen.body.len() < length {
        receive(&mut seen.body)?;
    }
    Some(seen)
}
