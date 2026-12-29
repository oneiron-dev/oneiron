//! Live integration tests for the narrow loopback HTTP/1.1 single-POST MCP server
//! (`mcp-loopback-post-at-one-address`):
//! - `one_post_one_reply`: the shipped `talk.lead.defaults` (`mcp.http_*`: 64 KiB of head, 32 MiB
//!   of body, no time limit set), host-supplied loopback listener validation, RFC 9728 protected-resource metadata,
//!   anonymous `server/discover`, authenticated old-style `initialize` + legacy calls, current
//!   `2026-07-28` single-POST calls with fresh board keyframes and no local kit start, valid
//!   notifications (`202`), events & form elicitation pass-through with fresh per-POST
//!   capabilities, no pipelined second dispatch, and lost reply never retrying a write.
//! - `unsigned_stops_before_read`: live per-request `talk.lead.defaults` enforcement (unset
//!   default vs Owner's tighter `http_header_bytes` / `http_body_bytes` / `http_io_ms` and back to
//!   unset on the same running server), unsigned POSTs (including old-style `initialize`) stopping
//!   with `401` before any vault read, forbidden methods/endpoints/headers, strict HTTP/1.1 framing
//!   checks, and authenticated pre-dispatch rejections.
//! - `pages_require_fresh_admission`: multi-connection `reply_more` paging for both current
//!   `2026-07-28` and old-style legacy calls, scope isolation across seat/scope/issuer/place, fresh
//!   token revocation & expiry checks, bounded store eviction, live Gate grant revocation, live
//!   source visibility loss, and write-tool paging without re-executing the write.

use host_mcp::http::{
    Access, DEFAULT_HTTP_BODY_BYTES, DEFAULT_HTTP_HEADER_BYTES, Limits, LoopbackServer, Resource,
    Response, Seat, Token,
};
use host_mcp::{DoorStart, HELD_REPLIES, PROTOCOL_VERSIONS, Replies, START_FIELD, Server};
use host_node::door;
use host_node::forms::Forms;
use proofs_host::between::Between;
use proofs_host::mcp::page;
use proofs_host::program::{Home, Seat as LabSeat, note, task, wait_within, with, world};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const REVISION: &str = "2026-07-28";
const NOW: u64 = 1_765_000_000;
const ISSUER: &str = "https://issuer.example.test";
const OTHER_ISSUER: &str = "https://other-issuer.example.test";
const ORIGIN_OK: &str = "https://client.example.test";
const EVENTS_EXT: &str = "io.modelcontextprotocol/events";
const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";
const CLIENT_TIMEOUT: Duration = Duration::from_secs(10);

fn current_msg(id: i64, method: &str, params: Value) -> String {
    current_msg_with_caps(id, method, params, json!({}))
}

fn current_msg_with_caps(id: i64, method: &str, mut params: Value, caps: Value) -> String {
    params.as_object_mut().unwrap().insert(
        "_meta".into(),
        json!({
            "io.modelcontextprotocol/protocolVersion": REVISION,
            "io.modelcontextprotocol/clientCapabilities": caps,
        }),
    );
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn seat_note_args(title: &str, text: &str) -> Value {
    with(
        &note("observation", title, text, &[]),
        json!({"source": "Observed"}),
    )
}

fn make_seat(
    door_path: &Path,
    forms: Forms,
    issuer: &str,
    subject: &str,
    scope: &str,
    seat: &LabSeat,
    place: &Value,
    replies: Replies,
) -> Seat {
    Seat {
        issuer: issuer.into(),
        subject: subject.into(),
        scope: scope.into(),
        server: Server {
            door: door_path.to_path_buf(),
            key: Some(seat.key()),
            folder: Some(seat.folder.clone()),
            place: Some(place.to_string()),
            forms,
        },
        replies,
    }
}

fn read_live_limits(owner_door: &Path, place: &Value) -> io::Result<Limits> {
    let reply = door::ask(
        owner_door,
        "call",
        &json!({
            "verb": "setting.read",
            "place": place,
            "args": LEAD_DEFAULTS_KEY,
        }),
    )?;
    let output = reply.pointer("/result/output").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "setting.read talk.lead.defaults returned no output",
        )
    })?;
    Limits::from_lead_defaults(output)
}

#[derive(Default)]
struct Books {
    tokens: BTreeMap<(String, String), Token>,
    lookups: usize,
    seat_calls: usize,
}

impl Books {
    fn clear_counts(&mut self) {
        self.lookups = 0;
        self.seat_calls = 0;
    }
}

struct BgAccess {
    seats: BTreeMap<(String, String, String), Seat>,
    books: Arc<Mutex<Books>>,
}

impl Access for BgAccess {
    fn lookup(&mut self, issuer: &str, bearer: &str) -> Option<Token> {
        let mut books = self.books.lock().unwrap();
        books.lookups += 1;
        books
            .tokens
            .get(&(issuer.to_string(), bearer.to_string()))
            .cloned()
    }

    fn seat(&mut self, issuer: &str, subject: &str, scope: &str) -> Option<&Seat> {
        self.books.lock().unwrap().seat_calls += 1;
        self.seats
            .get(&(issuer.to_string(), subject.to_string(), scope.to_string()))
    }
}

/// Runs the real [`LoopbackServer`] on a host-supplied loopback [`TcpListener`] in a background
/// thread, reading live `talk.lead.defaults` limits from the Owner's door at every request.
/// Dropping this handle signals `stop` and joins the server thread cleanly.
struct RunningServer {
    addr: SocketAddr,
    resource: Resource,
    clock: Arc<Mutex<u64>>,
    books: Arc<Mutex<Books>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<BTreeMap<(String, String, String), Seat>>>,
}

impl RunningServer {
    fn start(
        owner_door: PathBuf,
        place: Value,
        issuer: &str,
        scope: &str,
        suffixed_metadata: bool,
        seats: BTreeMap<(String, String, String), Seat>,
    ) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let metadata_path = if suffixed_metadata {
            "/.well-known/oauth-protected-resource/mcp"
        } else {
            "/.well-known/oauth-protected-resource"
        };
        let resource = Resource {
            endpoint: format!("http://{addr}/mcp"),
            metadata_url: format!("http://{addr}{metadata_path}"),
            origins: vec![ORIGIN_OK.to_string()],
            issuer: issuer.to_string(),
            scope: scope.to_string(),
        };
        let server =
            LoopbackServer::from_listeners(addr, vec![listener], resource.clone()).unwrap();
        let clock = Arc::new(Mutex::new(NOW));
        let books = Arc::new(Mutex::new(Books::default()));
        let stop = Arc::new(AtomicBool::new(false));

