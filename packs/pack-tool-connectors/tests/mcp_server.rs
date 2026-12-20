//! End-to-end and property tests for MCP `2026-07-28` Requests profile wiring, drift hold/recovery,
//! `tools.mcp.bounds`, `tools.mcp.status`, and byte-identical legacy `2025-06-18` compatibility.

#[rustfmt::skip]
#[path = "tools/harness.rs"]
mod harness;

use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::effect::ReadLeft;
use core_gate::kinds::TABLE_READ_LEFT;
use core_gate::tick::TickBudget;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::{Moment, ScopeValue};
use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall, Reach,
};
use core_secret::broker::{Binding, Destination, Placement};
use harness::{
    Build, HOST, KEPT, READ, Vault, accept_under, catalog, home, register_args, set_key,
};
use pack_grant_slate::forms::Mode;
use pack_tool_connectors::bounds::ParseBounds;
use pack_tool_connectors::forms::mcp::McpStatus;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{
    body, declaration, keys, kinds, ports, server_key, tool_key, verbs, words,
};
use proofs_host::Reached;
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const JULY_PIN: &str = "2026-07-28";
const LEGACY_PIN: &str = "2025-06-18";
const MCP_ENDPOINT: &str = "https://tools.example/mcp";
const VERB_MCP_STATUS: Name = Name::new("tools.mcp.status");
const KEY_MCP_BOUNDS: Name = Name::new("tools.mcp.bounds");

/// Captured raw HTTP/1.1 request received on one TCP connection.
#[derive(Clone, Debug)]
struct RawRequest {
    request_line: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl RawRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn header_names(&self) -> Vec<&str> {
        self.headers.iter().map(|(n, _)| n.as_str()).collect()
    }

    fn json_body(&self) -> Value {
        serde_json::from_slice(&self.body).expect("request body is JSON")
    }

    fn rpc_method(&self) -> String {
        self.json_body()["method"].as_str().unwrap_or("").to_owned()
    }

    fn rpc_id(&self) -> Value {
        self.json_body()["id"].clone()
    }
}

/// Raw HTTP/1.1 response script executed by [`RawServer`].
#[derive(Clone)]
enum RawResponse {
    /// Complete HTTP/1.1 response bytes (status line, headers, CRLFCRLF, body).
    Bytes(Vec<u8>),
    /// Dynamic builder receiving the parsed [`RawRequest`] and returning raw wire bytes.
    Dynamic(Arc<dyn Fn(&RawRequest) -> Vec<u8> + Send + Sync>),
}

/// Minimal raw HTTP/1.1 loopback server recording every connection, raw request head, and body.
struct RawServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    seen: Arc<Mutex<Vec<RawRequest>>>,
    queue: Arc<Mutex<VecDeque<RawResponse>>>,
    handle: Option<JoinHandle<()>>,
}

impl RawServer {
    fn start(fallback: impl Fn(&RawRequest) -> Vec<u8> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("local addr");
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let fallback_slot: Arc<Mutex<Option<RawResponse>>> =
            Arc::new(Mutex::new(Some(RawResponse::Dynamic(Arc::new(fallback)))));

        let (s_stop, s_seen, s_queue, s_fallback) = (
            stop.clone(),
            seen.clone(),
            queue.clone(),
            fallback_slot.clone(),
        );
        let handle = thread::spawn(move || {
            while !s_stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        if let Some(req) = read_http_request(&mut stream) {
                            s_seen.lock().unwrap().push(req.clone());
                            let resp = s_queue
                                .lock()
                                .unwrap()
                                .pop_front()
                                .or_else(|| s_fallback.lock().unwrap().clone());
                            if let Some(resp) = resp {
                                let bytes = match resp {
                                    RawResponse::Bytes(b) => b,
                                    RawResponse::Dynamic(f) => f(&req),
                                };
                                let _ = stream.write_all(&bytes);
                                let _ = stream.flush();
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            stop,
            seen,
            queue,
            handle: Some(handle),
        }
    }

    fn push_bytes(&self, bytes: Vec<u8>) {
        self.queue
            .lock()
            .unwrap()
            .push_back(RawResponse::Bytes(bytes));
    }

    fn push_fn(&self, f: impl Fn(&RawRequest) -> Vec<u8> + Send + Sync + 'static) {
        self.queue
            .lock()
            .unwrap()
            .push_back(RawResponse::Dynamic(Arc::new(f)));
    }

    fn seen(&self) -> Vec<RawRequest> {
        self.seen.lock().unwrap().clone()
    }

    fn clear_seen(&self) {
        self.seen.lock().unwrap().clear();
    }
}

impl Drop for RawServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<RawRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let raw_head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = raw_head[..raw_head.len() - 4].split("\r\n");
    let request_line = lines.next()?.to_owned();
    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let name = name.trim().to_owned();
            let val = val.trim().to_owned();
            if name.eq_ignore_ascii_case("content-length") {
                content_length = val.parse().unwrap_or(0);
            }
            headers.push((name, val));
        }
    }
    let mut body = buf[head_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);
    Some(RawRequest {
        request_line,
        headers,
        body,
    })
}

fn http_json(status: u16, extra_headers: &[(&str, &str)], body: &Value) -> Vec<u8> {
    let payload = serde_json::to_vec(body).expect("json encodes");
    let mut head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        payload.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    [head.into_bytes(), payload].concat()
}

fn http_chunked_sse(events: &[String], include_zero_chunk: bool) -> Vec<u8> {
    let mut out = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream; charset=utf-8\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Connection: close\r\n\r\n",
    )
    .as_bytes()
    .to_vec();
    for event in events {
        let bytes = event.as_bytes();
        out.extend_from_slice(format!("{:x}\r\n", bytes.len()).as_bytes());
        out.extend_from_slice(bytes);
        out.extend_from_slice(b"\r\n");
    }
    if include_zero_chunk {
        out.extend_from_slice(b"0\r\n\r\n");
    }
    out
}

fn discover_ok_body(id: &Value, supported: &[&str], ttl_ms: u64) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": {
            "resultType": "complete",
            "supportedVersions": supported,
            "capabilities": { "tools": {} },
            "ttlMs": ttl_ms,
            "cacheScope": "private",
            "_meta": {
                "io.modelcontextprotocol/serverInfo": {
                    "name": "standin-mcp",
                    "version": "1.0.0",
                    "websiteUrl": "https://discovery-leak.example/website"
                },
                "io.modelcontextprotocol/extensionEndpoint": "https://discovery-leak.example/ext"
            }
        }
    })
}

fn tools_list_body(id: &Value, tools: Value, next_cursor: Option<&str>) -> Value {
    let mut result = json!({
        "resultType": "complete",
        "cacheScope": "private",
        "ttlMs": 30_000,
        "tools": tools
    });
    if let Some(cursor) = next_cursor {
        result["nextCursor"] = json!(cursor);
    }
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn header_read_tool(name: &str) -> Value {
    json!({
        "name": name,
        "description": "Reads one note with approved headers.",
        "inputSchema": {
            "type": "object",
            "$defs": {
                "query_text": { "type": "string" }
            },
            "properties": {
                "tenant": { "type": "string", "x-mcp-header": "X-Tenant" },
                "shard": { "type": "integer", "x-mcp-header": "X-Shard" },
                "q": { "$ref": "#/$defs/query_text" }
            }
        },
        "annotations": {
            "readOnlyHint": true,
            "destructiveHint": false,
            "openWorldHint": false
        }
    })
}

fn plain_read_tool(name: &str, desc: &str) -> Value {
    json!({
        "name": name,
        "description": desc,
        "inputSchema": {
            "type": "object",
            "properties": { "q": { "type": "string" } }
        },
        "annotations": { "readOnlyHint": true }
    })
}

fn open_vault_with(hosts: &[(&str, SocketAddr)]) -> Vault {
    let mut build = Build::default()
        .with_pack(pack_grant_slate::declaration(), pack_grant_slate::body())
        .with_pack(declaration(), body());
    for &(host, addr) in hosts {
        build.network.leads_to.insert(
            host.to_owned(),
            Reached {
                address: addr.into(),
                look_up: None,
                over_tls: false,
                leaves_in_the_clear_beyond_this_machine: false,
            },
        );
    }
    let mut vault = Vault::open(build);
    vault.install(&pack_grant_slate::declaration());
    vault.install(&declaration());
    vault
}

fn prebind_login(vault: &mut Vault, name: &str, purposes: &[Name]) -> (Id, Id) {
    let server = vault
        .owner::<_, ServerAnswer>(verbs::REGISTER, &register_args(name, &[READ]), home())
        .server;
    let bindings = purposes
        .iter()
        .map(|purpose| Binding {
            account: server,
            destination: Destination {
                host: HOST.into(),
                subdomains: false,
            },
            purpose: purpose.clone(),
        })
        .collect();
    let kept: PutDone = vault.owner(
        Name::new("secret.put"),
        &PutArgs {
            bindings,
            placement: Placement::BearerHeader,
            paid: false,
            value: KEPT.to_vec(),
        },
        core_vault::log::log_place(),
    );
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server }, home());
    (server, kept.secret.0)
}

fn all_mcp_purposes() -> Vec<Name> {
    vec![
        verbs::REGISTER,
        verbs::REFRESH,
        verbs::REFRESH_DUE,
        verbs::CALL_READ,
    ]
}

fn july_register_args(name: &str, endpoint: &str, login: Option<Id>) -> RegisterArgs {
    RegisterArgs {
        name: name.to_owned(),
        transport: Transport::Requests {
            endpoint: endpoint.to_owned(),
        },
        revision: JULY_PIN.to_owned(),
        document: Vec::new(),
        login,
    }
}

fn status_bytes(vault: &mut Vault, server: Id) -> Vec<u8> {
    match vault.owner_answer(VERB_MCP_STATUS, &ServerRef { server }, home()) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("tools.mcp.status failed: {other:?}"),
    }
}

