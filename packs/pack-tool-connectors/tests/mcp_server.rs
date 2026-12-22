//! End-to-end and property tests for MCP `2026-07-28` Requests profile wiring, drift hold/recovery,
//! `tools.mcp.bounds`, `tools.mcp.status`, and byte-identical legacy `2025-06-18` compatibility.

#[rustfmt::skip]
#[path = "tools/harness.rs"]
mod harness;

use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::effect::ReadLeft;
use core_gate::kinds::TABLE_READ_LEFT;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Moment, ScopeValue};
use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use core_secret::broker::{Binding, Destination, Placement};
use harness::{Build, HOST, KEPT, READ, Vault, accept_under, catalog, home, register_args};
use pack_grant_slate::forms::Mode;
use pack_tool_connectors::forms::mcp::McpStatus;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::{body, declaration, kinds, server_key, tool_key, verbs, words};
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
