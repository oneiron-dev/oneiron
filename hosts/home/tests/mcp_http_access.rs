//! End-to-end checks for the MCP HTTP protected-resource boundary (`host_mcp::http`, row
//! `mcp-http-protected-resource`): loopback HTTP/1.1 request fixture, local authenticated token
//! introspection double, recording Unix door proxy, and a fresh private Vault with real Notes and
//! Code Mode packs and separate proved seats.

use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_mcp::http::{Access, Request, Resource, Response, Seat, Token, handle};
use host_node::door::{self, OwnKey};
use host_node::forms::Forms;
use host_node::hook::{MAP_TOOL, START_MAP};
use host_node::program::fenced_runner_with_forms;
use pack_code_mode::{keys as cm_keys, verbs as cm_verbs};
use pack_notes::verbs as note_verbs;
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const REVISION: &str = "2026-07-28";
const NOW: u64 = 1_760_000_000;
const ISSUER: &str = "https://issuer.example.test";
const OTHER_ISSUER: &str = "https://other-issuer.example.test";
const ORIGIN_OK: &str = "https://client.example.test";

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("mcp.http.access"), &[label]))
}

fn note_args(title: &str, text: &str) -> Value {
    json!({
        "title": title,
        "text": text,
        "kind": "observation",
        "tags": [],
        "about": [],
        "overrides": {
            "extraction": null,
            "level": null,
            "retention": null,
            "archive_after_days": null
        },
        "source": "UserStated",
        "origin": null,
        "written_from": []
    })
}

fn program(code: &str, input: &str, imports: &[&str]) -> Value {
    json!({
        "code": code,
        "imports": imports,
        "input": input.as_bytes(),
        "source": "Vault",
        "framed": [],
        "language": "javascript"
    })
}

fn current_msg(id: i64, method: &str, mut params: Value) -> String {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": REVISION,
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params
    })
    .to_string()
}

fn current_msg_with_meta(id: i64, method: &str, mut params: Value, extra_meta: Value) -> String {
    let mut meta = json!({
        "io.modelcontextprotocol/protocolVersion": REVISION,
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    if let (Some(dst), Some(src)) = (meta.as_object_mut(), extra_meta.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    params["_meta"] = meta;
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params
    })
    .to_string()
}

fn enrol_seat(
    v: &mut Vault,
    folder: &Path,
    label: &str,
    grant_place: Place,
    powers_granted: &[core_pack_api::base::register::Name],
) -> (OwnKey, String) {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, grant_place);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, grant_place),
        &people::ACCEPT,
    );
    let vault = v.host().gate().open_report().unwrap().vault;
    let key = OwnKey::make(folder).unwrap();
    let key_hex = serde_json::to_value(key.public())
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let args = key.enrol_args(vault, invited.person);
    let enrol = v.owner_answer(people::ENROL_KEY, &args, grant_place);
    v.done_or_confirmed(enrol, &people::ENROL_KEY);
    v.give(
        Holder::person(invited.person),
        None,
        powers_granted,
        Reach::At(grant_place),
    );
    (key, key_hex)
}

/// Unix socket proxy between `host_mcp::Server` and the real Vault seat door, recording every raw
/// JSON-RPC line sent to the node so tests can verify signed `params.as.key`, `params.place`,
/// zero node traffic on admission failure, and zero bearer leakage.
struct DoorSpy {
    listen_path: PathBuf,
    recorded: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl DoorSpy {
    fn start(listen_path: PathBuf, upstream: PathBuf) -> Self {
        let _ = std::fs::remove_file(&listen_path);
        let listener = UnixListener::bind(&listen_path).unwrap();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let rec = recorded.clone();
        let flag = stop.clone();
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(mut client) = stream else { continue };
                let mut req = String::new();
                if BufReader::new(&client).read_line(&mut req).is_err() || req.is_empty() {
                    continue;
                }
                rec.lock().unwrap().push(req.clone());
                let Ok(mut back) = UnixStream::connect(&upstream) else {
                    continue;
                };
                if back.write_all(req.as_bytes()).is_err() || back.flush().is_err() {
                    continue;
                }
                let mut reply = String::new();
                if BufReader::new(&back).read_line(&mut reply).is_ok() {
                    let _ = client.write_all(reply.as_bytes());
                    let _ = client.flush();
                }
            }
        });
        Self {
            listen_path,
            recorded,
            stop,
            handle: Some(handle),
        }
    }

    fn lines(&self) -> Vec<String> {
        self.recorded.lock().unwrap().clone()
    }

    fn clear(&self) {
        self.recorded.lock().unwrap().clear();
    }
}

impl Drop for DoorSpy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.listen_path);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        let _ = std::fs::remove_file(&self.listen_path);
    }
}

struct Stop(PathBuf);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = door::ask(&self.0, "stop", &json!({}));
    }
}

/// Local authenticated lookup double implementing [`Access`], recording every lookup and seat call.
struct LocalAccess {
    tokens: BTreeMap<(String, String), Token>,
    seats: BTreeMap<(String, String, String), Seat>,
    events: Vec<String>,
    lookups: usize,
    seat_calls: usize,
    lookup_bearers: Vec<String>,
    seat_args: Vec<(String, String, String)>,
    /// Optional mismatch override to simulate a buggy host returning a mismatched seat.
    mismatched_seat: Option<Seat>,
    /// Force `seat()` to return `None` to verify fail-closed behavior on absent binding.
    force_missing_seat: bool,
}

impl LocalAccess {
    fn new() -> Self {
        Self {
            tokens: BTreeMap::new(),
            seats: BTreeMap::new(),
            events: Vec::new(),
            lookups: 0,
            seat_calls: 0,
            lookup_bearers: Vec::new(),
            seat_args: Vec::new(),
            mismatched_seat: None,
            force_missing_seat: false,
        }
    }

    fn clear_counts(&mut self) {
        self.events.clear();
        self.lookups = 0;
        self.seat_calls = 0;
    }
}

impl Access for LocalAccess {
    fn lookup(&mut self, issuer: &str, bearer: &str) -> Option<Token> {
        self.lookups += 1;
        self.lookup_bearers.push(bearer.to_string());
        self.events.push(format!("lookup:{issuer}"));
        self.tokens
            .get(&(issuer.to_string(), bearer.to_string()))
            .cloned()
    }

    fn seat(&mut self, issuer: &str, subject: &str, scope: &str) -> Option<&Seat> {
        self.seat_calls += 1;
        self.seat_args
            .push((issuer.to_string(), subject.to_string(), scope.to_string()));
        self.events.push(format!("seat:{issuer}:{subject}:{scope}"));
        if self.force_missing_seat {
            return None;
        }
        if self.mismatched_seat.is_some() {
            return self.mismatched_seat.as_ref();
        }
        self.seats
            .get(&(issuer.to_string(), subject.to_string(), scope.to_string()))
    }
}

