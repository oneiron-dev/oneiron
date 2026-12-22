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