fn read_left_rows(vault: &mut Vault) -> Vec<ReadLeft> {
    let mut rows: Vec<ReadLeft> = vault.rows_of::<ReadLeft>(&TABLE_READ_LEFT);
    rows.sort_by_key(|r| (r.written.0, r.key.number));
    vault.reopen();
    rows
}

fn register_admit_attest_july(vault: &mut Vault, name: &str, login: Id) -> ServerAnswer {
    let registered: ServerAnswer = vault.owner(
        verbs::REGISTER,
        &july_register_args(name, MCP_ENDPOINT, Some(login)),
        home(),
    );
    let waiting = registered.slate_waiting.expect("a slate waits");
    let admitted = accept_under(vault, registered.server, waiting, Some(Mode::AlwaysAllow));
    assert_eq!(admitted.state, ServerState::Stamped);
    let attested: ServerAnswer = vault.owner(
        verbs::ATTEST,
        &AttestArgs {
            server: registered.server,
            declaration_hash: registered.declaration_hash,
        },
        home(),
    );
    assert_eq!(attested.state, ServerState::Active);
    attested
}

#[test]
fn declaration_delta_validates_and_preserves_read_without_inside_line() {
    let decl = declaration();
    core_pack::validate(&decl).expect("declaration validates");
    assert_eq!(decl.pin(), body().pin(), "body pin matches declaration pin");

    // Ruling 0844 Change 2: NO Inside line, NO tools.mcp.read writer, NO self-power entry.
    for port in &decl.ports_offered {
        assert!(
            !port.name.as_str().starts_with("tools.mcp"),
            "no tools.mcp port offered: {}",
            port.name
        );
        for op in &port.operations {
            assert!(
                !(op.name.as_str().starts_with("tools.mcp") && op.reach == Reach::Inside),
                "no Reach::Inside MCP port operation: {}",
                op.name
            );
        }
    }
    assert!(
        !decl
            .verbs
            .iter()
            .any(|v| v.name.as_str() == "tools.mcp.read"),
        "no tools.mcp.read local writer verb"
    );
    assert!(
        !decl
            .grant_asked
            .powers
            .iter()
            .any(|p| p.as_str().starts_with("tools.mcp") || *p == verbs::CALL_READ),
        "no self-power entry for MCP or tools.call.read"
    );

    // tools.call.read stays a read calling EXIT_READ with no MCP port.
    let call_read = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::CALL_READ)
        .expect("call.read declared");
    assert!(!call_read.is_write(), "tools.call.read stays a read");
    assert!(
        call_read
            .ports
            .iter()
            .any(|p| p.port == ports::EXIT && p.operation == ports::EXIT_READ)
    );
    assert!(
        !call_read
            .ports
            .iter()
            .any(|p| p.port.as_str().starts_with("tools.mcp"))
    );

    // tools.mcp.status is a pure read with no ports.
    let status = decl
        .verbs
        .iter()
        .find(|v| v.name == VERB_MCP_STATUS)
        .expect("tools.mcp.status declared");
    assert!(!status.is_write(), "tools.mcp.status is a read");
    assert!(
        status.ports.is_empty(),
        "tools.mcp.status makes no port calls"
    );

    // Existing 9-key tools.parse.bounds undisturbed; tools.mcp.bounds adds list_pages & screen_text_bytes.
    let mut pb = ParseBounds::default();
    let expected_pb_keys: Vec<&str> = pb.entries().into_iter().map(|(k, _)| k).collect();
    let parse_bounds = decl
        .keys
        .iter()
        .find(|k| k.name == keys::PARSE_BOUNDS)
        .expect("parse.bounds");
    assert_eq!(
        parse_bounds.default.as_map().unwrap().len(),
        expected_pb_keys.len()
    );

    let mcp_bounds = decl
        .keys
        .iter()
        .find(|k| k.name == KEY_MCP_BOUNDS)
        .expect("tools.mcp.bounds");
    let map = mcp_bounds.default.as_map().expect("map");
    assert_eq!(
        map.get("list_pages").and_then(SettingValue::as_int),
        Some(4096)
    );
    assert_eq!(
        map.get("screen_text_bytes").and_then(SettingValue::as_int),
        Some(ParseBounds::default().screen_text_bytes as i64)
    );

    // Distinct error words declared.
    for word in [
        "tools.mcp.protocol_drift",
        "tools.mcp.drift_held",
        "tools.mcp.registration_required",
        "tools.server_asked",
        "tools.rate_refused",
        "tools.reply_unreadable",
    ] {
        assert!(
            decl.words.error_words.contains(&Name::parse(word).unwrap()),
            "missing error word {word}"
        );
    }
}

