//! The doors of a named send through the base host's HTTP port (`src/outside/http/named.rs`) and
//! through `Beside`, each through `OutsidePort::start_named` and the job it answers with. Every far
//! side is on this machine's loopback: a far side in the clear that a test scripts byte by byte, or
//! the stand-in service over TLS, which shows a certificate of a throw-away authority made in
//! memory. The resolver is the fixed one a test hands in, every request and login is made up, and
//! no account is reached.

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, WireRequest};
use core_gate::host::named::{End, Event, Job};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::Endpoint;
use host_node::outside::{CERTIFICATE_REFUSED, HttpPort, Network, Reached, Resolver};
use proofs_host::{Authority, Service};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAIL: &str = "mail.example";
const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// The base every endpoint of these tests names, the suffix every request adds, and the two joined.
const BASE: &str = "/infer/v1";
const SUFFIX: &str = "/chat/completions";
const TARGET: &str = "/infer/v1/chat/completions";
/// The login the broker placed, made up.
const LOGIN: &str = "Bearer stand-in-access-0001";
/// The deadline of every send that is not about the deadline, and the test's own bound on a wait.
const LONG: Duration = Duration::from_secs(20);
const LARGEST: usize = 64 * 1024;

fn id(what: &str) -> Id {
    Id::of(Purpose::new("test.host.named_http"), &[what.as_bytes()])
}

/// The endpoint of one Owner entry, read as the contract reads it.
fn endpoint(url: &str) -> Endpoint {
    let entry = [("url", url), ("transport", "sse")];
    let entry = entry.map(|(key, text)| (key.to_string(), Value::Text(text.to_string())));
    Endpoint::parse(&Value::Map(entry.into())).expect("a named endpoint")
}

/// A request for `destination` at `path`, with its own headers `own` and `payload`, the made-up
/// login placed in `authorization`, as the Gate hands one to a port.
fn wire(destination: &str, path: &str, own: &[(&str, &str)], payload: &[u8]) -> Vec<u8> {
    let headers = own
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()));
    let request = WireRequest {
        act: id("the act"),
        number: 0,
        destination: destination.to_string(),
        method: "POST".to_string(),
        path: path.to_string(),
        query: Vec::new(),
        headers: headers.collect(),
        header: Some(("authorization".to_string(), LOGIN.as_bytes().to_vec())),
        payload: payload.to_vec(),
        is_look_up: false,
        within_ms: None,
    };
    postcard::to_allocvec(&request).expect("a wire request is plain data")
}

/// The named request to `endpoint`: its host, its base and the suffix, as a body builds it.
fn wire_to(endpoint: &Endpoint, own: &[(&str, &str)], payload: &[u8]) -> Vec<u8> {
    let path = endpoint.path(SUFFIX).expect("a path of the endpoint");
    wire(&endpoint.host, &path, own, payload)
}

/// A port whose network table is `table`, whose resolver gives MAIL this machine's loopback
/// address, and that trusts `roots` beside the roots built in.
fn port_with(
    table: BTreeMap<String, Reached>,
    roots: Vec<Vec<u8>>,
    deadline: Duration,
    largest_answer: usize,
) -> HttpPort {
    let resolver = Resolver::Fixed([(MAIL.to_string(), vec![HERE])].into());
    let more_trusted_roots = roots;
    let leads_to = table;
    HttpPort::new(Network {
        leads_to,
        deadline,
        largest_answer,
        more_trusted_roots,
        resolver,
    })
}

/// A port whose network table is empty.
fn port(roots: Vec<Vec<u8>>) -> HttpPort {
    port_with(BTreeMap::new(), roots, LONG, LARGEST)
}

/// The job of the named send of `wire` to `endpoint`, which `port` starts.
fn started(port: &dyn OutsidePort, endpoint: &Endpoint, wire: &[u8]) -> Box<dyn Job> {
    let job = port.start_named(endpoint, id("the send"), wire);
    job.expect("the port starts named sends")
}

