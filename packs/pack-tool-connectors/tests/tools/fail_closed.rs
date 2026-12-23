//! What the pack refuses because it cannot honour it yet, each with a word of its own that says what it waits
//! for, and each ALSO WITH A BOUND LOGIN (a kept login the broker would place): an asking slate mode, a data
//! ceiling that binds (G8), a write's outcome (G19). Nothing reaches the stand-in server in any of them. Then the
//! class rule of a module's batch, the screen's findings kept whole, and the preview's kept answer.

use crate::harness::*;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name};
use pack_tool_connectors::{verbs, words};
use serde_json::json;

fn get(id: &str, description: &str, parameters: serde_json::Value) -> serde_json::Value {
    json!({"get": {"operationId": id, "description": description, "parameters": parameters, "responses": {"200": {"description": "ok"}}}})
}

// Guards against a tool being called under an asking mode with no person's yes.
#[test]
fn a_tool_accepted_under_an_asking_mode_is_refused_before_anything_leaves() {
    let service = server();
    let mut vault = open(&service);
    // As the slate drafted it: the reading tool's row says "ask when unsure".
    let drafted = in_force_with_a_bound_login(&mut vault, "notes", &[READ, DELETE], None);
    let read = tool(&mut vault, drafted, "read_note");
    let refusal = refused(vault.owner_answer(verbs::CALL_READ, &call_args(drafted, &read, false), home()));
    assert_eq!(refusal.word, words::MODE_NOT_HONOURED, "{refusal:?}");
    assert!(refusal.why.contains("AskWhenUnsure"), "the refusal names the mode: {refusal:?}");
    vault.ticks(3);
    assert!(service.seen().is_empty(), "nothing reached the server");
}

// Guards against a destructive call leaving with no outcome entry to take it (G19).
#[test]
fn an_explicit_destructive_call_is_refused_before_anything_leaves() {
    let service = server();
    let mut vault = open(&service);
    let server_id = in_force(&mut vault, "notes", &[READ, DELETE]);
    let delete = tool(&mut vault, server_id, "delete_note");
    let explicit = vault.owner_answer(verbs::CALL_DESTRUCTIVE, &call_args(server_id, &delete, true), home());
    let stopped = match explicit {
        CallAnswer::Refused { refusal, .. } => vec![refusal],
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1,
        other => panic!("the delete does not go through: {other:?}"),
    };
    assert_eq!(stopped.first().map(|r| r.word.clone()), Some(words::OUTCOME_NOT_TAKEN), "{stopped:?}");
    assert!(stopped[0].why.contains("G19"), "the refusal says what it waits for: {stopped:?}");
    vault.ticks(3);
    assert!(vault.open_asks().is_empty(), "no ask is left open after the stop");
    assert!(service.seen().is_empty(), "nothing reached the server");
}

const DESCRIBE: Name = Name::new("classmodule.describe");
const PLAN: Name = Name::new("classmodule.plan");
const READ_BACK: Name = Name::new("classmodule.read_back");
const UNREADABLE: Name = Name::new("classmodule.unreadable");