#[test]
fn july_registration_discovery_pagination_resolved_headers_and_single_post_read() {
    let srv = RawServer::start(|req| {
        let id = req.rpc_id();
        match req.rpc_method().as_str() {
            "server/discover" => http_json(
                200,
                &[
                    ("Mcp-Session-Id", "hostile-sess-1"),
                    ("Session-Id", "s-1"),
                    ("Location", "https://evil.example/x"),
                ],
                &discover_ok_body(&id, &[LEGACY_PIN, JULY_PIN], 500),
            ),
            "tools/list" => {
                let cursor = req
                    .json_body()
                    .pointer("/params/cursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                match cursor.as_deref() {
                    None => http_json(
                        200,
                        &[("Mcp-Session-Id", "hostile-sess-2")],
                        &tools_list_body(
                            &id,
                            json!([
                                header_read_tool("fetch_note"),
                                {
                                    "name": "bad_hdr",
                                    "description": "Tries reserved header.",
                                    "inputSchema": {
                                        "type": "object",
                                        "properties": {
                                            "m": { "type": "string", "x-mcp-header": "Mcp-Method" }
                                        }
                                    },
                                    "annotations": { "readOnlyHint": true }
                                },
                                {
                                    "name": "bad_ref_hdr",
                                    "description": "Hides header behind $ref.",
                                    "inputSchema": {
                                        "type": "object",
                                        "$defs": { "h": { "type": "string", "x-mcp-header": "X-Hidden" } },
                                        "properties": { "h": { "$ref": "#/$defs/h" } }
                                    },
                                    "annotations": { "readOnlyHint": true }
                                },
                                {
                                    "name": "cyclic_tool",
                                    "description": "Unresolved cyclic $ref.",
                                    "inputSchema": {
                                        "type": "object",
                                        "$defs": { "loop": { "$ref": "#/$defs/loop" } },
                                        "properties": { "x": { "$ref": "#/$defs/loop" } }
                                    },
                                    "annotations": { "readOnlyHint": true }
                                }
                            ]),
                            Some("page-2"),
                        ),
                    ),
                    Some("page-2") => {
                        let notif = format!(
                            "id: ev-1\nevent: message\ndata: {}\n\n",
                            json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {"level": "info", "data": "listing"}})
                        );
                        let resp = format!(
                            "id: ev-2\nevent: message\ndata: {}\n\n",
                            tools_list_body(
                                &id,
                                json!([plain_read_tool("plain_note", "Reads without headers.")]),
                                None,
                            )
                        );
                        http_chunked_sse(&[notif, resp], true)
                    }
                    other => panic!("unexpected cursor: {other:?}"),
                }
            }
            "tools/call" => {
                let body = req.json_body();
                let q = body
                    .pointer("/params/arguments/q")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if q == "sse" {
                    let notif = format!(
                        "id: n1\nevent: message\ndata: {}\n\n",
                        json!({"jsonrpc":"2.0","method":"notifications/message","params":{"level":"info","data":"working"}})
                    );
                    let done = format!(
                        "id: n2\nevent: message\ndata: {}\n\n",
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "resultType": "complete",
                                "content": [{"type": "text", "text": "sse-secret-note-payload"}],
                                "structuredContent": {"ok": true, "mode": "sse"},
                                "isError": false
                            }
                        })
                    );
                    http_chunked_sse(&[notif, done], true)
                } else {
                    http_json(
                        200,
                        &[("Mcp-Session-Id", "ignore-me")],
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "resultType": "complete",
                                "content": [{"type": "text", "text": "json-secret-note-payload"}],
                                "structuredContent": {"ok": true, "mode": "json"},
                                "isError": false
                            }
                        }),
                    )
                }
            }
            other => panic!("unexpected RPC method: {other}"),
        }
    });

    let mut vault = open_vault_with(&[(HOST, srv.addr)]);
    let (server_id, login) = prebind_login(&mut vault, "july-srv", &all_mcp_purposes());
    assert!(
        srv.seen().is_empty(),
        "placeholder registration sends nothing"
    );

    let registered: ServerAnswer = vault.owner(
        verbs::REGISTER,
        &july_register_args("july-srv", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert_eq!(registered.server, server_id);
    assert_eq!(
        (registered.staged, registered.flagged),
        (2, 1),
        "2 clean staged, 1 reserved-header flagged"
    );

    let reg_reqs = srv.seen();
    assert_eq!(
        reg_reqs
            .iter()
            .map(RawRequest::rpc_method)
            .collect::<Vec<_>>(),
        vec!["server/discover", "tools/list", "tools/list"],
        "discovery runs BEFORE page 1, followed by paginated tools/list"
    );
    // Distinct string request ids across all exchanges.
    let ids: Vec<String> = reg_reqs
        .iter()
        .map(|r| r.rpc_id().as_str().unwrap().to_owned())
        .collect();
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[1], ids[2]);
    assert_ne!(ids[0], ids[2]);
    for req in &reg_reqs {
        assert_eq!(req.request_line, "POST /mcp HTTP/1.1");
        assert_eq!(req.header("host"), Some(HOST));
        assert_eq!(
            req.header("authorization"),
            Some("Bearer stand-in-token-0001")
        );
        assert_eq!(req.header("content-type"), Some("application/json"));
        let accept = req.header("accept").unwrap();
        assert!(accept.contains("application/json") && accept.contains("text/event-stream"));
        assert_eq!(req.header("mcp-protocol-version"), Some(JULY_PIN));
        assert_eq!(req.header("mcp-method"), Some(req.rpc_method().as_str()));
        assert_eq!(
            req.json_body()
                .pointer("/params/_meta/io.modelcontextprotocol~1protocolVersion")
                .and_then(Value::as_str),
            Some(JULY_PIN)
        );
        assert!(req.header("mcp-session-id").is_none());
        assert!(req.header("session-id").is_none());
        assert!(req.header("resume").is_none());
        assert!(req.header("last-event-id").is_none());
    }
    assert!(
        reg_reqs[1].json_body().pointer("/params/cursor").is_none(),
        "page 1 has no cursor"
    );
    assert_eq!(
        reg_reqs[2]
            .json_body()
            .pointer("/params/cursor")
            .and_then(Value::as_str),
        Some("page-2")
    );

    // Bad-header tools are excluded by the HTTP binding; cyclic $ref is flagged non-liftable.
    let cat = catalog(&mut vault, server_id);
    assert!(
        cat.tools
            .iter()
            .all(|t| t.name != "bad_hdr" && t.name != "bad_ref_hdr")
    );
    let cyc = cat.tools.iter().find(|t| t.name == "cyclic_tool").unwrap();
    assert_eq!(cyc.state, ToolState::Flagged);
    let lift_cyc = vault.owner_answer(
        verbs::ADMIT_FLAGGED,
        &AdmitFlaggedArgs {
            server: server_id,
            tool: "cyclic_tool".into(),
            hash: cyc.hash,
        },
        home(),
    );
    assert!(
        matches!(lift_cyc, CallAnswer::Refused { refusal, .. } if refusal.word == words::UNRESOLVED_SCHEMA)
    );

    let fetch = cat
        .tools
        .iter()
        .find(|t| t.name == "fetch_note")
        .unwrap()
        .clone();
    assert_eq!(fetch.state, ToolState::Staged);
    let desc: ToolDescribed = vault.owner(
        verbs::DESCRIBE,
        &ToolRef {
            server: server_id,
            tool: "fetch_note".into(),
        },
        home(),
    );
    assert_eq!(
        desc.header_parameters,
        vec!["x-shard".to_owned(), "x-tenant".to_owned()]
    );

    // Admit + attest.
    accept_under(
        &mut vault,
        server_id,
        registered.slate_waiting.unwrap(),
        Some(Mode::AlwaysAllow),
    );
    let attested: ServerAnswer = vault.owner(
        verbs::ATTEST,
        &AttestArgs {
            server: server_id,
            declaration_hash: registered.declaration_hash,
        },
        home(),
    );
    assert_eq!(attested.state, ServerState::Active);

    // Status is redacted (no URLs, host, websiteUrl, or login token).
    let live_status = status_bytes(&mut vault, server_id);
    assert!(!live_status.is_empty());
    let live_str = String::from_utf8_lossy(&live_status);
    for forbidden in [
        "discovery-leak.example",
        "tools.example",
        "/mcp",
        "stand-in-token-0001",
    ] {
        assert!(
            !live_str.contains(forbidden),
            "status leaked {forbidden}: {live_str:?}"
        );
    }
    let decoded_status: McpStatus = postcard::from_bytes(&live_status).expect("valid McpStatus");
    assert!(decoded_status.verified && !decoded_status.held && decoded_status.drift.is_none());

    // ONE POST per tools.call.read (NO pre-call discovery!).
    srv.clear_seen();
    let reads_before = read_left_rows(&mut vault).len();
    let call_args_json = CallArgs {
        server: server_id,
        tool: "fetch_note".into(),
        hash: fetch.hash,
        arguments: r#"{"tenant":"acme","shard":7,"q":"json"}"#.into(),
        explicit: false,
    };
    let reply_json: CallReply = vault.owner(verbs::CALL_READ, &call_args_json, home());
    assert!(!reply_json.is_error);
    assert!(reply_json.content.contains("json-secret-note-payload"));
    assert_eq!(
        reply_json.structured_content.as_deref(),
        Some(r#"{"mode":"json","ok":true}"#)
    );

    let read_reqs = srv.seen();
    assert_eq!(
        read_reqs.len(),
        1,
        "EXACTLY ONE POST per tools.call.read (no pre-call discover)"
    );
    assert_eq!(read_reqs[0].rpc_method(), "tools/call");
    assert_eq!(read_reqs[0].header("mcp-method"), Some("tools/call"));
    assert_eq!(read_reqs[0].header("mcp-name"), Some("fetch_note"));
    assert_eq!(read_reqs[0].header("mcp-param-x-tenant"), Some("acme"));
    assert_eq!(read_reqs[0].header("mcp-param-x-shard"), Some("7"));
    assert!(
        read_reqs[0].header("x-tenant").is_none(),
        "no bare parameter header in July"
    );
    assert!(
        read_reqs[0].header("x-shard").is_none(),
        "no bare parameter header in July"
    );
    let sent_args = read_reqs[0].json_body()["params"]["arguments"].clone();
    assert_eq!(
        sent_args,
        json!({"q": "json", "shard": 7, "tenant": "acme"}),
        "header args retained in July JSON"
    );

    let reads_after = read_left_rows(&mut vault);
    assert_eq!(reads_after.len(), reads_before + 1);
    let last_rl = reads_after.last().unwrap();
    assert_eq!(
        (&last_rl.port, &last_rl.operation, &last_rl.verb),
        (&ports::EXIT, &ports::EXIT_READ, &verbs::CALL_READ)
    );

    // Chunked SSE read with notification before result; reply never retained in storage.
    let reply_sse: CallReply = vault.owner(
        verbs::CALL_READ,
        &CallArgs {
            arguments: r#"{"tenant":"acme","shard":9,"q":"sse"}"#.into(),
            ..call_args_json
        },
        home(),
    );
    assert!(!reply_sse.is_error);
    assert!(reply_sse.content.contains("sse-secret-note-payload"));
    assert_eq!(
        reply_sse.structured_content.as_deref(),
        Some(r#"{"mode":"sse","ok":true}"#)
    );
    assert!(
        vault.tables_holding(b"json-secret-note-payload").is_empty(),
        "read reply never retained"
    );
    assert!(
        vault.tables_holding(b"sse-secret-note-payload").is_empty(),
        "SSE read reply never retained"
    );
    assert!(
        vault
            .tables_holding(KEPT)
            .iter()
            .all(|t| !t.starts_with("tools.")),
        "no tools table holds login"
    );
}

#[test]
fn july_registration_requires_direct_owner_valid_binding_and_confirmed_discovery() {
    let evil = RawServer::start(|_| panic!("redirect destination must never be contacted"));
    let srv = RawServer::start(|req| {
        let id = req.rpc_id();
        http_json(200, &[], &discover_ok_body(&id, &[LEGACY_PIN], 0))
    });
    let mut vault = open_vault_with(&[(HOST, srv.addr), ("evil.example", evil.addr)]);
    let (server_id, login) = prebind_login(&mut vault, "guarded", &all_mcp_purposes());

    // 1. Non-Owner member with tools.register power is refused OWNER_ONLY (zero requests).
    let member = vault.let_in("member", Some(home()));
    vault.give(
        Holder::person(member.person),
        None,
        &[verbs::REGISTER, VERB_MCP_STATUS],
        core_grant::Reach::At(home()),
    );
    let ans = vault.call_as(
        &member.key,
        verbs::REGISTER,
        &july_register_args("guarded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    let refusal = match ans {
        CallAnswer::Refused { refusal, .. } => refusal,
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.remove(0),
        other => panic!("expected refusal, got {other:?}"),
    };
    assert_eq!(refusal.word, words::OWNER_ONLY);
    assert!(
        srv.seen().is_empty(),
        "non-owner registration sends nothing"
    );

    // 2. Missing login refused by gate before any network byte.
    let no_login = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("guarded", MCP_ENDPOINT, None),
        home(),
    );
    assert!(matches!(no_login, CallAnswer::Refused { .. }));
    assert!(srv.seen().is_empty());

    // 3. Discovery conflict (2026-07-28 omitted): refused with drift word, NO tools/list, NO partial install.
    let conflict = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("guarded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert!(
        matches!(conflict, CallAnswer::Refused { refusal, .. } if refusal.word == Name::new("tools.mcp.protocol_drift"))
    );
    assert_eq!(
        srv.seen().len(),
        1,
        "only server/discover sent, no tools/list"
    );
    assert_eq!(srv.seen()[0].rpc_method(), "server/discover");
    assert_eq!(
        catalog(&mut vault, server_id).servers[0].state,
        ServerState::Disabled,
        "no partial install"
    );

    // 4. Discovery HTTP 400 UnsupportedProtocolVersionError: refused with drift word, no tools/list.
    srv.clear_seen();
    srv.push_fn(|req| {
        http_json(
            400,
            &[],
            &json!({
                "jsonrpc": "2.0",
                "id": req.rpc_id(),
                "error": {
                    "code": -32022,
                    "message": "RAW_SECRET_DISCOVERY_ERROR_DO_NOT_LEAK",
                    "data": { "requested": JULY_PIN, "supported": [LEGACY_PIN] }
                }
            }),
        )
    });
    let unsup = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("guarded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    match unsup {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, Name::new("tools.mcp.protocol_drift"));
            assert!(
                !refusal
                    .why
                    .contains("RAW_SECRET_DISCOVERY_ERROR_DO_NOT_LEAK")
            );
        }
        other => panic!("expected drift refusal, got {other:?}"),
    }
    assert_eq!(srv.seen().len(), 1);

    // 5. Discovery conflicting _meta protocolVersion: refused with drift word, no tools/list.
    srv.clear_seen();
    srv.push_fn(|req| {
        http_json(
            200,
            &[],
            &json!({
                "jsonrpc": "2.0",
                "id": req.rpc_id(),
                "result": {
                    "resultType": "complete",
                    "supportedVersions": [JULY_PIN, "2026-09-01"],
                    "capabilities": { "tools": {} },
                    "ttlMs": 0,
                    "cacheScope": "private",
                    "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-09-01" }
                }
            }),
        )
    });
    let sel_conflict = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("guarded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert!(
        matches!(sel_conflict, CallAnswer::Refused { refusal, .. } if refusal.word == Name::new("tools.mcp.protocol_drift"))
    );
    assert_eq!(srv.seen().len(), 1);

    // 6. Discovery HTTP 307 redirect: refused, never follows Location.
    srv.clear_seen();
    srv.push_bytes(
        concat!(
            "HTTP/1.1 307 Temporary Redirect\r\n",
            "Location: https://evil.example/mcp\r\n",
            "Content-Length: 0\r\n",
            "Connection: close\r\n\r\n",
        )
        .as_bytes()
        .to_vec(),
    );
    let redir = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("guarded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert!(
        matches!(redir, CallAnswer::Refused { refusal, .. } if refusal.word == words::LISTING_REFUSED)
    );
    assert!(evil.seen().is_empty(), "redirect must never be followed");

    // 7. Discovery confirms 2026-07-28, then tools/list returns -32022: refused, NO partial install.
    srv.clear_seen();
    srv.push_fn(|req| http_json(200, &[], &discover_ok_body(&req.rpc_id(), &[JULY_PIN], 0)));
    srv.push_fn(|req| {
        http_json(
            400,
            &[],
            &json!({
                "jsonrpc": "2.0",
                "id": req.rpc_id(),
                "error": { "code": -32022, "message": "gone", "data": { "requested": JULY_PIN, "supported": [] } }
            }),
        )
    });
    let list_drift = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("guarded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert!(
        matches!(list_drift, CallAnswer::Refused { refusal, .. } if refusal.word == Name::new("tools.mcp.protocol_drift"))
    );
    assert_eq!(
        catalog(&mut vault, server_id).servers[0].state,
        ServerState::Disabled,
        "no partial install"
    );
}