/// Minimal loopback HTTP/1.1 fixture exercising [`host_mcp::http::handle`] over `127.0.0.1` TCP.
struct LoopbackFixture {
    addr: SocketAddr,
    resource: Arc<Mutex<Resource>>,
    clock: Arc<Mutex<u64>>,
    access: Arc<Mutex<LocalAccess>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl LoopbackFixture {
    fn start(scope: &str, access: LocalAccess) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let resource = Arc::new(Mutex::new(Resource {
            endpoint: format!("http://{addr}/mcp"),
            metadata_url: format!("http://{addr}/.well-known/oauth-protected-resource"),
            origins: vec![ORIGIN_OK.to_string()],
            issuer: ISSUER.to_string(),
            scope: scope.to_string(),
        }));
        let clock = Arc::new(Mutex::new(NOW));
        let access = Arc::new(Mutex::new(access));
        let stop = Arc::new(AtomicBool::new(false));
        let (r, c, a, flag) = (
            resource.clone(),
            clock.clone(),
            access.clone(),
            stop.clone(),
        );
        let thread = thread::spawn(move || {
            for stream in listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                serve_one_http(stream, &r, &c, &a);
            }
        });
        Self {
            addr,
            resource,
            clock,
            access,
            stop,
            thread: Some(thread),
        }
    }

    fn host_header(&self) -> String {
        self.addr.to_string()
    }

    fn endpoint(&self) -> String {
        self.resource.lock().unwrap().endpoint.clone()
    }

    fn metadata_url(&self) -> String {
        self.resource.lock().unwrap().metadata_url.clone()
    }

    fn send_raw(
        &self,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Response {
        let mut wire = format!("{method} {target} HTTP/1.1\r\n");
        for (k, v) in headers {
            wire.push_str(&format!("{k}: {v}\r\n"));
        }
        wire.push_str("\r\n");
        wire.push_str(body);
        let mut stream = TcpStream::connect(self.addr).unwrap();
        stream.write_all(wire.as_bytes()).unwrap();
        stream.flush().unwrap();
        read_http_response(&mut stream)
    }
}

impl Drop for LoopbackFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve_one_http(
    mut stream: TcpStream,
    resource: &Mutex<Resource>,
    clock: &Mutex<u64>,
    access: &Mutex<LocalAccess>,
) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut start_line = String::new();
    if reader.read_line(&mut start_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = start_line
        .trim_end_matches(['\r', '\n'])
        .split(' ')
        .collect();
    if parts.len() < 2 {
        return;
    }
    let (method, target) = (parts[0], parts[1]);
    let mut raw_headers: Vec<(String, String)> = Vec::new();
    let mut body_len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let val = v.trim_start_matches([' ', '\t']);
            if k.eq_ignore_ascii_case("content-length")
                && let Ok(n) = val.trim().parse::<usize>()
            {
                body_len = n;
            }
            raw_headers.push((k.to_string(), val.to_string()));
        }
    }
    let mut body_bytes = vec![0u8; body_len];
    if body_len > 0 && reader.read_exact(&mut body_bytes).is_err() {
        return;
    }
    let body = String::from_utf8(body_bytes).unwrap_or_default();
    let header_refs: Vec<(&str, &str)> = raw_headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let host = resource.lock().unwrap().clone();
    let now = *clock.lock().unwrap();
    let resp = {
        let mut guard = access.lock().unwrap();
        handle(
            &host,
            Request {
                method,
                target,
                headers: &header_refs,
                body: &body,
            },
            now,
            &mut *guard,
        )
    };
    let mut out = format!("HTTP/1.1 {} X\r\n", resp.status);
    for (k, v) in &resp.headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("Connection: close\r\n\r\n");
    out.push_str(&resp.body);
    let _ = stream.write_all(out.as_bytes());
    let _ = stream.flush();
}

fn read_http_response(stream: &mut TcpStream) -> Response {
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).unwrap();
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
    Response {
        status,
        headers,
        body,
    }
}

fn header_of<'a>(resp: &'a Response, name: &str) -> Option<&'a str> {
    resp.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn assert_no_bearer_anywhere(resp: &Response, spy: &DoorSpy, bearers: &[&str]) {
    for bearer in bearers {
        assert!(
            !resp.body.contains(bearer),
            "bearer leaked in HTTP body: {}",
            resp.body
        );
        for (k, v) in &resp.headers {
            assert!(
                !k.contains(bearer) && !v.contains(bearer),
                "bearer leaked in HTTP header {k}: {v}"
            );
        }
        for line in spy.lines() {
            assert!(!line.contains(bearer), "bearer leaked to node: {line}");
        }
    }
}

fn parse_cursor(text: &str) -> Option<String> {
    let first_line = text.lines().next()?;
    let after = first_line.split(", cursor ").nth(1)?;
    let handle = after.split(':').next()?.trim();
    (handle != "none").then(|| handle.to_string())
}

struct LiveEnv {
    owner_sock: PathBuf,
    spy: DoorSpy,
    forms: Forms,
    home: Place,
    other: Place,
    alice_folder: PathBuf,
    alice_key: OwnKey,
    alice_key_hex: String,
    bob_folder: PathBuf,
    bob_key: OwnKey,
    bob_key_hex: String,
}

fn with_vault(test: impl FnOnce(&LiveEnv)) {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body());
    let mut v = Vault::open(build.clone());
    v.install(&pack_notes::declaration());
    v.install(&pack_code_mode::declaration());
    v.never_ask_for_reversible_work();

    let home = place(b"home");
    let other = place(b"other");
    let alice_folder = v.machine.folder().join("seat-alice-read");
    let bob_folder = v.machine.folder().join("seat-bob-write");

    let (alice_key, alice_key_hex) = enrol_seat(
        &mut v,
        &alice_folder,
        "AliceRead",
        home,
        &[powers::READ, note_verbs::FIND, cm_verbs::EXECUTE],
    );
    let (bob_key, bob_key_hex) = enrol_seat(
        &mut v,
        &bob_folder,
        "BobWrite",
        home,
        &[
            powers::READ,
            note_verbs::FIND,
            note_verbs::CREATE,
            cm_verbs::EXECUTE,
        ],
    );
    std::fs::write(alice_folder.join(START_MAP), "alice read map").unwrap();
    std::fs::write(bob_folder.join(START_MAP), "bob write map").unwrap();

    v.close();
    let dir = tempfile::tempdir().unwrap();
    let owner_sock = dir.path().join("owner");
    let seats_sock = dir.path().join("seats");
    let spy_sock = dir.path().join("spy-seats");
    let machine = &v.machine;
    let core = core_gate::tables::core_decl().unwrap();
    let forms_for_mcp = Forms::of(
        &core,
        &build.compiled,
        &[pack_notes::forms, pack_code_mode::forms],
    );

    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = machine.opening();
            opening.compiled = build.compiled;
            opening.bodies = build.bodies;
            opening.forms = vec![pack_notes::forms, pack_code_mode::forms];
            let forms = Forms::of(&core, &opening.compiled, &opening.forms);
            opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
            proofs_host::open(opening)
                .serve_with_seats(&owner_sock, Some(&seats_sock))
                .unwrap();
        });
        let started = Instant::now();
        while UnixStream::connect(&seats_sock).is_err() || UnixStream::connect(&owner_sock).is_err()
        {
            assert!(!server.is_finished() && started.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(10));
        }
        let _stop = Stop(owner_sock.clone());
        let spy = DoorSpy::start(spy_sock, seats_sock.clone());
        let env = LiveEnv {
            owner_sock: owner_sock.clone(),
            spy,
            forms: forms_for_mcp,
            home,
            other,
            alice_folder,
            alice_key,
            alice_key_hex,
            bob_folder,
            bob_key,
            bob_key_hex,
        };
        test(&env);
    });
}

