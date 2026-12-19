//! The doors of a named send through the base host's HTTP port (`src/outside/http/named.rs`) and
//! through `Beside`, each through `OutsidePort::start_named` and the job it answers with. Every far
//! side is on this machine's loopback: a far side in the clear that a test scripts byte by byte, or
//! the stand-in service over TLS, which shows a certificate of a throw-away authority made in
//! memory. The resolver is the fixed one a test hands in, every request and login is made up, and
//! no account is reached.

use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{Beside as Stands, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::named::{End, Event, Job};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::Endpoint;
use host_node::outside::{
    ACT_HEADER, Address, Beside, CERTIFICATE_REFUSED, HttpPort, NAME_NOT_RESOLVED, NO_TLS_SESSION,
    Network, Reached, Resolver,
};
use proofs_host::{Answer, Authority, Route, Service};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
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

/// Reads `connection` until the other side closes it or it breaks, then says when.
fn until_closed(connection: &mut TcpStream) -> Instant {
    let mut rest = [0u8; 256];
    while connection.read(&mut rest).is_ok_and(|n| n > 0) {}
    Instant::now()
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

/// The door "a named send leaves for its endpoint, once, as the contract wrote it": a POST over TLS
/// to an explicit port and a nested base, the name resolved by the fixed resolver, the certificate
/// checked against the endpoint's portless name with the throw-away authority trusted. The service
/// hears ONE request: the base and the suffix as its target, `Host` with the explicit port, the
/// act's id, the request's own headers in their order, the placed login last, and the payload. Its
/// chunked event stream comes back as one head, the events decoded, and the end.
#[test]
fn a_tls_post_to_an_explicit_port_and_a_nested_base_leaves_once_and_streams_back() {
    let authority = Authority::new();
    let stream = chunks_of(&["data: first\n\n", "data: second\n\n"]);
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked";
    let answer = format!("{head}\r\n\r\n{stream}");
    let route = Route::new("POST", TARGET, move |_| Answer::as_written(answer.clone()));
    let service = Service::start_over_tls(vec![route], authority.certificate_for(MAIL));
    let at = service.address().port();
    let endpoint = endpoint(&format!("https://{MAIL}:{at}{BASE}"));
    let own = [("content-type", "application/json"), ("x-made-up", "one")];
    let wire = wire_to(&endpoint, &own, b"{\"stream\":true}");
    let told = drained(&mut *started(
        &port(vec![authority.root()]),
        &endpoint,
        &wire,
    ));
    let event_stream = vec![("Content-Type".to_string(), "text/event-stream".to_string())];
    assert_eq!(told.head, Some((200, event_stream)));
    assert_eq!(told.body, b"data: first\n\ndata: second\n\n");
    assert_eq!(told.end, Some(End::Answered));
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "heard once");
    assert_eq!(
        (seen[0].method.as_str(), seen[0].path.as_str()),
        ("POST", TARGET)
    );
    let names: Vec<&str> = seen[0]
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let written = ["Host", "Content-Length", "Connection", ACT_HEADER];
    assert_eq!(
        names,
        [
            &written[..],
            &["content-type", "x-made-up", "authorization"]
        ]
        .concat()
    );
    let host = format!("{MAIL}:{at}");
    assert_eq!(
        seen[0].header("host"),
        Some(host.as_str()),
        "the explicit port"
    );
    assert_eq!(
        seen[0].header(ACT_HEADER),
        Some(id("the send").to_hex().as_str())
    );
    assert_eq!(seen[0].header("authorization"), Some(LOGIN));
    assert_eq!(seen[0].body, b"{\"stream\":true}");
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

/// The door "a handshake held open blocks nobody": a far side takes the connection and never
/// answers the TLS handshake. The start answers at once, and the job tells nothing while the
/// handshake is held; meanwhile the caller starts a second named send, which is answered whole.
/// When the far side closes in the handshake, the job ends before any byte with the word of a
/// session not made, and what the far side read holds neither the target nor the login.
#[test]
fn a_handshake_held_open_blocks_neither_the_start_nor_the_caller() {
    let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
    let at = held.local_addr().expect("its address").port();
    let (let_go, holding) = mpsc::channel::<()>();
    let (read_back, read) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut connection, _) = held.accept().expect("the send connects");
        let wait = Some(Duration::from_millis(20));
        connection.set_read_timeout(wait).expect("a read that ends");
        let (mut heard, mut rest, bound) = (Vec::new(), [0u8; 4096], Instant::now() + LONG);
        // It reads what the host writes, its side of the handshake, and answers nothing.
        while holding.try_recv().is_err() && Instant::now() < bound {
            if let Ok(n) = connection.read(&mut rest) {
                heard.extend_from_slice(&rest[..n]);
            }
        }
        read_back.send(heard).expect("the test waits for it");
    });
    let endpoint = endpoint(&format!("https://{MAIL}:{at}{BASE}"));
    let port = port(Vec::new());
    let asked = Instant::now();
    let mut job = started(&port, &endpoint, &wire_to(&endpoint, &[], b"payload"));
    assert!(
        asked.elapsed() < Duration::from_secs(5),
        "the start answers at once"
    );
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        job.drain().is_empty(),
        "nothing while the handshake is held"
    );
    let far = FarSide::writing("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    let other = drained(&mut *started(
        &port,
        &far.endpoint(),
        &wire_to(&far.endpoint(), &[], b""),
    ));
    assert_eq!(
        (other.body, other.end),
        (b"ok".to_vec(), Some(End::Answered))
    );
    assert!(
        job.drain().is_empty(),
        "still nothing: the handshake is still held"
    );
    let_go.send(()).expect("the far side waits for it");
    let told = drained(&mut *job);
    assert!(told.why().starts_with(NO_TLS_SESSION), "{}", told.why());
    let heard = read.recv_timeout(LONG).expect("what the far side read");
    assert!(
        !heard.is_empty(),
        "the host wrote its side of the handshake"
    );
    let request = contains(&heard, TARGET.as_bytes()) || contains(&heard, LOGIN.as_bytes());
    assert!(!request, "no byte of the request was written");
}