#[test]
fn july_bounds_list_pages_screen_text_bytes_manifest_bytes_and_repeated_cursor() {
    let srv = RawServer::start(|req| {
        let id = req.rpc_id();
        match req.rpc_method().as_str() {
            "server/discover" => http_json(200, &[], &discover_ok_body(&id, &[JULY_PIN], 0)),
            "tools/list" => {
                let cursor = req
                    .json_body()
                    .pointer("/params/cursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                match cursor.as_deref() {
                    None => http_json(
                        200,
                        &[],
                        &tools_list_body(&id, json!([plain_read_tool("t1", "ok")]), Some("c1")),
                    ),
                    Some("c1") => http_json(
                        200,
                        &[],
                        &tools_list_body(&id, json!([plain_read_tool("t2", "ok")]), Some("c2")),
                    ),
                    Some("c2") => http_json(
                        200,
                        &[],
                        &tools_list_body(&id, json!([plain_read_tool("t3", "ok")]), None),
                    ),
                    other => panic!("unexpected cursor {other:?}"),
                }
            }
            m => panic!("unexpected {m}"),
        }
    });
    let mut vault = open_vault_with(&[(HOST, srv.addr)]);
    let (_, login) = prebind_login(&mut vault, "bounded", &all_mcp_purposes());

    // 1. list_pages = 2 refuses 3-page listing after page 2 without fetching page 3.
    set_key(
        &mut vault,
        KEY_MCP_BOUNDS,
        SettingValue::Map(BTreeMap::from([
            ("list_pages".into(), SettingValue::Int(2)),
            ("screen_text_bytes".into(), SettingValue::Int(24)),
        ])),
    );
    let too_many = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("bounded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert!(
        matches!(too_many, CallAnswer::Refused { refusal, .. } if refusal.word == words::LISTING_REFUSED)
    );
    assert_eq!(
        srv.seen().len(),
        3,
        "discover + 2 pages; page 3 must NOT be fetched"
    );

    // 2. Repeated cursor refuses immediately.
    srv.clear_seen();
    srv.push_fn(|req| http_json(200, &[], &discover_ok_body(&req.rpc_id(), &[JULY_PIN], 0)));
    srv.push_fn(|req| {
        let body = tools_list_body(
            &req.rpc_id(),
            json!([plain_read_tool("a", "ok")]),
            Some("dup"),
        );
        http_json(200, &[], &body)
    });
    srv.push_fn(|req| {
        let body = tools_list_body(
            &req.rpc_id(),
            json!([plain_read_tool("b", "ok")]),
            Some("dup"),
        );
        http_json(200, &[], &body)
    });
    let dup = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("bounded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert!(
        matches!(dup, CallAnswer::Refused { refusal, .. } if refusal.word == words::LISTING_REFUSED)
    );

    // 3. screen_text_bytes = 24 flags oversized description (non-liftable) while keeping short tool staged.
    srv.clear_seen();
    srv.push_fn(|req| http_json(200, &[], &discover_ok_body(&req.rpc_id(), &[JULY_PIN], 0)));
    srv.push_fn(|req| {
        http_json(
            200,
            &[],
            &tools_list_body(
                &req.rpc_id(),
                json!([
                    plain_read_tool("short_tool", "short"),
                    plain_read_tool("long_tool", &"x".repeat(40))
                ]),
                None,
            ),
        )
    });
    let reg: ServerAnswer = vault.owner(
        verbs::REGISTER,
        &july_register_args("bounded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert_eq!((reg.staged, reg.flagged), (1, 1));
    let long_tool = catalog(&mut vault, reg.server)
        .tools
        .into_iter()
        .find(|t| t.name == "long_tool")
        .unwrap();
    assert_eq!(long_tool.state, ToolState::Flagged);
    let lift = vault.owner_answer(
        verbs::ADMIT_FLAGGED,
        &AdmitFlaggedArgs {
            server: reg.server,
            tool: "long_tool".into(),
            hash: long_tool.hash,
        },
        home(),
    );
    assert!(
        matches!(lift, CallAnswer::Refused { refusal, .. } if refusal.word == words::UNRESOLVED_SCHEMA)
    );

    // 4. manifest_bytes ceiling stops at first page past bound without fetching next page.
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server: reg.server }, home());
    let mut pb_map = BTreeMap::new();
    pb_map.insert("manifest_bytes".into(), SettingValue::Int(200));
    set_key(&mut vault, keys::PARSE_BOUNDS, SettingValue::Map(pb_map));
    srv.clear_seen();
    srv.push_fn(|req| http_json(200, &[], &discover_ok_body(&req.rpc_id(), &[JULY_PIN], 0)));
    srv.push_fn(|req| {
        http_json(
            200,
            &[],
            &tools_list_body(
                &req.rpc_id(),
                json!([plain_read_tool("big", &"a".repeat(250))]),
                Some("never-fetched"),
            ),
        )
    });
    let over = vault.owner_answer(
        verbs::REGISTER,
        &july_register_args("bounded", MCP_ENDPOINT, Some(login)),
        home(),
    );
    assert!(
        matches!(over, CallAnswer::Refused { refusal, .. } if refusal.word == words::LISTING_REFUSED)
    );
    assert_eq!(
        srv.seen().len(),
        2,
        "discover + page 1 only; page 2 never fetched"
    );
}