fn owner_call(owner_sock: &Path, place: Place, verb: &str, args: Value) -> Value {
    let params = json!({
        "verb": verb,
        "args": args,
        "place": place,
        "call": door::fresh_name(),
    });
    let reply = door::ask(owner_sock, "call", &params).unwrap();
    assert_eq!(reply["result"]["answer"], "done", "{reply}");
    reply["result"]["output"].clone()
}

fn make_seat(
    env: &LiveEnv,
    subject: &str,
    scope: &str,
    key: OwnKey,
    folder: PathBuf,
    budget: usize,
) -> Seat {
    Seat {
        issuer: ISSUER.to_string(),
        subject: subject.to_string(),
        scope: scope.to_string(),
        server: host_mcp::Server {
            door: env.spy.listen_path.clone(),
            key: Some(key),
            folder: Some(folder),
            place: Some(json!(env.home).to_string()),
            forms: env.forms.clone(),
        },
        replies: host_mcp::Replies::new(budget),
    }
}

#[test]
fn anonymous_has_no_seat() {
    with_vault(|env| {
        owner_call(
            &env.owner_sock,
            env.home,
            "notes.create",
            note_args("Seed", "Cedar note in home"),
        );

        let mut access = LocalAccess::new();
        let valid_bearer = "bearer-secret-alice-anon-check";
        access.seats.insert(
            (ISSUER.into(), "alice".into(), "notes.read".into()),
            make_seat(
                env,
                "alice",
                "notes.read",
                OwnKey::open(&env.alice_folder).unwrap(),
                env.alice_folder.clone(),
                0,
            ),
        );
        let fixture = LoopbackFixture::start("notes.read", access);
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.tokens.insert(
                (ISSUER.into(), valid_bearer.into()),
                Token {
                    issuer: ISSUER.into(),
                    subject: "alice".into(),
                    audience: fixture.endpoint(),
                    scopes: vec!["notes.read".into()],
                    expires_at: NOW + 600,
                    active: true,
                    revoked: false,
                },
            );
        }
        let host_hdr = fixture.host_header();
        env.spy.clear();

        // 1. Static protected-resource metadata over loopback HTTP/1.1; ignores X-Forwarded-Host.
        let meta = fixture.send_raw(
            "GET",
            "/.well-known/oauth-protected-resource",
            &[
                ("Host", &host_hdr),
                ("X-Forwarded-Host", "evil.example.test"),
                ("Accept", "application/json"),
            ],
            "",
        );
        assert_eq!(meta.status, 200, "{}", meta.body);
        let meta_json: Value = serde_json::from_str(&meta.body).unwrap();
        assert_eq!(meta_json["resource"], fixture.endpoint());
        assert_eq!(meta_json["authorization_servers"], json!([ISSUER]));
        assert_eq!(meta_json["bearer_methods_supported"], json!(["header"]));
        assert!(!meta.body.contains("evil.example.test"));

        // 2. Anonymous server/discover succeeds with static public catalogue and touches nothing.
        let discover = current_msg(1, "server/discover", json!({}));
        let len = discover.len().to_string();
        let disc_resp = fixture.send_raw(
            "POST",
            "/mcp",
            &[
                ("Host", &host_hdr),
                ("Origin", ORIGIN_OK),
                ("Content-Type", "application/json"),
                ("Accept", "application/json"),
                ("Content-Length", &len),
            ],
            &discover,
        );
        assert_eq!(disc_resp.status, 200, "{}", disc_resp.body);
        let disc_json: Value = serde_json::from_str(&disc_resp.body).unwrap();
        assert_eq!(disc_json["id"], 1);
        assert_eq!(disc_json["result"]["resultType"], "complete");
        assert_eq!(disc_json["result"]["cacheScope"], "public");
        assert!(disc_json["result"]["supportedVersions"].is_array());
        assert!(disc_json["result"]["capabilities"].is_object());

        // 3. Anonymous invalid server/discover is parsed/validated without resolving a seat.
        let bad_ver = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "server/discover",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2025-11-25",
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        let len = bad_ver.len().to_string();
        let bad_ver_resp = fixture.send_raw(
            "POST",
            "/mcp",
            &[
                ("Host", &host_hdr),
                ("Content-Type", "application/json"),
                ("Content-Length", &len),
            ],
            &bad_ver,
        );
        assert_eq!(bad_ver_resp.status, 200);
        let bad_ver_json: Value = serde_json::from_str(&bad_ver_resp.body).unwrap();
        assert_eq!(bad_ver_json["error"]["code"], -32022);

        // 4. Every non-discover MCP method without bearer fails 401 with WWW-Authenticate.
        let unauth_bodies = vec![
            current_msg(3, "tools/list", json!({})),
            current_msg(
                4,
                "tools/call",
                json!({"name": "notes.find", "arguments": {"args": {"words": "cedar", "kind": null, "count": null}}}),
            ),
            current_msg(
                5,
                "tools/call",
                json!({"name": MAP_TOOL, "arguments": {}}),
            ),
            current_msg(
                6,
                "tools/call",
                json!({"name": "reply_more", "arguments": {"cursor": "r1-x@0"}}),
            ),
            current_msg(
                7,
                "tools/call",
                json!({"name": "pack.list_verbs", "arguments": {}}),
            ),
            json!({"jsonrpc": "2.0", "id": 8, "method": "tools/list", "params": {}}).to_string(),
            r#"{"jsonrpc":"2.0","id":9,"method":"server/discover","method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}"#.to_string(),
            format!("[{},{}]", discover, current_msg(10, "tools/list", json!({}))),
        ];
        for body in &unauth_bodies {
            let len = body.len().to_string();
            let resp = fixture.send_raw(
                "POST",
                "/mcp",
                &[
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &len),
                ],
                body,
            );
            assert_eq!(resp.status, 401, "body={body}, resp={}", resp.body);
            let challenge = header_of(&resp, "WWW-Authenticate").unwrap();
            assert!(challenge.starts_with("Bearer "), "{challenge}");
            assert!(
                challenge.contains(&format!("resource_metadata=\"{}\"", fixture.metadata_url())),
                "{challenge}"
            );
        }

        // 5. Forbidden credential/authority sources & ambiguous headers fail 4xx with 0 access/node calls.
        let list_body = current_msg(11, "tools/list", json!({}));
        let list_len = list_body.len().to_string();
        let auth_ok = format!("Bearer {valid_bearer}");
        let body_with_tok = json!({
            "access_token": valid_bearer,
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": REVISION,
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
        .to_string();
        let body_tok_len = body_with_tok.len().to_string();
        let form_body = format!("access_token={valid_bearer}");
        let form_len = form_body.len().to_string();
        let query_target = format!("/mcp?access_token={valid_bearer}");

        let negative_cases: Vec<(&str, &str, Vec<(&str, &str)>, &str)> = vec![
            (
                "cookie alone",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Cookie", "access_token=bearer-secret-alice-anon-check"),
                ],
                &list_body,
            ),
            (
                "query access_token alone",
                &query_target,
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                ],
                &list_body,
            ),
            (
                "query access_token with header",
                &query_target,
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Authorization", &auth_ok),
                ],
                &list_body,
            ),
            (
                "json body access_token alone",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &body_tok_len),
                ],
                &body_with_tok,
            ),
            (
                "json body access_token with header",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &body_tok_len),
                    ("Authorization", &auth_ok),
                ],
                &body_with_tok,
            ),
            (
                "form body access_token",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/x-www-form-urlencoded"),
                    ("Content-Length", &form_len),
                ],
                &form_body,
            ),
            (
                "wrong host with X-Forwarded-Host",
                "/mcp",
                vec![
                    ("Host", "evil.example.test"),
                    ("X-Forwarded-Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Authorization", &auth_ok),
                ],
                &list_body,
            ),
            (
                "missing host with X-Forwarded-Host",
                "/mcp",
                vec![
                    ("X-Forwarded-Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Authorization", &auth_ok),
                ],
                &list_body,
            ),
            (
                "wrong origin scheme",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Origin", "http://client.example.test"),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Authorization", &auth_ok),
                ],
                &list_body,
            ),
            (
                "wrong origin port",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Origin", "https://client.example.test:8443"),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Authorization", &auth_ok),
                ],
                &list_body,
            ),
            (
                "duplicate authorization",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Authorization", &auth_ok),
                    ("authorization", &auth_ok),
                ],
                &list_body,
            ),
            (
                "multi-credential authorization",
                "/mcp",
                vec![
                    ("Host", &host_hdr),
                    ("Content-Type", "application/json"),
                    ("Content-Length", &list_len),
                    ("Authorization", "Bearer a, Bearer b"),
                ],
                &list_body,
            ),
        ];

        for (label, target, headers, body) in negative_cases {
            let resp = fixture.send_raw("POST", target, &headers, body);
            assert!(
                (400..500).contains(&resp.status),
                "{label}: expected 4xx, got {} ({})",
                resp.status,
                resp.body
            );
            assert_no_bearer_anywhere(&resp, &env.spy, &[valid_bearer]);
        }

        let guard = fixture.access.lock().unwrap();
        assert_eq!(
            guard.lookups, 0,
            "anonymous/invalid requests must never lookup"
        );
        assert_eq!(
            guard.seat_calls, 0,
            "anonymous/invalid requests must never resolve seat"
        );
        assert!(
            env.spy.lines().is_empty(),
            "anonymous/invalid requests must never touch node: {:?}",
            env.spy.lines()
        );
    });
}