/// What a job told, checked as it was drained: ONE head before any byte of the entity, the
/// entity's bytes in order, ONE end, and nothing after it.
#[derive(Default)]
struct Told {
    head: Option<(u16, Vec<(String, String)>)>,
    body: Vec<u8>,
    end: Option<End>,
}

impl Told {
    fn take(&mut self, events: Vec<Event>) {
        for event in events {
            assert!(self.end.is_none(), "nothing comes after the end: {event:?}");
            match event {
                Event::Head { status, headers } => {
                    assert!(self.head.is_none(), "one head");
                    self.head = Some((status, headers));
                }
                Event::Chunk(bytes) => {
                    assert!(
                        self.head.is_some(),
                        "the entity's bytes come after the head"
                    );
                    assert!(!bytes.is_empty(), "a chunk holds bytes");
                    self.body.extend_from_slice(&bytes);
                }
                Event::End(end) => self.end = Some(end),
            }
        }
    }

    /// Drains `job` without waiting, every millisecond, until `enough` holds.
    fn until(&mut self, job: &mut dyn Job, enough: impl Fn(&Told) -> bool) {
        let bound = Instant::now() + LONG;
        while !enough(self) {
            let (head, came, end) = (&self.head, self.body.len(), &self.end);
            assert!(
                Instant::now() < bound,
                "no more: {head:?}, {came} bytes, {end:?}"
            );
            self.take(job.drain());
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn status(&self) -> Option<u16> {
        self.head.as_ref().map(|(status, _)| *status)
    }

    /// The why of an end before any byte, with no head and no byte before it.
    fn why(&self) -> &str {
        assert!(
            self.head.is_none() && self.body.is_empty(),
            "nothing came before the end"
        );
        match &self.end {
            Some(End::BeforeBytes { why }) => why,
            other => panic!("the send ends before any byte, not {other:?}"),
        }
    }
}

/// Everything `job` tells up to its end; the drains after it give nothing.
fn drained(job: &mut dyn Job) -> Told {
    let mut told = Told::default();
    told.until(job, |told| told.end.is_some());
    assert!(job.drain().is_empty(), "the drains after the end are empty");
    told
}

fn contains(bytes: &[u8], part: &[u8]) -> bool {
    bytes.windows(part.len()).any(|window| window == part)
}

/// A far side on this machine's loopback, in the clear. It takes connections one at a time, reads
/// one request off each (its head, then its body by its length), keeps it, and hands the
/// connection to its script; the connection closes when the script returns.
struct FarSide {
    address: SocketAddr,
    heard: Arc<Mutex<Vec<String>>>,
}

impl FarSide {
    fn start(script: impl Fn(&mut TcpStream) + Send + 'static) -> FarSide {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
        let address = listener.local_addr().expect("its address");
        let heard = Arc::new(Mutex::new(Vec::new()));
        let kept = heard.clone();
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                let Ok(mut connection) = connection else {
                    continue;
                };
                connection
                    .set_nodelay(true)
                    .expect("a connection that sends at once");
                let request = request_of(&mut connection);
                kept.lock().unwrap().push(request);
                script(&mut connection);
            }
        });
        FarSide { address, heard }
    }

    /// A far side that answers every request with `answer`, as it is written, and closes.
    fn writing(answer: impl Into<Vec<u8>>) -> FarSide {
        let answer = answer.into();
        FarSide::start(move |connection| {
            let _ = connection.write_all(&answer);
        })
    }

    /// The endpoint in the clear that leads to this far side, with the base of these tests.
    fn endpoint(&self) -> Endpoint {
        endpoint(&format!("http://127.0.0.1:{}{BASE}", self.address.port()))
    }

    /// Every request read so far, one for each connection taken, in order.
    fn heard(&self) -> Vec<String> {
        self.heard.lock().unwrap().clone()
    }
}

