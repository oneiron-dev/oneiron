//! Sentence 8, the half the pack sees: a header argument reaches the wire as a header, a class of its own; a tool
//! that takes one is admitted with that ceiling and the slate shows it. What a calling run read is seen by the
//! Gate alone (G8): every answer that shows a tool below that ceiling says the ceiling is NOT ENFORCED YET.

use crate::harness::*;
use pack_grant_slate::forms as slate;
use pack_tool_connectors::forms::*;
use pack_tool_connectors::verbs;
use serde_json::json;

fn traced_document() -> Vec<u8> {
    let id = json!({"name": "id", "in": "path", "required": true, "schema": {"type": "string"}});
    let trace = json!({"name": "X-Trace", "in": "header", "required": false, "schema": {"type": "string"}});
    let op = |id_: &str, params: serde_json::Value| json!({"get": {"operationId": id_, "description": "Reads one note.", "parameters": params, "responses": {"200": {"description": "ok"}}}});
    let paths = json!({"/read_note/{id}": op("read_note", json!([id.clone()])), "/traced_read/{id}": op("traced_read", json!([id, trace]))});
    serde_json::to_vec(&json!({"openapi": "3.1.0", "info": {"title": "Notes", "version": "1"}, "servers": [{"url": "/api"}], "paths": paths})).expect("a JSON value encodes")
}

#[test]
fn a_tool_that_takes_a_header_argument_is_admitted_at_the_header_class_and_a_lower_ceiling_says_not_enforced_yet() {
    let service = server();
    let mut vault = open(&service);
    let registered: ServerAnswer = vault.owner(verbs::REGISTER, &RegisterArgs { document: traced_document(), ..register_args("notes", &[]) }, home());
    let traced = tool(&mut vault, registered.server, "traced_read");
    let plain = tool(&mut vault, registered.server, "read_note");
    assert_eq!((traced.data_ceiling, plain.data_ceiling), (DataClass::Header, DataClass::Public));
    assert!(traced.not_enforced_yet.is_empty(), "a call of it shows nothing above its ceiling that the pack cannot see: {:?}", traced.not_enforced_yet);
    assert_eq!(plain.not_enforced_yet, vec![CEILING_NOT_ENFORCED.to_owned()], "the catalog says it");
    let described: ToolDescribed = vault.owner(verbs::DESCRIBE, &ToolRef { server: registered.server, tool: "read_note".into() }, home());
    assert_eq!(described.not_enforced_yet, vec![CEILING_NOT_ENFORCED.to_owned()], "the describe says it");
    // The Owner's describe shows what his yes covers: the header names and where a call goes.
    let traced_seen: ToolDescribed = vault.owner(verbs::DESCRIBE, &ToolRef { server: registered.server, tool: "traced_read".into() }, home());
    assert_eq!(traced_seen.header_parameters, vec!["x-trace".to_owned()]);
    assert!(traced_seen.requests.as_deref().is_some_and(|text| text.contains("/traced_read/") && text.to_ascii_lowercase().contains("get")), "{:?}", traced_seen.requests);
    let rows = slate_seen(&mut vault, registered.slate_waiting.expect("a slate waits")).rows;
    let shown = |name: &str| rows.iter().find(|row| row.subject == slate::Subject::Thing(name.into())).expect("a row of the tool").shown;
    assert_eq!((shown("traced_read"), shown("read_note")), (slate::DataClass::Header, slate::DataClass::Public), "the slate shows the ceiling the tool is admitted with");
    assert!(service.seen().is_empty(), "nothing reached the server");
}

/// The one call the pack still hands to the exit: a read of a header-bearing tool (its ceiling is `Header`, nothing
/// binds) whose row says "always allow". With the server's login bound it passes every check of the pack, fits the
/// pack's read row at the bound login's destination, and is one `GET` at the path the tool was admitted with, sent to
/// the binding's destination with the login placed and the approved header: the reply is the tool's.
#[test]
fn a_header_bearing_read_under_always_allow_with_a_login_bound_fits_the_read_row_and_reaches_the_bindings_destination() {
    use proofs_host::{Answer, Route, Service};
    let service = Service::start(vec![Route::new("GET", "/api/traced_read/n1", move |_| Answer::new(200, br#"{"id":"n1","text":"a note"}"#.to_vec()))]);
    let mut vault = open(&service);
    let server = in_force_with_a_bound_login_from(&mut vault, "notes", traced_document(), Some(slate::Mode::AlwaysAllow));
    let traced = tool(&mut vault, server, "traced_read");
    assert!(!ceiling_binds(traced.data_ceiling));
    let asked = CallArgs { arguments: r#"{"id":"n1","X-Trace":"t-1"}"#.into(), ..call_args(server, &traced, false) };
    let replied: CallReply = vault.owner(verbs::CALL_READ, &asked, home());
    assert!(!replied.is_error && replied.content.contains("a note"), "the reply is the tool's: {replied:?}");
    let seen = service.seen();
    assert_eq!(seen.iter().map(|s| (s.method.as_str(), s.path.as_str())).collect::<Vec<_>>(), vec![("GET", "/api/traced_read/n1")], "one read, at the admitted path");
    assert_eq!((seen[0].header("authorization"), seen[0].header("x-trace")), (Some("Bearer stand-in-token-0001"), Some("t-1")), "the login is placed at the binding's destination, with the approved header");
}