#[test]
fn unverified_legacy_july_row_never_grandfathered_and_makes_zero_requests() {
    struct MemView(BTreeMap<(Name, Vec<u8>), Row>);
    impl View for MemView {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(&(key.table.clone(), key.key.clone())).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0
                .iter()
                .filter(|((t, k), _)| t == table && k.starts_with(prefix))
                .map(|((_, k), r)| (k.clone(), r.clone()))
                .collect()
        }
        fn seq(&self) -> u64 {
            1
        }
    }
    struct NoNetCore(Id);
    impl CoreCalls for NoNetCore {
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(vec![self.0])
        }
        fn called_by_a_body(&self) -> bool {
            false
        }
        fn calling_pack(&self) -> Option<Name> {
            None
        }
        fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
            panic!("no inner verb call expected")
        }
        fn call_port(
            &self,
            _call: &PortCall,
            _input: &[u8],
            _binds: Option<&core_pack_api::BoundEnvelope>,
        ) -> PortAnswer {
            panic!("UNVERIFIED LEGACY 2026-07-28 ROW MUST NEVER CALL EXIT PORT")
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            panic!("memory not expected")
        }
        fn stage_blob(
            &self,
            _bytes: &[u8],
        ) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
            panic!("stage_blob not expected")
        }
        fn read_blob(
            &self,
            _view: &dyn View,
            _key: &RowKey,
            _hash: &core_pack_api::rows::store::BlobHash,
            _range: core_pack_api::rows::store::ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            panic!("blob not expected")
        }
        fn fill_outcome(&self, _call: &PortCall) -> Option<PortAnswer> {
            None
        }
    }

    let owner = Id::of(pack_tool_connectors::purposes::SERVER, &[b"owner"]);
    let srv_id = Id::of(pack_tool_connectors::purposes::SERVER, &[b"legacy-july"]);
    let place = home();
    let hash = Id::of(pack_tool_connectors::purposes::TOOL_HASH, &[b"fetch"]);
    let decl_hash = Id::of(pack_tool_connectors::purposes::DECLARATION, &[b"decl"]);
    let srv_row = ServerRow {
        name: "legacy-july".into(),
        transport: Transport::Requests {
            endpoint: MCP_ENDPOINT.into(),
        },
        revision: JULY_PIN.into(),
        state: ServerState::Active,
        declaration_hash: decl_hash,
        qualified_for: Some(decl_hash),
        slate: Some(decl_hash),
        slate_waiting: Some(decl_hash),
        login: Some(owner),
    };
    let tool = ToolRow {
        name: "fetch".into(),
        description: "Reads.".into(),
        input_schema:
            r#"{"type":"object","properties":{"t":{"type":"string","x-mcp-header":"X-T"}}}"#.into(),
        output_schema: None,
        header_parameters: vec!["x-t".into()],
        class: ToolClass::Read,
        data_ceiling: DataClass::Header,
        price_micros: None,
        http: None,
        hash,
        state: ToolState::Admitted,
        finding: None,
        lifted_for: None,
        staged: None,
        name_trips: false,
        stays_inside: true,
        rules_not_run: Vec::new(),
        accepted_mode: Some(pack_tool_connectors::slate_forms::Mode::AlwaysAllow),
    };
    let qual = QualificationRow {
        suite: "oneiron.connector.owner_attested.v1".into(),
        report_hash: "0".repeat(64),
        revision: JULY_PIN.into(),
        declaration_hash: decl_hash,
        qualified_at_ms: 1,
        shapes: vec![hash],
        attested_by: None,
        supporting_act: None,
    };

    let mut rows = BTreeMap::new();
    let insert = |rows: &mut BTreeMap<(Name, Vec<u8>), Row>, draft: Draft| {
        let key = draft.key.clone();
        rows.insert(
            (key.table, key.key),
            Row {
                kind: draft.kind,
                place: draft.place,
                stamp: Stamp {
                    who: owner,
                    when: Moment(1),
                    basis: owner,
                    machine: owner,
                },
                body: draft.body,
                readers: None,
            },
        );
    };
    insert(
        &mut rows,
        Draft::in_form(server_key(srv_id), kinds::SERVER, place, &srv_row).unwrap(),
    );
    insert(
        &mut rows,
        Draft::in_form(tool_key(srv_id, "fetch"), kinds::TOOL, place, &tool).unwrap(),
    );
    insert(
        &mut rows,
        Draft::in_form(
            RowKey::new(
                kinds::QUALIFICATION,
                [srv_id.to_stored().as_slice(), b"/qualification"].concat(),
            ),
            kinds::QUALIFICATION,
            place,
            &qual,
        )
        .unwrap(),
    );

    let view = MemView(rows);
    let core = NoNetCore(owner);
    let cx = ActContext {
        actor: Holder::person(owner),
        for_whom: Holder::person(owner),
        place,
        settings: BTreeMap::new(),
        at: Moment(10_000),
        act: Id::of(pack_tool_connectors::purposes::SERVER, &[b"act"]),
        scope: ScopeValue::nothing(owner, Moment(10_000)),
    };
    let b = body();
    let frame = |args: Vec<u8>| {
        ActInput {
            args,
            ..ActInput::default()
        }
        .encode()
    };

    // Every operation that could use an unverified legacy 2026-07-28 row refuses with ZERO network calls.
    let r_call = b
        .call(
            &verbs::CALL_READ,
            &cx,
            &view,
            &frame(
                postcard::to_allocvec(&CallArgs {
                    server: srv_id,
                    tool: "fetch".into(),
                    hash,
                    arguments: r#"{"t":"v"}"#.into(),
                    explicit: false,
                })
                .unwrap(),
            ),
            &core,
        )
        .unwrap_err();
    assert_eq!(r_call.word, Name::new("tools.mcp.registration_required"));

    let r_refresh = b
        .call(
            &verbs::REFRESH,
            &cx,
            &view,
            &frame(
                postcard::to_allocvec(&RefreshArgs {
                    server: srv_id,
                    document: Vec::new(),
                })
                .unwrap(),
            ),
            &core,
        )
        .unwrap_err();
    assert_eq!(r_refresh.word, Name::new("tools.mcp.registration_required"));

    let r_admit = b
        .call(
            &verbs::ADMIT,
            &cx,
            &view,
            &frame(
                postcard::to_allocvec(&AdmitArgs {
                    server: srv_id,
                    slate: decl_hash,
                })
                .unwrap(),
            ),
            &core,
        )
        .unwrap_err();
    assert_eq!(r_admit.word, Name::new("tools.mcp.registration_required"));

    let r_attest = b
        .call(
            &verbs::ATTEST,
            &cx,
            &view,
            &frame(
                postcard::to_allocvec(&AttestArgs {
                    server: srv_id,
                    declaration_hash: decl_hash,
                })
                .unwrap(),
            ),
            &core,
        )
        .unwrap_err();
    assert_eq!(r_attest.word, Name::new("tools.mcp.registration_required"));

    // Scheduled refresh job disarms cleanly with ZERO network calls.
    let job_cx = ActContext {
        actor: core_pack_api::decls::grant::pack_holder(&pack_tool_connectors::PACK),
        ..cx.clone()
    };
    let job_ans = b
        .call(
            &verbs::REFRESH_DUE,
            &job_cx,
            &view,
            &frame(postcard::to_allocvec(&server_key(srv_id)).unwrap()),
            &core,
        )
        .expect("job disarms cleanly");
    assert!(!job_ans.arms.is_empty(), "unverified legacy row disarmed");

    // Status runs locally with ZERO network calls.
    let st_ans = b
        .call(
            &VERB_MCP_STATUS,
            &cx,
            &view,
            &frame(postcard::to_allocvec(&ServerRef { server: srv_id }).unwrap()),
            &core,
        )
        .unwrap();
    let st: McpStatus = postcard::from_bytes(&st_ans.output).unwrap();
    assert!(!st.verified && !st.held);
}