/// One request read off `connection`: its head up to the empty line, then its body by its length.
fn request_of(connection: &mut TcpStream) -> String {
    let (mut bytes, mut byte) = (Vec::new(), [0u8]);
    while !bytes.ends_with(b"\r\n\r\n") && connection.read(&mut byte).is_ok_and(|n| n == 1) {
        bytes.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"));
    let mut body = vec![0; length.and_then(|n| n.trim().parse().ok()).unwrap_or(0)];
    let _ = connection.read_exact(&mut body);
    bytes.extend_from_slice(&body);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A listener on this machine's loopback that nobody may reach: it takes no connection itself.
struct Trap(TcpListener);

impl Trap {
    fn new() -> Trap {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
        listener
            .set_nonblocking(true)
            .expect("a listener that does not wait");
        Trap(listener)
    }

    fn port(&self) -> u16 {
        self.0.local_addr().expect("its address").port()
    }

    /// True when a connection reached it.
    fn reached(&self) -> bool {
        self.0.accept().is_ok()
    }
}

/// An answer in the transfer coding "chunked", its coded body `coded`.
fn chunked(coded: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{coded}")
}

/// The coded body of `parts` in the transfer coding "chunked": one chunk each, then the last chunk.
fn chunks_of(parts: &[&str]) -> String {
    let chunks: String = parts
        .iter()
        .map(|part| format!("{:x}\r\n{part}\r\n", part.len()))
        .collect();
    format!("{chunks}0\r\n\r\n")
}

/// The door "the certificate is checked before any byte of the request": a service whose
/// certificate is for another name, and one whose authority this host was not handed, are refused
/// inside the handshake. The job ends before any byte with the certificate's word, the service
/// reads no request, and what this host wrote to it holds neither the target nor the login.
#[test]
fn a_wrong_tls_name_or_a_missing_trust_root_ends_the_send_before_any_byte() {
    let authority = Authority::new();
    let another_name = authority.certificate_for("other.example");
    let cases = [
        (
            "another name",
            another_name,
            vec![authority.root()],
            "not for the destination's name",
        ),
        (
            "no trusted root",
            authority.certificate_for(MAIL),
            Vec::new(),
            "no authority this host",
        ),
    ];
    for (what, shows, roots, said) in cases {
        let service = Service::start_over_tls(Vec::new(), shows);
        let endpoint = endpoint(&format!(
            "https://{MAIL}:{}{BASE}",
            service.address().port()
        ));
        let wire = wire_to(&endpoint, &[], b"payload");
        let told = drained(&mut *started(&port(roots), &endpoint, &wire));
        let why = told.why();
        assert!(
            why.starts_with(CERTIFICATE_REFUSED) && why.contains(said),
            "{what}: {why}"
        );
        assert!(
            service.seen().is_empty(),
            "{what}: the service read no request"
        );
        let written = service.heard_without_a_session().concat();
        assert!(!written.is_empty(), "{what}: the handshake began");
        let request = contains(&written, TARGET.as_bytes()) || contains(&written, LOGIN.as_bytes());
        assert!(!request, "{what}: no byte of the request was written");
    }
}

/// The door "the largest answer is the most bytes of an answer that are read" (exact succeeds, one
/// byte over fails), for each framing: an answer of exactly the largest answer's bytes, head and
/// all, ends whole; the same answer one byte above the bound ends unknown.
#[test]
fn an_answer_of_exactly_the_largest_answer_is_whole_and_one_byte_more_is_unknown() {
    let body = "x".repeat(100);
    let sized = format!("Content-Length: {}\r\n\r\n{body}", body.len());
    let coded = format!("Transfer-Encoding: chunked\r\n\r\n{}", chunks_of(&[&body]));
    let to_the_close = format!("\r\n{body}");
    for (what, framing) in [
        ("a length", sized),
        ("chunked", coded),
        ("to the close", to_the_close),
    ] {
        let answer = format!("HTTP/1.1 200 OK\r\n{framing}");
        for (largest, end) in [
            (answer.len(), End::Answered),
            (answer.len() - 1, End::Unknown),
        ] {
            let far = FarSide::writing(answer.clone());
            let port = port_with(BTreeMap::new(), Vec::new(), LONG, largest);
            let wire = wire_to(&far.endpoint(), &[], b"");
            let told = drained(&mut *started(&port, &far.endpoint(), &wire));
            assert_eq!(
                told.end,
                Some(end),
                "{what}: {} bytes within {largest}",
                answer.len()
            );
        }
    }
}

#[cfg(target_os = "linux")]
mod connect_cancel_support {
    use super::{HERE, LONG};

    use std::ffi::{CStr, c_char};
    use std::fs;
    use std::io::Read;

    use std::path::Path;
    use std::sync::{Mutex, mpsc};
    use std::time::{Duration, Instant};

    pub(super) const GATED_HOST: &str = "gated.example";
    pub(super) const STALLED_HOST: &str = "stalled.example";
    const AF_INET: i32 = 2;
    const SOCK_STREAM: i32 = 1;
    const EAI_NONAME: i32 = -2;

    #[repr(C)]
    struct SockAddrIn {
        sin_family: u16,
        sin_port: u16,
        sin_addr: [u8; 4],
        sin_zero: [u8; 8],
    }

    #[repr(C)]
    pub(super) struct AddrInfo {
        ai_flags: i32,
        ai_family: i32,
        ai_socktype: i32,
        ai_protocol: i32,
        ai_addrlen: u32,
        ai_addr: *mut SockAddrIn,
        ai_canonname: *mut c_char,
        ai_next: *mut AddrInfo,
    }

    struct ResolverGate {
        entered: mpsc::Sender<String>,
        release: mpsc::Receiver<()>,
    }

    static GATED: Mutex<Option<ResolverGate>> = Mutex::new(None);
    static STALLED_TIDS: Mutex<Option<mpsc::Sender<String>>> = Mutex::new(None);

    #[allow(unsafe_code)] // shrinks an already-bound loopback listener's backlog to 1 in tests
    unsafe extern "C" {
        fn listen(fd: i32, backlog: i32) -> i32;
    }

    pub(super) fn arm_gated_resolver() -> (mpsc::Receiver<String>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        *GATED.lock().unwrap() = Some(ResolverGate {
            entered: entered_tx,
            release: release_rx,
        });
        (entered_rx, release_tx)
    }

    fn current_tid() -> String {
        let link = fs::read_link("/proc/thread-self").expect("proc thread-self symlink");
        link.file_name()
            .expect("thread id component")
            .to_string_lossy()
            .into_owned()
    }

    fn loopback_addrinfo(port: u16) -> *mut AddrInfo {
        let octets = match HERE {
            std::net::IpAddr::V4(v4) => v4.octets(),
            std::net::IpAddr::V6(_) => unreachable!("loopback v4"),
        };
        let addr = Box::into_raw(Box::new(SockAddrIn {
            sin_family: AF_INET as u16,
            sin_port: port.to_be(),
            sin_addr: octets,
            sin_zero: [0; 8],
        }));
        Box::into_raw(Box::new(AddrInfo {
            ai_flags: 0,
            ai_family: AF_INET,
            ai_socktype: SOCK_STREAM,
            ai_protocol: 0,
            ai_addrlen: size_of::<SockAddrIn>() as u32,
            ai_addr: addr,
            ai_canonname: std::ptr::null_mut(),
            ai_next: std::ptr::null_mut(),
        }))
    }

    /// Link-time resolver hook for `Resolver::OfThisMachine` in this integration test binary.
    #[allow(unsafe_code)] // C ABI interposition for deterministic resolver gating in tests
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn getaddrinfo(
        node: *const c_char,
        service: *const c_char,
        _hints: *const AddrInfo,
        res: *mut *mut AddrInfo,
    ) -> i32 {
        if node.is_null() || res.is_null() {
            return EAI_NONAME;
        }
        // SAFETY: `node` was checked non-null and is a C string handed by std's resolver.
        let name = unsafe { CStr::from_ptr(node) }.to_str().unwrap_or("");
        let port = if service.is_null() {
            0
        } else {
            // SAFETY: `service` was checked non-null and is a C string handed by std's resolver.
            unsafe { CStr::from_ptr(service) }
                .to_str()
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0)
        };
        if name == GATED_HOST {
            let gate = GATED.lock().unwrap().take();
            if let Some(gate) = gate {
                let _ = gate.entered.send(current_tid());
                let _ = gate.release.recv_timeout(LONG);
            }
            // SAFETY: `res` was checked non-null and receives a freshly allocated `AddrInfo`.
            unsafe { *res = loopback_addrinfo(port) };
            return 0;
        }
        if name == STALLED_HOST {
            if let Some(tx) = STALLED_TIDS.lock().unwrap().take() {
                let _ = tx.send(current_tid());
            }
            // SAFETY: `res` was checked non-null and receives a freshly allocated `AddrInfo`.
            unsafe { *res = loopback_addrinfo(port) };
            return 0;
        }
        EAI_NONAME
    }

    #[allow(unsafe_code)] // pairs with the test binary's `getaddrinfo` allocation above
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn freeaddrinfo(mut res: *mut AddrInfo) {
        while !res.is_null() {
            // SAFETY: `res` was allocated by `loopback_addrinfo` using `Box::into_raw`.
            let info = unsafe { Box::from_raw(res) };
            if !info.ai_addr.is_null() {
                // SAFETY: `ai_addr` was allocated by `loopback_addrinfo` using `Box::into_raw`.
                drop(unsafe { Box::from_raw(info.ai_addr) });
            }
            res = info.ai_next;
        }
    }

    pub(super) fn wait_until(what: &str, bound: Duration, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + bound;
        while !done() {
            assert!(Instant::now() < until, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(super) fn thread_alive(tid: &str) -> bool {
        Path::new("/proc/self/task").join(tid).exists()
    }
}

/// Dropping a job while name resolution is in flight opens zero TCP connections to the listener
/// once resolution completes and terminates the worker promptly.
#[cfg(target_os = "linux")]
#[test]
fn dropping_a_job_while_resolving_opens_no_connection_and_stops_at_once() {
    use connect_cancel_support::{GATED_HOST, arm_gated_resolver, thread_alive, wait_until};

    let trap = Trap::new();
    let endpoint = endpoint(&format!("https://{GATED_HOST}:{}{BASE}", trap.port()));
    let wire = wire_to(&endpoint, &[], b"{\"stream\":true}");
    let port = HttpPort::new(Network {
        leads_to: BTreeMap::new(),
        deadline: LONG,
        largest_answer: LARGEST,
        more_trusted_roots: Vec::new(),
        resolver: Resolver::OfThisMachine,
    });
    let (entered, release) = arm_gated_resolver();
    let job = started(&port, &endpoint, &wire);
    let worker_tid = entered
        .recv_timeout(Duration::from_secs(5))
        .expect("worker entered resolver");
    assert!(
        !trap.reached(),
        "no connection opened while resolution is gated"
    );

    let dropped_at = Instant::now();
    drop(job);
    release.send(()).expect("unblock resolver");

    wait_until(
        "worker thread exit after resolver drop",
        Duration::from_secs(1),
        || !thread_alive(&worker_tid),
    );
    assert!(
        dropped_at.elapsed() < Duration::from_secs(1),
        "worker exited promptly after drop: {:?}",
        dropped_at.elapsed()
    );
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        !trap.reached(),
        "zero TCP connections opened after dropping job during resolution"
    );
}