#[test]
fn bearer_resolves_only_its_current_scope() {
    with_vault(|env| {
        let long_text = format!("Cedar {}", "alpha-beta-gamma-delta ".repeat(80));
        owner_call(
            &env.owner_sock,
            env.home,
            "notes.create",
            note_args("CedarHome", &long_text),
        );
        owner_call(
            &env.owner_sock,
            env.other,
            "notes.create",
            note_args("CedarOther", "Cedar secret in other place"),
        );
        owner_call(
            &env.owner_sock,
            env.home,
            "setting.set",
            json!({
                "key": cm_keys::OUTSIDE_CODE_REVIEW,
                "place": "Vault",
                "value": {"Bool": false}
            }),
        );

        let alice_bearer = "bearer-secret-alice-read-01";
        let bob_bearer = "bearer-secret-bob-write-02";
        let other_issuer_bearer = "bearer-secret-other-issuer-03";
        let all_bearers = [alice_bearer, bob_bearer, other_issuer_bearer];

        let mut access = LocalAccess::new();
        access.seats.insert(
            (ISSUER.into(), "alice".into(), "notes.read".into()),
            make_seat(
                env,
                "alice",
                "notes.read",
                OwnKey::open(&env.alice_folder).unwrap(),
                env.alice_folder.clone(),
                700,
            ),
        );
        access.seats.insert(
            (ISSUER.into(), "bob".into(), "notes.write".into()),
            make_seat(
                env,
                "bob",
                "notes.write",
                OwnKey::open(&env.bob_folder).unwrap(),
                env.bob_folder.clone(),
                0,
            ),
        );
        let fixture = LoopbackFixture::start("notes.read", access);
        let endpoint = fixture.endpoint();
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.tokens.insert(
                (ISSUER.into(), alice_bearer.into()),
                Token {
                    issuer: ISSUER.into(),
                    subject: "alice".into(),
                    audience: endpoint.clone(),
                    scopes: vec!["notes.read".into()],
                    expires_at: NOW + 600,
                    active: true,
                    revoked: false,
                },
            );
            guard.tokens.insert(
                (ISSUER.into(), bob_bearer.into()),
                Token {
                    issuer: ISSUER.into(),
                    subject: "bob".into(),
                    audience: endpoint.clone(),
                    scopes: vec!["notes.write".into()],
                    expires_at: NOW + 600,
                    active: true,
                    revoked: false,
                },
            );
            guard.tokens.insert(
                (ISSUER.into(), other_issuer_bearer.into()),
                Token {
                    issuer: OTHER_ISSUER.into(),
                    subject: "alice".into(),
                    audience: endpoint.clone(),
                    scopes: vec!["notes.read".into()],
                    expires_at: NOW + 600,
                    active: true,
                    revoked: false,
                },
            );
        }
        let host_hdr = fixture.host_header();
        let post = |bearer: &str, body: &str| -> Response {
            let auth = format!("Bearer {bearer}");
            let len = body.len().to_string();
            fixture.send_raw(
                "POST",
                "/mcp",
                &[
                    ("Host", &host_hdr),
                    ("Origin", ORIGIN_OK),
                    ("Content-Type", "application/json"),
                    ("Accept", "application/json"),
                    ("Content-Length", &len),
                    ("Authorization", &auth),
                ],
                body,
            )
        };

        // 1. Alice lists tools under her restricted read scope.
        env.spy.clear();
        fixture.access.lock().unwrap().clear_counts();
        let list_resp = post(alice_bearer, &current_msg(1, "tools/list", json!({})));
        assert_eq!(list_resp.status, 200, "{}", list_resp.body);
        assert_no_bearer_anywhere(&list_resp, &env.spy, &all_bearers);
        let list_json: Value = serde_json::from_str(&list_resp.body).unwrap();
        assert_eq!(list_json["result"]["resultType"], "complete");
        let tool_names: Vec<&str> = list_json["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(tool_names.contains(&"execute"), "{tool_names:?}");
        assert!(tool_names.contains(&"reply_more"), "{tool_names:?}");
        assert!(
            !tool_names.contains(&MAP_TOOL),
            "local start_map must never be listed over HTTP: {tool_names:?}"
        );
        {
            let guard = fixture.access.lock().unwrap();
            assert!(guard.lookups >= 1 && guard.seat_calls >= 1);
        }
        let signed_keys: Vec<String> = env
            .spy
            .lines()
            .iter()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["method"] == "call")
            .filter_map(|v| v["params"]["as"]["key"].as_str().map(str::to_string))
            .collect();
        assert!(!signed_keys.is_empty());
        assert!(
            signed_keys.iter().all(|k| k == &env.alice_key_hex),
            "every node call must be signed by alice's key alone: {signed_keys:?}"
        );

        // 2. Alice reads notes in home with untrusted _meta & arguments.as.key — ignored!
        //    Response paginates under budget 700, producing a cursor for reply_more.
        env.spy.clear();
        let find_body = current_msg_with_meta(
            2,
            "tools/call",
            json!({
                "name": "notes.find",
                "arguments": {
                    "args": {"words": "cedar", "kind": null, "count": null},
                    "place": env.home,
                    "as": {"key": env.bob_key_hex}
                }
            }),
            json!({
                "label": "owner",
                "caller": "bob",
                "key_folder": env.bob_folder.display().to_string()
            }),
        );
        let find_resp = post(alice_bearer, &find_body);
        assert_eq!(find_resp.status, 200, "{}", find_resp.body);
        assert_no_bearer_anywhere(&find_resp, &env.spy, &all_bearers);
        let find_json: Value = serde_json::from_str(&find_resp.body).unwrap();
        assert_eq!(find_json["result"]["resultType"], "complete");
        assert_eq!(find_json["result"]["isError"], false, "{find_json}");
        let page1 = find_json["result"]["content"][0]["text"].as_str().unwrap();
        let first_cursor = parse_cursor(page1).expect("long reply must paginate");
        let mut full_reply = page1.split_once('\n').unwrap().1.to_string();
        assert!(
            env.spy
                .lines()
                .iter()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter(|v| v["method"] == "call")
                .all(|v| v["params"]["as"]["key"] == env.alice_key_hex),
            "untrusted arguments.as.key must never override seat key"
        );

        // Continue paging to cursor none as Alice, verifying full released done answer.
        let mut cur = Some(first_cursor.clone());
        let mut req_id = 3;
        while let Some(handle) = cur {
            let more_body = current_msg(
                req_id,
                "tools/call",
                json!({"name": "reply_more", "arguments": {"cursor": handle}}),
            );
            let more_resp = post(alice_bearer, &more_body);
            assert_eq!(more_resp.status, 200, "{}", more_resp.body);
            let more_json: Value = serde_json::from_str(&more_resp.body).unwrap();
            assert_eq!(more_json["result"]["resultType"], "complete");
            assert_eq!(more_json["result"]["isError"], false, "{more_json}");
            let text = more_json["result"]["content"][0]["text"].as_str().unwrap();
            full_reply.push_str(text.split_once('\n').unwrap().1);
            cur = parse_cursor(text);
            req_id += 1;
        }
        let decoded_find: Value = serde_json::from_str(&full_reply).unwrap();
        assert_eq!(decoded_find["answer"], "done", "{decoded_find}");
        assert_eq!(decoded_find["output"].as_array().unwrap().len(), 1);
        assert_eq!(decoded_find["output"][0]["note"]["title"], "CedarHome");

        // 2b. Omitting place in arguments uses Alice's bound seat place on the node wire.
        env.spy.clear();
        let default_place_body = current_msg(
            19,
            "tools/call",
            json!({
                "name": "notes.find",
                "arguments": {"args": {"words": "cedar", "kind": null, "count": null}}
            }),
        );
        let default_place_resp = post(alice_bearer, &default_place_body);
        assert_eq!(default_place_resp.status, 200);
        let default_place_calls: Vec<Value> = env
            .spy
            .lines()
            .iter()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["method"] == "call" && v["params"]["verb"] == "notes.find")
            .collect();
        assert_eq!(default_place_calls.len(), 1);
        assert_eq!(default_place_calls[0]["params"]["place"], json!(env.home));
        assert_eq!(
            default_place_calls[0]["params"]["as"]["key"],
            env.alice_key_hex
        );

        // 3. Alice cannot escape her seat's bound place (`env.other` -> 403 at admission, 0 node calls).
        env.spy.clear();
        let other_place_body = current_msg(
            20,
            "tools/call",
            json!({
                "name": "notes.find",
                "arguments": {
                    "args": {"words": "cedar", "kind": null, "count": null},
                    "place": env.other
                }
            }),
        );
        let other_resp = post(alice_bearer, &other_place_body);
        assert_eq!(other_resp.status, 403, "{}", other_resp.body);
        assert!(
            env.spy.lines().is_empty(),
            "out-of-place call must be refused before reaching the node"
        );

        // 4. Alice cannot write via dotted `notes.create`, projected `notes_create`,
        //    or nested Code Mode (`codemode.execute` and `execute`).
        for (idx, tool_name) in [(21, "notes.create"), (22, "notes_create")] {
            let create_body = current_msg(
                idx,
                "tools/call",
                json!({
                    "name": tool_name,
                    "arguments": {"args": note_args("Denied", "must not write"), "place": env.home}
                }),
            );
            let resp = post(alice_bearer, &create_body);
            assert_eq!(resp.status, 200);
            let val: Value = serde_json::from_str(&resp.body).unwrap();
            assert_eq!(val["result"]["isError"], true, "{tool_name}: {val}");
        }
        let nested_code = r#"let word = "not denied";
            try {
                await globalThis.__callVerb("notes.create", {
                    title: "NestedDenied", text: "nope", kind: "observation",
                    tags: [], about: [],
                    overrides: {extraction: null, level: null, retention: null, archive_after_days: null},
                    source: "UserStated", origin: null, written_from: []
                });
            } catch (e) { if (e instanceof Denied) word = e.word; }
            finish(word);"#;
        let read_full = |bearer: &str, mut val: Value, next_id: &mut i64| -> Value {
            let text = val["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_string();
            let Some(mut cur) = parse_cursor(&text) else {
                return serde_json::from_str(&text).unwrap();
            };
            let mut joined = text.split_once('\n').unwrap().1.to_string();
            loop {
                let more_body = current_msg(
                    *next_id,
                    "tools/call",
                    json!({"name": "reply_more", "arguments": {"cursor": cur}}),
                );
                *next_id += 1;
                let more_resp = post(bearer, &more_body);
                assert_eq!(more_resp.status, 200, "{}", more_resp.body);
                val = serde_json::from_str(&more_resp.body).unwrap();
                assert_eq!(val["result"]["isError"], false, "{val}");
                let part = val["result"]["content"][0]["text"].as_str().unwrap();
                joined.push_str(part.split_once('\n').unwrap().1);
                match parse_cursor(part) {
                    Some(next) => cur = next,
                    None => break,
                }
            }
            serde_json::from_str(&joined).unwrap()
        };
        let mut cm_id = 100;
        // The text of a finished short `execute` is its program's output and nothing else. The fields
        // stand in the structured copy, which the reply budget may leave out.
        let assert_short_says = |val: &Value, told: &str| {
            assert_eq!(val["result"]["content"][0]["text"], told, "{val}");
            if let Some(copy) = val["result"].get("structuredContent") {
                assert_eq!(copy["answer"], "done", "{val}");
                assert_eq!(copy["output"]["state"], "Finished", "{val}");
                assert_eq!(copy["output"]["output"], told, "{val}");
            }
        };
        for (idx, tool_name) in [(23, "codemode.execute"), (24, "execute")] {
            let exec_args = if tool_name == "execute" {
                program(nested_code, "", &["notes.create"])
            } else {
                json!({"args": program(nested_code, "", &["notes.create"])})
            };
            let exec_body = current_msg(
                idx,
                "tools/call",
                json!({"name": tool_name, "arguments": exec_args}),
            );
            let resp = post(alice_bearer, &exec_body);
            assert_eq!(resp.status, 200, "{tool_name}: {}", resp.body);
            let val: Value = serde_json::from_str(&resp.body).unwrap();
            assert_eq!(val["result"]["isError"], false, "{tool_name}: {val}");
            if tool_name == "execute" {
                assert_short_says(&val, "grant.missing_power");
                continue;
            }
            let decoded = read_full(alice_bearer, val, &mut cm_id);
            assert_eq!(decoded["answer"], "done", "{tool_name}: {decoded}");
            assert_eq!(
                decoded["output"]["state"], "Finished",
                "{tool_name}: {decoded}"
            );
            // The dotted name keeps its bytes.
            let word = json!(b"grant.missing_power");
            assert_eq!(decoded["output"]["output"], word, "{tool_name}: {decoded}");
        }
        // Nested read inside Code Mode succeeds under Alice's read grant.
        let nested_read_code = r#"const found = await globalThis.__callVerb(
                "notes.find",
                {words: "cedar", kind: null, count: null}
            );
            finish(String(found.length));"#;
        let mut read_exec_args = program(nested_read_code, "", &["notes.find"]);
        read_exec_args
            .as_object_mut()
            .unwrap()
            .insert("as".into(), json!({"key": env.bob_key_hex}));
        let read_exec_body = current_msg(
            240,
            "tools/call",
            json!({"name": "execute", "arguments": read_exec_args}),
        );
        let read_exec_resp = post(alice_bearer, &read_exec_body);
        assert_eq!(read_exec_resp.status, 200, "{}", read_exec_resp.body);
        let read_exec_val: Value = serde_json::from_str(&read_exec_resp.body).unwrap();
        assert_eq!(read_exec_val["result"]["isError"], false, "{read_exec_val}");
        assert_short_says(&read_exec_val, "1");
        // Confirm vault still has only the 1 seeded note in home.
        let count_after = owner_call(
            &env.owner_sock,
            env.home,
            "notes.find",
            json!({"words": "nope", "kind": null, "count": null}),
        );
        assert_eq!(count_after.as_array().unwrap().len(), 0);

        // 5. Local helper `start_map` is refused over HTTP (current and legacy) with zero
        //    key-folder contents exposed even though `seat.server.folder` is `Some(...)` and
        //    holds `start-map`.
        let map_current_meta = current_msg_with_meta(
            25,
            "tools/call",
            json!({"name": MAP_TOOL, "arguments": {}}),
            json!({"key_folder": env.bob_folder.display().to_string()}),
        );
        let map_current_plain = current_msg(
            251,
            "tools/call",
            json!({"name": MAP_TOOL, "arguments": {}}),
        );
        let map_legacy = json!({
            "jsonrpc": "2.0",
            "id": 252,
            "method": "tools/call",
            "params": {"name": MAP_TOOL, "arguments": {}}
        })
        .to_string();
        for (label, body) in [
            ("current+meta", &map_current_meta),
            ("current", &map_current_plain),
            ("legacy", &map_legacy),
        ] {
            env.spy.clear();
            let map_resp = post(alice_bearer, body);
            assert_eq!(map_resp.status, 403, "{label}: {}", map_resp.body);
            assert!(
                env.spy.lines().is_empty(),
                "{label}: start_map must fail before reaching node"
            );
            assert!(
                !map_resp.body.contains("alice read map")
                    && !map_resp.body.contains("bob write map"),
                "{label}: start_map must never leak local key-folder contents: {}",
                map_resp.body
            );
            assert_no_bearer_anywhere(&map_resp, &env.spy, &all_bearers);
        }

        // 6. Inadequate scope (Bob's notes.write token on notes.read resource) -> 403, 0 seat/node calls.
        env.spy.clear();
        fixture.access.lock().unwrap().clear_counts();
        let wrong_scope = post(bob_bearer, &current_msg(26, "tools/list", json!({})));
        assert_eq!(wrong_scope.status, 403, "{}", wrong_scope.body);
        assert!(env.spy.lines().is_empty());
        {
            let guard = fixture.access.lock().unwrap();
            assert_eq!((guard.lookups, guard.seat_calls), (1, 0));
        }

        // 7. Wrong issuer for subject "alice" -> 401, 0 seat/node calls.
        env.spy.clear();
        fixture.access.lock().unwrap().clear_counts();
        let wrong_iss = post(
            other_issuer_bearer,
            &current_msg(27, "tools/list", json!({})),
        );
        assert_eq!(wrong_iss.status, 401, "{}", wrong_iss.body);
        assert!(env.spy.lines().is_empty());
        {
            let guard = fixture.access.lock().unwrap();
            assert_eq!((guard.lookups, guard.seat_calls), (1, 0));
        }

        // 8. Switch resource to notes.write so Bob is admitted:
        //    - Bob cannot steal Alice's reply_more cursor.
        //    - Bob CAN create notes via notes.create and notes_create.
        fixture.resource.lock().unwrap().scope = "notes.write".into();
        let steal_cursor = post(
            bob_bearer,
            &current_msg(
                28,
                "tools/call",
                json!({"name": "reply_more", "arguments": {"cursor": first_cursor}}),
            ),
        );
        assert_eq!(steal_cursor.status, 200);
        let steal_json: Value = serde_json::from_str(&steal_cursor.body).unwrap();
        assert_eq!(steal_json["result"]["isError"], true, "{steal_json}");
        let steal_text = steal_json["result"]["content"][0]["text"].as_str().unwrap();
        assert!(steal_text.starts_with("reply_more.refused"), "{steal_text}");
        assert!(!steal_text.contains("alpha-beta-gamma-delta"));

        let bob_create = post(
            bob_bearer,
            &current_msg(
                29,
                "tools/call",
                json!({
                    "name": "notes_create",
                    "arguments": {
                        "args": note_args("BobWritten", "Spruce note written by Bob"),
                        "place": env.home
                    }
                }),
            ),
        );
        assert_eq!(bob_create.status, 200, "{}", bob_create.body);
        let bob_json: Value = serde_json::from_str(&bob_create.body).unwrap();
        assert_eq!(bob_json["result"]["isError"], false, "{bob_json}");
        assert_eq!(bob_json["result"]["structuredContent"]["answer"], "done");
        assert_no_bearer_anywhere(&bob_create, &env.spy, &all_bearers);

        // 8b. Cross-issuer same-subject seat ("alice" under OTHER_ISSUER) cannot read
        //     Alice's ISSUER reply_more cursor, and ISSUER's bearer is rejected under OTHER_ISSUER.
        let other_issuer_valid_bearer = "bearer-secret-other-issuer-valid-04";
        let extended_bearers = [
            alice_bearer,
            bob_bearer,
            other_issuer_bearer,
            other_issuer_valid_bearer,
        ];
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.tokens.insert(
                (OTHER_ISSUER.into(), other_issuer_valid_bearer.into()),
                Token {
                    issuer: OTHER_ISSUER.into(),
                    subject: "alice".into(),
                    audience: endpoint.clone(),
                    scopes: vec!["notes.read".into()],
                    expires_at: NOW + 600,
                    active: true,
                    revoked: false,
                },
            );
            guard.seats.insert(
                (OTHER_ISSUER.into(), "alice".into(), "notes.read".into()),
                Seat {
                    issuer: OTHER_ISSUER.into(),
                    subject: "alice".into(),
                    scope: "notes.read".into(),
                    server: host_mcp::Server {
                        door: env.spy.listen_path.clone(),
                        key: Some(OwnKey::open(&env.alice_folder).unwrap()),
                        folder: Some(env.alice_folder.clone()),
                        place: Some(json!(env.home).to_string()),
                        forms: env.forms.clone(),
                    },
                    replies: host_mcp::Replies::new(700),
                },
            );
        }
        {
            let mut res = fixture.resource.lock().unwrap();
            res.issuer = OTHER_ISSUER.into();
            res.scope = "notes.read".into();
        }
        env.spy.clear();
        let cross_issuer_more = post(
            other_issuer_valid_bearer,
            &current_msg(
                290,
                "tools/call",
                json!({"name": "reply_more", "arguments": {"cursor": first_cursor}}),
            ),
        );
        assert_eq!(cross_issuer_more.status, 200, "{}", cross_issuer_more.body);
        let cross_json: Value = serde_json::from_str(&cross_issuer_more.body).unwrap();
        assert_eq!(cross_json["result"]["isError"], true, "{cross_json}");
        let cross_text = cross_json["result"]["content"][0]["text"].as_str().unwrap();
        assert!(cross_text.starts_with("reply_more.refused"), "{cross_text}");
        assert!(!cross_text.contains("alpha-beta-gamma-delta"));
        assert!(env.spy.lines().is_empty());
        assert_no_bearer_anywhere(&cross_issuer_more, &env.spy, &extended_bearers);

        let wrong_issuer_for_cursor = post(
            alice_bearer,
            &current_msg(
                291,
                "tools/call",
                json!({"name": "reply_more", "arguments": {"cursor": first_cursor}}),
            ),
        );
        assert_eq!(
            wrong_issuer_for_cursor.status, 401,
            "{}",
            wrong_issuer_for_cursor.body
        );
        assert!(env.spy.lines().is_empty());
        assert_no_bearer_anywhere(&wrong_issuer_for_cursor, &env.spy, &extended_bearers);

        // 9. Switch back to ISSUER + notes.read, revoke Alice's token, and verify fresh lookup
        //    blocks BOTH new calls AND Alice's own reply_more cursor with ZERO node calls.
        {
            let mut res = fixture.resource.lock().unwrap();
            res.issuer = ISSUER.into();
            res.scope = "notes.read".into();
        }
        {
            let mut guard = fixture.access.lock().unwrap();
            guard
                .tokens
                .get_mut(&(ISSUER.into(), alice_bearer.into()))
                .unwrap()
                .revoked = true;
            guard.clear_counts();
        }
        env.spy.clear();
        let revoked_more = post(
            alice_bearer,
            &current_msg(
                30,
                "tools/call",
                json!({"name": "reply_more", "arguments": {"cursor": first_cursor}}),
            ),
        );
        assert_eq!(revoked_more.status, 401, "{}", revoked_more.body);
        assert!(env.spy.lines().is_empty());
        assert_no_bearer_anywhere(&revoked_more, &env.spy, &all_bearers);

        // 10. Unrevoke, advance clock past expiry -> 401, 0 node calls.
        {
            let mut guard = fixture.access.lock().unwrap();
            guard
                .tokens
                .get_mut(&(ISSUER.into(), alice_bearer.into()))
                .unwrap()
                .revoked = false;
        }
        *fixture.clock.lock().unwrap() = NOW + 600;
        env.spy.clear();
        let expired = post(alice_bearer, &current_msg(31, "tools/list", json!({})));
        assert_eq!(expired.status, 401);
        assert!(env.spy.lines().is_empty());

        // 11. Restore clock, inject unkeyed seat (key = None) -> fails closed 403, NEVER ask_raw!
        *fixture.clock.lock().unwrap() = NOW;
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.mismatched_seat = Some(Seat {
                issuer: ISSUER.into(),
                subject: "alice".into(),
                scope: "notes.read".into(),
                server: host_mcp::Server {
                    door: env.spy.listen_path.clone(),
                    key: None,
                    folder: None,
                    place: Some(json!(env.home).to_string()),
                    forms: env.forms.clone(),
                },
                replies: host_mcp::Replies::new(0),
            });
        }
        env.spy.clear();
        let unkeyed = post(alice_bearer, &current_msg(32, "tools/list", json!({})));
        assert_eq!(unkeyed.status, 403, "{}", unkeyed.body);
        assert!(
            env.spy.lines().is_empty(),
            "unkeyed seat must fail closed and never call ask_raw"
        );

        // 12. Inject mismatched-subject seat -> fails closed 403, 0 node calls.
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.mismatched_seat = Some(Seat {
                issuer: ISSUER.into(),
                subject: "bob".into(),
                scope: "notes.read".into(),
                server: host_mcp::Server {
                    door: env.spy.listen_path.clone(),
                    key: Some(OwnKey::open(&env.bob_folder).unwrap()),
                    folder: Some(env.bob_folder.clone()),
                    place: Some(json!(env.home).to_string()),
                    forms: env.forms.clone(),
                },
                replies: host_mcp::Replies::new(0),
            });
        }
        env.spy.clear();
        let mismatched = post(alice_bearer, &current_msg(33, "tools/list", json!({})));
        assert_eq!(mismatched.status, 403, "{}", mismatched.body);
        assert!(env.spy.lines().is_empty());
        assert_no_bearer_anywhere(&mismatched, &env.spy, &all_bearers);

        // 13. Inject unbound-place seat (place = None) -> fails closed 403, 0 node calls.
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.mismatched_seat = Some(Seat {
                issuer: ISSUER.into(),
                subject: "alice".into(),
                scope: "notes.read".into(),
                server: host_mcp::Server {
                    door: env.spy.listen_path.clone(),
                    key: Some(OwnKey::open(&env.alice_folder).unwrap()),
                    folder: Some(env.alice_folder.clone()),
                    place: None,
                    forms: env.forms.clone(),
                },
                replies: host_mcp::Replies::new(0),
            });
        }
        env.spy.clear();
        let unbound_place = post(alice_bearer, &current_msg(34, "tools/list", json!({})));
        assert_eq!(unbound_place.status, 403, "{}", unbound_place.body);
        assert!(env.spy.lines().is_empty());

        // 14. Restore Alice's real seat: client cannot override seat's bound place (`env.other` -> 403, 0 node calls),
        // while matching bound place (`env.home`) succeeds with `params.place == env.home`.
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.mismatched_seat = None;
        }
        env.spy.clear();
        let other_place_call = post(
            alice_bearer,
            &current_msg(
                35,
                "tools/call",
                json!({
                    "name": "notes.find",
                    "arguments": {
                        "place": env.other,
                        "args": {"words": "pine", "kind": null, "count": null}
                    }
                }),
            ),
        );
        assert_eq!(other_place_call.status, 403, "{}", other_place_call.body);
        assert!(
            env.spy.lines().is_empty(),
            "client place escape must fail at admission with 0 node calls"
        );
        assert!(!other_place_call.body.contains("pine"));

        let mut other_exec_args = program(nested_read_code, "", &["notes.find"]);
        other_exec_args
            .as_object_mut()
            .unwrap()
            .insert("place".into(), json!(env.other));
        let other_exec_call = post(
            alice_bearer,
            &current_msg(
                36,
                "tools/call",
                json!({"name": "execute", "arguments": other_exec_args}),
            ),
        );
        assert_eq!(other_exec_call.status, 403, "{}", other_exec_call.body);
        assert!(env.spy.lines().is_empty());

        env.spy.clear();
        let same_place_call = post(
            alice_bearer,
            &current_msg(
                37,
                "tools/call",
                json!({
                    "name": "notes.find",
                    "arguments": {
                        "place": env.home,
                        "args": {"words": "cedar", "kind": null, "count": null}
                    }
                }),
            ),
        );
        assert_eq!(same_place_call.status, 200, "{}", same_place_call.body);
        let same_val: Value = serde_json::from_str(&same_place_call.body).unwrap();
        assert_eq!(same_val["result"]["isError"], false, "{same_val}");
        let same_calls: Vec<Value> = env
            .spy
            .lines()
            .iter()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|m| m["method"] == "call")
            .collect();
        assert!(!same_calls.is_empty());
        assert!(
            same_calls
                .iter()
                .all(|m| m["params"]["place"] == json!(env.home)
                    && m["params"]["as"]["key"] == env.alice_key_hex),
            "every node call must stay on Alice's key and bound place: {same_calls:?}"
        );
        assert_no_bearer_anywhere(&same_place_call, &env.spy, &all_bearers);

        env.spy.clear();
        let null_place_call = post(
            alice_bearer,
            &current_msg(
                38,
                "tools/call",
                json!({
                    "name": "notes.find",
                    "arguments": {
                        "place": null,
                        "args": {"words": "cedar", "kind": null, "count": null}
                    }
                }),
            ),
        );
        assert_eq!(null_place_call.status, 200, "{}", null_place_call.body);
        let null_val: Value = serde_json::from_str(&null_place_call.body).unwrap();
        assert_eq!(null_val["result"]["isError"], false, "{null_val}");
        let null_calls: Vec<Value> = env
            .spy
            .lines()
            .iter()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|m| m["method"] == "call")
            .collect();
        assert!(!null_calls.is_empty());
        assert!(
            null_calls
                .iter()
                .all(|m| m["params"]["place"] == json!(env.home)
                    && m["params"]["as"]["key"] == env.alice_key_hex),
            "null place must default to Alice's bound seat place: {null_calls:?}"
        );
        assert_no_bearer_anywhere(&null_place_call, &env.spy, &all_bearers);

        // 15. Absent seat, wrong-issuer seat, wider-scope seat, and empty-object place all fail
        // closed with 403, 0 node calls, and zero bearer leakage.
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.force_missing_seat = true;
        }
        env.spy.clear();
        let absent_seat = post(alice_bearer, &current_msg(39, "tools/list", json!({})));
        assert_eq!(absent_seat.status, 403, "{}", absent_seat.body);
        assert!(env.spy.lines().is_empty());
        assert_no_bearer_anywhere(&absent_seat, &env.spy, &all_bearers);

        let bad_seats: Vec<(&str, Seat)> = vec![
            (
                "different issuer seat",
                Seat {
                    issuer: OTHER_ISSUER.into(),
                    subject: "alice".into(),
                    scope: "notes.read".into(),
                    server: host_mcp::Server {
                        door: env.spy.listen_path.clone(),
                        key: Some(OwnKey::open(&env.alice_folder).unwrap()),
                        folder: Some(env.alice_folder.clone()),
                        place: Some(json!(env.home).to_string()),
                        forms: env.forms.clone(),
                    },
                    replies: host_mcp::Replies::new(0),
                },
            ),
            (
                "wider scope seat",
                Seat {
                    issuer: ISSUER.into(),
                    subject: "alice".into(),
                    scope: "notes.read notes.write".into(),
                    server: host_mcp::Server {
                        door: env.spy.listen_path.clone(),
                        key: Some(OwnKey::open(&env.bob_folder).unwrap()),
                        folder: Some(env.bob_folder.clone()),
                        place: Some(json!(env.home).to_string()),
                        forms: env.forms.clone(),
                    },
                    replies: host_mcp::Replies::new(0),
                },
            ),
            (
                "empty place object seat",
                Seat {
                    issuer: ISSUER.into(),
                    subject: "alice".into(),
                    scope: "notes.read".into(),
                    server: host_mcp::Server {
                        door: env.spy.listen_path.clone(),
                        key: Some(OwnKey::open(&env.alice_folder).unwrap()),
                        folder: Some(env.alice_folder.clone()),
                        place: Some("{}".into()),
                        forms: env.forms.clone(),
                    },
                    replies: host_mcp::Replies::new(0),
                },
            ),
        ];
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.force_missing_seat = false;
        }
        for (idx, (label, bad_seat)) in bad_seats.into_iter().enumerate() {
            {
                let mut guard = fixture.access.lock().unwrap();
                guard.mismatched_seat = Some(bad_seat);
            }
            env.spy.clear();
            let resp = post(
                alice_bearer,
                &current_msg(40 + idx as i64, "tools/list", json!({})),
            );
            assert_eq!(resp.status, 403, "{label}: {}", resp.body);
            assert!(env.spy.lines().is_empty(), "{label} must never touch node");
            assert_no_bearer_anywhere(&resp, &env.spy, &all_bearers);
        }
        {
            let mut guard = fixture.access.lock().unwrap();
            guard.mismatched_seat = None;
        }

        // 16. Malformed duplicate-key JSON body with valid bearer fails 400 with static message,
        // zero node calls, and never reflects the bearer credential; and no bearer ever enters seat().
        env.spy.clear();
        let dup_body = format!(r#"{{"{alice_bearer}":1,"{alice_bearer}":2}}"#);
        let dup_resp = post(alice_bearer, &dup_body);
        assert_eq!(dup_resp.status, 400, "{}", dup_resp.body);
        assert!(env.spy.lines().is_empty());
        assert_no_bearer_anywhere(&dup_resp, &env.spy, &all_bearers);
        {
            let guard = fixture.access.lock().unwrap();
            assert!(!guard.lookup_bearers.is_empty());
            for (issuer, subject, scope) in &guard.seat_args {
                for bearer in &all_bearers {
                    assert!(
                        !issuer.contains(bearer)
                            && !subject.contains(bearer)
                            && !scope.contains(bearer),
                        "bearer leaked into Access::seat arguments: ({issuer}, {subject}, {scope})"
                    );
                }
            }
        }

        let _ = (&env.alice_key, &env.bob_key);
    });
}