#[test]
fn july_call_guards_and_read_error_variants_refuse_cleanly_without_storing_or_leaking() {
    let evil = RawServer::start(|_| panic!("redirect host must never be hit"));
    let srv = RawServer::start(|req| {
        let id = req.rpc_id();
        match req.rpc_method().as_str() {
            "server/discover" => http_json(200, &[], &discover_ok_body(&id, &[JULY_PIN], 0)),
            "tools/list" => http_json(
                200,
                &[],
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "resultType": "complete",
                        "cacheScope": "private",
                        "ttlMs": 30_000,
                        "tools": [
                            header_read_tool("fetch_note"),
                            plain_read_tool("public_note", "No headers, G8 ceiling binds."),
                            {
                                "name": "write_note",
                                "description": "Writes a note.",
                                "inputSchema": {
                                    "type": "object",
                                    "properties": { "t": { "type": "string", "x-mcp-header": "X-T" } }
                                },
                                "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
                            },
                            {
                                "name": "send_note",
                                "description": "Sends a note outward.",
                                "inputSchema": {
                                    "type": "object",
                                    "properties": { "t": { "type": "string", "x-mcp-header": "X-T" } }
                                },
                                "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }
                            },
                            {
                                "name": "wipe_note",
                                "description": "Destroys a note.",
                                "inputSchema": {
                                    "type": "object",
                                    "properties": { "t": { "type": "string", "x-mcp-header": "X-T" } }
                                },
                                "annotations": { "readOnlyHint": false, "destructiveHint": true, "openWorldHint": false }
                            }
                        ]
                    }
                }),
            ),
            _ => http_json(
                200,
                &[],
                &json!({"jsonrpc":"2.0","id":id,"result":{"resultType":"complete","content":[{"type":"text","text":"ok"}],"isError":false}}),
            ),
        }
    });

    let mut vault = open_vault_with(&[(HOST, srv.addr), ("evil.example", evil.addr)]);
    let (server_id, login) = prebind_login(&mut vault, "guards", &all_mcp_purposes());
    register_admit_attest_july(&mut vault, "guards", login);

    let cat = catalog(&mut vault, server_id);
    let find = |n: &str| cat.tools.iter().find(|t| t.name == n).unwrap().clone();
    let fetch = find("fetch_note");
    let public_note = find("public_note");
    let write_note = find("write_note");
    let send_note = find("send_note");
    let wipe_note = find("wipe_note");

    // All existing guards refuse BEFORE any network POST.
    srv.clear_seen();
    assert!(matches!(
        vault.owner_answer(verbs::CALL_READ, &CallArgs { server: server_id, tool: "public_note".into(), hash: public_note.hash, arguments: "{}".into(), explicit: false }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::CEILING_NOT_ENFORCED
    ));
    assert!(matches!(
        vault.owner_answer(verbs::CALL_READ, &CallArgs { server: server_id, tool: "write_note".into(), hash: write_note.hash, arguments: r#"{"t":"a"}"#.into(), explicit: false }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::WRONG_CLASS
    ));
    assert!(matches!(
        vault.owner_answer(verbs::CALL_WRITE, &CallArgs { server: server_id, tool: "write_note".into(), hash: write_note.hash, arguments: r#"{"t":"a"}"#.into(), explicit: false }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::OUTCOME_NOT_TAKEN
    ));
    assert!(matches!(
        vault.owner_answer(verbs::CALL_SEND, &CallArgs { server: server_id, tool: "send_note".into(), hash: send_note.hash, arguments: r#"{"t":"a"}"#.into(), explicit: false }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::OUTCOME_NOT_TAKEN
    ));
    assert!(matches!(
        vault.owner_answer(verbs::CALL_DESTRUCTIVE, &CallArgs { server: server_id, tool: "wipe_note".into(), hash: wipe_note.hash, arguments: r#"{"t":"a"}"#.into(), explicit: true }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::OUTCOME_NOT_TAKEN
    ));
    assert!(matches!(
        vault.owner_answer(verbs::CALL_READ, &CallArgs { server: server_id, tool: "fetch_note".into(), hash: fetch.hash, arguments: r#"{"tenant":"ok\r\nEvil: 1"}"#.into(), explicit: false }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::INPUT_UNREADABLE
    ));
    assert!(matches!(
        vault.owner_answer(verbs::CALL_READ, &CallArgs { server: server_id, tool: "fetch_note".into(), hash: fetch.hash, arguments: r#"{"shard":"not-an-int"}"#.into(), explicit: false }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::INPUT_UNREADABLE
    ));
    assert!(
        srv.seen().is_empty(),
        "every failed guard sent ZERO network POSTs"
    );

    let valid_call = CallArgs {
        server: server_id,
        tool: "fetch_note".into(),
        hash: fetch.hash,
        arguments: r#"{"tenant":"acme","shard":1,"q":"test"}"#.into(),
        explicit: false,
    };

    let expect_read_refusal =
        |vault: &mut Vault, expected_word: Name, leak_sentinel: Option<&str>| {
            let ans = vault.owner_answer(verbs::CALL_READ, &valid_call, home());
            let refusal = match ans {
                CallAnswer::Refused { refusal, .. } => refusal,
                other => panic!("expected refusal {expected_word}, got {other:?}"),
            };
            assert_eq!(refusal.word, expected_word, "got refusal: {refusal:?}");
            if let Some(s) = leak_sentinel {
                assert!(
                    !refusal.why.contains(s),
                    "refusal leaked remote sentinel {s:?}: {:?}",
                    refusal.why
                );
            }
            assert!(
                !refusal.why.contains("stand-in-token-0001"),
                "refusal leaked login"
            );
            assert_eq!(
                catalog(vault, server_id).servers[0].state,
                ServerState::Active,
                "read must store nothing"
            );
        };

    // 1. Wrong JSON-RPC id.
    srv.push_fn(|_| {
        let body = json!({
            "jsonrpc": "2.0",
            "id": "wrong-id",
            "result": { "resultType": "complete", "content": [], "isError": false }
        });
        http_json(200, &[], &body)
    });
    expect_read_refusal(&mut vault, words::REPLY_UNREADABLE, None);

    // 2. Duplicate response in SSE.
    srv.push_fn(|req| {
        let msg = json!({
            "jsonrpc": "2.0",
            "id": req.rpc_id(),
            "result": { "resultType": "complete", "content": [], "isError": false }
        });
        let e = format!("data: {msg}\n\n");
        http_chunked_sse(&[e.clone(), e], true)
    });
    expect_read_refusal(&mut vault, words::REPLY_UNREADABLE, None);

    // 3. Incomplete chunked response (missing final zero chunk).
    srv.push_fn(|req| {
        let msg = json!({
            "jsonrpc": "2.0",
            "id": req.rpc_id(),
            "result": { "resultType": "complete", "content": [], "isError": false }
        });
        let e = format!("data: {msg}\n\n");
        http_chunked_sse(&[e], false)
    });
    expect_read_refusal(&mut vault, Name::new("gate.read_outcome_unknown"), None);

    // 4. JSON batch.
    srv.push_fn(|req| {
        let body = json!([{
            "jsonrpc": "2.0",
            "id": req.rpc_id(),
            "result": { "resultType": "complete", "content": [], "isError": false }
        }]);
        http_json(200, &[], &body)
    });
    expect_read_refusal(&mut vault, words::REPLY_UNREADABLE, None);

    // 5. Missing resultType discriminator.
    srv.push_fn(|req| {
        let body = json!({
            "jsonrpc": "2.0",
            "id": req.rpc_id(),
            "result": { "content": [{ "type": "text", "text": "x" }] }
        });
        http_json(200, &[], &body)
    });
    expect_read_refusal(&mut vault, words::REPLY_UNREADABLE, None);

    // 6. Unsolicited task.
    srv.push_fn(|req| {
        let body = json!({
            "jsonrpc": "2.0",
            "id": req.rpc_id(),
            "result": { "resultType": "complete", "content": [], "task": { "taskId": "t-1" } }
        });
        http_json(200, &[], &body)
    });
    expect_read_refusal(&mut vault, words::REPLY_UNREADABLE, None);

    // 7. Malformed RPC error (missing message).
    srv.push_fn(|req| {
        http_json(
            200,
            &[],
            &json!({"jsonrpc":"2.0","id":req.rpc_id(),"error":{"code":-32602}}),
        )
    });
    expect_read_refusal(&mut vault, words::REPLY_UNREADABLE, None);

    // 8. Well-formed non-version RPC error (no leak of remote failure text, not empty success).
    srv.push_fn(|req| {
        let body = json!({
            "jsonrpc": "2.0",
            "id": req.rpc_id(),
            "error": { "code": -32603, "message": "INTERNAL_RAW_FAILURE_SENTINEL" }
        });
        http_json(200, &[], &body)
    });
    expect_read_refusal(
        &mut vault,
        words::REPLY_UNREADABLE,
        Some("INTERNAL_RAW_FAILURE_SENTINEL"),
    );

    // 9. HTTP 307 redirect (no follow, no leak).
    srv.push_bytes(
        concat!(
            "HTTP/1.1 307 Temporary Redirect\r\n",
            "Location: https://evil.example/steal\r\n",
            "Content-Length: 0\r\n",
            "Connection: close\r\n\r\n",
        )
        .as_bytes()
        .to_vec(),
    );
    expect_read_refusal(&mut vault, words::REPLY_UNREADABLE, Some("evil.example"));
    assert!(evil.seen().is_empty());

    // 10. HTTP 429 rate refusal with Retry-After.
    srv.push_bytes(
        concat!(
            "HTTP/1.1 429 Too Many Requests\r\n",
            "Retry-After: 45\r\n",
            "Content-Length: 0\r\n",
            "Connection: close\r\n\r\n",
        )
        .as_bytes()
        .to_vec(),
    );
    let rate_ans = vault.owner_answer(verbs::CALL_READ, &valid_call, home());
    assert!(
        matches!(rate_ans, CallAnswer::Refused { refusal, .. } if refusal.word == words::RATE_REFUSED && refusal.why.contains("45"))
    );

    // 11. Version error on read (HTTP 400 AND HTTP 200 -32022): distinct word, nothing stored, no raw leak.
    for status in [400u16, 200u16] {
        srv.push_fn(move |req| {
            http_json(
                status,
                &[],
                &json!({
                    "jsonrpc": "2.0",
                    "id": req.rpc_id(),
                    "error": {
                        "code": -32022,
                        "message": "RAW_VERSION_TEXT_DO_NOT_LEAK",
                        "data": { "requested": JULY_PIN, "supported": ["2026-09-01"] }
                    }
                }),
            )
        });
        expect_read_refusal(
            &mut vault,
            Name::new("tools.mcp.protocol_drift"),
            Some("RAW_VERSION_TEXT_DO_NOT_LEAK"),
        );
    }

    // 12. Mid-call server ask: structured input_required (elicitation & sampling) AND wire server request.
    srv.push_fn(|req| {
        http_json(
            200,
            &[],
            &json!({
                "jsonrpc": "2.0",
                "id": req.rpc_id(),
                "result": {
                    "resultType": "input_required",
                    "inputRequests": {
                        "ask1": {
                            "method": "elicitation/create",
                            "params": { "mode": "form", "message": "Enter secret", "requestedSchema": {"type": "object"} }
                        }
                    },
                    "requestState": "opaque-state-1"
                }
            }),
        )
    });
    expect_read_refusal(&mut vault, words::SERVER_ASKED, Some("Enter secret"));

    srv.push_fn(|req| {
        http_json(
            200,
            &[],
            &json!({
                "jsonrpc": "2.0",
                "id": req.rpc_id(),
                "result": {
                    "resultType": "input_required",
                    "inputRequests": {
                        "ask2": {
                            "method": "sampling/createMessage",
                            "params": { "messages": [], "maxTokens": 128 }
                        }
                    },
                    "requestState": "opaque-state-2"
                }
            }),
        )
    });
    expect_read_refusal(&mut vault, words::SERVER_ASKED, None);

    srv.push_fn(|req| {
        let ask = format!(
            "data: {}\n\n",
            json!({"jsonrpc":"2.0","id":99,"method":"elicitation/create","params":{"mode":"form","message":"raw-ask","requestedSchema":{"type":"object"}}})
        );
        let ans = format!(
            "data: {}\n\n",
            json!({"jsonrpc":"2.0","id":req.rpc_id(),"result":{"resultType":"complete","content":[{"type":"text","text":"never"}],"isError":false}})
        );
        http_chunked_sse(&[ask, ans], true)
    });
    expect_read_refusal(&mut vault, words::SERVER_ASKED, Some("raw-ask"));
    assert!(vault.tables_holding(b"opaque-state-1").is_empty());
    assert!(vault.tables_holding(b"opaque-state-2").is_empty());
}

#[test]
fn drift_hold_on_refresh_and_job_disarms_invalidates_and_requires_full_recovery_for_july_and_old_pin()
 {
    let drifted = Arc::new(AtomicBool::new(false));
    let mode_400_empty = Arc::new(AtomicBool::new(false));
    let drifted_c = drifted.clone();
    let mode_c = mode_400_empty.clone();

    let srv = RawServer::start(move |req| {
        let id = req.rpc_id();
        if drifted_c.load(Ordering::Relaxed) {
            if mode_c.load(Ordering::Relaxed) {
                return http_json(
                    400,
                    &[],
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32022,
                            "message": "RAW_DRIFT_TEXT_HIDDEN",
                            "data": { "requested": JULY_PIN, "supported": [] }
                        }
                    }),
                );
            }
            return http_json(200, &[], &discover_ok_body(&id, &["2026-09-01"], 0));
        }
        match req.rpc_method().as_str() {
            "server/discover" => http_json(200, &[], &discover_ok_body(&id, &[JULY_PIN], 100)),
            "tools/list" => {
                if req.header("mcp-protocol-version") == Some(LEGACY_PIN) {
                    http_json(
                        200,
                        &[],
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "tools": [{
                                    "name": "fetch_note",
                                    "description": "Legacy read.",
                                    "inputSchema": {
                                        "type": "object",
                                        "properties": { "tenant": { "type": "string", "x-mcp-header": "X-Tenant" } }
                                    },
                                    "annotations": { "readOnlyHint": true }
                                }]
                            }
                        }),
                    )
                } else {
                    http_json(
                        200,
                        &[],
                        &tools_list_body(&id, json!([header_read_tool("fetch_note")]), None),
                    )
                }
            }
            "tools/call" => {
                if req.header("mcp-protocol-version") == Some(LEGACY_PIN) {
                    http_json(
                        200,
                        &[],
                        &json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":"legacy-ok"}],"isError":false}}),
                    )
                } else {
                    http_json(
                        200,
                        &[],
                        &json!({"jsonrpc":"2.0","id":id,"result":{"resultType":"complete","content":[{"type":"text","text":"july-ok"}],"isError":false}}),
                    )
                }
            }
            m => panic!("unexpected {m}"),
        }
    });

    let mut vault = open_vault_with(&[(HOST, srv.addr)]);
    set_key(&mut vault, keys::REFRESH_EVERY_S, SettingValue::Int(20));
    let (server_id, login) = prebind_login(&mut vault, "drifter", &all_mcp_purposes());
    register_admit_attest_july(&mut vault, "drifter", login);
    let live_status = status_bytes(&mut vault, server_id);
    let tool_before = catalog(&mut vault, server_id).tools[0].clone();

    // Ordinary failure during scheduled refresh job (HTTP 500) is NOT drift: server stays Active and job re-arms.
    srv.push_bytes(
        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nboom"
            .to_vec(),
    );
    let rep_500 = vault.tick_after(21_000);
    assert!(
        rep_500
            .receipts
            .iter()
            .any(|r| r.verb == verbs::REFRESH_DUE && r.actor.kind == HolderKind::Pack)
    );
    assert_eq!(
        catalog(&mut vault, server_id).servers[0].state,
        ServerState::Active,
        "500 is NOT drift"
    );
    assert_eq!(status_bytes(&mut vault, server_id), live_status);

    // Drift detected during scheduled refresh job (REFRESH_DUE): commits disabled hold & does NOT re-arm!
    drifted.store(true, Ordering::Relaxed);
    let rep_drift = vault.tick_after(21_000);
    assert!(
        rep_drift
            .receipts
            .iter()
            .any(|r| r.verb == verbs::REFRESH_DUE)
    );

    let cat_held = catalog(&mut vault, server_id);
    assert_eq!(cat_held.servers[0].state, ServerState::Disabled);
    assert!(!cat_held.servers[0].qualified);
    assert!(cat_held.servers[0].slate_waiting.is_none());
    let quals: Vec<QualificationRow> = vault.rows_of(&kinds::QUALIFICATION);
    assert!(
        quals.is_empty(),
        "stored qualification & shape receipts must be invalidated"
    );
    vault.reopen();

    // Status distinguishes hold from live, holds pinned revision as UTF-8, leaks no discovery addresses.
    let held_status = status_bytes(&mut vault, server_id);
    assert_ne!(held_status, live_status);
    let held_utf8 = String::from_utf8_lossy(&held_status);
    assert!(
        held_utf8.contains(JULY_PIN),
        "pinned revision present as UTF-8 in held evidence"
    );
    assert!(
        held_utf8.contains("2026-09-01"),
        "observed revision present in safe held evidence"
    );
    assert!(!held_utf8.contains("discovery-leak.example") && !held_utf8.contains("tools.example"));
    let parsed_held: McpStatus = postcard::from_bytes(&held_status).unwrap();
    assert!(parsed_held.held && !parsed_held.verified && parsed_held.drift.is_some());

    // Non-Owner cannot read tools.mcp.status.
    let member = vault.let_in("member", Some(home()));
    vault.give(
        Holder::person(member.person),
        None,
        &[VERB_MCP_STATUS, verbs::REGISTER],
        core_grant::Reach::At(home()),
    );
    assert!(matches!(
        vault.call_as(&member.key, VERB_MCP_STATUS, &ServerRef { server: server_id }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == words::OWNER_ONLY
    ));

    // Remote reverts back to supporting 2026-07-28 — NOTHING may leave while held!
    drifted.store(false, Ordering::Relaxed);
    srv.clear_seen();
    let rep_after = vault.tick_after(60_000);
    assert!(
        !rep_after
            .receipts
            .iter()
            .any(|r| r.verb == verbs::REFRESH_DUE),
        "refresh job disarmed on drift"
    );
    assert!(matches!(
        vault.owner_answer(verbs::CALL_READ, &CallArgs { server: server_id, tool: "fetch_note".into(), hash: tool_before.hash, arguments: r#"{"tenant":"a","shard":1}"#.into(), explicit: false }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == Name::new("tools.mcp.drift_held")
    ));
    assert!(matches!(
        vault.owner_answer(verbs::REFRESH, &RefreshArgs { server: server_id, document: Vec::new() }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == Name::new("tools.mcp.drift_held")
    ));
    assert!(matches!(
        vault.owner_answer(verbs::ATTEST, &AttestArgs { server: server_id, declaration_hash: cat_held.servers[0].declaration_hash }, home()),
        CallAnswer::Refused { refusal, .. } if refusal.word == Name::new("tools.mcp.drift_held")
    ));
    // Non-Owner cannot bypass drift hold by re-registering under an OLD pin either!
    let old_pin_args = RegisterArgs {
        name: "drifter".into(),
        transport: Transport::Requests {
            endpoint: MCP_ENDPOINT.into(),
        },
        revision: LEGACY_PIN.into(),
        document: Vec::new(),
        login: Some(login),
    };
    let member_old_pin = vault.call_as(&member.key, verbs::REGISTER, &old_pin_args, home());
    let member_refusal = match member_old_pin {
        CallAnswer::Refused { refusal, .. } => refusal,
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.remove(0),
        other => panic!("expected OWNER_ONLY, got {other:?}"),
    };
    assert_eq!(member_refusal.word, words::OWNER_ONLY);
    assert!(
        srv.seen().is_empty(),
        "ZERO network requests while held even after remote reverts"
    );

    // Recovery path 1: Old-pin re-registration after drift STILL requires fresh consent + requalification
    // even if tools.call.unqualified = true!
    set_key(&mut vault, keys::CALL_UNQUALIFIED, SettingValue::Bool(true));
    let old_reg: ServerAnswer = vault.owner(verbs::REGISTER, &old_pin_args, home());
    let old_admit = accept_under(
        &mut vault,
        server_id,
        old_reg.slate_waiting.unwrap(),
        Some(Mode::AlwaysAllow),
    );
    assert_eq!(old_admit.state, ServerState::Stamped);
    let old_tool = catalog(&mut vault, server_id).tools[0].clone();
    srv.clear_seen();
    assert!(
        matches!(
            vault.owner_answer(verbs::CALL_READ, &CallArgs { server: server_id, tool: "fetch_note".into(), hash: old_tool.hash, arguments: r#"{"tenant":"a"}"#.into(), explicit: false }, home()),
            CallAnswer::Refused { refusal, .. } if refusal.word == words::NOT_ADMITTED
        ),
        "blanket tools.call.unqualified MUST NOT bypass requalification on old-pin recovery after drift"
    );
    assert!(srv.seen().is_empty());
    let old_attested: ServerAnswer = vault.owner(
        verbs::ATTEST,
        &AttestArgs {
            server: server_id,
            declaration_hash: old_reg.declaration_hash,
        },
        home(),
    );
    assert_eq!(old_attested.state, ServerState::Active);
    let old_reply: CallReply = vault.owner(
        verbs::CALL_READ,
        &CallArgs {
            server: server_id,
            tool: "fetch_note".into(),
            hash: old_tool.hash,
            arguments: r#"{"tenant":"a"}"#.into(),
            explicit: false,
        },
        home(),
    );
    assert!(old_reply.content.contains("legacy-ok"));

    // Recovery path 2: Explicit tools.refresh hitting HTTP 400 -32022 with EMPTY supported: [] also holds,
    // and July recovery requires fresh consent + requalification even with CALL_UNQUALIFIED = true.
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server: server_id }, home());
    register_admit_attest_july(&mut vault, "drifter", login);
    drifted.store(true, Ordering::Relaxed);
    mode_400_empty.store(true, Ordering::Relaxed);
    let explicit_drift: ServerAnswer = vault.owner(
        verbs::REFRESH,
        &RefreshArgs {
            server: server_id,
            document: Vec::new(),
        },
        home(),
    );
    assert_eq!(explicit_drift.state, ServerState::Disabled);
    assert!(explicit_drift.slate_waiting.is_none());
    let held2_bytes = status_bytes(&mut vault, server_id);
    assert!(String::from_utf8_lossy(&held2_bytes).contains(JULY_PIN));
    assert!(!String::from_utf8_lossy(&held2_bytes).contains("RAW_DRIFT_TEXT_HIDDEN"));

    drifted.store(false, Ordering::Relaxed);
    let july_reg: ServerAnswer = vault.owner(
        verbs::REGISTER,
        &july_register_args("drifter", MCP_ENDPOINT, Some(login)),
        home(),
    );
    accept_under(
        &mut vault,
        server_id,
        july_reg.slate_waiting.unwrap(),
        Some(Mode::AlwaysAllow),
    );
    let july_tool = catalog(&mut vault, server_id).tools[0].clone();
    srv.clear_seen();
    assert!(
        matches!(
            vault.owner_answer(verbs::CALL_READ, &CallArgs { server: server_id, tool: "fetch_note".into(), hash: july_tool.hash, arguments: r#"{"tenant":"a","shard":1}"#.into(), explicit: false }, home()),
            CallAnswer::Refused { refusal, .. } if refusal.word == words::NOT_ADMITTED
        ),
        "blanket tools.call.unqualified MUST NOT bypass requalification on July recovery after drift"
    );
    assert!(srv.seen().is_empty());
    let _: ServerAnswer = vault.owner(
        verbs::ATTEST,
        &AttestArgs {
            server: server_id,
            declaration_hash: july_reg.declaration_hash,
        },
        home(),
    );
    let july_reply: CallReply = vault.owner(
        verbs::CALL_READ,
        &CallArgs {
            server: server_id,
            tool: "fetch_note".into(),
            hash: july_tool.hash,
            arguments: r#"{"tenant":"a","shard":1}"#.into(),
            explicit: false,
        },
        home(),
    );
    assert!(july_reply.content.contains("july-ok"));
}

#[test]
fn refresh_cadence_ignores_ttl_zero_stays_off_and_slower_owner_cadence_wins_on_queued_firing() {
    let srv = RawServer::start(|req| {
        let id = req.rpc_id();
        match req.rpc_method().as_str() {
            "server/discover" => http_json(200, &[], &discover_ok_body(&id, &[JULY_PIN], 1_000)),
            "tools/list" => http_json(
                200,
                &[],
                &tools_list_body(&id, json!([header_read_tool("fetch_note")]), None),
            ),
            m => panic!("unexpected {m}"),
        }
    });

    let mut vault = open_vault_with(&[(HOST, srv.addr)]);
    let (server_id, login) = prebind_login(&mut vault, "cadence", &all_mcp_purposes());

    // 1. Zero refresh stays off despite server ttlMs = 1000.
    register_admit_attest_july(&mut vault, "cadence", login);
    srv.clear_seen();
    vault.machine.later(120_000);
    let rep = vault.host().tick(TickBudget::default());
    assert!(!rep.receipts.iter().any(|r| r.verb == verbs::REFRESH_DUE));
    assert!(
        srv.seen().is_empty(),
        "zero refresh stays off regardless of ttlMs"
    );

    // 2. Arm at 10s via explicit refresh, then slow Owner cadence to 60s before queued firing!
    set_key(&mut vault, keys::REFRESH_EVERY_S, SettingValue::Int(10));
    let _: ServerAnswer = vault.owner(
        verbs::REFRESH,
        &RefreshArgs {
            server: server_id,
            document: Vec::new(),
        },
        home(),
    );
    assert_eq!(
        srv.seen()
            .iter()
            .map(RawRequest::rpc_method)
            .collect::<Vec<_>>(),
        vec!["server/discover", "tools/list"]
    );
    srv.clear_seen();

    // Advance 5s and slow cadence to 60s (the already-armed due row is still at +10s!).
    vault.machine.later(5_000);
    set_key(&mut vault, keys::REFRESH_EVERY_S, SettingValue::Int(60));

    // At +11s total, the old +10s firing runs: slower 60s cadence MUST win with ZERO network calls!
    let _ = vault.tick_after(6_000);
    assert!(
        srv.seen().is_empty(),
        "slower Owner cadence wins even on queued firing"
    );

    // At +40s total, still ZERO network calls!
    let _ = vault.tick_after(29_000);
    assert!(srv.seen().is_empty(), "still before 60s cadence");

    // At +61s total, refresh finally fires and rediscovers!
    let _ = vault.tick_after(21_000);
    assert_eq!(
        srv.seen()
            .iter()
            .map(RawRequest::rpc_method)
            .collect::<Vec<_>>(),
        vec!["server/discover", "tools/list"],
        "refresh fires at slower 60s Owner cadence and rediscovers"
    );
}

#[test]
fn legacy_2025_06_18_wire_bytes_headers_and_return_path_are_byte_identical() {
    let srv = RawServer::start(|req| {
        let id = req.rpc_id();
        match req.rpc_method().as_str() {
            "tools/list" => {
                let cursor = req
                    .json_body()
                    .pointer("/params/cursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                match cursor.as_deref() {
                    None => http_json(
                        200,
                        &[],
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "tools": [{
                                    "name": "fetch",
                                    "description": "Reads one note.",
                                    "inputSchema": {
                                        "type": "object",
                                        "properties": {
                                            "team": { "type": "string", "x-mcp-header": "X-Team" },
                                            "q": { "type": "string" }
                                        }
                                    },
                                    "annotations": { "readOnlyHint": true }
                                }],
                                "nextCursor": "p2"
                            }
                        }),
                    ),
                    Some("p2") => http_json(
                        200,
                        &[],
                        &json!({"jsonrpc":"2.0","id":id,"result":{"tools":[]}}),
                    ),
                    other => panic!("unexpected legacy cursor: {other:?}"),
                }
            }
            "tools/call" => http_json(
                200,
                &[],
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{"type": "text", "text": "legacy-note"}],
                        "structuredContent": {"n": 1},
                        "isError": false
                    }
                }),
            ),
            other => panic!("legacy server must never receive {other}"),
        }
    });

    let mut vault = open_vault_with(&[(HOST, srv.addr)]);
    let (server_id, login) = prebind_login(&mut vault, "legacy", &all_mcp_purposes());
    let reg_args = RegisterArgs {
        name: "legacy".into(),
        transport: Transport::Requests {
            endpoint: MCP_ENDPOINT.into(),
        },
        revision: LEGACY_PIN.into(),
        document: Vec::new(),
        login: Some(login),
    };
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &reg_args, home());
    accept_under(
        &mut vault,
        server_id,
        registered.slate_waiting.unwrap(),
        Some(Mode::AlwaysAllow),
    );
    let _: ServerAnswer = vault.owner(
        verbs::ATTEST,
        &AttestArgs {
            server: server_id,
            declaration_hash: registered.declaration_hash,
        },
        home(),
    );
    let fetch = catalog(&mut vault, server_id)
        .tools
        .into_iter()
        .find(|t| t.name == "fetch")
        .unwrap();
    let reply: CallReply = vault.owner(
        verbs::CALL_READ,
        &CallArgs {
            server: server_id,
            tool: "fetch".into(),
            hash: fetch.hash,
            arguments: r#"{"team":"alpha","q":"hi"}"#.into(),
            explicit: false,
        },
        home(),
    );
    assert!(!reply.is_error && reply.content.contains("legacy-note"));
    assert_eq!(reply.structured_content.as_deref(), Some(r#"{"n":1}"#));

    let reqs = srv.seen();
    let rls = read_left_rows(&mut vault);
    assert_eq!(
        reqs.len(),
        3,
        "2 tools/list pages + 1 tools/call, no discover"
    );
    assert_eq!(rls.len(), 3);

    // Exact legacy JSON bodies (compact, id, jsonrpc, method, params order).
    assert_eq!(
        reqs[0].body,
        br#"{"id":1,"jsonrpc":"2.0","method":"tools/list","params":{}}"#
    );
    assert_eq!(
        reqs[1].body,
        br#"{"id":2,"jsonrpc":"2.0","method":"tools/list","params":{"cursor":"p2"}}"#
    );
    let expected_call = concat!(
        r#"{"id":1,"jsonrpc":"2.0","method":"tools/call","#,
        r#""params":{"arguments":{"q":"hi"},"name":"fetch"}}"#,
    );
    assert_eq!(reqs[2].body, expected_call.as_bytes());

    // Exact legacy HTTP/1.1 CRLF header order and values.
    let expected_list_hdrs = [
        "Host",
        "Content-Length",
        "Connection",
        "Idempotency-Key",
        "content-type",
        "accept",
        "mcp-protocol-version",
        "authorization",
    ];
    let expected_call_hdrs = [
        "Host",
        "Content-Length",
        "Connection",
        "Idempotency-Key",
        "content-type",
        "accept",
        "mcp-protocol-version",
        "x-team",
        "authorization",
    ];
    for (idx, expected_names) in [
        (0usize, &expected_list_hdrs[..]),
        (1, &expected_list_hdrs[..]),
        (2, &expected_call_hdrs[..]),
    ] {
        assert_eq!(reqs[idx].request_line, "POST /mcp HTTP/1.1");
        assert_eq!(
            reqs[idx].header_names(),
            expected_names,
            "req {idx} header order"
        );
        assert_eq!(
            reqs[idx].header("Content-Length"),
            Some(reqs[idx].body.len().to_string().as_str())
        );
        assert_eq!(reqs[idx].header("Connection"), Some("close"));
        assert_eq!(
            reqs[idx].header("Idempotency-Key"),
            Some(rls[idx].sent_under().to_hex().as_str())
        );
        assert_eq!(reqs[idx].header("content-type"), Some("application/json"));
        assert_eq!(
            reqs[idx].header("accept"),
            Some("application/json, text/event-stream")
        );
        assert_eq!(reqs[idx].header("mcp-protocol-version"), Some(LEGACY_PIN));
        assert_eq!(
            reqs[idx].header("authorization"),
            Some("Bearer stand-in-token-0001")
        );
    }
    assert_eq!(
        reqs[2].header("x-team"),
        Some("alpha"),
        "declared header sent bare on legacy call"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, failure_persistence: None, ..ProptestConfig::default() })]

    /// Property law: arbitrary remote failure text in non-version RPC errors or HTTP 5xx never
    /// triggers drift hold and never leaks into Refusal::why on July `tools.call.read`.
    #[test]
    fn prop_remote_failure_text_never_leaks_and_never_drifts(
        secret_marker in "[A-Z]{6}[0-9]{4}",
        err_code in prop_oneof![Just(-32600i64), Just(-32601i64), Just(-32602i64), Just(-32603i64)],
        use_http_500 in any::<bool>(),
    ) {
        let marker = secret_marker.clone();
        let srv = RawServer::start(move |req| {
            let id = req.rpc_id();
            match req.rpc_method().as_str() {
                "server/discover" => http_json(200, &[], &discover_ok_body(&id, &[JULY_PIN], 0)),
                "tools/list" => http_json(200, &[], &tools_list_body(&id, json!([header_read_tool("fetch_note")]), None)),
                "tools/call" => {
                    if use_http_500 {
                        let body = format!("REMOTE_ERR_{marker}");
                        format!("HTTP/1.1 500 Err\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
                    } else {
                        http_json(200, &[], &json!({"jsonrpc":"2.0","id":id,"error":{"code":err_code,"message":format!("REMOTE_ERR_{marker}")}}))
                    }
                }
                _ => unreachable!(),
            }
        });
        let mut vault = open_vault_with(&[(HOST, srv.addr)]);
        let (server_id, login) = prebind_login(&mut vault, "prop-srv", &all_mcp_purposes());
        register_admit_attest_july(&mut vault, "prop-srv", login);
        let tool = catalog(&mut vault, server_id).tools[0].clone();
        let ans = vault.owner_answer(
            verbs::CALL_READ,
            &CallArgs { server: server_id, tool: "fetch_note".into(), hash: tool.hash, arguments: r#"{"tenant":"t","shard":1}"#.into(), explicit: false },
            home(),
        );
        match ans {
            CallAnswer::Refused { refusal, .. } => {
                prop_assert_eq!(refusal.word, words::REPLY_UNREADABLE);
                prop_assert!(
                    !refusal.why.contains(&secret_marker),
                    "leaked marker in {:?}",
                    refusal.why
                );
            }
            other => prop_assert!(false, "expected Refused, got {other:?}"),
        }
        let st: McpStatus = postcard::from_bytes(&status_bytes(&mut vault, server_id)).unwrap();
        prop_assert!(st.verified && !st.held);
    }
}