        let clock_bg = clock.clone();
        let books_bg = books.clone();
        let stop_bg = stop.clone();
        let thread = thread::spawn(move || {
            let mut proxy = BgAccess {
                seats,
                books: books_bg,
            };
            server
                .serve_until(
                    &stop_bg,
                    || read_live_limits(&owner_door, &place),
                    || *clock_bg.lock().unwrap(),
                    &mut proxy,
                )
                .unwrap();
            proxy.seats
        });
        Self {
            addr,
            resource,
            clock,
            books,
            stop,
            thread: Some(thread),
        }
    }

    fn stop_and_take_seats(mut self) -> BTreeMap<(String, String, String), Seat> {
        self.stop.store(true, Ordering::Release);
        self.thread.take().unwrap().join().unwrap()
    }

    fn add_token(&self, issuer: &str, bearer: &str, subject: &str, scope: &str) {
        self.books.lock().unwrap().tokens.insert(
            (issuer.into(), bearer.into()),
            Token {
                issuer: issuer.into(),
                subject: subject.into(),
                audience: self.resource.endpoint.clone(),
                scopes: vec![scope.into()],
                expires_at: NOW + 600,
                active: true,
                revoked: false,
            },
        );
    }

    fn host_header(&self) -> String {
        self.addr.to_string()
    }

    fn endpoint(&self) -> &str {
        &self.resource.endpoint
    }

    fn metadata_url(&self) -> &str {
        &self.resource.metadata_url
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect_timeout(&self.addr, CLIENT_TIMEOUT).unwrap();
        stream.set_read_timeout(Some(CLIENT_TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(CLIENT_TIMEOUT)).unwrap();
        stream
    }

    fn send_wire(&self, wire: &[u8]) -> (Response, bool) {
        let mut stream = self.connect();
        stream.write_all(wire).unwrap();
        stream.flush().unwrap();
        read_http_response_and_eof(&mut stream)
    }

    fn send_raw(
        &self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (Response, bool) {
        let mut wire = format!("{method} {target} HTTP/1.1\r\n");
        for (k, v) in headers {
            wire.push_str(&format!("{k}: {v}\r\n"));
        }
        wire.push_str("\r\n");
        wire.push_str(body);
        self.send_wire(wire.as_bytes())
    }

    fn post_json(&self, bearer: &str, extra: &[(&str, &str)], body: &str) -> (Response, bool) {
        let host = self.host_header();
        let len = body.len().to_string();
        let auth = format!("Bearer {bearer}");
        let mut hdrs: Vec<(&str, &str)> = vec![
            ("Host", &host),
            ("Origin", ORIGIN_OK),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("Content-Length", &len),
            ("Authorization", &auth),
            ("MCP-Protocol-Version", REVISION),
        ];
        hdrs.extend_from_slice(extra);
        self.send_raw("POST", "/mcp", &hdrs, body)
    }

    fn post_legacy(&self, bearer: &str, extra: &[(&str, &str)], body: &str) -> (Response, bool) {
        let host = self.host_header();
        let len = body.len().to_string();
        let auth = format!("Bearer {bearer}");
        let mut hdrs: Vec<(&str, &str)> = vec![
            ("Host", &host),
            ("Origin", ORIGIN_OK),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("Content-Length", &len),
            ("Authorization", &auth),
        ];
        hdrs.extend_from_slice(extra);
        self.send_raw("POST", "/mcp", &hdrs, body)
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn read_http_response_and_eof(stream: &mut TcpStream) -> (Response, bool) {
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    let n = reader.read_line(&mut status_line).unwrap();
    assert!(n > 0, "server closed connection without HTTP status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let mut headers = Vec::new();
    let mut content_length = None;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        let (k, v) = trimmed.split_once(':').unwrap();
        let val = v.trim_start_matches([' ', '\t']).to_string();
        if k.eq_ignore_ascii_case("content-length") {
            content_length = val.trim().parse::<usize>().ok();
        }
        headers.push((k.to_string(), val));
    }
    let mut body = String::new();
    if let Some(len) = content_length {
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).unwrap();
        body = String::from_utf8(buf).unwrap();
    } else {
        reader.read_to_string(&mut body).unwrap();
    }
    let mut tail = [0u8; 1];
    let closed_eof = matches!(reader.read(&mut tail), Ok(0));
    (
        Response {
            status,
            headers,
            body,
        },
        closed_eof,
    )
}

fn header_of<'a>(resp: &'a Response, name: &str) -> Option<&'a str> {
    resp.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn verb_calls(asked: &[Value], verb: &str) -> usize {
    asked
        .iter()
        .filter(|v| {
            v.get("method").and_then(Value::as_str) == Some("call")
                && v.pointer("/params/verb").and_then(Value::as_str) == Some(verb)
        })
        .count()
}

fn assert_clean_transport_headers(resp: &Response, asked: &[Value], bearers: &[&str]) {
    assert_eq!(
        header_of(resp, "Connection"),
        Some("close"),
        "every HTTP response must advertise Connection: close: {:?}",
        resp.headers
    );
    assert!(
        header_of(resp, "Mcp-Session-Id").is_none(),
        "server must never emit Mcp-Session-Id: {:?}",
        resp.headers
    );
    assert!(
        header_of(resp, "Set-Cookie").is_none(),
        "server must never emit Set-Cookie: {:?}",
        resp.headers
    );
    assert!(
        header_of(resp, "Access-Control-Allow-Origin").is_none(),
        "server must never emit cross-origin ACAO: {:?}",
        resp.headers
    );
    if let Some(ct) = header_of(resp, "Content-Type") {
        assert!(
            !ct.to_ascii_lowercase().contains("text/event-stream"),
            "narrow POST server must never emit SSE: {ct}"
        );
    }
    for bearer in bearers {
        assert!(
            !resp.body.contains(bearer),
            "bearer leaked in body: {}",
            resp.body
        );
        for (k, v) in &resp.headers {
            assert!(
                !k.contains(bearer) && !v.contains(bearer),
                "bearer leaked in header {k}: {v}"
            );
        }
        for req in asked {
            let line = req.to_string();
            assert!(!line.contains(bearer), "bearer leaked to door wire: {line}");
        }
    }
}

fn all_served_versions() -> Value {
    let versions: Vec<&str> = std::iter::once(REVISION)
        .chain(PROTOCOL_VERSIONS.iter().copied())
        .collect();
    json!(versions)
}

#[test]
fn one_post_one_reply() {
    let home = Home::with(&["talk", "notes", "tasks", "board"]);
    home.never_ask();
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    home.member(&alice);
    home.member(&bob);
    let alice_key = serde_json::to_value(alice.key().public()).unwrap();

    let home_text = "cedar single-post payload ".repeat(12);
    home.note("observation", "CedarPost", &home_text, &[]);
    home.owner(
        "tasks.create",
        with(
            &task("Board visibility task"),
            json!({"open_to_take": true}),
        ),
    );

    // 1. Real talk.lead.defaults Setting ships the byte caps (B16: 64 KiB of headers, 32 MiB of body) and leaves
    //    http_io_ms UNSET (None = the server's own 5 s).
    let defaults_snapshot = home.owner("setting.read", json!(LEAD_DEFAULTS_KEY));
    let unset_limits = Limits::from_lead_defaults(&defaults_snapshot).unwrap();
    assert_eq!(unset_limits.header_bytes(), Some(DEFAULT_HTTP_HEADER_BYTES));
    assert_eq!(unset_limits.body_bytes(), Some(DEFAULT_HTTP_BODY_BYTES));
    assert_eq!(unset_limits.io_ms(), None);

    // Missing mcp group fails closed before accepting traffic.
    let mut without_mcp = defaults_snapshot["value"].clone();
    without_mcp["Map"].as_object_mut().unwrap().remove("mcp");
    assert!(Limits::from_lead_defaults(&without_mcp).is_err());

    // Host-supplied listener validation: refuse non-loopback, port 0, empty listeners, wildcard
    // origin, and wildcard-bound socket.
    {
        let lo = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let bound = lo.local_addr().unwrap();
        let res = Resource {
            endpoint: format!("http://{bound}/mcp"),
            metadata_url: format!("http://{bound}/.well-known/oauth-protected-resource"),
            origins: vec![ORIGIN_OK.into()],
            issuer: ISSUER.into(),
            scope: "notes.read".into(),
        };
        assert!(
            LoopbackServer::new(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), bound.port()),
                lo.try_clone().unwrap(),
                res.clone(),
            )
            .is_err()
        );
        assert!(
            LoopbackServer::new(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
                lo.try_clone().unwrap(),
                res.clone(),
            )
            .is_err()
        );
        assert!(LoopbackServer::from_listeners(bound, vec![], res.clone()).is_err());
        let mut wild_origin = res.clone();
        wild_origin.origins.push("*".into());
        assert!(LoopbackServer::new(bound, lo.try_clone().unwrap(), wild_origin).is_err());
        if let Ok(wild_sock) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)) {
            let wp = wild_sock.local_addr().unwrap().port();
            let lo_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), wp);
            let lo_res = Resource {
                endpoint: format!("http://{lo_addr}/mcp"),
                metadata_url: format!("http://{lo_addr}/.well-known/oauth-protected-resource"),
                origins: vec![ORIGIN_OK.into()],
                issuer: ISSUER.into(),
                scope: "notes.read".into(),
            };
            assert!(LoopbackServer::new(lo_addr, wild_sock, lo_res).is_err());
        }
    }

    // 2. Start server on host-supplied loopback listener with full-projection Replies carrying
    //    `giving_start(true)` to prove HTTP never triggers local kit startup or shared board
    //    baselines across clients.
    let spy = Between::new(&home.seats, |_| None);
    let alice_bearer = "bearer-one-post-alice-01";
    let bob_bearer = "bearer-one-post-bob-02";
    let all_bearers = [alice_bearer, bob_bearer];

    let mut seats = BTreeMap::new();
    seats.insert(
        (ISSUER.into(), "alice".into(), "notes.read".into()),
        make_seat(
            &spy.door,
            Forms::walked(&host_home::linked::linked().forms),
            ISSUER,
            "alice",
            "notes.read",
            &alice,
            &home.place,
            Replies::new(8_000).giving_start(true).with_exposed_tools([
                "notes.find",
                "notes.create",
                "tasks.create",
            ]),
        ),
    );
    seats.insert(
        (ISSUER.into(), "bob".into(), "notes.read".into()),
        make_seat(
            &spy.door,
            Forms::walked(&host_home::linked::linked().forms),
            ISSUER,
            "bob",
            "notes.read",
            &bob,
            &home.place,
            Replies::new(8_000),
        ),
    );
    let server = RunningServer::start(
        home.door.clone(),
        home.place.clone(),
        ISSUER,
        "notes.read",
        false,
        seats,
    );
    server.add_token(ISSUER, alice_bearer, "alice", "notes.read");
    server.add_token(ISSUER, bob_bearer, "bob", "notes.read");
    let host = server.host_header();

    // 3. Prove the shipped http_* limits (good defaults B16: 64 KiB of head, 32 MiB of body, no time
    //    limit set) admit ordinary large requests:
    //    - Header > 16 KiB succeeds (`200 OK`)
    //    - Body > 1 MiB succeeds (`200 OK`)
    //    - Slow-arriving headers (350ms pause) succeed (`200 OK`)
    let discover = current_msg(1, "server/discover", json!({}));
    {
        let huge_pad = "h".repeat(20_000);
        let len = discover.len().to_string();
        let (big_hdr, eof) = server.send_raw(
            "POST",
            "/mcp",
            &[
                ("Host", &host),
                ("Origin", ORIGIN_OK),
                ("X-Pad", &huge_pad),
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
                ("Content-Length", &len),
            ],
            &discover,
        );
        assert_eq!(
            big_hdr.status, 200,
            "the default http_header_bytes (64 KiB) admits a 20 KB head: {}",
            big_hdr.body
        );
        assert!(eof);

        let padded_body = format!("{}{discover}", " ".repeat(1_100_000));
        let big_len = padded_body.len().to_string();
        let (big_body, eof) = server.send_raw(
            "POST",
            "/mcp",
            &[
                ("Host", &host),
                ("Origin", ORIGIN_OK),
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
                ("Content-Length", &big_len),
            ],
            &padded_body,
        );
        assert_eq!(
            big_body.status, 200,
            "the default http_body_bytes (32 MiB) admits a 1.1 MB body: {}",
            big_body.body
        );
        assert!(eof);

        let mut slow = server.connect();
        let part1 = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nOrigin: {ORIGIN_OK}\r\nContent-Type: application/json\r\n"
        );
        let part2 = format!(
            "Accept: application/json\r\nContent-Length: {}\r\n\r\n{discover}",
            discover.len()
        );
        slow.write_all(part1.as_bytes()).unwrap();
        slow.flush().unwrap();
        thread::sleep(Duration::from_millis(350));
        slow.write_all(part2.as_bytes()).unwrap();
        slow.flush().unwrap();
        let (slow_resp, slow_eof) = read_http_response_and_eof(&mut slow);
        assert_eq!(
            slow_resp.status, 200,
            "unset http_io_ms must not time out: {}",
            slow_resp.body
        );
        assert!(slow_eof);
    }

    // 4. Protected-resource metadata at standard address (and path-suffixed RFC 9728 address).
    let mark = spy.asked().len();
    server.books.lock().unwrap().clear_counts();
    let (meta, eof) = server.send_raw(
        "GET",
        "/.well-known/oauth-protected-resource",
        &[("Host", &host), ("Accept", "application/json")],
        "",
    );
    assert_eq!(meta.status, 200, "{}", meta.body);
    assert!(eof, "connection must close after metadata response");
    assert_clean_transport_headers(&meta, &spy.asked()[mark..], &all_bearers);
    let meta_json: Value = serde_json::from_str(&meta.body).unwrap();
    assert_eq!(meta_json["resource"], server.endpoint());
    assert_eq!(meta_json["authorization_servers"], json!([ISSUER]));
    assert_eq!(meta_json["bearer_methods_supported"], json!(["header"]));
    assert!(spy.asked()[mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);

    {
        let suffixed = RunningServer::start(
            home.door.clone(),
            home.place.clone(),
            ISSUER,
            "notes.read",
            true,
            BTreeMap::new(),
        );
        let sh = suffixed.host_header();
        let (smeta, seof) = suffixed.send_raw(
            "GET",
            "/.well-known/oauth-protected-resource/mcp",
            &[("Host", &sh), ("Accept", "application/json")],
            "",
        );
        assert_eq!(smeta.status, 200, "{}", smeta.body);
        assert!(seof);
        assert_eq!(
            serde_json::from_str::<Value>(&smeta.body).unwrap()["resource"],
            suffixed.endpoint()
        );
    }

    // 5. Anonymous server/discover over single POST chooses JSON even when Accept includes SSE,
    //    advertises both `2026-07-28` and the legacy `initialize` revisions, closes connection,
    //    and touches nothing.
    let disc_len = discover.len().to_string();
    let (disc, disc_eof) = server.send_raw(
        "POST",
        "/mcp",
        &[
            ("Host", &host),
            ("Origin", ORIGIN_OK),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("Content-Length", &disc_len),
            ("MCP-Protocol-Version", REVISION),
            ("Mcp-Method", "server/discover"),
        ],
        &discover,
    );
    assert_eq!(disc.status, 200, "{}", disc.body);
    assert!(disc_eof, "connection must close after discover response");
    assert_eq!(header_of(&disc, "Content-Type"), Some("application/json"));
    assert_clean_transport_headers(&disc, &spy.asked()[mark..], &all_bearers);
    let disc_json: Value = serde_json::from_str(&disc.body).unwrap();
    assert_eq!(disc_json["result"]["resultType"], "complete");
    assert_eq!(
        disc_json["result"]["supportedVersions"],
        all_served_versions()
    );
    assert!(spy.asked()[mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);

    // 6. Authenticated old-style `initialize` client over HTTP POST `/mcp` is served cleanly
    //    (never refused): `initialize`, `notifications/initialized`, legacy `tools/list`, and
    //    legacy `tools/call` all succeed without local start or shared board baselines.
    {
        let leg_mark = spy.asked().len();
        let init_body = json!({
            "jsonrpc": "2.0",
            "id": 100,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "legacy-http-client", "version": "1.0"}
            }
        })
        .to_string();
        let (init_resp, init_eof) = server.post_legacy(alice_bearer, &[], &init_body);
        assert_eq!(init_resp.status, 200, "{}", init_resp.body);
        assert!(init_eof, "connection must close after initialize response");
        assert_eq!(
            header_of(&init_resp, "Content-Type"),
            Some("application/json")
        );
        assert_eq!(header_of(&init_resp, "Cache-Control"), Some("no-store"));
        assert_clean_transport_headers(&init_resp, &spy.asked()[leg_mark..], &all_bearers);
        let init_json: Value = serde_json::from_str(&init_resp.body).unwrap();
        assert_eq!(init_json["id"], 100);
        assert_eq!(init_json["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(init_json["result"]["serverInfo"]["name"], "oneiron");
        assert!(init_json["result"]["capabilities"]["tools"].is_object());
        assert!(init_json["result"]["instructions"].is_string());
        assert!(
            !init_json["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains(host_mcp::DOOR_START),
            "HTTP initialize must never trigger local start_at_the_door"
        );

        let inited_notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        })
        .to_string();
        let (inited_resp, inited_eof) = server.post_legacy(
            alice_bearer,
            &[("MCP-Protocol-Version", "2025-11-25")],
            &inited_notif,
        );
        assert_eq!(inited_resp.status, 202, "{}", inited_resp.body);
        assert!(inited_resp.body.is_empty());
        assert!(inited_eof);
        assert_clean_transport_headers(&inited_resp, &spy.asked()[leg_mark..], &all_bearers);

        let leg_list = json!({
            "jsonrpc": "2.0",
            "id": 101,
            "method": "tools/list",
            "params": {}
        })
        .to_string();
        let (ll_resp, ll_eof) = server.post_legacy(
            alice_bearer,
            &[("MCP-Protocol-Version", "2025-11-25")],
            &leg_list,
        );
        assert_eq!(ll_resp.status, 200, "{}", ll_resp.body);
        assert!(ll_eof);
        let ll_json: Value = serde_json::from_str(&ll_resp.body).unwrap();
        assert!(ll_json["result"]["tools"].is_array());

        let leg_call = json!({
            "jsonrpc": "2.0",
            "id": 102,
            "method": "tools/call",
            "params": {
                "name": "notes.find",
                "arguments": {"args": {"words": "cedar", "kind": null, "count": null}}
            }
        })
        .to_string();
        let (lc_resp, lc_eof) = server.post_legacy(
            alice_bearer,
            &[("MCP-Protocol-Version", "2025-11-25")],
            &leg_call,
        );
        assert_eq!(lc_resp.status, 200, "{}", lc_resp.body);
        assert!(lc_eof);
        let lc_json: Value = serde_json::from_str(&lc_resp.body).unwrap();
        assert_eq!(lc_json["result"]["isError"], false, "{lc_json}");
        assert!(lc_json["result"]["structuredContent"]["board"]["keyframe"].is_string());
        assert!(
            lc_json["result"]["structuredContent"]
                .get(START_FIELD)
                .is_none()
        );
        assert!(
            spy.asked()[leg_mark..]
                .iter()
                .filter(|v| v["method"] == "call")
                .all(|v| v["params"]["as"]["key"] == alice_key),
            "every legacy Alice call must be signed by Alice's enrolled key"
        );
    }

    // 7. Authenticated current (2026-07-28) single POST with Mcp-Method + Mcp-Name (base64 and
    //    plain) returns JSON, closes connection, leaves start_at_the_door untouched, and gives
    //    fresh board keyframes on consecutive POSTs (no shared baseline!).
    let cur_mark = spy.asked().len();
    let find_body = current_msg(
        2,
        "tools/call",
        json!({
            "name": "notes.find",
            "arguments": {"args": {"words": "cedar", "kind": null, "count": null}}
        }),
    );
    // "notes.find" in RFC 4648 base64 is "bm90ZXMuZmluZA==".
    let (r1, eof1) = server.post_json(
        alice_bearer,
        &[
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", "=?base64?bm90ZXMuZmluZA==?="),
        ],
        &find_body,
    );
    assert_eq!(r1.status, 200, "{}", r1.body);
    assert!(eof1);
    assert_eq!(header_of(&r1, "Content-Type"), Some("application/json"));
    assert_eq!(header_of(&r1, "Cache-Control"), Some("no-store"));
    assert_clean_transport_headers(&r1, &spy.asked()[cur_mark..], &all_bearers);
    let v1: Value = serde_json::from_str(&r1.body).unwrap();
    assert_eq!(v1["result"]["isError"], false, "{v1}");
    assert!(
        spy.asked()[cur_mark..]
            .iter()
            .filter(|v| v["method"] == "call")
            .all(|v| v["params"]["as"]["key"] == alice_key),
        "every Alice call must be signed by Alice's enrolled key"
    );
    assert!(
        v1["result"]["structuredContent"].get(START_FIELD).is_none(),
        "no local kit start over HTTP: {v1}"
    );
    assert!(
        v1["result"]["structuredContent"]["board"]["keyframe"].is_string(),
        "first POST gets a fresh board keyframe: {v1}"
    );
    assert!(
        v1["result"]["structuredContent"]["board"]
            .get("delta")
            .is_none(),
        "first POST must not be a delta: {v1}"
    );

    let (r2, eof2) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.find")],
        &find_body,
    );
    assert_eq!(r2.status, 200, "{}", r2.body);
    assert!(eof2);
    let v2: Value = serde_json::from_str(&r2.body).unwrap();
    assert!(
        v2["result"]["structuredContent"]["board"]["keyframe"].is_string(),
        "second POST must get a fresh board keyframe, never a shared delta: {v2}"
    );
    assert!(
        v2["result"]["structuredContent"]["board"]
            .get("delta")
            .is_none(),
        "second POST must never receive a delta built on POST 1's baseline: {v2}"
    );

    // 8. Valid July notification returns 202 Accepted with empty body and closes connection.
    let notif = json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": {
            "requestId": 2,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": REVISION,
                "io.modelcontextprotocol/clientCapabilities": {}
            }
        }
    })
    .to_string();
    let (n_resp, n_eof) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "notifications/cancelled")],
        &notif,
    );
    assert_eq!(n_resp.status, 202, "{}", n_resp.body);
    assert!(n_resp.body.is_empty());
    assert!(n_eof);
    assert_clean_transport_headers(&n_resp, &spy.asked()[cur_mark..], &all_bearers);

    // 9. Installed event & form handlers pass through unchanged with fresh per-POST capabilities.
    let events_with_cap = current_msg_with_caps(
        3,
        "events/list",
        json!({}),
        json!({"extensions": {(EVENTS_EXT): {}}}),
    );
    let (ev_ok, ev_eof) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "events/list")],
        &events_with_cap,
    );
    assert_eq!(ev_ok.status, 200, "{}", ev_ok.body);
    assert!(ev_eof);
    let ev_ok_json: Value = serde_json::from_str(&ev_ok.body).unwrap();
    assert_eq!(
        ev_ok_json["result"]["resultType"], "complete",
        "{ev_ok_json}"
    );

    let events_without_cap = current_msg(4, "events/list", json!({}));
    let (ev_no_cap, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "events/list")],
        &events_without_cap,
    );
    assert_eq!(ev_no_cap.status, 200, "{}", ev_no_cap.body);
    let ev_no_cap_json: Value = serde_json::from_str(&ev_no_cap.body).unwrap();
    assert_eq!(
        ev_no_cap_json["error"]["code"], -32601,
        "capabilities must be fresh per POST: {ev_no_cap_json}"
    );

    let mut partial_task = task("placeholder");
    partial_task.as_object_mut().unwrap().remove("line");
    let form_call_with_cap = current_msg_with_caps(
        5,
        "tools/call",
        json!({
            "name": "tasks_create",
            "arguments": {"args": partial_task.clone()}
        }),
        json!({"elicitation": {"form": {}}}),
    );
    let (form_ok, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "tasks_create")],
        &form_call_with_cap,
    );
    assert_eq!(form_ok.status, 200, "{}", form_ok.body);
    let form_json: Value = serde_json::from_str(&form_ok.body).unwrap();
    assert_eq!(
        form_json["result"]["resultType"], "input_required",
        "installed form handler must pass through unchanged: {form_json}"
    );

    let form_call_no_cap = current_msg(
        6,
        "tools/call",
        json!({
            "name": "tasks_create",
            "arguments": {"args": partial_task}
        }),
    );
    let (form_plain, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "tasks_create")],
        &form_call_no_cap,
    );
    assert_eq!(form_plain.status, 200, "{}", form_plain.body);
    let form_plain_json: Value = serde_json::from_str(&form_plain.body).unwrap();
    assert_ne!(
        form_plain_json["result"]["resultType"], "input_required",
        "elicitation capability must not stick across POSTs: {form_plain_json}"
    );

    // 10. No pipelined second dispatch: two back-to-back POSTs on one TCP stream -> first answers,
    //     socket closes, second write NEVER dispatches.
    let pipe_mark = spy.asked().len();
    let req1_body = current_msg(7, "tools/list", json!({}));
    let req2_body = current_msg(
        8,
        "tools/call",
        json!({
            "name": "notes.create",
            "arguments": {"args": seat_note_args("PipelinedMustNotRun", "forbidden second dispatch")}
        }),
    );
    let wire_pipelined = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nOrigin: {ORIGIN_OK}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nAuthorization: Bearer {bob_bearer}\r\nMCP-Protocol-Version: {REVISION}\r\nMcp-Method: tools/list\r\n\r\n{req1_body}\
         POST /mcp HTTP/1.1\r\nHost: {host}\r\nOrigin: {ORIGIN_OK}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nAuthorization: Bearer {bob_bearer}\r\nMCP-Protocol-Version: {REVISION}\r\nMcp-Method: tools/call\r\nMcp-Name: notes.create\r\n\r\n{req2_body}",
        req1_body.len(),
        req2_body.len(),
    );
    let (pipe_resp, pipe_eof) = server.send_wire(wire_pipelined.as_bytes());
    assert_eq!(pipe_resp.status, 200, "{}", pipe_resp.body);
    assert!(pipe_eof, "socket must close after first response");
    let pipe_json: Value = serde_json::from_str(&pipe_resp.body).unwrap();
    assert_eq!(pipe_json["id"], 7);
    assert_eq!(
        verb_calls(&spy.asked()[pipe_mark..], "notes.create"),
        0,
        "pipelined second request must never dispatch"
    );
    let found_pipelined = home.owner(
        "notes.find",
        json!({"words": "PipelinedMustNotRun", "kind": null, "count": null}),
    );
    assert_eq!(found_pipelined.as_array().unwrap().len(), 0);

    // 11. Lose the reply without losing the request: verify the write ran exactly once.
    let lost_mark = spy.asked().len();
    let lost_body = current_msg(
        9,
        "tools/call",
        json!({
            "name": "notes.create",
            "arguments": {"args": seat_note_args("LostReplyOnce", "unique-lost-reply-marker")}
        }),
    );
    {
        let mut stream = server.connect();
        let wire = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nOrigin: {ORIGIN_OK}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nAuthorization: Bearer {bob_bearer}\r\nMCP-Protocol-Version: {REVISION}\r\nMcp-Method: tools/call\r\nMcp-Name: notes.create\r\n\r\n{lost_body}",
            lost_body.len()
        );
        stream.write_all(wire.as_bytes()).unwrap();
        stream.flush().unwrap();
        stream.shutdown(Shutdown::Read).unwrap();
        wait_within(CLIENT_TIMEOUT, "lost-reply notes.create dispatch", || {
            (verb_calls(&spy.asked()[lost_mark..], "notes.create") > 0).then_some(())
        });
    }
    // The server handles one stream at a time, so the ping waits for the write to finish.
    let (ping, _) = server.send_raw(
        "GET",
        "/.well-known/oauth-protected-resource",
        &[("Host", &host)],
        "",
    );
    assert_eq!(ping.status, 200);
    assert_eq!(
        verb_calls(&spy.asked()[lost_mark..], "notes.create"),
        1,
        "lost reply must never trigger a retry"
    );
    let created_lost = home.owner(
        "notes.find",
        json!({"words": "unique-lost-reply-marker", "kind": null, "count": null}),
    );
    assert_eq!(
        created_lost.as_array().unwrap().len(),
        1,
        "expected one note after lost reply: {created_lost}"
    );

    // Stop cleanly and verify `replies.door_start()` was never activated across all HTTP requests
    // (both legacy `initialize` and current `2026-07-28` tool calls).
    let seats_after = server.stop_and_take_seats();
    assert_eq!(
        seats_after[&(ISSUER.into(), "alice".into(), "notes.read".into())]
            .replies
            .door_start(),
        DoorStart::Unasked
    );
}

