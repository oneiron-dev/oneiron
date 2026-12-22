//! A stand-in for an MCP server of the pin `2026-07-28` on loopback, and the Owner's steps that put it in force.

#![allow(dead_code)]

use super::harness::{ENDPOINT, HOST, KEPT, READ, Vault, accept_under, home, register_args};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_secret::broker::{Binding, Destination, Placement};
use pack_grant_slate::forms::Mode;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::verbs;
use proofs_host::{Answer, Route, Seen, Service};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub const PIN: &str = "2026-07-28";

/// An answer as it goes over the wire, with this content type.
pub fn answer(status: u16, content_type: &str, body: &str) -> Answer {
    let length = body.len();
    let head =
        format!("HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nContent-Length: {length}");
    Answer::as_written(format!("{head}\r\nConnection: close\r\n\r\n{body}"))
}

pub fn json_answer(body: &Value) -> Answer {
    answer(200, "application/json", &body.to_string())
}

/// The JSON-RPC message of a request.
pub fn rpc(seen: &Seen) -> Value {
    serde_json::from_slice(&seen.body).unwrap()
}

/// The JSON-RPC answer to `request` with this result.
pub fn result(request: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": request["id"], "result": result})
}

/// What a server says of itself: its pin, and these capabilities.
pub fn discovered(capabilities: Value) -> Value {
    json!({"resultType": "complete", "supportedVersions": [PIN], "capabilities": capabilities, "ttlMs": 0,
        "cacheScope": "private"})
}

pub fn listed(tools: Value) -> Value {
    json!({"resultType": "complete", "ttlMs": 1, "cacheScope": "private", "tools": tools})
}

type Reply = Box<dyn FnOnce(&Value) -> Answer + Send>;

/// The stand-in with one tool to read by, `fetch_note`; a call of it is answered by the next of the waiting replies.
pub struct Mcp {
    pub service: Service,
    replies: Arc<Mutex<VecDeque<Reply>>>,
}

impl Mcp {
    pub fn start() -> Mcp {
        let replies: Arc<Mutex<VecDeque<Reply>>> = Arc::default();
        let waiting = replies.clone();
        let tool = json!({"name": "fetch_note", "description": "Reads a note.",
            "inputSchema": {"type": "object", "properties": {"query": {"type": "string"},
                "tenant": {"type": "string", "x-mcp-header": "x-tenant"}}},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false}});
        let answer = move |seen: &Seen| {
            let request = rpc(seen);
            let told = match request["method"].as_str().unwrap() {
                "server/discover" => discovered(json!({"tools": {}})),
                "tools/list" => listed(json!([tool])),
                _ => {
                    let reply = waiting.lock().unwrap().pop_front();
                    return reply.expect("a reply waits for the call")(&request);
                }
            };
            json_answer(&result(&request, told))
        };
        let service = Service::start(vec![Route::new("POST", "/api", answer)]);
        Mcp { service, replies }
    }

    /// The next call of the tool is answered so.
    pub fn next(&self, reply: impl FnOnce(&Value) -> Answer + Send + 'static) {
        self.replies.lock().unwrap().push_back(Box::new(reply));
    }

    /// The next call of the tool has this result.
    pub fn next_result(&self, told: Value) {
        self.next(move |request| json_answer(&result(request, told)));
    }
}

/// The arguments that register a server of this pin with a kept login, bound to it for `purposes`.
pub fn registration(vault: &mut Vault, pin: &str, purposes: &[Name]) -> RegisterArgs {
    let args = register_args("notes", &[READ]);
    let server = vault
        .owner::<_, ServerAnswer>(verbs::REGISTER, &args, home())
        .server;
    let destination = Destination {
        host: HOST.into(),
        subdomains: false,
    };
    let bind = |purpose: &Name| Binding {
        account: server,
        destination: destination.clone(),
        purpose: purpose.clone(),
    };
    let put = PutArgs {
        bindings: purposes.iter().map(bind).collect(),
        placement: Placement::BearerHeader,
        paid: false,
        value: KEPT.to_vec(),
    };
    let log = core_vault::log::log_place();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &put, log);
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server }, home());
    RegisterArgs {
        transport: Transport::Requests {
            endpoint: ENDPOINT.into(),
        },
        revision: pin.into(),
        document: Vec::new(),
        login: Some(kept.secret.0),
        ..args
    }
}

/// Registered and its slate accepted; not attested yet.
pub fn admitted(vault: &mut Vault, args: &RegisterArgs) -> ServerAnswer {
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, args, home());
    let waiting = registered.slate_waiting.unwrap();
    accept_under(vault, registered.server, waiting, Some(Mode::AlwaysAllow));
    registered
}

pub fn attest(vault: &mut Vault, registered: &ServerAnswer) {
    let args = AttestArgs {
        server: registered.server,
        declaration_hash: registered.declaration_hash,
    };
    let attested: ServerAnswer = vault.owner(verbs::ATTEST, &args, home());
    assert_eq!(attested.state, ServerState::Active);
}

/// The stand-in in force for calls: its id.
pub fn mcp_in_force(vault: &mut Vault, purposes: &[Name]) -> Id {
    let args = registration(vault, PIN, purposes);
    let registered = admitted(vault, &args);
    attest(vault, &registered);
    registered.server
}