/// The door "a chunked stream is handed on as it comes, decoded": a far side writes an event
/// stream in chunks: each size line split across two writes, one with an extension, the line end
/// behind each chunk's data split too; a character of three bytes split between two chunks, so
/// that one event goes across two chunks; two events in one chunk. Its last write waits until the
/// caller drained every event before it: the caller drains them before that write is made, then
/// the last event, the last chunk with a trailer, and the end. What is handed on is the events'
/// bytes exactly: no size line, extension, line end or trailer.
#[test]
fn a_chunked_event_stream_is_handed_on_decoded_as_it_comes() {
    let before = "data: {\"text\":\"caf\u{e9} \u{2615}\"}\n\ndata: second\n\ndata: third\n\n";
    let last = "data: [DONE]\n\n";
    // The first chunk ends inside the three bytes of the cup; the second holds the rest of them,
    // the end of the first event and two events more.
    let cut = before.find('\u{2615}').expect("the cup") + 1;
    let (one, two) = before.as_bytes().split_at(cut);
    let (one, two) = (one.to_vec(), two.to_vec());
    let (let_go, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let far = FarSide::start(move |connection| {
        let mut write = |bytes: &[u8]| {
            let _ = connection.write_all(bytes);
            std::thread::sleep(Duration::from_millis(10));
        };
        write(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n");
        write(b"Transfer-Encoding: chunked\r\n\r\n");
        for (chunk, extension) in [(one.as_slice(), ""), (two.as_slice(), ";made-up=1")] {
            let size_line = format!("{:x}{extension}\r\n", chunk.len());
            let (size, rest) = size_line.as_bytes().split_at(1);
            for part in [size, rest, chunk, b"\r".as_slice(), b"\n".as_slice()] {
                write(part);
            }
        }
        let _ = held.lock().unwrap().recv_timeout(LONG);
        write(format!("{:x}\r\n{last}\r\n0\r\nX-Made-Up: one\r\n\r\n", last.len()).as_bytes());
    });
    let wire = wire_to(&far.endpoint(), &[], b"{\"stream\":true}");
    let mut job = started(&port(Vec::new()), &far.endpoint(), &wire);
    let mut told = Told::default();
    told.until(&mut *job, |told| told.body.len() >= before.len());
    assert_eq!(
        told.body,
        before.as_bytes(),
        "every event before the last write, decoded"
    );
    assert!(told.end.is_none(), "no end before the last write");
    let_go.send(()).expect("the far side waits for it");
    told.until(&mut *job, |told| told.end.is_some());
    assert!(job.drain().is_empty(), "nothing after the end");
    let event_stream = vec![("Content-Type".to_string(), "text/event-stream".to_string())];
    assert_eq!(
        (told.head, told.end),
        (Some((200, event_stream)), Some(End::Answered))
    );
    assert_eq!(String::from_utf8(told.body), Ok(format!("{before}{last}")));
    assert_eq!(far.heard().len(), 1, "one request");
}

/// The door "an answer is whole only as its framing says". Whole: an answer after two interim
/// answers (the one head handed on is the final one), one that ends where the far side closes, a
/// chunked one with a trailer, and one with no body by HTTP's rules. Unknown, never whole, with
/// what came before the fault: lengths that are ambiguous or conflict (two that differ, a length
/// beside the coding), a body shorter than its length, a coding this port does not read, a chunked
/// body that is malformed (a size that is no number, a chunk longer than its size line, a trailer
/// that is no field) or cut short anywhere, an interim answer alone, no answer, no HTTP.
#[test]
fn an_answer_ends_whole_only_as_its_framing_says_and_unknown_when_ambiguous_short_or_malformed() {
    let interim =
        "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </made-up>\r\n\r\n";
    let whole = [
        (
            "after two interim answers",
            format!("{interim}HTTP/1.1 201 Created\r\nContent-Length: 6\r\n\r\nqueued"),
            201,
            "queued",
        ),
        (
            "to the close",
            "HTTP/1.1 200 OK\r\n\r\nall of it, to the close".to_string(),
            200,
            "all of it, to the close",
        ),
        (
            "chunked, with a trailer",
            chunked("3\r\nque\r\n3;made-up=1\r\nued\r\n0\r\nX-Made-Up: one\r\n\r\n"),
            200,
            "queued",
        ),
        (
            "no body by HTTP's rules",
            "HTTP/1.1 204 No Content\r\nContent-Length: 10\r\n\r\n".to_string(),
            204,
            "",
        ),
    ];
    for (what, written, status, body) in whole {
        let far = FarSide::writing(written);
        let told = drained(&mut *started(
            &port(Vec::new()),
            &far.endpoint(),
            &wire_to(&far.endpoint(), &[], b""),
        ));
        let expected = (Some(status), body.as_bytes(), Some(End::Answered));
        assert_eq!(
            (told.status(), told.body.as_slice(), told.end),
            expected,
            "{what}"
        );
    }
    let ok = "HTTP/1.1 200 OK\r\n";
    let whole_coded = "6\r\nqueued\r\n0\r\n\r\n";
    let unknown = [
        (
            "two lengths that differ",
            format!("{ok}Content-Length: 6\r\nContent-Length: 7\r\n\r\nqueued!"),
            None,
            "",
        ),
        (
            "a length beside the coding",
            format!("{ok}Content-Length: 6\r\nTransfer-Encoding: chunked\r\n\r\n{whole_coded}"),
            None,
            "",
        ),
        (
            "a body shorter than its length",
            format!("{ok}Content-Length: 10\r\n\r\nqueued"),
            Some(200),
            "queued",
        ),
        (
            "a transfer coding not read",
            format!("{ok}Transfer-Encoding: gzip\r\n\r\nqueued"),
            None,
            "",
        ),
        (
            "a content coding",
            format!("{ok}Content-Encoding: gzip\r\nContent-Length: 6\r\n\r\nqueued"),
            None,
            "",
        ),
        (
            "a size that is no hex number",
            chunked("six\r\nqueued\r\n0\r\n\r\n"),
            Some(200),
            "",
        ),
        (
            "a chunk longer than its size line",
            chunked("3\r\nqueued\r\n0\r\n\r\n"),
            Some(200),
            "que",
        ),
        (
            "a trailer that is no field",
            chunked("6\r\nqueued\r\n0\r\nnot-a-field\r\n\r\n"),
            Some(200),
            "queued",
        ),
        ("cut inside a chunk", chunked("6\r\nque"), Some(200), "que"),
        (
            "cut before the last chunk",
            chunked("6\r\nqueued\r\n"),
            Some(200),
            "queued",
        ),
        (
            "cut inside the trailers",
            chunked("6\r\nqueued\r\n0\r\nX-Made-Up: one\r\n"),
            Some(200),
            "queued",
        ),
        (
            "an interim answer alone",
            "HTTP/1.1 100 Continue\r\n\r\n".to_string(),
            None,
            "",
        ),
        ("no answer", String::new(), None, ""),
        ("no HTTP", "ICY 200 OK\r\n\r\nqueued".to_string(), None, ""),
    ];
    for (what, written, status, came) in unknown {
        let far = FarSide::writing(written);
        let told = drained(&mut *started(
            &port(Vec::new()),
            &far.endpoint(),
            &wire_to(&far.endpoint(), &[], b""),
        ));
        let expected = (status, came.as_bytes(), Some(End::Unknown));
        assert_eq!(
            (told.status(), told.body.as_slice(), told.end),
            expected,
            "{what}"
        );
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

/// The door "a named send goes to its endpoint and to no alias of another reach": each of these is
/// refused before anything leaves, and nobody is connected to:
/// - an endpoint in the clear that names a NAME (the resolver gives it this machine's loopback);
/// - a request built for an endpoint over TLS, handed with an endpoint in the clear;
/// - an endpoint whose host is not its name at its port (TLS would check one, the request go to
///   the other);
/// - a request whose path is not the endpoint's base and a plain suffix.
#[test]
fn an_endpoint_or_a_request_that_aliases_another_reach_is_refused_before_anything_leaves() {
    let trap = Trap::new();
    let clear = endpoint(&format!("http://127.0.0.1:{}{BASE}", trap.port()));
    let over_tls = endpoint(&format!("https://{MAIL}:{}{BASE}", trap.port()));
    let named_in_the_clear = Endpoint {
        tls: false,
        ..over_tls.clone()
    };
    let another_host = Endpoint {
        host: clear.host.clone(),
        ..over_tls.clone()
    };
    let cases = [
        (
            "a name in the clear",
            &named_in_the_clear,
            wire_to(&named_in_the_clear, &[], b""),
            "in the clear",
        ),
        (
            "a request for the TLS endpoint",
            &clear,
            wire_to(&over_tls, &[], b""),
            "another host",
        ),
        (
            "a host that is not the endpoint's",
            &another_host,
            wire_to(&another_host, &[], b""),
            "its server name",
        ),
        (
            "a path outside the base",
            &clear,
            wire(&clear.host, "/elsewhere/chat", &[], b""),
            "base",
        ),
    ];
    for (what, endpoint, wire, said) in cases {
        let told = drained(&mut *started(&port(Vec::new()), endpoint, &wire));
        assert!(told.why().contains(said), "{what}: {}", told.why());
        assert!(!trap.reached(), "{what}: nobody was connected to");
    }
}

/// The door "a redirect is an answer like any other, never followed": a far side answers with a
/// redirect to another listener, for each status of a redirect. The job hands on the redirect's
/// head with its `Location` and ends whole; the far side heard one request, and the listener the
/// redirect names was never reached.
#[test]
fn a_redirect_to_another_listener_is_handed_on_and_never_followed() {
    let trap = Trap::new();
    let location = format!("http://127.0.0.1:{}{TARGET}", trap.port());
    for status in [301, 302, 303, 307, 308] {
        let moved = format!("HTTP/1.1 {status} Moved\r\nLocation: {location}\r\nContent-Length: 0");
        let far = FarSide::writing(format!("{moved}\r\n\r\n"));
        let told = drained(&mut *started(
            &port(Vec::new()),
            &far.endpoint(),
            &wire_to(&far.endpoint(), &[], b""),
        ));
        let named = vec![("Location".to_string(), location.clone())];
        assert_eq!(
            (told.head, told.body.len(), told.end),
            (Some((status, named)), 0, Some(End::Answered))
        );
        assert_eq!(far.heard().len(), 1, "{status}: one request");
        assert!(!trap.reached(), "{status}: the redirect was not followed");
    }
}

/// The door "the host's own headers are the host's": a request whose own headers name, in any
/// letter case, one this port writes (`Host`, `Content-Length`, `Connection`, `Transfer-Encoding`,
/// the act's id) or the one its login is placed in, is refused before anything leaves; the why
/// names the header, and nobody is connected to.
#[test]
fn a_request_whose_own_headers_name_one_the_host_writes_is_refused_before_anything_leaves() {
    let trap = Trap::new();
    let endpoint = endpoint(&format!("http://127.0.0.1:{}{BASE}", trap.port()));
    for name in [
        "HOST",
        "Content-length",
        "connection",
        "Transfer-Encoding",
        "idempotency-KEY",
        "Authorization",
    ] {
        let wire = wire_to(&endpoint, &[("x-made-up", "one"), (name, "two")], b"");
        let told = drained(&mut *started(&port(Vec::new()), &endpoint, &wire));
        assert!(
            told.why().contains(&format!("{name:?}")),
            "{name}: {}",
            told.why()
        );
    }
    assert!(!trap.reached(), "nobody was connected to");
}

/// The door "a named send neither reads nor writes the network table, and never falls back to
/// it". The table leads MAIL, in the clear, to a service of its own; the endpoint names MAIL over
/// TLS at another service's port. The named send is answered by the endpoint's service, and the
/// table's hears nothing. Then the table is as it was: an ordinary send for MAIL goes where the
/// table says, and one for the endpoint's host is refused, the table having no row for it. A port
/// whose resolver does not know MAIL ends the named send before any byte with the resolver's word,
/// though its table has a row for MAIL: nobody else heard a request.
#[test]
fn a_named_send_neither_reads_nor_writes_the_network_table_nor_falls_back_to_it() {
    let authority = Authority::new();
    let answered = Route::new("POST", TARGET, |_| Answer::new(200, "the endpoint's"));
    let named = Service::start_over_tls(vec![answered], authority.certificate_for(MAIL));
    let table_service = Service::start(vec![Route::new("POST", "/send", |_| {
        Answer::new(200, "the table's")
    })]);
    let address = Address::Fixed(table_service.address());
    let row = Reached {
        address,
        look_up: None,
        over_tls: false,
        leaves_in_the_clear_beyond_this_machine: false,
    };
    let table: BTreeMap<String, Reached> = [(MAIL.to_string(), row)].into();
    let endpoint = endpoint(&format!("https://{MAIL}:{}{BASE}", named.address().port()));
    let port = port_with(table.clone(), vec![authority.root()], LONG, LARGEST);
    let told = drained(&mut *started(
        &port,
        &endpoint,
        &wire_to(&endpoint, &[], b""),
    ));
    assert_eq!(
        (told.body, told.end),
        (b"the endpoint's".to_vec(), Some(End::Answered))
    );
    assert!(
        table_service.seen().is_empty(),
        "the table's service heard nothing"
    );
    let ordinary = port.send(id("an ordinary act"), &wire(MAIL, "/send", &[], b""));
    assert!(
        matches!(ordinary, SendOutcome::Sent { .. }),
        "the table's row stands: {ordinary:?}"
    );
    assert_eq!(table_service.seen().len(), 1, "where the table says");
    let SendOutcome::Failed { why } =
        port.send(id("another act"), &wire(&endpoint.host, "/send", &[], b""))
    else {
        panic!("an ordinary send for the endpoint's host finds no row");
    };
    assert!(why.contains("no address for the destination"), "{why}");
    let unresolved = Resolver::Fixed(BTreeMap::new());
    let network = Network {
        leads_to: table,
        deadline: LONG,
        largest_answer: LARGEST,
        more_trusted_roots: vec![authority.root()],
        resolver: unresolved,
    };
    let told = drained(&mut *started(
        &HttpPort::new(network),
        &endpoint,
        &wire_to(&endpoint, &[], b""),
    ));
    assert!(told.why().starts_with(NAME_NOT_RESOLVED), "{}", told.why());
    assert_eq!(
        (named.seen().len(), table_service.seen().len()),
        (1, 1),
        "nobody else heard a request"
    );
}

/// The door "dropping the job stops the send at once and sends nothing again". A far side writes
/// the head and a first event, then waits for more of the connection: the caller drains the event
/// and drops the job, and the far side sees the connection end at once, long before the deadline;
/// it took one connection and heard one request, and no second one comes. A job dropped while a
/// far side holds its handshake open lets its connection go the same way.
#[test]
fn dropping_a_live_job_lets_its_connection_go_at_once_and_sends_nothing_again() {
    let (closed_at, closes) = mpsc::channel();
    let closed_at = Mutex::new(closed_at);
    let far = FarSide::start(move |connection| {
        let head =
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked";
        let first = "data: first\n\n";
        let _ = write!(connection, "{head}\r\n\r\n{:x}\r\n{first}\r\n", first.len());
        let _ = closed_at.lock().unwrap().send(until_closed(connection));
    });
    let mut job = started(
        &port(Vec::new()),
        &far.endpoint(),
        &wire_to(&far.endpoint(), &[], b""),
    );
    let mut told = Told::default();
    told.until(&mut *job, |told| !told.body.is_empty());
    assert_eq!(told.body, b"data: first\n\n");
    let dropped_at = Instant::now();
    drop(job);
    let closed = closes
        .recv_timeout(LONG)
        .expect("the far side sees the connection end");
    let after = closed.duration_since(dropped_at);
    assert!(
        after < Duration::from_secs(5),
        "{after:?} after the drop, with a deadline of {LONG:?}"
    );
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        far.heard().len(),
        1,
        "one connection, one request: nothing was sent again"
    );

    let held = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
    let endpoint = endpoint(&format!(
        "https://{MAIL}:{}{BASE}",
        held.local_addr().expect("its address").port()
    ));
    let job = started(&port(Vec::new()), &endpoint, &wire_to(&endpoint, &[], b""));
    let (mut connection, _) = held.accept().expect("the send connects");
    let dropped_at = Instant::now();
    drop(job);
    let after = until_closed(&mut connection).duration_since(dropped_at);
    assert!(
        after < Duration::from_secs(5),
        "{after:?} after the drop, in the handshake"
    );
}

/// The door "failed means no byte left, unknown starts at the first write", for a named send: a
/// refused connection ends before any byte; a far side that took the request, wrote part of an
/// answer and stalled ends unknown when the deadline ran out, after the head and the bytes that
/// came; so does one that took the request and wrote nothing. The time an awaited send has left
/// (MW-1, `within_ms`) stands in place of the port's own deadline, a far longer one.
#[test]
fn a_partial_reply_stalled_past_the_deadline_is_unknown_and_a_refused_connection_is_failed() {
    let deadline = Duration::from_millis(300);
    let refused = endpoint(&format!("http://127.0.0.1:1{BASE}"));
    let port = port_with(BTreeMap::new(), Vec::new(), deadline, LARGEST);
    let told = drained(&mut *started(&port, &refused, &wire_to(&refused, &[], b"")));
    assert!(told.why().contains("no connection"), "{}", told.why());
    let part = "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nthe first";
    let awaited = port_with(BTreeMap::new(), Vec::new(), LONG, LARGEST);
    let cases = [
        (
            "part of an answer",
            &port,
            None,
            part,
            Some(200),
            "the first",
        ),
        ("nothing", &port, None, "", None, ""),
        (
            "part of an awaited answer",
            &awaited,
            Some(300),
            part,
            Some(200),
            "the first",
        ),
    ];
    for (what, port, within_ms, written, status, came) in cases {
        let far = FarSide::start(move |connection| {
            let _ = connection.write_all(written.as_bytes());
            until_closed(connection);
        });
        let mut request: WireRequest =
            postcard::from_bytes(&wire_to(&far.endpoint(), &[], b"")).expect("a wire request");
        request.within_ms = within_ms;
        let wire = postcard::to_allocvec(&request).expect("a wire request is plain data");
        let asked = Instant::now();
        let told = drained(&mut *started(port, &far.endpoint(), &wire));
        let expected = (status, came.as_bytes(), Some(End::Unknown));
        assert_eq!(
            (told.status(), told.body.as_slice(), told.end),
            expected,
            "{what}"
        );
        let took = asked.elapsed();
        assert!(
            took >= deadline,
            "{what}: at the deadline, not before ({took:?})"
        );
        assert!(
            took < LONG / 2,
            "{what}: at the deadline, not later ({took:?})"
        );
        assert_eq!(far.heard().len(), 1, "{what}: one request");
    }
}

/// The door "Beside hands a named send to its port, whether a loop serves or not": before and
/// after the loop serves, the start answers at once while the far side holds its answer, the job
/// then streams the answer whole, the far side heard one request, nothing of the named send is
/// kept among the sends beside the loop, and an ordinary send still reaches only what the network
/// table says (here nothing).
#[test]
fn beside_hands_a_named_send_to_its_port_whether_a_loop_serves_or_not() {
    for serving in [false, true] {
        let (let_go, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let far = FarSide::start(move |connection| {
            let _ = held.lock().unwrap().recv_timeout(LONG);
            let _ = connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nqueued");
        });
        let beside = Beside::new(
            Arc::new(port(Vec::new())),
            Arc::new(AtomicBool::new(serving)),
        );
        let asked = Instant::now();
        let mut job = started(
            &beside,
            &far.endpoint(),
            &wire_to(&far.endpoint(), &[], b""),
        );
        assert!(
            asked.elapsed() < Duration::from_secs(5),
            "serving {serving}: at once"
        );
        assert!(
            job.drain().is_empty(),
            "serving {serving}: the answer is held"
        );
        assert_eq!(
            beside.beside(id("the send")),
            Stands::No,
            "serving {serving}"
        );
        let_go.send(()).expect("the far side waits for it");
        let told = drained(&mut *job);
        let expected = (Some(200), b"queued".as_slice(), Some(End::Answered));
        assert_eq!(
            (told.status(), told.body.as_slice(), told.end),
            expected,
            "serving {serving}"
        );
        assert_eq!(far.heard().len(), 1, "serving {serving}: one request");
        let ordinary = beside.send(id("an ordinary act"), &wire(MAIL, "/send", &[], b""));
        assert!(
            matches!(ordinary, SendOutcome::Failed { .. }),
            "serving {serving}: {ordinary:?}"
        );
    }
}

/// The door "no queue without a bound": a far side writes an answer of 8 MiB as fast as the
/// connection takes it, and the caller drains nothing for a while. The job then holds a bounded
/// part of the answer, though the far side wrote more; as the caller drains, the worker reads on,
/// until the answer is whole and in order.
#[test]
fn a_job_holds_a_bounded_part_of_an_answer_its_caller_has_not_drained() {
    const SIZE: usize = 8 * 1024 * 1024;
    const PIECE: usize = 16 * 1024;
    let byte = |n: usize| (n % 251) as u8;
    let written = Arc::new(AtomicUsize::new(0));
    let theirs = written.clone();
    let far = FarSide::start(move |connection| {
        let _ = write!(
            connection,
            "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\n\r\n"
        );
        let piece: Vec<u8> = (0..PIECE).map(byte).collect();
        for _ in 0..SIZE / PIECE {
            if connection.write_all(&piece).is_err() {
                return;
            }
            theirs.fetch_add(PIECE, Ordering::SeqCst);
        }
    });
    let port = port_with(BTreeMap::new(), Vec::new(), LONG, 2 * SIZE);
    let mut job = started(&port, &far.endpoint(), &wire_to(&far.endpoint(), &[], b""));
    std::thread::sleep(Duration::from_millis(500));
    let mut told = Told::default();
    told.take(job.drain());
    let (held, far_wrote) = (told.body.len(), written.load(Ordering::SeqCst));
    assert!(
        held <= 1024 * 1024,
        "the job held {held} bytes its caller had not drained"
    );
    assert!(
        far_wrote > held + PIECE,
        "the far side wrote {far_wrote} bytes, the job took {held}"
    );
    told.until(&mut *job, |told| told.end.is_some());
    assert_eq!((told.body.len(), told.end), (SIZE, Some(End::Answered)));
    assert!(
        told.body
            .chunks(PIECE)
            .all(|piece| piece.iter().enumerate().all(|(n, b)| *b == byte(n)))
    );
}

#[cfg(target_os = "linux")]
mod connect_cancel_support {
    use super::{HERE, LONG};
    use std::collections::BTreeSet;
    use std::ffi::{CStr, c_char};
    use std::fs;
    use std::io::Read;
    use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::os::fd::AsRawFd;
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

    pub(super) fn arm_stalled_resolver() -> mpsc::Receiver<String> {
        let (tx, rx) = mpsc::channel();
        *STALLED_TIDS.lock().unwrap() = Some(tx);
        rx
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

    /// A loopback listener whose accept queue is filled so the next TCP connect stalls in SYN_SENT.
    pub(super) struct StalledListener {
        listener: TcpListener,
        address: SocketAddr,
        fillers: Vec<TcpStream>,
    }

    impl StalledListener {
        #[allow(unsafe_code)] // calls `listen(fd, 1)` on an owned TcpListener fd
        pub(super) fn new() -> StalledListener {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port");
            // SAFETY: `listener` owns a valid bound listening socket fd.
            let rc = unsafe { listen(listener.as_raw_fd(), 1) };
            assert_eq!(rc, 0, "shrink listen backlog to 1");
            let address = listener.local_addr().expect("its address");
            let mut fillers = Vec::new();
            let mut stalled = false;
            for _ in 0..16 {
                match TcpStream::connect_timeout(&address, Duration::from_millis(80)) {
                    Ok(stream) => fillers.push(stream),
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                        stalled = true;
                        break;
                    }
                    Err(e) => panic!("unexpected filler connect error: {e}"),
                }
            }
            assert!(stalled, "accept queue filled so new connects stall");
            StalledListener {
                listener,
                address,
                fillers,
            }
        }

        pub(super) fn port(&self) -> u16 {
            self.address.port()
        }

        /// Drains the queued filler connections and proves no cancelled request connected or sent
        /// bytes.
        pub(super) fn assert_no_replay(self) {
            let filler_addrs: BTreeSet<SocketAddr> = self
                .fillers
                .iter()
                .map(|stream| stream.local_addr().expect("filler local addr"))
                .collect();
            self.listener
                .set_nonblocking(true)
                .expect("nonblocking drain");
            let mut accepted = Vec::new();
            while let Ok((mut conn, peer)) = self.listener.accept() {
                assert!(
                    filler_addrs.contains(&peer),
                    "unexpected non-filler peer connected: {peer}"
                );
                conn.set_nonblocking(true).expect("nonblocking peer");
                let mut byte = [0u8; 1];
                assert!(
                    conn.read(&mut byte).is_err(),
                    "unexpected bytes arrived on a queued connection"
                );
                accepted.push(conn);
            }
            assert_eq!(accepted.len(), filler_addrs.len(), "only filler sockets");
            std::thread::sleep(Duration::from_millis(100));
            assert!(
                self.listener.accept().is_err(),
                "no late or replayed connection arrived after drop"
            );
            drop(accepted);
            drop(self.fillers);
        }
    }

    /// Socket inodes currently in TCP state `02` (SYN_SENT) connecting to `127.0.0.1:port`.
    pub(super) fn syn_sent_inodes(port: u16) -> Vec<u64> {
        let target = format!("{:08X}:{:04X}", u32::from_ne_bytes([127, 0, 0, 1]), port);
        let table = fs::read_to_string("/proc/self/net/tcp").expect("read /proc/self/net/tcp");
        table
            .lines()
            .skip(1)
            .filter_map(|line| {
                let mut cols = line.split_whitespace();
                let _slot = cols.next()?;
                let _local = cols.next()?;
                let remote = cols.next()?;
                let state = cols.next()?;
                let inode = cols.nth(5)?;
                (remote == target && state == "02")
                    .then(|| inode.parse::<u64>().ok())
                    .flatten()
            })
            .collect()
    }

    /// True while this process holds an open file descriptor referring to `socket:[inode]`.
    pub(super) fn holds_socket_inode(inode: u64) -> bool {
        let target = format!("socket:[{inode}]");
        let Ok(entries) = fs::read_dir("/proc/self/fd") else {
            return false;
        };
        entries.flatten().any(|entry| {
            fs::read_link(entry.path())
                .ok()
                .is_some_and(|link| link.to_string_lossy() == target)
        })
    }

    pub(super) fn wait_for_syn_sent_inode(port: u16) -> u64 {
        let bound = Instant::now() + Duration::from_secs(5);
        while Instant::now() < bound {
            for inode in syn_sent_inodes(port) {
                if holds_socket_inode(inode) {
                    return inode;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no SYN_SENT socket appeared for 127.0.0.1:{port}");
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

/// Dropping a job while TCP `connect()` is stalled in SYN_SENT aborts the connect promptly well
/// before a multi-second deadline, closes the socket without leaking it, exits the worker thread,
/// and never replays the request.
#[cfg(target_os = "linux")]
#[test]
fn dropping_a_job_during_a_stalled_connect_aborts_promptly_without_leak_or_replay() {
    use connect_cancel_support::{
        STALLED_HOST, StalledListener, arm_stalled_resolver, holds_socket_inode, syn_sent_inodes,
        thread_alive, wait_for_syn_sent_inode, wait_until,
    };

    // Case 1: literal loopback HTTP endpoint.
    let stalled_http = StalledListener::new();
    let http_endpoint = endpoint(&format!("http://127.0.0.1:{}{BASE}", stalled_http.port()));
    let http_wire = wire_to(&http_endpoint, &[], b"{\"stream\":true}");
    let http_port = port_with(BTreeMap::new(), Vec::new(), LONG, LARGEST);
    let http_job = started(&http_port, &http_endpoint, &http_wire);
    let http_inode = wait_for_syn_sent_inode(stalled_http.port());

    let dropped_at = Instant::now();
    drop(http_job);
    wait_until("stalled HTTP connect abort", Duration::from_secs(1), || {
        !holds_socket_inode(http_inode)
            && !syn_sent_inodes(stalled_http.port()).contains(&http_inode)
    });
    assert!(
        dropped_at.elapsed() < Duration::from_secs(1),
        "HTTP connect aborted well before {LONG:?}: {:?}",
        dropped_at.elapsed()
    );
    stalled_http.assert_no_replay();

    // Case 2: resolved HTTPS endpoint, also confirming the worker thread exits promptly.
    let stalled_https = StalledListener::new();
    let https_endpoint = endpoint(&format!(
        "https://{STALLED_HOST}:{}{BASE}",
        stalled_https.port()
    ));
    let https_wire = wire_to(&https_endpoint, &[], b"{\"stream\":true}");
    let https_port = HttpPort::new(Network {
        leads_to: BTreeMap::new(),
        deadline: LONG,
        largest_answer: LARGEST,
        more_trusted_roots: Vec::new(),
        resolver: Resolver::OfThisMachine,
    });
    let tids = arm_stalled_resolver();
    let https_job = started(&https_port, &https_endpoint, &https_wire);
    let worker_tid = tids
        .recv_timeout(Duration::from_secs(5))
        .expect("worker resolved stalled host");
    let https_inode = wait_for_syn_sent_inode(stalled_https.port());

    let dropped_at = Instant::now();
    drop(https_job);
    wait_until(
        "stalled HTTPS connect abort and thread exit",
        Duration::from_secs(1),
        || {
            !holds_socket_inode(https_inode)
                && !syn_sent_inodes(stalled_https.port()).contains(&https_inode)
                && !thread_alive(&worker_tid)
        },
    );
    assert!(
        dropped_at.elapsed() < Duration::from_secs(1),
        "HTTPS connect aborted well before {LONG:?}: {:?}",
        dropped_at.elapsed()
    );
    stalled_https.assert_no_replay();
}
