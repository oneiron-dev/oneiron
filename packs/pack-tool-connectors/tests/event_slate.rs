//! The Owner says yes to one type of event of a server, on a slate of its own, before it can be bound to a room: the yes
//! is for the type as it was listed, and one that changed waits for another.

#[path = "tools/harness.rs"]
mod harness;
#[path = "tools/mcp_service.rs"]
mod mcp_service;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use harness::*;
use mcp_service::*;
use pack_grant_slate::{forms as slate, verbs as slates};
use pack_tool_connectors::forms::events::{self, BindArgs, EventsRead, RouteSelection};
use pack_tool_connectors::forms::*;
use pack_tool_connectors::verbs;
use proofs_host::{Route, Service};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const EXTENSION: &str = "io.modelcontextprotocol/events";

fn event(name: &str) -> Value {
    json!({"name": name, "description": "A note was posted", "delivery": ["poll"],
        "inputSchema": {"type": "object", "properties": {"tag": {"$ref": "#/$defs/tag"}}, "required": ["tag"],
            "$defs": {"tag": {"type": "string", "minLength": 2}}, "additionalProperties": false},
        "payloadSchema": {"type": "object", "properties": {"number": {"type": "integer"}}}})
}

/// Lists its events as they stand, one on the first page.
fn service(items: Arc<Mutex<Vec<Value>>>) -> Service {
    let answer = move |seen: &proofs_host::Seen| {
        let request = rpc(seen);
        let told = match request["method"].as_str().unwrap() {
            "server/discover" => {
                discovered(json!({"tools": {}, "extensions": {(EXTENSION): {"listChanged": true}}}))
            }
            "tools/list" => listed(json!([{"name": "notes", "description": "Read notes",
                "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": true}}])),
            _ => {
                let items = items.lock().unwrap();
                let more = request["params"]["cursor"] == "more";
                let mut page = json!({"resultType": "complete", "events": if more { &items[1..] } else { &items[..1] }});
                if !more && items.len() > 1 {
                    page["nextCursor"] = json!("more");
                }
                page
            }
        };
        json_answer(&result(&request, told))
    };
    Service::start(vec![Route::new("POST", "/api", answer)])
}

fn listing(vault: &mut Vault, server: &ServerRef) -> EventsRead {
    let _: () = vault.owner(events::LIST, server, home());
    vault.owner(events::READ, server, home())
}

/// The Owner's yes to the event's slate, which holds no power and names the server's event and not the server.
fn say_yes(vault: &mut Vault, waiting: Id, server: Id) {
    let seen = slate_seen(vault, waiting);
    assert!(seen.actor != server && seen.powers.is_empty() && seen.rows.len() == 1);
    let changes = vec![(seen.rows[0].subject.clone(), Some(slate::Mode::AlwaysAllow))];
    let edit = slate::EditArgs {
        slate: waiting,
        rows_hash: seen.rows_hash,
        changes,
    };
    let edited = vault.owner_answer(slates::EDIT, &edit, home());
    vault.done_or_confirmed(edited, &slates::EDIT);
    let seen = slate_seen(vault, waiting);
    let yes = slate::AcceptArgs {
        slate: waiting,
        description_hash: seen.description_hash,
        rows_hash: seen.rows_hash,
        charter: None,
    };
    let accepted = vault.owner_answer(slates::ACCEPT, &yes, home());
    vault.done_or_confirmed(accepted, &slates::ACCEPT);
}

#[test]
fn piece() {
    let mut hidden = event("bad");
    hidden["payloadSchema"]["$defs"] = json!({"unused": {"description": HIDDEN}});
    let mut push = event("push");
    push["delivery"] = json!(["push"]);
    let items = Arc::new(Mutex::new(vec![push, event("notes"), hidden]));
    let service = service(items.clone());
    let mut vault = open(&service);
    vault.never_ask_for_reversible_work();
    let args = registration(&mut vault, PIN, &[verbs::REGISTER, events::LIST]);
    let registered = admitted(&mut vault, &args);
    let server = ServerRef {
        server: registered.server,
    };
    refused(vault.owner_answer(events::LIST, &server, home()));
    attest(&mut vault, &registered);

    let first = listing(&mut vault, &server);
    let told: Vec<_> = first
        .types
        .iter()
        .map(|t| (t.name.as_str(), t.eligible))
        .collect();
    assert_eq!(told, [("bad", false), ("notes", true), ("push", false)]);
    assert!(
        first.types[0]
            .rules
            .contains(&"hidden instructions".to_owned())
    );
    let asked: Value = serde_json::from_slice(&service.seen().last().unwrap().body).unwrap();
    let able = &asked["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"];
    assert!(able["extensions"][EXTENSION].is_object());

    let place = |label: &str| Id::of(Purpose::new("tools.test.destination"), &[label.as_bytes()]);
    let route = |filter: &str| {
        Some(RouteSelection {
            filter_json: json!({"tag": filter}).to_string(),
            room: place("room"),
            lead: place("lead"),
        })
    };
    let mut bind = BindArgs {
        server: server.server,
        name: "notes".into(),
        hash: first.types[1].hash,
        slate: first.waiting_slate.unwrap(),
        place: home(),
        route: route("ok"),
    };
    let shut = |vault: &mut Vault, bind: &BindArgs| {
        let answer = vault.owner_answer(events::BIND, bind, home());
        assert!(!matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    };
    shut(&mut vault, &bind);
    say_yes(&mut vault, bind.slate, server.server);
    let mut short = bind.clone();
    short.route = route("x");
    shut(&mut vault, &short);
    let _: () = vault.owner(events::BIND, &bind, home());
    vault.reopen();
    let read: EventsRead = vault.owner(events::READ, &server, home());
    assert_eq!(read.types[1].binding.as_ref().unwrap().slate, bind.slate);

    // Changed: the binding ends, and neither the old yes nor the old shape binds the new one.
    let mut changed = event("notes");
    changed["payloadSchema"]["properties"]["number"]["type"] = json!("string");
    *items.lock().unwrap() = vec![changed];
    let second = listing(&mut vault, &server);
    assert!(second.types[0].stale && second.types[0].binding.is_none());
    shut(&mut vault, &bind);
    bind.hash = second.types[0].hash;
    shut(&mut vault, &bind);
    bind.slate = second.waiting_slate.unwrap();
    say_yes(&mut vault, bind.slate, server.server);
    let _: () = vault.owner(events::BIND, &bind, home());
    let mut broken = event("notes");
    broken["payloadSchema"] = json!({"$ref": "#/$defs/missing"});
    *items.lock().unwrap() = vec![broken];
    let blocked = listing(&mut vault, &server);
    assert!(blocked.waiting_slate.is_none() && !blocked.types[0].eligible);
    shut(&mut vault, &bind);
}
