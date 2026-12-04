//! The pack's rows at the bound login's destination, through the base host: a tool server is registered with its
//! kept login bound, and the listing it sends fits the pack's read row and goes to that binding's destination; the
//! same listing without a login has no row and nothing leaves. (A write with the login bound is refused by the pack
//! before anything leaves: `fail_closed`.)

use crate::harness::*;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::verbs;
use proofs_host::{Answer, Route, Service};
use serde_json::{Value, json};

/// The tool server's address: the host the stand-in answers for, at the path the Owner types.
const MCP_ENDPOINT: &str = "https://tools.example/mcp";

/// A stand-in tool server on loopback: `POST /mcp` answers a JSON-RPC `tools/list` with one tool that says it only
/// reads, under the request's own id (the shapes of the protocol's `tools/list` result: `tools`, each with `name`,
/// `description`, `inputSchema` and `annotations`). It counts what it saw.
fn tool_server() -> Service {
    Service::start(vec![Route::new("POST", "/mcp", |seen| {
        let id = serde_json::from_slice::<Value>(&seen.body).ok().and_then(|message| message.get("id").cloned()).unwrap_or(Value::Null);
        let tool = json!({"name": "read_note", "description": "Reads one note.", "inputSchema": {"type": "object", "properties": {}}, "annotations": {"readOnlyHint": true}});
        Answer::new(200, serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "result": {"tools": [tool]}})).expect("a JSON value encodes"))
    })])
}

fn tool_server_args(name: &str, login: Option<core_pack_api::base::fingerprint::Id>) -> RegisterArgs {
    RegisterArgs { name: name.into(), transport: Transport::Requests { endpoint: MCP_ENDPOINT.into() }, revision: "2025-06-18".into(), document: Vec::new(), login }
}

/// The door of the row: the server is first registered from a description file (no request) to learn its id; the
/// Owner keeps a login bound to that id at the server's host for the listing's verbs; the server is switched off
/// and registered again under the same name as a tool server with the login's handle. Its `tools/list` is one
/// `POST /mcp` that reaches the binding's destination with the login placed, and its slate waits.
#[test]
fn with_its_login_bound_a_tool_servers_listing_fits_the_read_row_and_reaches_the_bindings_destination() {
    use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
    use core_secret::broker::{Binding, Destination, Placement};
    let service = tool_server();
    let mut vault = open(&service);
    let server = vault.owner::<_, ServerAnswer>(verbs::REGISTER, &register_args("mcp", &[READ]), home()).server;
    let bindings = [verbs::REGISTER, verbs::REFRESH].map(|purpose| Binding { account: server, destination: Destination { host: HOST.into(), subdomains: false }, purpose }).to_vec();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: KEPT.to_vec() }, core_vault::log::log_place());
    let _: ServerAnswer = vault.owner(verbs::DISABLE, &ServerRef { server }, home());
    assert!(service.seen().is_empty(), "a description file is read with no request");
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &tool_server_args("mcp", Some(kept.secret.0)), home());
    assert_eq!(registered.server, server, "the same name keeps its id");
    assert!(registered.slate_waiting.is_some(), "the listed tool waits for a slate: {registered:?}");
    let seen = service.seen();
    assert_eq!(seen.iter().map(|s| (s.method.as_str(), s.path.as_str())).collect::<Vec<_>>(), vec![("POST", "/mcp")], "one listing request, at the server's address");
    assert_eq!(seen[0].header("authorization"), Some("Bearer stand-in-token-0001"), "the kept login is placed at the binding's destination");
    assert!(String::from_utf8_lossy(&seen[0].body).contains("tools/list"));
    let holding = vault.tables_holding(KEPT);
    assert!(holding.iter().all(|table| !table.starts_with("tools.")), "no row of the pack holds the login's value: {holding:?}");
}

/// The other side of the row: a tool server registered WITHOUT a login sends a listing that no row covers (the row
/// is at a bound login's destination); the read door refuses it and nothing reaches the server.
#[test]
fn without_a_login_a_tool_servers_listing_has_no_row_and_nothing_reaches_the_server() {
    let service = tool_server();
    let mut vault = open(&service);
    let refusal = match vault.owner_answer(verbs::REGISTER, &tool_server_args("mcp", None), home()) {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("a listing with no row does not go out: {other:?}"),
    };
    assert_eq!(refusal.word, Name::new("gate.read_outside_not_a_read"), "{refusal:?}");
    assert!(service.seen().is_empty(), "nothing reached the server");
}
