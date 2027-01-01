//! Live HTTP/1.1 framing, admission and paging against the loopback server.
//! Observe signed dispatch at the seat door separately from the Owner's live settings reads.

use crate::mcp_http_access::{Books, ISSUER, NOW, Registry, Seats};
use crate::mcp_wire::{
    HttpReply, REVISION, connect, current_msg, current_msg_with_caps, finish_pages, one_reply,
    request, success,
};
use host_mcp::http::{
    DEFAULT_HTTP_BODY_BYTES, DEFAULT_HTTP_HEADER_BYTES, Limits, LoopbackServer, Resource,
};
use host_mcp::{DoorStart, HELD_REPLIES, PROTOCOL_VERSIONS, Replies, START_FIELD, Server};
use host_node::door;
use host_node::forms::Forms;
use proofs_host::between::Between;
use proofs_host::mcp::page;
use proofs_host::program::{Home, Seat as LabSeat, note, task, wait_within, with, world};
use serde_json::{Value, json};
use std::io::{self, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const METADATA: &str = "/.well-known/oauth-protected-resource";
const OTHER_ISSUER: &str = "https://other-issuer.example.test";
const ORIGIN_OK: &str = "https://client.example.test";
const EVENTS_EXT: &str = "io.modelcontextprotocol/events";
const LEAD_DEFAULTS_KEY: &str = "talk.lead.defaults";
const CLIENT_TIMEOUT: Duration = Duration::from_secs(10);

fn seat_note_args(title: &str, text: &str) -> Value {
    with(
        &note("observation", title, text, &[]),
        json!({"source": "Observed"}),
    )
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

type Entry<'a> = (&'a str, &'a str, &'a LabSeat, Replies);

struct RunningServer {
    addr: SocketAddr,
    resource: Resource,
    clock: Arc<Mutex<u64>>,
    books: Arc<Mutex<Books>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<Seats>>,
}

impl RunningServer {
    fn start<'a>(home: &Home, spy: &Between, entries: impl IntoIterator<Item = Entry<'a>>) -> Self {
        Self::at(
            home,
            spy,
            (ISSUER, "notes.read", &home.place),
            METADATA,
            entries,
        )
    }

    fn at<'a>(
        home: &Home,
        spy: &Between,
        (issuer, scope, seat_place): (&str, &str, &Value),
        metadata_path: &str,
        entries: impl IntoIterator<Item = Entry<'a>>,
    ) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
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
        let mut proxy = Registry::default();
        for (subject, bearer, seat, replies) in entries {
            let server = Server {
                door: spy.door.clone(),
                key: Some(seat.key()),
                folder: Some(seat.folder.clone()),
                place: Some(seat_place.to_string()),
                forms: Forms::walked(&host_home::linked::linked().forms),
            };
            proxy.issue(&resource, subject, bearer, server, replies);
        }
        let books = proxy.books.clone();
        let owner_door = home.door.clone();
        let place = home.place.clone();
        let stop = Arc::new(AtomicBool::new(false));

        let clock_bg = clock.clone();
        let stop_bg = stop.clone();
        let thread = thread::spawn(move || {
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

    fn stop_and_take_seats(mut self) -> Seats {
        self.stop.store(true, Ordering::Release);
        self.thread.take().unwrap().join().unwrap()
    }

    #[track_caller]
    fn no_admission(&self) {
        self.books.lock().unwrap().no_admission();
    }

    fn connect(&self) -> TcpStream {
        connect(self.addr, CLIENT_TIMEOUT).unwrap()
    }

    fn truncated(&self, raw: &str) -> HttpReply {
        let mut stream = self.connect();
        stream.write_all(raw.as_bytes()).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        one_reply(stream)
    }

    fn send_wire(&self, wire: &[u8]) -> HttpReply {
        let mut stream = self.connect();
        stream.write_all(wire).unwrap();
        stream.flush().unwrap();
        one_reply(stream)
    }

    fn send_raw(
        &self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> HttpReply {
        self.send_wire(request(method, target, headers, body).as_bytes())
    }

    fn post_json(&self, bearer: &str, extra: &[(&str, &str)], body: &str) -> HttpReply {
        let mut headers = vec![("MCP-Protocol-Version", REVISION)];
        headers.extend_from_slice(extra);
        self.post_legacy(bearer, &headers, body)
    }

    fn post_legacy(&self, bearer: &str, extra: &[(&str, &str)], body: &str) -> HttpReply {
        let host = self.addr.to_string();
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

fn verb_calls(asked: &[Value], verb: &str) -> usize {
    asked
        .iter()
        .filter(|v| {
            v.get("method").and_then(Value::as_str) == Some("call")
                && v.pointer("/params/verb").and_then(Value::as_str) == Some(verb)
        })
        .count()
}

#[track_caller]
fn assert_clean_transport_headers(resp: &HttpReply, asked: &[Value], bearers: &[&str]) {
    assert_eq!(
        resp.header("Connection"),
        Some("close"),
        "{:?}",
        resp.headers
    );
    for name in [
        "Mcp-Session-Id",
        "Set-Cookie",
        "Access-Control-Allow-Origin",
    ] {
        assert!(resp.header(name).is_none(), "{name} in {:?}", resp.headers);
    }
    if let Some(ct) = resp.header("Content-Type") {
        assert!(
            !ct.to_ascii_lowercase().contains("text/event-stream"),
            "{ct}"
        );
    }
    for bearer in bearers {
        assert!(!resp.body.contains(bearer));
        for (k, v) in &resp.headers {
            assert!(
                !k.contains(bearer) && !v.contains(bearer),
                "bearer leaked to header"
            );
        }
        for req in asked {
            assert!(
                !req.to_string().contains(bearer),
                "bearer leaked to seat door"
            );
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

    let defaults_snapshot = home.owner("setting.read", json!(LEAD_DEFAULTS_KEY));
    let unset_limits = Limits::from_lead_defaults(&defaults_snapshot).unwrap();
    assert_eq!(unset_limits.header_bytes(), Some(DEFAULT_HTTP_HEADER_BYTES));
    assert_eq!(unset_limits.body_bytes(), Some(DEFAULT_HTTP_BODY_BYTES));
    assert_eq!(unset_limits.io_ms(), None);

    // Missing mcp group fails closed before accepting traffic.
    let mut without_mcp = defaults_snapshot["value"].clone();
    without_mcp["Map"].as_object_mut().unwrap().remove("mcp");
    assert!(Limits::from_lead_defaults(&without_mcp).is_err());

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let bound = listener.local_addr().unwrap();
    let local = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let resource = |addr: SocketAddr| Resource {
        endpoint: format!("http://{addr}/mcp"),
        metadata_url: format!("http://{addr}{METADATA}"),
        origins: vec![ORIGIN_OK.into()],
        issuer: ISSUER.into(),
        scope: "notes.read".into(),
    };
    for bad in [
        SocketAddr::from((Ipv4Addr::UNSPECIFIED, bound.port())),
        local(0),
    ] {
        assert!(LoopbackServer::new(bad, listener.try_clone().unwrap(), resource(bound)).is_err());
    }
    assert!(LoopbackServer::from_listeners(bound, vec![], resource(bound)).is_err());
    let mut wildcard = resource(bound);
    wildcard.origins.push("*".into());
    assert!(LoopbackServer::new(bound, listener, wildcard).is_err());
    if let Ok(wild) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)) {
        let addr = local(wild.local_addr().unwrap().port());
        assert!(LoopbackServer::new(addr, wild, resource(addr)).is_err());
    }

    let spy = Between::new(&home.seats, |_| None);
    let alice_bearer = "bearer-one-post-alice-01";
    let bob_bearer = "bearer-one-post-bob-02";
    let all_bearers = [alice_bearer, bob_bearer];

    let exposed = Replies::new(8_000).giving_start(true).with_exposed_tools([
        "notes.find",
        "notes.create",
        "tasks.create",
    ]);
    let server = RunningServer::start(
        &home,
        &spy,
        [
            ("alice", alice_bearer, &alice, exposed),
            ("bob", bob_bearer, &bob, Replies::new(8_000)),
        ],
    );
    let host = server.addr.to_string();

    let discover = current_msg(1, "server/discover", json!({}));
    {
        let pad = "h".repeat(20_000);
        let padded = format!("{}{discover}", " ".repeat(1_100_000));
        for (body, extra) in [(&discover, Some(("X-Pad", pad.as_str()))), (&padded, None)] {
            let len = body.len().to_string();
            let mut headers = vec![("Host", host.as_str()), ("Origin", ORIGIN_OK)];
            headers.extend(extra);
            headers.extend([
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
                ("Content-Length", &len),
            ]);
            server.send_raw("POST", "/mcp", &headers, body).check(200);
        }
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
        let slow_resp = one_reply(slow);
        slow_resp.check(200);
    }

    let mark = spy.asked().len();
    server.books.lock().unwrap().clear_counts();
    let meta = server.send_raw(
        "GET",
        "/.well-known/oauth-protected-resource",
        &[("Host", &host), ("Accept", "application/json")],
        "",
    );
    meta.check(200);

    assert_clean_transport_headers(&meta, &spy.asked()[mark..], &all_bearers);
    let meta_json = meta.json();
    assert_eq!(meta_json["resource"], server.resource.endpoint);
    assert_eq!(meta_json["authorization_servers"], json!([ISSUER]));
    assert_eq!(meta_json["bearer_methods_supported"], json!(["header"]));
    assert!(spy.asked()[mark..].is_empty());
    server.no_admission();

    {
        let suffixed = RunningServer::at(
            &home,
            &spy,
            (ISSUER, "notes.read", &home.place),
            "/.well-known/oauth-protected-resource/mcp",
            [],
        );
        let sh = suffixed.addr.to_string();
        let smeta = suffixed.send_raw(
            "GET",
            "/.well-known/oauth-protected-resource/mcp",
            &[("Host", &sh), ("Accept", "application/json")],
            "",
        );
        smeta.check(200);

        assert_eq!(smeta.json()["resource"], suffixed.resource.endpoint);
    }

    let disc_len = discover.len().to_string();
    let disc = server.send_raw(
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
    disc.check(200);

    assert_eq!(disc.header("Content-Type"), Some("application/json"));
    assert_clean_transport_headers(&disc, &spy.asked()[mark..], &all_bearers);
    let disc_json = disc.json();
    assert_eq!(disc_json["result"]["resultType"], "complete");
    assert_eq!(
        disc_json["result"]["supportedVersions"],
        all_served_versions()
    );
    assert!(spy.asked()[mark..].is_empty());
    server.no_admission();

    let signed_by_alice = |mark: usize| {
        let requests = spy.asked();
        let mut calls = requests[mark..]
            .iter()
            .filter(|req| req["method"] == "call")
            .peekable();
        assert!(calls.peek().is_some());
        assert!(calls.all(|req| req["params"]["as"]["key"] == alice_key));
    };
    let check_find = |reply: &HttpReply| {
        let result = &reply.ok()["result"];
        assert_eq!(result["isError"], false, "{result}");
        let content = &result["structuredContent"];
        assert!(content.get(START_FIELD).is_none());
        assert!(content["board"]["keyframe"].is_string());
        assert!(content["board"].get("delta").is_none());
    };
    let json_headers = |reply: &HttpReply| {
        assert_eq!(reply.header("Content-Type"), Some("application/json"));
        assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    };
    let find = json!({
        "name":"notes.find",
        "arguments":{"args":{"words":"cedar","kind":null,"count":null}}
    });
    let legacy = [("MCP-Protocol-Version", "2025-11-25")];
    let mark = spy.asked().len();
    let init = server.post_legacy(
        alice_bearer,
        &[],
        &json!({
            "jsonrpc":"2.0", "id":100, "method":"initialize",
            "params": {
                "protocolVersion":"2025-11-25", "capabilities":{},
                "clientInfo":{"name":"legacy-http-client","version":"1.0"}
            }
        })
        .to_string(),
    );
    json_headers(&init);
    assert_clean_transport_headers(&init, &spy.asked()[mark..], &all_bearers);
    let init = init.ok();
    assert_eq!(init["id"], 100);
    let result = &init["result"];
    assert_eq!(result["protocolVersion"], "2025-11-25");
    assert_eq!(result["serverInfo"]["name"], "oneiron");
    assert!(result["capabilities"]["tools"].is_object());
    assert!(
        !result["instructions"]
            .as_str()
            .unwrap()
            .contains(host_mcp::DOOR_START)
    );

    let initialized = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let reply = server.post_legacy(alice_bearer, &legacy, &initialized.to_string());
    reply.check(202);
    assert!(reply.body.is_empty());
    assert_clean_transport_headers(&reply, &spy.asked()[mark..], &all_bearers);
    let legacy_call = |id: i64, method: &str, params: Value| {
        let body = json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params});
        server.post_legacy(alice_bearer, &legacy, &body.to_string())
    };
    assert!(legacy_call(101, "tools/list", json!({})).ok()["result"]["tools"].is_array());
    check_find(&legacy_call(102, "tools/call", find.clone()));
    signed_by_alice(mark);

    // Each POST needs a full keyframe, even if the same client just received one.
    let mark = spy.asked().len();
    let find_body = current_msg(2, "tools/call", find);
    for name in ["=?base64?bm90ZXMuZmluZA==?=", "notes.find"] {
        let start = spy.asked().len();
        let headers = [("Mcp-Method", "tools/call"), ("Mcp-Name", name)];
        let reply = server.post_json(alice_bearer, &headers, &find_body);
        json_headers(&reply);
        assert_clean_transport_headers(&reply, &spy.asked()[start..], &all_bearers);
        check_find(&reply);
        signed_by_alice(start);
    }
    let cancelled = json!({
        "jsonrpc":"2.0", "method":"notifications/cancelled",
        "params":{"requestId":2,"_meta":{
            "io.modelcontextprotocol/protocolVersion":REVISION,
            "io.modelcontextprotocol/clientCapabilities":{}
        }}
    });
    let reply = server.post_json(
        alice_bearer,
        &[("Mcp-Method", "notifications/cancelled")],
        &cancelled.to_string(),
    );
    reply.check(202);
    assert!(reply.body.is_empty());
    assert_clean_transport_headers(&reply, &spy.asked()[mark..], &all_bearers);

    let events = |id, caps| {
        let body = current_msg_with_caps(id, "events/list", json!({}), caps);
        server
            .post_json(alice_bearer, &[("Mcp-Method", "events/list")], &body)
            .ok()
    };
    let enabled = events(3, json!({"extensions":{(EVENTS_EXT):{}}}));
    assert_eq!(enabled["result"]["resultType"], "complete");
    assert_eq!(events(4, json!({}))["error"]["code"], -32601);

    let mut partial_task = task("placeholder");
    partial_task.as_object_mut().unwrap().remove("line");
    let form = |id, caps| {
        let params = json!({"name":"tasks_create", "arguments":{"args":partial_task}});
        let body = current_msg_with_caps(id, "tools/call", params, caps);
        let headers = [("Mcp-Method", "tools/call"), ("Mcp-Name", "tasks_create")];
        server.post_json(alice_bearer, &headers, &body).ok()
    };
    let elicited = form(5, json!({"elicitation":{"form":{}}}));
    assert_eq!(elicited["result"]["resultType"], "input_required");
    assert_ne!(form(6, json!({}))["result"]["resultType"], "input_required");

    let bob_post = |body: &str, method, name: Option<&str>| {
        let len = body.len().to_string();
        let auth = format!("Bearer {bob_bearer}");
        let mut headers = vec![
            ("Host", host.as_str()),
            ("Origin", ORIGIN_OK),
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
            ("Content-Length", &len),
            ("Authorization", &auth),
            ("MCP-Protocol-Version", REVISION),
            ("Mcp-Method", method),
        ];
        if let Some(name) = name {
            headers.push(("Mcp-Name", name));
        }
        request("POST", "/mcp", &headers, body)
    };
    let create = |id, title: &str, words: &str| {
        let args = seat_note_args(title, words);
        let params = json!({"name":"notes.create", "arguments":{"args":args}});
        bob_post(
            &current_msg(id, "tools/call", params),
            "tools/call",
            Some("notes.create"),
        )
    };
    let writes = |mark: usize| verb_calls(&spy.asked()[mark..], "notes.create");
    let notes = |words: &str| {
        let query = json!({"words":words,"kind":null,"count":null});
        home.owner("notes.find", query).as_array().unwrap().len()
    };
    let mark = spy.asked().len();
    let list = bob_post(&current_msg(7, "tools/list", json!({})), "tools/list", None);
    let second = create(8, "PipelinedMustNotRun", "forbidden second dispatch");
    let pipelined = server.send_wire(format!("{list}{second}").as_bytes());
    assert_eq!(pipelined.ok()["id"], 7);
    assert_eq!(writes(mark), 0, "second pipelined request dispatched");
    assert_eq!(notes("PipelinedMustNotRun"), 0);

    let mark = spy.asked().len();
    let lost = create(9, "LostReplyOnce", "unique-lost-reply-marker");
    {
        let mut stream = server.connect();
        stream.write_all(lost.as_bytes()).unwrap();
        stream.shutdown(Shutdown::Read).unwrap();
        wait_within(CLIENT_TIMEOUT, "lost-reply notes.create dispatch", || {
            (writes(mark) > 0).then_some(())
        });
    }
    // The server handles one stream at a time, so the ping waits for the write to finish.
    server
        .send_raw("GET", METADATA, &[("Host", &host)], "")
        .check(200);
    assert_eq!(writes(mark), 1, "a lost reply must not trigger a retry");
    assert_eq!(notes("unique-lost-reply-marker"), 1);

    let seats_after = server.stop_and_take_seats();
    assert_eq!(
        seats_after[&(ISSUER.into(), "alice".into(), "notes.read".into())]
            .replies
            .door_start(),
        DoorStart::Unasked
    );
}

fn reader_server(bearer: &str) -> (Home, Between, RunningServer) {
    let home = Home::with(&["talk", "notes"]);
    home.never_ask();
    let alice = home.seat("alice");
    home.give(alice.holder(), &["memory.read", "notes.find"]);
    let spy = Between::new(&home.seats, |_| None);
    let server = RunningServer::start(
        &home,
        &spy,
        [("alice", bearer, &alice, Replies::new(8_000))],
    );
    (home, spy, server)
}

#[test]
fn unsigned_stops_before_read() {
    let alice_bearer = "bearer-unsigned-check-alice-secret";
    let (home, spy, server) = reader_server(alice_bearer);
    let all_bearers = [alice_bearer];
    let host = server.addr.to_string();
    let auth = format!("Bearer {alice_bearer}");

    let discover = current_msg(1, "server/discover", json!({}));
    let large_header = |body: &str| {
        server.send_raw(
            "POST",
            "/mcp",
            &[
                ("Host", &host),
                ("X-Pad", &"x".repeat(600)),
                ("Content-Type", "application/json"),
                ("Content-Length", &body.len().to_string()),
            ],
            body,
        )
    };
    large_header(&discover).check(200);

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
    large_header("{}").check(431);
    // Refuse the declared length before any bytes of the body arrive.
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 401\r\nAuthorization: {auth}\r\n\r\n"
    );
    server.send_wire(head.as_bytes()).check(413);
    let started = Instant::now();
    server
        .send_wire(b"POST /mcp HTTP/1.1\r\nHost: 127.0.0.1")
        .check(408);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(spy.asked()[lim_mark..].is_empty());
    server.no_admission();

    home.owner(
        "setting.clear",
        json!({"key": LEAD_DEFAULTS_KEY, "place": "Vault"}),
    );
    let restored =
        Limits::from_lead_defaults(&home.owner("setting.read", json!(LEAD_DEFAULTS_KEY))).unwrap();
    assert_eq!(restored.header_bytes(), Some(DEFAULT_HTTP_HEADER_BYTES));
    assert_eq!(restored.body_bytes(), Some(DEFAULT_HTTP_BODY_BYTES));
    assert_eq!(restored.io_ms(), None);
    large_header(&discover).check(200);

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
        let resp = server.send_raw(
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
        resp.check(401);

        let www = resp.header("WWW-Authenticate").unwrap();
        assert!(www.contains(&format!(
            "resource_metadata=\"{}\"",
            server.resource.metadata_url
        )));
        assert_clean_transport_headers(&resp, &spy.asked()[mark..], &all_bearers);
    }
    assert!(spy.asked()[mark..].is_empty());
    server.no_admission();

    let list_body = current_msg(10, "tools/list", json!({}));
    let list_len = list_body.len().to_string();

    let rejected = |resp: HttpReply, status, label: &str| {
        assert_eq!(resp.status, status, "{label}: {}", resp.body);

        let asked = spy.asked();
        assert_clean_transport_headers(&resp, &asked[mark..], &all_bearers);
        assert!(asked[mark..].is_empty(), "{label}");
        server.no_admission();
        resp
    };

    let host_header = ("Host", host.as_str());
    let bearer = ("Authorization", auth.as_str());
    let bare = [host_header];
    let signed = [host_header, bearer];
    let empty = [host_header, ("Content-Length", "0")];
    let metadata = "/.well-known/oauth-protected-resource";
    for (method, path, headers, status, allow) in [
        ("GET", "/mcp", &signed[..], 405, Some("POST")),
        ("DELETE", "/mcp", &signed, 405, Some("POST")),
        ("OPTIONS", "/mcp", &bare, 405, Some("POST")),
        ("POST", metadata, &empty, 405, Some("GET")),
        ("GET", "/sse", &bare, 404, None),
        ("POST", "/messages", &empty, 404, None),
    ] {
        let label = format!("{method} {path}");
        let resp = rejected(server.send_raw(method, path, headers, ""), status, &label);
        if let Some(value) = allow {
            assert_eq!(resp.header("Allow"), Some(value), "{label}");
        }
    }

    let json = ("Content-Type", "application/json");
    let len = ("Content-Length", list_len.as_str());
    let post = |headers: &[(&str, &str)], status| {
        let reply = server.send_raw("POST", "/mcp", headers, &list_body);
        let names = headers.iter().map(|h| h.0).collect::<Vec<_>>();
        rejected(reply, status, &names.join(", "));
    };
    let session = ("Mcp-Session-Id", "sess-123");
    let resume = ("Last-Event-ID", "99");
    let text = ("Content-Type", "text/plain");
    let sse = ("Accept", "text/event-stream");
    let gzip = ("Content-Encoding", "gzip");
    post(&[host_header, json, len, bearer, session], 400);
    post(&[host_header, json, len, bearer, resume], 400);
    post(&[host_header, json, sse, len, bearer], 406);
    post(&[host_header, len, bearer], 415);
    post(&[host_header, text, len, bearer], 415);
    post(&[host_header, json, gzip, len, bearer], 415);
    for origin in ["https://evil.example.test", "*"] {
        post(&[host_header, ("Origin", origin), json, len, bearer], 403);
    }

    let start = format!("POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n");
    let wire = format!("{start}Content-Length: 2\r\n\r\n{{}}");
    for (raw, status) in [
        (
            format!("{start}Transfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n"),
            501,
        ),
        (
            wire.replace(
                "Content-Length",
                "Transfer-Encoding: chunked\r\nContent-Length",
            ),
            400,
        ),
        (
            wire.replace("Content-Length", "Content-Length: 2\r\nContent-Length"),
            400,
        ),
        (format!("{start}\r\n"), 411),
        (wire.replace("HTTP/1.1", "HTTP/1.0"), 505),
        (wire.replacen("\r\n", "\n", 1), 400),
        (wire.replace("Host:", "Host :"), 400),
        (wire.replace("Content-Type", " folded\r\nContent-Type"), 400),
        (wire.replace("/mcp", &format!("http://{host}/mcp")), 400),
        (
            wire.replace("Content-Type", "Expect: 100-continue\r\nContent-Type"),
            417,
        ),
    ] {
        assert_ne!(raw, wire);
        rejected(server.send_wire(raw.as_bytes()), status, &raw);
    }

    let partial = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: 50\r\nAuthorization: {auth}\r\n\r\n{{\"partial\":"
    );
    rejected(server.truncated(&partial), 400, "truncated body");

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
        let resp = server.post_json(alice_bearer, &extra_hdrs, body);
        assert_eq!(resp.status, 400, "{label}: {}", resp.body);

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
        let mismatch = server.post_json(alice_bearer, &[], &bad_ver_body);
        mismatch.check(400);

        let len = bad_ver_body.len().to_string();
        let unsup = server.send_raw(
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
        unsup.check(400);
        let parsed = unsup.json();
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
    let param_resp = server.post_json(
        alice_bearer,
        &[
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", "notes.find"),
            ("Mcp-Param-Zone", "us-east"),
        ],
        &call_find,
    );
    param_resp.check(400);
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
    let alice_grant = home.give(alice.holder(), &["memory.read", "notes.find"]);
    let bob_grant = home.give(bob.holder(), &["memory.read", "notes.find", "notes.create"]);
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

    let server = RunningServer::start(
        &home,
        &spy,
        [
            ("alice", alice_bearer, &alice, Replies::new(700)),
            ("bob", bob_bearer, &bob, Replies::new(388)),
        ],
    );
    let call = |srv: &RunningServer, token: &str, id, name: &str, arguments: Value| {
        let params = json!({"name":name,"arguments":arguments});
        let body = current_msg(id, "tools/call", params);
        srv.post_json(
            token,
            &[("Mcp-Method", "tools/call"), ("Mcp-Name", name)],
            &body,
        )
    };
    let find_args = json!({"args":{"words":"cedar","kind":null,"count":null}});
    let find = |id| call(&server, alice_bearer, id, "notes.find", find_args.clone());
    let more = |srv: &RunningServer, token: &str, id, cursor: &str| {
        call(srv, token, id, "reply_more", json!({"cursor":cursor}))
    };
    let read_page = |reply| page(&success(reply)["result"]);
    let first_page = |reply| {
        let (cursor, text) = read_page(reply);
        (cursor.expect("the reply must paginate"), text)
    };
    let finish = |token: &str, mut id: i64, first: &str, full: String| {
        let headers = [("Mcp-Method", "tools/call"), ("Mcp-Name", "reply_more")];
        let decoded = finish_pages((Some(first.into()), full), &mut id, |body| {
            server.post_json(token, &headers, body)
        });
        assert_eq!(decoded["answer"], "done", "{decoded}");
        decoded
    };
    let refused = |reply: HttpReply| {
        let result = &reply.ok()["result"];
        assert_eq!(result["isError"], true, "{result}");
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("reply_more.refused"),
            "{result}"
        );
        assert!(!reply.body.contains("alpha-beta-gamma"));
    };

    let mark = spy.asked().len();
    let first = find(1);
    assert_clean_transport_headers(&first, &spy.asked()[mark..], &all_bearers);
    let (cursor, initial) = first_page(first);
    let decoded = finish(alice_bearer, 2, &cursor, initial);
    assert_eq!(decoded["output"][0]["note"]["title"], "CedarPaged");
    let cedar_note_key = decoded["output"][0]["note"]["key"].clone();

    let legacy = |token: &str, id: i64, name: &str, arguments: Value| {
        let body = json!({"jsonrpc":"2.0", "id":id, "method":"tools/call", "params":{"name":name,"arguments":arguments}});
        server.post_legacy(token, &[], &body.to_string())
    };
    let legacy_cursor = || first_page(legacy(alice_bearer, 30, "notes.find", find_args.clone())).0;
    let legacy_more =
        |token: &str, handle: &str| legacy(token, 31, "reply_more", json!({"cursor":handle}));
    let handle = legacy_cursor();
    refused(legacy_more(bob_bearer, &handle));
    read_page(legacy_more(alice_bearer, &handle));

    let (cursor, _) = first_page(find(49));
    let iso_mark = spy.asked().len();
    let isolated = |srv: &RunningServer, token: &str| {
        refused(more(srv, token, 50, &cursor));
        assert!(spy.asked()[iso_mark..].is_empty());
    };
    isolated(&server, bob_bearer);
    for (issuer, scope, place, token) in [
        (ISSUER, "notes.write", &home.place, alice_other_scope_bearer),
        (
            OTHER_ISSUER,
            "notes.read",
            &home.place,
            alice_other_issuer_bearer,
        ),
        (ISSUER, "notes.read", &other_place, alice_other_place_bearer),
    ] {
        let other = RunningServer::at(
            &home,
            &spy,
            (issuer, scope, place),
            METADATA,
            [("alice", token, &alice, Replies::new(700))],
        );
        isolated(&other, token);
    }

    let mark = spy.asked().len();
    for (revoked, now) in [(true, NOW), (false, NOW + 600)] {
        server.books.lock().unwrap().revoke(alice_bearer, revoked);
        *server.clock.lock().unwrap() = now;
        more(&server, alice_bearer, 50, &cursor).check(401);
        assert!(spy.asked()[mark..].is_empty());
    }
    *server.clock.lock().unwrap() = NOW;

    for i in 0..=HELD_REPLIES {
        first_page(find(60 + i as i64));
    }
    refused(more(&server, alice_bearer, 50, &cursor));

    // Refresh both cursors after eviction so only grant revocation can explain refusal.
    let (current, _) = first_page(find(1));
    let live_legacy = legacy_cursor();
    home.take_back(&alice_grant);
    refused(more(&server, alice_bearer, 90, &current));
    refused(legacy_more(alice_bearer, &handle));
    refused(legacy_more(alice_bearer, &live_legacy));

    home.give(alice.holder(), &["memory.read", "notes.find"]);
    let (visible, _) = first_page(find(1));
    home.owner("memory.archive", cedar_note_key);
    refused(more(&server, alice_bearer, 91, &visible));

    let create = |id, title: &str, marker: &str| {
        let mark = spy.asked().len();
        let args = json!({"args":seat_note_args(title, marker)});
        let reply = call(&server, bob_bearer, id, "notes.create", args);
        assert_eq!(verb_calls(&spy.asked()[mark..], "notes.create"), 1);
        first_page(reply)
    };
    let created = |marker: &str| {
        home.owner(
            "notes.find",
            json!({"words":marker,"kind":null,"count":null}),
        )
    };
    let (one, initial) = create(100, "WritePagedOne", "write-paged-one-marker");
    let mark = spy.asked().len();
    finish(bob_bearer, 101, &one, initial);
    assert_eq!(verb_calls(&spy.asked()[mark..], "notes.create"), 0);
    assert_eq!(
        created("write-paged-one-marker").as_array().unwrap().len(),
        1
    );

    let no_replay = |id, handle: &str| {
        let mark = spy.asked().len();
        refused(more(&server, bob_bearer, id, handle));
        assert_eq!(verb_calls(&spy.asked()[mark..], "notes.create"), 0);
    };
    let (two, _) = create(120, "WritePagedTwo", "write-paged-two-marker");
    home.take_back(&bob_grant);
    no_replay(121, &two);

    home.give(bob.holder(), &["memory.read", "notes.find", "notes.create"]);
    let (three, _) = create(130, "WritePagedThree", "write-paged-three-marker");
    home.owner(
        "memory.archive",
        created("write-paged-three-marker")[0]["note"]["key"].take(),
    );
    no_replay(131, &three);
}

#[test]
fn chunked_transfer_encoding_and_proxy_framing() {
    let alice_bearer = "bearer-chunked-proxy-alice-secret";
    let (home, spy, server) = reader_server(alice_bearer);
    home.note(
        "observation",
        "ChunkedProxyNote",
        "chunked-café-marker",
        &[],
    );
    let all_bearers = [alice_bearer];
    let host = server.addr.to_string();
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

    let list_body = current_msg(1, "tools/list", json!({}));
    let list_chunks = encode_chunks(&[list_body.as_bytes()], "");
    let chunked = |te: &str, extra: &str, body: &[u8]| {
        [build_chunked_head(te, extra).as_bytes(), body].concat()
    };
    let list = server.send_wire(&chunked(
        "chunked",
        "Mcp-Method: tools/list\r\n",
        &list_chunks,
    ));
    let body = list.ok();
    assert_eq!(body["id"], 1);
    assert!(body["result"]["tools"].is_array(), "{body}");
    assert_clean_transport_headers(&list, &spy.asked(), &all_bearers);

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
    let find_headers = "Mcp-Method: tools/call\r\nMcp-Name: notes.find\r\n";
    for (encoding, split_bytes) in [("CHUNKED", false), ("chunked", true)] {
        let wire = chunked(encoding, find_headers, &multi_chunks);
        let resp = if split_bytes {
            let mut stream = server.connect();
            stream.set_nodelay(true).unwrap();
            for byte in &wire {
                stream.write_all(std::slice::from_ref(byte)).unwrap();
                stream.flush().unwrap();
                thread::yield_now();
            }
            one_reply(stream)
        } else {
            server.send_wire(&wire)
        };
        let body = resp.ok();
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

    let session = chunked("chunked", "Mcp-Session-Id: sess-1\r\n", &list_chunks);
    server.send_wire(&session).check(400);
    let dup_keys = concat!(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","method":"server/discover","#,
        r#""params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
        r#""io.modelcontextprotocol/clientCapabilities":{}}}}"#,
    )
    .as_bytes();
    let dup = encode_chunks(&[&dup_keys[..32], &dup_keys[32..]], "");
    server.send_wire(&chunked("chunked", "", &dup)).check(400);

    let reject_mark = spy.asked().len();
    server.books.lock().unwrap().clear_counts();
    let rejected = |wire: &[u8], status| {
        let resp = server.send_wire(wire);
        assert_eq!(
            resp.status,
            status,
            "{:?}: {}",
            String::from_utf8_lossy(wire),
            resp.body
        );
        assert_clean_transport_headers(&resp, &spy.asked()[reject_mark..], &all_bearers);
        server.no_admission();
        assert!(spy.asked()[reject_mark..].is_empty());
    };
    let head = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\n"
    );
    for fields in [
        "Transfer-Encoding: chunked\r\nContent-Length: 2",
        "Content-Length: 2\r\nTransfer-Encoding: chunked",
        "Transfer-Encoding: gzip\r\nContent-Length: 2",
    ] {
        rejected(format!("{head}{fields}\r\n\r\n{{}}").as_bytes(), 400);
    }
    for first in ["chunked", "gzip"] {
        let duplicate = format!(
            "{head}Transfer-Encoding: {first}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
        );
        rejected(duplicate.as_bytes(), 400);
    }
    for encoding in ["gzip, chunked", "gzip", "chunked, chunked", "deflate", ""] {
        rejected(
            format!("{head}Transfer-Encoding: {encoding}\r\n\r\n0\r\n\r\n").as_bytes(),
            501,
        );
    }
    let malformed = |body: &[u8]| rejected(&chunked("chunked", "", body), 400);
    malformed(b"0\r\nX-Trailer: 1\r\n\r\n");
    for size in ["zz", "-2", "+2", "0x2", " 2", "2 "] {
        malformed(format!("{size}\r\n{{}}\r\n0\r\n\r\n").as_bytes());
    }
    malformed(b"fffffffffffffffff\r\n");
    malformed(format!("{}\r\n", "0".repeat(130)).as_bytes());
    malformed(b"2\r\n{}XX0\r\n\r\n");
    malformed(b"2\n{}\n0\n\n");
    malformed(b"2\r\n\xff\xfe\r\n0\r\n\r\n");
    let partial = format!("{}10\r\n{{\"partial\":", build_chunked_head("chunked", ""));
    let resp = server.truncated(&partial);
    resp.check(400);
    assert_clean_transport_headers(&resp, &spy.asked()[reject_mark..], &all_bearers);
    assert!(spy.asked()[reject_mark..].is_empty());
    server.no_admission();

    let mut overridden = home.owner("setting.read", json!(LEAD_DEFAULTS_KEY))["value"].take();
    overridden["Map"]["mcp"]["Map"]["http_body_bytes"] = json!({"Int": 200});
    overridden["Map"]["mcp"]["Map"]["http_io_ms"] = json!({"Int": 200});
    home.set(LEAD_DEFAULTS_KEY, overridden);

    // A declared total of 201 bytes exceeds the new cap before the last chunk arrives.
    rejected(&chunked("chunked", "", b"c9\r\n"), 413);
    let cumulative = format!("96\r\n{}\r\n33\r\n", "a".repeat(150));
    rejected(&chunked("chunked", "", cumulative.as_bytes()), 413);
    let started = Instant::now();
    rejected(&chunked("chunked", "", b"10\r\nhello"), 408);
    assert!(started.elapsed() < Duration::from_secs(2));
}