#[test]
fn unsigned_stops_before_read() {
    let home = Home::with(&["talk", "notes"]);
    home.never_ask();
    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.find"]);
    let spy = Between::new(&home.seats, |_| None);

    let alice_bearer = "bearer-unsigned-check-alice-secret";
    let all_bearers = [alice_bearer];
    let mut seats = BTreeMap::new();
    seats.insert(
        (ISSUER.into(), "alice".into(), "notes.read".into()),
        make_seat(
            &spy.door,
            Forms::walked(&host_home::linked::linked().forms),
            ISSUER,
            "alice",
            "notes.read",
            &alice,
            &home.place,
            Replies::new(8_000),
        ),
    );
    let server = RunningServer::start(
        home.door.clone(),
        home.place.clone(),
        ISSUER,
        "notes.read",
        false,
        seats,
    );
    server.add_token(ISSUER, alice_bearer, "alice", "notes.read");
    let host = server.host_header();
    let auth = format!("Bearer {alice_bearer}");

    // 1. Live per-request `talk.lead.defaults` limits:
    //    Starts unset (600-byte header succeeds); Owner sets tighter numbers on the SAME running
    //    server (no restart!) -> 431 / 413 / 408 enforced BEFORE any access or seat lookup;
    //    Owner clears -> unset again and 600-byte header succeeds again!
    let discover = current_msg(1, "server/discover", json!({}));
    let disc_len = discover.len().to_string();
    let huge_hdr = "x".repeat(600);
    let (before_set, eof) = server.send_raw(
        "POST",
        "/mcp",
        &[
            ("Host", &host),
            ("X-Pad", &huge_hdr),
            ("Content-Type", "application/json"),
            ("Content-Length", &disc_len),
        ],
        &discover,
    );
    assert_eq!(
        before_set.status, 200,
        "unset default allows 600-byte header: {}",
        before_set.body
    );
    assert!(eof);

    let orig_snapshot = home.owner("setting.read", json!(LEAD_DEFAULTS_KEY));
    let mut overridden = orig_snapshot["value"].clone();
    overridden["Map"]["mcp"]["Map"]["http_header_bytes"] = json!({"Int": 512});
    overridden["Map"]["mcp"]["Map"]["http_body_bytes"] = json!({"Int": 400});
    overridden["Map"]["mcp"]["Map"]["http_io_ms"] = json!({"Int": 200});
    home.set(LEAD_DEFAULTS_KEY, overridden);
    let live_override = home.owner("setting.read", json!(LEAD_DEFAULTS_KEY));
    let tight = Limits::from_lead_defaults(&live_override).unwrap();
    assert_eq!(tight.header_bytes(), Some(512));
    assert_eq!(tight.body_bytes(), Some(400));
    assert_eq!(tight.io_ms(), Some(200));

    let lim_mark = spy.asked().len();
    server.books.lock().unwrap().clear_counts();
    // - http_header_bytes = 512 -> 431
    let (hdr_resp, hdr_eof) = server.send_raw(
        "POST",
        "/mcp",
        &[
            ("Host", &host),
            ("X-Pad", &huge_hdr),
            ("Content-Type", "application/json"),
            ("Content-Length", "2"),
        ],
        "{}",
    );
    assert_eq!(hdr_resp.status, 431, "{}", hdr_resp.body);
    assert!(hdr_eof);

    // - http_body_bytes = 400 -> 413 without even sending the oversized body
    {
        let mut stream = server.connect();
        let head = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 401\r\nAuthorization: {auth}\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.flush().unwrap();
        let (body_resp, body_eof) = read_http_response_and_eof(&mut stream);
        assert_eq!(body_resp.status, 413, "{}", body_resp.body);
        assert!(body_eof);
    }

    // - http_io_ms = 200 -> stalled request times out with 408 well under 2s
    {
        let started = Instant::now();
        let mut stream = server.connect();
        stream
            .write_all(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1")
            .unwrap();
        stream.flush().unwrap();
        let (to_resp, to_eof) = read_http_response_and_eof(&mut stream);
        let elapsed = started.elapsed();
        assert_eq!(to_resp.status, 408, "{}", to_resp.body);
        assert!(to_eof);
        assert!(
            elapsed < Duration::from_secs(2),
            "owner override http_io_ms=200 must apply, took {elapsed:?}"
        );
    }
    assert!(spy.asked()[lim_mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);

    // Clear talk.lead.defaults -> same running server returns to the shipped caps (no time limit of the Owner's).
    home.owner(
        "setting.clear",
        json!({"key": LEAD_DEFAULTS_KEY, "place": "Vault"}),
    );
    let restored =
        Limits::from_lead_defaults(&home.owner("setting.read", json!(LEAD_DEFAULTS_KEY))).unwrap();
    assert_eq!(restored.header_bytes(), Some(DEFAULT_HTTP_HEADER_BYTES));
    assert_eq!(restored.body_bytes(), Some(DEFAULT_HTTP_BODY_BYTES));
    assert_eq!(restored.io_ms(), None);
    let (after_clear, _) = server.send_raw(
        "POST",
        "/mcp",
        &[
            ("Host", &host),
            ("X-Pad", &huge_hdr),
            ("Content-Type", "application/json"),
            ("Content-Length", &disc_len),
        ],
        &discover,
    );
    assert_eq!(after_clear.status, 200, "{}", after_clear.body);

    // 2. Unsigned non-discover POST requests (including old-style `initialize`!) fail 401 with
    //    WWW-Authenticate, 0 access lookups, 0 seat door calls.
    let mark = spy.asked().len();
    server.books.lock().unwrap().clear_counts();
    let legacy_init = json!({
        "jsonrpc": "2.0",
        "id": 22,
        "method": "initialize",
        "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "c", "version": "1"}}
    })
    .to_string();
    for body in [
        legacy_init.clone(),
        current_msg(1, "tools/list", json!({})),
        current_msg(
            2,
            "tools/call",
            json!({"name": "notes.find", "arguments": {"args": {"words": "x"}}}),
        ),
        current_msg(
            3,
            "tools/call",
            json!({"name": "reply_more", "arguments": {"cursor": "r1-abc@0"}}),
        ),
        current_msg(4, "events/list", json!({})),
        current_msg(5, "tasks/get", json!({"taskId": "v1.x"})),
    ] {
        let len = body.len().to_string();
        let (resp, eof) = server.send_raw(
            "POST",
            "/mcp",
            &[
                ("Host", &host),
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
                ("Content-Length", &len),
            ],
            &body,
        );
        assert_eq!(resp.status, 401, "body={body}: {}", resp.body);
        assert!(eof);
        let www = header_of(&resp, "WWW-Authenticate").unwrap();
        assert!(www.contains(&format!("resource_metadata=\"{}\"", server.metadata_url())));
        assert_clean_transport_headers(&resp, &spy.asked()[mark..], &all_bearers);
    }
    assert!(spy.asked()[mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);

    // 3. Forbidden methods, old SSE endpoints, session/resume headers, media & origin checks ->
    //    all fail closed with ZERO access lookups and ZERO vault calls.
    let list_body = current_msg(10, "tools/list", json!({}));
    let list_len = list_body.len().to_string();
    for (label, method, target, hdrs, body, expected_status, expected_allow) in [
        (
            "GET /mcp forbidden",
            "GET",
            "/mcp",
            vec![("Host", host.as_str()), ("Authorization", auth.as_str())],
            "",
            405,
            Some("POST"),
        ),
        (
            "DELETE /mcp forbidden",
            "DELETE",
            "/mcp",
            vec![("Host", host.as_str()), ("Authorization", auth.as_str())],
            "",
            405,
            Some("POST"),
        ),
        (
            "OPTIONS /mcp forbidden",
            "OPTIONS",
            "/mcp",
            vec![("Host", host.as_str())],
            "",
            405,
            Some("POST"),
        ),
        (
            "POST metadata forbidden",
            "POST",
            "/.well-known/oauth-protected-resource",
            vec![("Host", host.as_str()), ("Content-Length", "0")],
            "",
            405,
            Some("GET"),
        ),
        (
            "old /sse rejected",
            "GET",
            "/sse",
            vec![("Host", host.as_str())],
            "",
            404,
            None,
        ),
        (
            "old /messages rejected",
            "POST",
            "/messages",
            vec![("Host", host.as_str()), ("Content-Length", "0")],
            "",
            404,
            None,
        ),
        (
            "Mcp-Session-Id rejected",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Content-Type", "application/json"),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
                ("Mcp-Session-Id", "sess-123"),
            ],
            list_body.as_str(),
            400,
            None,
        ),
        (
            "Last-Event-ID rejected",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Content-Type", "application/json"),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
                ("Last-Event-ID", "99"),
            ],
            list_body.as_str(),
            400,
            None,
        ),
        (
            "SSE-only Accept rejected",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Content-Type", "application/json"),
                ("Accept", "text/event-stream"),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
            ],
            list_body.as_str(),
            406,
            None,
        ),
        (
            "missing Content-Type rejected on strict POST",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
            ],
            list_body.as_str(),
            415,
            None,
        ),
        (
            "non-JSON Content-Type rejected",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Content-Type", "text/plain"),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
            ],
            list_body.as_str(),
            415,
            None,
        ),
        (
            "Content-Encoding rejected",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Content-Type", "application/json"),
                ("Content-Encoding", "gzip"),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
            ],
            list_body.as_str(),
            415,
            None,
        ),
        (
            "disallowed Origin rejected",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Origin", "https://evil.example.test"),
                ("Content-Type", "application/json"),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
            ],
            list_body.as_str(),
            403,
            None,
        ),
        (
            "wildcard Origin header rejected",
            "POST",
            "/mcp",
            vec![
                ("Host", host.as_str()),
                ("Origin", "*"),
                ("Content-Type", "application/json"),
                ("Content-Length", list_len.as_str()),
                ("Authorization", auth.as_str()),
            ],
            list_body.as_str(),
            403,
            None,
        ),
    ] {
        let (resp, eof) = server.send_raw(method, target, &hdrs, body);
        assert_eq!(resp.status, expected_status, "{label}: {}", resp.body);
        assert!(eof, "{label}: connection must close");
        if let Some(allow) = expected_allow {
            assert_eq!(header_of(&resp, "Allow"), Some(allow), "{label}");
        }
        assert_clean_transport_headers(&resp, &spy.asked()[mark..], &all_bearers);
    }
    assert!(spy.asked()[mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);

    // 4. Incomplete / ambiguous framing & unsupported transfer encodings -> 0 access, 0 vault.
    for (label, raw_wire, expected_status) in [
        (
            "Transfer-Encoding: gzip, chunked rejected 501",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n"
            ),
            501,
        ),
        (
            "TE + CL ambiguous rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            400,
        ),
        (
            "duplicate Content-Length rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            400,
        ),
        (
            "POST without Content-Length rejected 411",
            format!("POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n\r\n"),
            411,
        ),
        (
            "HTTP/1.0 rejected 505",
            format!(
                "POST /mcp HTTP/1.0\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            505,
        ),
        (
            "bare LF rejected 400",
            format!(
                "POST /mcp HTTP/1.1\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            400,
        ),
        (
            "space before colon rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost : {host}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            400,
        ),
        (
            "obs-fold rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\n folded\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            400,
        ),
        (
            "absolute forwarding URI rejected 400",
            format!(
                "POST http://{host}/mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            400,
        ),
        (
            "Expect: 100-continue rejected 417",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nExpect: 100-continue\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
            ),
            417,
        ),
    ] {
        let (resp, eof) = server.send_wire(raw_wire.as_bytes());
        assert_eq!(resp.status, expected_status, "{label}: {}", resp.body);
        assert!(eof, "{label}");
        assert_clean_transport_headers(&resp, &spy.asked()[mark..], &all_bearers);
    }

    // Truncated body (peer shuts down write before sending Content-Length bytes) -> 400, 0 reads.
    {
        let mut stream = server.connect();
        let partial = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 50\r\nAuthorization: {auth}\r\n\r\n{{\"partial\":"
        );
        stream.write_all(partial.as_bytes()).unwrap();
        stream.flush().unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let (resp, eof) = read_http_response_and_eof(&mut stream);
        assert_eq!(resp.status, 400, "{}", resp.body);
        assert!(eof);
    }
    assert!(spy.asked()[mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);

    // 5. Authenticated pre-dispatch rejections (batches, multiple RPCs, duplicate keys,
    //    inconsistent headers, unsupported protocol version, undeclared Mcp-Param-*) stop before
    //    any tool dispatch.
    let batch_two = format!("[{list_body},{discover}]");
    let batch_one = format!("[{list_body}]");
    let multi_rpc = format!("{list_body}{list_body}");
    let dup_keys = concat!(
        r#"{"jsonrpc":"2.0","id":21,"method":"tools/list","method":"server/discover","#,
        r#""params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
        r#""io.modelcontextprotocol/clientCapabilities":{}}}}"#,
    );
    let july_inited = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized",
        "params": {
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": REVISION,
                "io.modelcontextprotocol/clientCapabilities": {}
            }
        }
    })
    .to_string();
    let call_find = current_msg(
        24,
        "tools/call",
        json!({"name": "notes.find", "arguments": {"args": {"words": "x"}}}),
    );

    for (label, extra_hdrs, body) in [
        ("JSON batch of 2", vec![], batch_two.as_str()),
        ("JSON batch of 1", vec![], batch_one.as_str()),
        ("multiple RPCs in one body", vec![], multi_rpc.as_str()),
        ("duplicate JSON keys", vec![], dup_keys),
        (
            "inconsistent Mcp-Method",
            vec![("Mcp-Method", "tools/call")],
            list_body.as_str(),
        ),
        (
            "stray Mcp-Name on tools/list",
            vec![("Mcp-Name", "notes.find")],
            list_body.as_str(),
        ),
        (
            "inconsistent Mcp-Name on tools/call",
            vec![("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.create")],
            call_find.as_str(),
        ),
        (
            "July-enveloped notifications/initialized refused",
            vec![("Mcp-Method", "notifications/initialized")],
            july_inited.as_str(),
        ),
        (
            "legacy initialize with mismatched MCP-Protocol-Version: 2026-07-28 header",
            vec![],
            legacy_init.as_str(),
        ),
    ] {
        let (resp, eof) = server.post_json(alice_bearer, &extra_hdrs, body);
        assert_eq!(resp.status, 400, "{label}: {}", resp.body);
        assert!(eof, "{label}");
        assert_clean_transport_headers(&resp, &spy.asked()[mark..], &all_bearers);
    }

    // Inconsistent MCP-Protocol-Version header vs body -> 400; consistent unsupported version
    // inside July _meta -> 400 + -32022 advertising all served revisions.
    {
        let bad_ver_body = json!({
            "jsonrpc": "2.0",
            "id": 25,
            "method": "tools/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        let (mismatch, _) = server.post_json(alice_bearer, &[], &bad_ver_body);
        assert_eq!(mismatch.status, 400, "{}", mismatch.body);

        let len = bad_ver_body.len().to_string();
        let (unsup, _) = server.send_raw(
            "POST",
            "/mcp",
            &[
                ("Host", &host),
                ("Origin", ORIGIN_OK),
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
                ("Content-Length", &len),
                ("Authorization", &auth),
                ("MCP-Protocol-Version", "2025-11-25"),
                ("Mcp-Method", "tools/list"),
            ],
            &bad_ver_body,
        );
        assert_eq!(unsup.status, 400, "{}", unsup.body);
        let parsed: Value = serde_json::from_str(&unsup.body).unwrap();
        assert_eq!(parsed["error"]["code"], -32022);
        assert_eq!(parsed["error"]["data"]["supported"], all_served_versions());
    }
    assert!(
        spy.asked()[mark..].is_empty(),
        "all pre-dispatch rejections must make 0 vault calls: {:?}",
        &spy.asked()[mark..]
    );

    // Undeclared Mcp-Param-* header on tools/call -> 400 BEFORE dispatching the tool.
    let param_mark = spy.asked().len();
    let (param_resp, _) = server.post_json(
        alice_bearer,
        &[
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", "notes.find"),
            ("Mcp-Param-Zone", "us-east"),
        ],
        &call_find,
    );
    assert_eq!(param_resp.status, 400, "{}", param_resp.body);
    assert_eq!(
        verb_calls(&spy.asked()[param_mark..], "notes.find"),
        0,
        "undeclared Mcp-Param-* must reject before tool dispatch"
    );
}

#[test]
fn pages_require_fresh_admission() {
    let home = Home::with(&["talk", "notes"]);
    home.never_ask();
    let other_place = world();
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    let mut alice_grant = home.give(alice.holder(), &["memory.read", "notes.find"]);
    let mut bob_grant = home.give(bob.holder(), &["memory.read", "notes.find", "notes.create"]);
    home.give_at(
        &other_place,
        alice.holder(),
        &["memory.read", "notes.find"],
        json!("Ordinary"),
    );

    let cedar_payload = "cedar-paged-secret-segment-alpha-beta-gamma ".repeat(30);
    home.note("observation", "CedarPaged", &cedar_payload, &[]);

    let spy = Between::new(&home.seats, |_| None);
    let alice_bearer = "bearer-pages-alice-01";
    let bob_bearer = "bearer-pages-bob-02";
    let alice_other_scope_bearer = "bearer-pages-alice-other-scope-03";
    let alice_other_issuer_bearer = "bearer-pages-alice-other-issuer-04";
    let alice_other_place_bearer = "bearer-pages-alice-other-place-05";
    let all_bearers = [
        alice_bearer,
        bob_bearer,
        alice_other_scope_bearer,
        alice_other_issuer_bearer,
        alice_other_place_bearer,
    ];

    // Alice has budget 700 (paginates `notes.find`); Bob has budget 388 (paginates `notes.create`
    // so we prove writes paginate across connections WITHOUT re-executing).
    let mut seats = BTreeMap::new();
    seats.insert(
        (ISSUER.into(), "alice".into(), "notes.read".into()),
        make_seat(
            &spy.door,
            Forms::walked(&host_home::linked::linked().forms),
            ISSUER,
            "alice",
            "notes.read",
            &alice,
            &home.place,
            Replies::new(700),
        ),
    );
    seats.insert(
        (ISSUER.into(), "bob".into(), "notes.read".into()),
        make_seat(
            &spy.door,
            Forms::walked(&host_home::linked::linked().forms),
            ISSUER,
            "bob",
            "notes.read",
            &bob,
            &home.place,
            Replies::new(388),
        ),
    );
    let server = RunningServer::start(
        home.door.clone(),
        home.place.clone(),
        ISSUER,
        "notes.read",
        false,
        seats,
    );
    server.add_token(ISSUER, alice_bearer, "alice", "notes.read");
    server.add_token(ISSUER, bob_bearer, "bob", "notes.read");

    let find_body = current_msg(
        1,
        "tools/call",
        json!({
            "name": "notes.find",
            "arguments": {"args": {"words": "cedar", "kind": null, "count": null}}
        }),
    );

    // 1. Multi-connection paging succeeds for Alice on fresh TCP connections per page (current AND
    //    old-style legacy!).
    let p1_mark = spy.asked().len();
    let (p1_resp, p1_eof) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.find")],
        &find_body,
    );
    assert_eq!(p1_resp.status, 200, "{}", p1_resp.body);
    assert!(p1_eof, "page 1 connection must close before page 2");
    assert_clean_transport_headers(&p1_resp, &spy.asked()[p1_mark..], &all_bearers);
    let p1_json: Value = serde_json::from_str(&p1_resp.body).unwrap();
    assert_eq!(p1_json["result"]["isError"], false, "{p1_json}");
    let (first_cursor_opt, mut full) = page(&p1_json["result"]);
    let first_cursor = first_cursor_opt.expect("long notes.find must paginate");

    let mut cur = Some(first_cursor.clone());
    let mut req_id = 2;
    while let Some(handle) = cur {
        let more_body = current_msg(
            req_id,
            "tools/call",
            json!({"name": "reply_more", "arguments": {"cursor": handle}}),
        );
        let (m_resp, m_eof) = server.post_json(
            alice_bearer,
            &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
            &more_body,
        );
        assert_eq!(m_resp.status, 200, "{}", m_resp.body);
        assert!(m_eof);
        let m_json: Value = serde_json::from_str(&m_resp.body).unwrap();
        assert_eq!(m_json["result"]["isError"], false, "{m_json}");
        let (next, part) = page(&m_json["result"]);
        full.push_str(&part);
        cur = next;
        req_id += 1;
    }
    let decoded_find: Value = serde_json::from_str(&full).unwrap();
    assert_eq!(decoded_find["answer"], "done", "{decoded_find}");
    assert_eq!(decoded_find["output"][0]["note"]["title"], "CedarPaged");
    let cedar_note_key = decoded_find["output"][0]["note"]["key"].clone();

    // Legacy `tools/call` + `reply_more` paging across fresh TCP connections also succeeds and
    // enforces scope isolation (Bob cannot steal Alice's legacy cursor).
    let leg_find = json!({
        "jsonrpc": "2.0",
        "id": 30,
        "method": "tools/call",
        "params": {
            "name": "notes.find",
            "arguments": {"args": {"words": "cedar", "kind": null, "count": null}}
        }
    })
    .to_string();
    let (lp1, lp1_eof) = server.post_legacy(alice_bearer, &[], &leg_find);
    assert_eq!(lp1.status, 200, "{}", lp1.body);
    assert!(lp1_eof);
    let lp1_json: Value = serde_json::from_str(&lp1.body).unwrap();
    let (leg_cursor_opt, _) = page(&lp1_json["result"]);
    let leg_cursor = leg_cursor_opt.expect("legacy notes.find must paginate");
    let leg_more = json!({
        "jsonrpc": "2.0",
        "id": 31,
        "method": "tools/call",
        "params": {"name": "reply_more", "arguments": {"cursor": leg_cursor}}
    })
    .to_string();
    let (bob_leg_steal, _) = server.post_legacy(bob_bearer, &[], &leg_more);
    let bob_leg_val: Value = serde_json::from_str(&bob_leg_steal.body).unwrap();
    assert_eq!(bob_leg_val["result"]["isError"], true, "{bob_leg_val}");
    assert!(!bob_leg_steal.body.contains("alpha-beta-gamma"));
    let (alice_leg_p2, _) = server.post_legacy(alice_bearer, &[], &leg_more);
    let alice_leg_val: Value = serde_json::from_str(&alice_leg_p2.body).unwrap();
    assert_eq!(alice_leg_val["result"]["isError"], false, "{alice_leg_val}");

    // 2. Scope isolation: Bob (different seat), Alice with different OAuth scope, Alice with
    //    different issuer, and Alice at a different place are ALL refused with 0 door calls.
    let iso_mark = spy.asked().len();
    let more_first = current_msg(
        50,
        "tools/call",
        json!({"name": "reply_more", "arguments": {"cursor": first_cursor}}),
    );
    let (bob_steal, _) = server.post_json(
        bob_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_first,
    );
    assert_eq!(bob_steal.status, 200, "{}", bob_steal.body);
    let bob_val: Value = serde_json::from_str(&bob_steal.body).unwrap();
    assert_eq!(bob_val["result"]["isError"], true);
    assert!(
        bob_val["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("reply_more.refused")
    );
    assert!(!bob_steal.body.contains("alpha-beta-gamma"));
    assert!(spy.asked()[iso_mark..].is_empty());

    for (label, iss, sc, pl, tok) in [
        (
            "different scope",
            ISSUER,
            "notes.write",
            &home.place,
            alice_other_scope_bearer,
        ),
        (
            "different issuer",
            OTHER_ISSUER,
            "notes.read",
            &home.place,
            alice_other_issuer_bearer,
        ),
        (
            "different place",
            ISSUER,
            "notes.read",
            &other_place,
            alice_other_place_bearer,
        ),
    ] {
        let mut other_seats = BTreeMap::new();
        other_seats.insert(
            (iss.into(), "alice".into(), sc.into()),
            make_seat(
                &spy.door,
                Forms::walked(&host_home::linked::linked().forms),
                iss,
                "alice",
                sc,
                &alice,
                pl,
                Replies::new(700),
            ),
        );
        let other_srv = RunningServer::start(
            home.door.clone(),
            home.place.clone(),
            iss,
            sc,
            false,
            other_seats,
        );
        other_srv.add_token(iss, tok, "alice", sc);
        let m = spy.asked().len();
        let (resp, _) = other_srv.post_json(
            tok,
            &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
            &more_first,
        );
        assert_eq!(resp.status, 200, "{label}: {}", resp.body);
        let val: Value = serde_json::from_str(&resp.body).unwrap();
        assert_eq!(val["result"]["isError"], true, "{label}: {val}");
        assert!(
            val["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("reply_more.refused"),
            "{label}: {val}"
        );
        assert!(!resp.body.contains("alpha-beta-gamma"), "{label}");
        assert!(spy.asked()[m..].is_empty(), "{label} touched node");
    }

    // 3. Fresh token admission on every page: revoked or expired token fails 401, 0 door calls.
    {
        let mut guard = server.books.lock().unwrap();
        guard
            .tokens
            .get_mut(&(ISSUER.into(), alice_bearer.into()))
            .unwrap()
            .revoked = true;
    }
    let rev_mark = spy.asked().len();
    let (revoked_resp, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_first,
    );
    assert_eq!(revoked_resp.status, 401, "{}", revoked_resp.body);
    assert!(spy.asked()[rev_mark..].is_empty());

    {
        let mut guard = server.books.lock().unwrap();
        guard
            .tokens
            .get_mut(&(ISSUER.into(), alice_bearer.into()))
            .unwrap()
            .revoked = false;
    }
    *server.clock.lock().unwrap() = NOW + 600;
    let (exp_resp, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_first,
    );
    assert_eq!(exp_resp.status, 401, "{}", exp_resp.body);
    assert!(spy.asked()[rev_mark..].is_empty());
    *server.clock.lock().unwrap() = NOW;

    // 4. Bounded reply store eviction (HELD_REPLIES = 8): 9 newer paged calls evict the oldest.
    for i in 0..=HELD_REPLIES {
        let body = current_msg(
            60 + i as i64,
            "tools/call",
            json!({
                "name": "notes.find",
                "arguments": {"args": {"words": "cedar", "kind": null, "count": null}}
            }),
        );
        let (r, _) = server.post_json(
            alice_bearer,
            &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.find")],
            &body,
        );
        assert_eq!(r.status, 200);
    }
    let (evicted_resp, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_first,
    );
    assert_eq!(evicted_resp.status, 200, "{}", evicted_resp.body);
    let evicted_val: Value = serde_json::from_str(&evicted_resp.body).unwrap();
    assert_eq!(evicted_val["result"]["isError"], true);
    assert!(
        evicted_val["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("reply_more.refused")
    );

    // 5. Live governing Gate grant revocation between page 1 and page 2 (bearer token stays
    //    valid!): page 2 MUST be refused for both current and legacy cursors without leaking!
    let (grant_p1, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.find")],
        &find_body,
    );
    assert_eq!(grant_p1.status, 200);
    let grant_cursor = page(&serde_json::from_str::<Value>(&grant_p1.body).unwrap()["result"])
        .0
        .unwrap();
    home.take_back(&alice_grant);

    let more_grant = current_msg(
        90,
        "tools/call",
        json!({"name": "reply_more", "arguments": {"cursor": grant_cursor}}),
    );
    let (revoked_grant_resp, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_grant,
    );
    assert_eq!(
        revoked_grant_resp.status, 200,
        "{}",
        revoked_grant_resp.body
    );
    let revoked_grant_val: Value = serde_json::from_str(&revoked_grant_resp.body).unwrap();
    assert_eq!(
        revoked_grant_val["result"]["isError"], true,
        "{revoked_grant_val}"
    );
    assert!(
        revoked_grant_val["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("reply_more.refused"),
        "{revoked_grant_val}"
    );
    assert!(!revoked_grant_resp.body.contains("alpha-beta-gamma"));

    // Legacy cursor also refused when Alice's Gate grant is revoked!
    let (leg_rev_resp, _) = server.post_legacy(alice_bearer, &[], &leg_more);
    let leg_rev_val: Value = serde_json::from_str(&leg_rev_resp.body).unwrap();
    assert_eq!(leg_rev_val["result"]["isError"], true, "{leg_rev_val}");
    assert!(!leg_rev_resp.body.contains("alpha-beta-gamma"));

    // 6. Live source visibility loss between page 1 and page 2 (BOTH bearer token AND governing
    //    Gate grant stay valid!): archiving the note refuses page 2!
    alice_grant = home.give(alice.holder(), &["memory.read", "notes.find"]);
    let (vis_p1, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.find")],
        &find_body,
    );
    assert_eq!(vis_p1.status, 200);
    let vis_cursor = page(&serde_json::from_str::<Value>(&vis_p1.body).unwrap()["result"])
        .0
        .unwrap();
    home.owner("memory.archive", cedar_note_key);

    let more_vis = current_msg(
        91,
        "tools/call",
        json!({"name": "reply_more", "arguments": {"cursor": vis_cursor}}),
    );
    let (lost_vis_resp, _) = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_vis,
    );
    assert_eq!(lost_vis_resp.status, 200, "{}", lost_vis_resp.body);
    let lost_vis_val: Value = serde_json::from_str(&lost_vis_resp.body).unwrap();
    assert_eq!(lost_vis_val["result"]["isError"], true, "{lost_vis_val}");
    assert!(
        lost_vis_val["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("reply_more.refused"),
        "{lost_vis_val}"
    );
    assert!(!lost_vis_resp.body.contains("alpha-beta-gamma"));
    let _ = alice_grant;

    // 7. Write tool paging NEVER re-executes the write on `reply_more`, yet STILL rechecks
    //    governing grant and created-row visibility!
    let w1_mark = spy.asked().len();
    let create_body_1 = current_msg(
        100,
        "tools/call",
        json!({
            "name": "notes.create",
            "arguments": {"args": seat_note_args("WritePagedOne", "write-paged-one-marker")}
        }),
    );
    let (w1_resp, _) = server.post_json(
        bob_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.create")],
        &create_body_1,
    );
    assert_eq!(w1_resp.status, 200, "{}", w1_resp.body);
    assert_eq!(verb_calls(&spy.asked()[w1_mark..], "notes.create"), 1);
    let w1_json: Value = serde_json::from_str(&w1_resp.body).unwrap();
    assert_eq!(w1_json["result"]["isError"], false, "{w1_json}");
    let (mut w_cur, mut w_full) = page(&w1_json["result"]);
    assert!(
        w_cur.is_some(),
        "notes.create under budget 388 must paginate"
    );

    let w1_more_mark = spy.asked().len();
    let mut w_id = 101;
    while let Some(handle) = w_cur {
        let more_w = current_msg(
            w_id,
            "tools/call",
            json!({"name": "reply_more", "arguments": {"cursor": handle}}),
        );
        let (wm, _) = server.post_json(
            bob_bearer,
            &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
            &more_w,
        );
        assert_eq!(wm.status, 200, "{}", wm.body);
        let wmv: Value = serde_json::from_str(&wm.body).unwrap();
        assert_eq!(wmv["result"]["isError"], false, "{wmv}");
        let (next, part) = page(&wmv["result"]);
        w_full.push_str(&part);
        w_cur = next;
        w_id += 1;
    }
    assert_eq!(
        verb_calls(&spy.asked()[w1_more_mark..], "notes.create"),
        0,
        "reply_more must NEVER re-execute a write verb"
    );
    let decoded_w1: Value = serde_json::from_str(&w_full).unwrap();
    assert_eq!(decoded_w1["answer"], "done", "{decoded_w1}");
    let count_w1 = home.owner(
        "notes.find",
        json!({"words": "write-paged-one-marker", "kind": null, "count": null}),
    );
    assert_eq!(count_w1.as_array().unwrap().len(), 1);

    // Revoke Bob's `notes.create` grant between page 1 and page 2 -> page 2 refused, 0 writes!
    let create_body_2 = current_msg(
        120,
        "tools/call",
        json!({
            "name": "notes.create",
            "arguments": {"args": seat_note_args("WritePagedTwo", "write-paged-two-marker")}
        }),
    );
    let (w2_resp, _) = server.post_json(
        bob_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.create")],
        &create_body_2,
    );
    let w2_cursor = page(&serde_json::from_str::<Value>(&w2_resp.body).unwrap()["result"])
        .0
        .unwrap();
    home.take_back(&bob_grant);
    let w2_mark = spy.asked().len();
    let more_w2 = current_msg(
        121,
        "tools/call",
        json!({"name": "reply_more", "arguments": {"cursor": w2_cursor}}),
    );
    let (w2_refused, _) = server.post_json(
        bob_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_w2,
    );
    let w2_val: Value = serde_json::from_str(&w2_refused.body).unwrap();
    assert_eq!(w2_val["result"]["isError"], true, "{w2_val}");
    assert!(
        w2_val["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("reply_more.refused"),
        "{w2_val}"
    );
    assert_eq!(verb_calls(&spy.asked()[w2_mark..], "notes.create"), 0);

    // Re-grant Bob, cut a new paged `notes.create`, archive the created note before page 2 ->
    // page 2 refused via read-only row probe, 0 write re-execution!
    bob_grant = home.give(bob.holder(), &["memory.read", "notes.find", "notes.create"]);
    let create_body_3 = current_msg(
        130,
        "tools/call",
        json!({
            "name": "notes.create",
            "arguments": {"args": seat_note_args("WritePagedThree", "write-paged-three-marker")}
        }),
    );
    let (w3_resp, _) = server.post_json(
        bob_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "notes.create")],
        &create_body_3,
    );
    let w3_cursor = page(&serde_json::from_str::<Value>(&w3_resp.body).unwrap()["result"])
        .0
        .unwrap();
    let w3_found = home.owner(
        "notes.find",
        json!({"words": "write-paged-three-marker", "kind": null, "count": null}),
    );
    let w3_key = w3_found[0]["note"]["key"].clone();
    home.owner("memory.archive", w3_key);
    let w3_mark = spy.asked().len();
    let more_w3 = current_msg(
        131,
        "tools/call",
        json!({"name": "reply_more", "arguments": {"cursor": w3_cursor}}),
    );
    let (w3_refused, _) = server.post_json(
        bob_bearer,
        &[("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")],
        &more_w3,
    );
    let w3_val: Value = serde_json::from_str(&w3_refused.body).unwrap();
    assert_eq!(w3_val["result"]["isError"], true, "{w3_val}");
    assert!(
        w3_val["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("reply_more.refused"),
        "{w3_val}"
    );
    assert_eq!(verb_calls(&spy.asked()[w3_mark..], "notes.create"), 0);
    let _ = bob_grant;
}

#[test]
fn chunked_transfer_encoding_and_proxy_framing() {
    let home = Home::with(&["talk", "notes"]);
    home.never_ask();
    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.find"]);
    home.note(
        "observation",
        "ChunkedProxyNote",
        "chunked-café-marker",
        &[],
    );
    let spy = Between::new(&home.seats, |_| None);

    let alice_bearer = "bearer-chunked-proxy-alice-secret";
    let all_bearers = [alice_bearer];
    let mut seats = BTreeMap::new();
    seats.insert(
        (ISSUER.into(), "alice".into(), "notes.read".into()),
        make_seat(
            &spy.door,
            Forms::walked(&host_home::linked::linked().forms),
            ISSUER,
            "alice",
            "notes.read",
            &alice,
            &home.place,
            Replies::new(8_000),
        ),
    );
    let server = RunningServer::start(
        home.door.clone(),
        home.place.clone(),
        ISSUER,
        "notes.read",
        false,
        seats,
    );
    server.add_token(ISSUER, alice_bearer, "alice", "notes.read");
    let host = server.host_header();
    let auth = format!("Bearer {alice_bearer}");

    let encode_chunks = |parts: &[&[u8]], ext: &str| -> Vec<u8> {
        let mut out = Vec::new();
        for part in parts {
            assert!(!part.is_empty());
            out.extend_from_slice(format!("{:x}{ext}\r\n", part.len()).as_bytes());
            out.extend_from_slice(part);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b"0\r\n\r\n");
        out
    };

    let build_chunked_head = |te_value: &str, extra: &str| -> String {
        format!(
            "POST /mcp HTTP/1.1\r\n\
             Host: {host}\r\n\
             Origin: {ORIGIN_OK}\r\n\
             Content-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\n\
             Authorization: {auth}\r\n\
             MCP-Protocol-Version: {REVISION}\r\n\
             Transfer-Encoding: {te_value}\r\n\
             {extra}\r\n"
        )
    };

    // 1. Valid single-chunk and multi-chunk POST /mcp (including case-insensitive CHUNKED and
    //    multi-byte UTF-8 split across chunks) -> 200 with full authenticated MCP JSON-RPC dispatch.
    let list_body = current_msg(1, "tools/list", json!({}));
    {
        let mut wire = build_chunked_head("chunked", "Mcp-Method: tools/list\r\n").into_bytes();
        wire.extend_from_slice(&encode_chunks(&[list_body.as_bytes()], ""));
        let (resp, eof) = server.send_wire(&wire);
        assert_eq!(resp.status, 200, "single-chunk tools/list: {}", resp.body);
        assert!(eof);
        let body: Value = serde_json::from_str(&resp.body).unwrap();
        assert_eq!(body["id"], 1);
        assert!(body["result"]["tools"].is_array(), "{body}");
        assert_clean_transport_headers(&resp, &spy.asked(), &all_bearers);
    }

    let find_body = current_msg(
        2,
        "tools/call",
        json!({"name": "notes.find", "arguments": {"args": {"words": "chunked-café-marker", "kind": null, "count": null}}}),
    );
    let find_bytes = find_body.as_bytes();
    // Split right in the middle of the 2-byte UTF-8 sequence for 'é' (0xc3 0xa9).
    let cafe_pos = find_bytes
        .windows(2)
        .position(|w| w == "é".as_bytes())
        .unwrap()
        + 1;
    let multi_chunks = encode_chunks(
        &[
            &find_bytes[..17],
            &find_bytes[17..cafe_pos],
            &find_bytes[cafe_pos..cafe_pos + 11],
            &find_bytes[cafe_pos + 11..],
        ],
        ";ext=1",
    );
    {
        let mut wire = build_chunked_head(
            "CHUNKED",
            "Mcp-Method: tools/call\r\nMcp-Name: notes.find\r\n",
        )
        .into_bytes();
        wire.extend_from_slice(&multi_chunks);
        let (resp, eof) = server.send_wire(&wire);
        assert_eq!(resp.status, 200, "multi-chunk CHUNKED find: {}", resp.body);
        assert!(eof);
        let body: Value = serde_json::from_str(&resp.body).unwrap();
        assert_eq!(body["id"], 2);
        assert_eq!(body["result"]["isError"], false, "{body}");
        assert!(
            body["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("ChunkedProxyNote"),
            "{body}"
        );
        assert_clean_transport_headers(&resp, &spy.asked(), &all_bearers);
    }

    // 2. Multi-chunk split across arbitrary 1-byte TCP write boundaries (crossing chunk header,
    //    hex size, CRLF, payload, and terminator) -> 200.
    {
        let mut wire = build_chunked_head(
            "chunked",
            "Mcp-Method: tools/call\r\nMcp-Name: notes.find\r\n",
        )
        .into_bytes();
        wire.extend_from_slice(&multi_chunks);
        let mut stream = server.connect();
        stream.set_nodelay(true).unwrap();
        for byte in &wire {
            stream.write_all(std::slice::from_ref(byte)).unwrap();
            stream.flush().unwrap();
            thread::yield_now();
        }
        let (resp, eof) = read_http_response_and_eof(&mut stream);
        assert_eq!(resp.status, 200, "1-byte TCP chunked write: {}", resp.body);
        assert!(eof);
        let body: Value = serde_json::from_str(&resp.body).unwrap();
        assert_eq!(body["id"], 2);
        assert_eq!(body["result"]["isError"], false, "{body}");
        assert!(
            body["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("ChunkedProxyNote"),
            "{body}"
        );
        assert_clean_transport_headers(&resp, &spy.asked(), &all_bearers);
    }

    // Security invariants on chunked requests: Mcp-Session-Id -> 400 and duplicate JSON keys -> 400.
    {
        let mut session_wire =
            build_chunked_head("chunked", "Mcp-Session-Id: sess-1\r\n").into_bytes();
        session_wire.extend_from_slice(&encode_chunks(&[list_body.as_bytes()], ""));
        let (resp, eof) = server.send_wire(&session_wire);
        assert_eq!(resp.status, 400, "chunked + Mcp-Session-Id: {}", resp.body);
        assert!(eof);

        let dup_keys = concat!(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","method":"server/discover","#,
            r#""params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
            r#""io.modelcontextprotocol/clientCapabilities":{}}}}"#,
        );
        let mut dup_wire = build_chunked_head("chunked", "").into_bytes();
        dup_wire.extend_from_slice(&encode_chunks(
            &[&dup_keys.as_bytes()[..32], &dup_keys.as_bytes()[32..]],
            "",
        ));
        let (resp, eof) = server.send_wire(&dup_wire);
        assert_eq!(
            resp.status, 400,
            "chunked duplicate JSON keys: {}",
            resp.body
        );
        assert!(eof);
    }

    // 4-8. Framing smuggling defenses, unsupported Transfer-Encoding, trailers, malformed chunks,
    //      non-UTF-8 chunked body, and truncated stream -> 0 access lookups, 0 vault calls.
    let reject_mark = spy.asked().len();
    server.books.lock().unwrap().clear_counts();
    let overlong_chunk_line = format!("{}\r\n", "0".repeat(130));
    let invalid_utf8_wire = {
        let mut w = build_chunked_head("chunked", "").into_bytes();
        w.extend_from_slice(b"2\r\n\xff\xfe\r\n0\r\n\r\n");
        w
    };
    for (label, wire, expected_status) in [
        // 4. Both Transfer-Encoding: chunked AND Content-Length -> 400.
        (
            "TE chunked + CL rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n{{}}"
            )
            .into_bytes(),
            400,
        ),
        (
            "CL + TE chunked rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n{{}}"
            )
            .into_bytes(),
            400,
        ),
        (
            "TE gzip + CL rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: gzip\r\nContent-Length: 2\r\n\r\n{{}}"
            )
            .into_bytes(),
            400,
        ),
        // 5. Duplicate Transfer-Encoding headers -> 400.
        (
            "duplicate TE chunked rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
            )
            .into_bytes(),
            400,
        ),
        (
            "duplicate TE gzip + chunked rejected 400",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
            )
            .into_bytes(),
            400,
        ),
        // 6. Non-chunked / stacked Transfer-Encoding -> 501.
        (
            "stacked TE gzip, chunked rejected 501",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n"
            )
            .into_bytes(),
            501,
        ),
        (
            "TE gzip rejected 501",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: gzip\r\n\r\n0\r\n\r\n"
            )
            .into_bytes(),
            501,
        ),
        (
            "TE chunked, chunked rejected 501",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: chunked, chunked\r\n\r\n0\r\n\r\n"
            )
            .into_bytes(),
            501,
        ),
        (
            "TE deflate rejected 501",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: deflate\r\n\r\n0\r\n\r\n"
            )
            .into_bytes(),
            501,
        ),
        (
            "TE empty rejected 501",
            format!(
                "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nTransfer-Encoding: \r\n\r\n0\r\n\r\n"
            )
            .into_bytes(),
            501,
        ),
        // 7. Non-empty trailing headers after `0\r\n` -> 400.
        (
            "non-empty trailer after 0 chunk rejected 400",
            format!("{}0\r\nX-Trailer: 1\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        // 8. Malformed chunk-size lines, oversized hex, missing CRLF, bare LF, non-UTF-8 -> 400.
        (
            "malformed hex chunk size rejected 400",
            format!("{}zz\r\n{{}}\r\n0\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        (
            "negative chunk size rejected 400",
            format!("{}-2\r\n{{}}\r\n0\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        (
            "plus-prefixed chunk size rejected 400",
            format!("{}+2\r\n{{}}\r\n0\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        (
            "0x-prefixed chunk size rejected 400",
            format!("{}0x2\r\n{{}}\r\n0\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        (
            "leading space chunk size rejected 400",
            format!("{} 2\r\n{{}}\r\n0\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        (
            "trailing space chunk size rejected 400",
            format!("{}2 \r\n{{}}\r\n0\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        (
            "oversized hex fffffffffffffffff rejected 400",
            format!(
                "{}fffffffffffffffff\r\n",
                build_chunked_head("chunked", "")
            )
            .into_bytes(),
            400,
        ),
        (
            "overlong chunk size line rejected 400",
            format!(
                "{}{overlong_chunk_line}",
                build_chunked_head("chunked", "")
            )
            .into_bytes(),
            400,
        ),
        (
            "missing CRLF after chunk data rejected 400",
            format!("{}2\r\n{{}}XX0\r\n\r\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        (
            "bare LF in chunked body rejected 400",
            format!("{}2\n{{}}\n0\n\n", build_chunked_head("chunked", "")).into_bytes(),
            400,
        ),
        ("non-UTF-8 chunked body rejected 400", invalid_utf8_wire, 400),
    ] {
        let (resp, eof) = server.send_wire(&wire);
        assert_eq!(resp.status, expected_status, "{label}: {}", resp.body);
        assert!(eof, "{label}");
        assert_clean_transport_headers(&resp, &spy.asked()[reject_mark..], &all_bearers);
    }

    // Truncated chunked stream (peer closes write mid-chunk) -> 400, 0 lookups, 0 vault calls.
    {
        let mut stream = server.connect();
        let partial = format!("{}10\r\n{{\"partial\":", build_chunked_head("chunked", ""));
        stream.write_all(partial.as_bytes()).unwrap();
        stream.flush().unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let (resp, eof) = read_http_response_and_eof(&mut stream);
        assert_eq!(resp.status, 400, "truncated chunked stream: {}", resp.body);
        assert!(eof);
        assert_clean_transport_headers(&resp, &spy.asked()[reject_mark..], &all_bearers);
    }
    assert!(spy.asked()[reject_mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);

    // 3 & 9. Enforce tight live mcp.http_body_bytes=200 and mcp.http_io_ms=200 on chunked bodies.
    let orig_snapshot = home.owner("setting.read", json!(LEAD_DEFAULTS_KEY));
    let mut overridden = orig_snapshot["value"].clone();
    overridden["Map"]["mcp"]["Map"]["http_body_bytes"] = json!({"Int": 200});
    overridden["Map"]["mcp"]["Map"]["http_io_ms"] = json!({"Int": 200});
    home.set(LEAD_DEFAULTS_KEY, overridden);

    let lim_mark = spy.asked().len();
    server.books.lock().unwrap().clear_counts();

    // 3a. Single chunk declaring 201 bytes (0xc9) -> 413 immediately WITHOUT sending chunk data.
    {
        let mut stream = server.connect();
        let head_and_size = format!("{}c9\r\n", build_chunked_head("chunked", ""));
        stream.write_all(head_and_size.as_bytes()).unwrap();
        stream.flush().unwrap();
        let (resp, eof) = read_http_response_and_eof(&mut stream);
        assert_eq!(resp.status, 413, "single oversized chunk: {}", resp.body);
        assert!(eof);
        assert_clean_transport_headers(&resp, &spy.asked()[lim_mark..], &all_bearers);
    }

    // 3b. Cumulative multi-chunk size (150 + 51 = 201 > 200) -> 413 BEFORE sending chunk 2 bytes.
    {
        let mut stream = server.connect();
        let chunk1 = "a".repeat(150);
        let wire = format!(
            "{}96\r\n{chunk1}\r\n33\r\n",
            build_chunked_head("chunked", "")
        );
        stream.write_all(wire.as_bytes()).unwrap();
        stream.flush().unwrap();
        let (resp, eof) = read_http_response_and_eof(&mut stream);
        assert_eq!(
            resp.status, 413,
            "cumulative oversized chunked body: {}",
            resp.body
        );
        assert!(eof);
        assert_clean_transport_headers(&resp, &spy.asked()[lim_mark..], &all_bearers);
    }

    // 9. Stalled incomplete chunk body hits mcp.http_io_ms=200 deadline -> 408 well under 2s.
    {
        let started = Instant::now();
        let mut stream = server.connect();
        let stalled = format!("{}10\r\nhello", build_chunked_head("chunked", ""));
        stream.write_all(stalled.as_bytes()).unwrap();
        stream.flush().unwrap();
        let (resp, eof) = read_http_response_and_eof(&mut stream);
        let elapsed = started.elapsed();
        assert_eq!(resp.status, 408, "stalled chunked body: {}", resp.body);
        assert!(eof);
        assert!(
            elapsed < Duration::from_secs(2),
            "stalled chunked body must honor http_io_ms=200, took {elapsed:?}"
        );
        assert_clean_transport_headers(&resp, &spy.asked()[lim_mark..], &all_bearers);
    }

    assert!(spy.asked()[lim_mark..].is_empty());
    assert_eq!(server.books.lock().unwrap().lookups, 0);
}
