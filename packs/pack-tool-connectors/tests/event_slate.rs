//! Owner consent to one type through the real Gate, loopback service and grant slate.

#[allow(unused_imports)]
#[path = "tools/harness.rs"]
mod harness;

use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_secret::broker::{Binding, Destination, Placement};
use harness::{ENDPOINT, HOST, KEPT, READ, Vault, home, slate_seen};
use pack_grant_slate::{forms as slate, verbs as slates};
use pack_tool_connectors::forms::events::{self, BindArgs, EventsRead, RouteSelection};
use pack_tool_connectors::forms::*;
use pack_tool_connectors::verbs;
use proofs_host::{Answer, Route, Service};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const JULY: &str = "2026-07-28";
const EXTENSION: &str = "io.modelcontextprotocol/events";

fn event(name: &str) -> Value {
    json!({
        "name": name, "description": "A note was posted", "delivery": ["poll"],
        "inputSchema": {"type":"object", "properties":{"tag":{"$ref":"#/$defs/tag"}},
            "$defs":{"tag":{"type":"string", "minLength":2}},
            "required":["tag"], "additionalProperties":false},
        "payloadSchema": {"type":"object", "properties":{"number":{"type":"integer"}}}
    })
}

fn service(catalog: Arc<Mutex<Vec<Value>>>) -> Service {
    Service::start(vec![Route::new("POST", "/api", move |request| {
        let rpc: Value = serde_json::from_slice(&request.body).unwrap();
        let mut result = match rpc["method"].as_str().unwrap() {
            "server/discover" => {
                json!({"supportedVersions":[JULY], "cacheScope":"private", "ttlMs":1,
                "capabilities":{"tools":{}, "extensions":{(EXTENSION):{"listChanged":true}}}})
            }
            "tools/list" => json!({"cacheScope":"private", "ttlMs":1, "tools":[{
                "name":"notes", "description":"Read notes", "inputSchema":{"type":"object"},
                "annotations":{"readOnlyHint":true}
            }]}),
            "events/list" => {
                let items = catalog.lock().unwrap();
                if rpc["params"].get("cursor").is_none() && items.len() > 1 {
                    json!({"events":[items[0]], "nextCursor":"more"})
                } else if rpc["params"]["cursor"] == "more" {
                    json!({"events":items[1..]})
                } else {
                    json!({"events":*items})
                }
            }
            _ => return Answer::new(400, Vec::new()),
        };
        result["resultType"] = json!("complete");
        let body = json!({"jsonrpc":"2.0", "id":rpc["id"], "result":result}).to_string();
        Answer::as_written(format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))
    })])
}

fn registration(vault: &mut Vault) -> RegisterArgs {
    let server = harness::register(vault, "notes", &[READ]).server;
    let bindings = [verbs::REGISTER, events::LIST]
        .into_iter()
        .map(|purpose| Binding {
            account: server,
            destination: Destination {
                host: HOST.into(),
                subdomains: false,
            },
            purpose,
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
    RegisterArgs {
        name: "notes".into(),
        transport: Transport::Requests {
            endpoint: ENDPOINT.into(),
        },
        revision: JULY.into(),
        document: Vec::new(),
        login: Some(kept.secret.0),
    }
}

fn activate(vault: &mut Vault, args: &RegisterArgs) -> ServerRef {
    let r: ServerAnswer = vault.owner(verbs::REGISTER, args, home());
    harness::accept_and_admit(vault, r.server, r.slate_waiting.unwrap());
    let server = ServerRef { server: r.server };
    let answer = vault.owner_answer(events::LIST, &server, home());
    assert!(!matches!(answer, CallAnswer::Done { .. }));
    let active: ServerAnswer = vault.owner(
        verbs::ATTEST,
        &AttestArgs {
            server: r.server,
            declaration_hash: r.declaration_hash,
        },
        home(),
    );
    assert_eq!(active.state, ServerState::Active);
    server
}

fn accept(vault: &mut Vault, id: Id, server: Id) {
    let seen = slate_seen(vault, id);
    assert_eq!(seen.kind, slate::ActorKind::ToolServer);
    assert_ne!(seen.actor, server);
    assert_eq!(seen.state, slate::SlateState::Drafted);
    assert!(seen.powers.is_empty());
    assert_eq!(seen.rows.len(), 1);
    assert_eq!(seen.rows[0].subject, slate::Subject::Thing("notes".into()));
    let edit = vault.owner_answer(
        slates::EDIT,
        &slate::EditArgs {
            slate: id,
            rows_hash: seen.rows_hash,
            changes: vec![(seen.rows[0].subject.clone(), Some(slate::Mode::AlwaysAllow))],
        },
        home(),
    );
    vault.done_or_confirmed(edit, &slates::EDIT);
    let edited = slate_seen(vault, id);
    let yes = vault.owner_answer(
        slates::ACCEPT,
        &slate::AcceptArgs {
            slate: id,
            description_hash: edited.description_hash,
            rows_hash: edited.rows_hash,
            charter: None,
        },
        home(),
    );
    vault.done_or_confirmed(yes, &slates::ACCEPT);
    assert_eq!(slate_seen(vault, id).state, slate::SlateState::Accepted);
}

fn listing(v: &mut Vault, server: &ServerRef) -> EventsRead {
    let _: () = v.owner(events::LIST, server, home());
    v.owner(events::READ, server, home())
}

fn rejected(v: &mut Vault, args: &BindArgs) {
    let answer = v.owner_answer(events::BIND, args, home());
    assert!(!matches!(answer, CallAnswer::Done { .. }));
}

#[test]
fn piece() {
    let mut bad = event("bad");
    bad["payloadSchema"]["$defs"] = json!({"unused":{"description":harness::HIDDEN}});
    let mut push = event("push");
    push["delivery"] = json!(["push"]);
    let items = Arc::new(Mutex::new(vec![push, event("notes"), bad]));
    let service = service(items.clone());
    let mut v = harness::open(&service);
    v.never_ask_for_reversible_work();
    let args = registration(&mut v);
    let server = activate(&mut v, &args);
    let before = harness::catalog(&mut v, server.server);
    let first = listing(&mut v, &server);
    let names: Vec<_> = first.types.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["bad", "notes", "push"]);
    assert!(
        first.types[0]
            .rules
            .contains(&"hidden instructions".to_owned())
    );
    assert!(!first.types[0].eligible && !first.types[2].eligible);
    assert!(first.types[1].eligible);
    let slate = first.waiting_slate.unwrap();
    let destination = |label| Id::of(Purpose::new("tools.test.destination"), &[label]);
    let mut bind = BindArgs {
        server: server.server,
        name: "notes".into(),
        hash: first.types[1].hash,
        slate,
        place: home(),
        route: Some(RouteSelection {
            filter_json: r#"{"tag":"ok"}"#.to_owned(),
            room: destination(b"room"),
            lead: destination(b"lead"),
        }),
    };
    rejected(&mut v, &bind);
    accept(&mut v, slate, server.server);
    let mut invalid = bind.clone();
    invalid.route.as_mut().unwrap().filter_json = r#"{"tag":"x"}"#.into();
    rejected(&mut v, &invalid);
    let _: () = v.owner(events::BIND, &bind, home());
    v.reopen();
    let read: EventsRead = v.owner(events::READ, &server, home());
    assert_eq!(read.types[1].binding.as_ref().unwrap().slate, slate);
    assert_eq!(before, harness::catalog(&mut v, server.server));
    let calls = service.seen();
    assert_eq!(calls.len(), 5);
    for (i, call) in calls.iter().enumerate() {
        let json: Value = serde_json::from_slice(&call.body).unwrap();
        let capabilities = &json["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"];
        assert_eq!(capabilities["extensions"][EXTENSION].is_object(), i >= 2);
    }
    let mut changed = event("notes");
    changed["payloadSchema"]["properties"]["number"]["type"] = json!("string");
    *items.lock().unwrap() = vec![changed];
    let second = listing(&mut v, &server);
    assert_ne!(second.types[0].hash, bind.hash);
    assert!(second.types[0].stale && second.types[0].binding.is_none());
    rejected(&mut v, &bind);
    bind.hash = second.types[0].hash;
    rejected(&mut v, &bind);
    bind.slate = second.waiting_slate.unwrap();
    accept(&mut v, bind.slate, server.server);
    let _: () = v.owner(events::BIND, &bind, home());
    let mut broken = event("notes");
    broken["payloadSchema"] = json!({"$ref":"#/$defs/missing"});
    *items.lock().unwrap() = vec![broken];
    let blocked = listing(&mut v, &server);
    assert!(blocked.waiting_slate.is_none());
    assert!(!blocked.types[0].eligible && blocked.types[0].binding.is_none());
    rejected(&mut v, &bind);
}

#[test]
fn withdrawal_duplicates_and_generation() {
    let items = Arc::new(Mutex::new(vec![event("notes")]));
    let service = service(items.clone());
    let mut v = harness::open(&service);
    v.never_ask_for_reversible_work();
    let args = registration(&mut v);
    let server = activate(&mut v, &args);
    let first = listing(&mut v, &server);
    let slate = first.waiting_slate.unwrap();
    accept(&mut v, slate, server.server);
    let subject = slate_seen(&mut v, slate).actor;
    let bind = BindArgs {
        server: server.server,
        name: "notes".into(),
        hash: first.types[0].hash,
        slate,
        place: home(),
        route: Some(RouteSelection {
            filter_json: r#"{"tag":"ok"}"#.to_owned(),
            room: Id::of(Purpose::new("tools.test.room"), &[]),
            lead: Id::of(Purpose::new("tools.test.lead"), &[]),
        }),
    };
    rejected(
        &mut v,
        &BindArgs {
            place: harness::elsewhere(),
            ..bind.clone()
        },
    );
    let _: () = v.owner(events::BIND, &bind, home());
    let _: () = v.owner(
        events::BIND,
        &BindArgs {
            route: None,
            ..bind.clone()
        },
        home(),
    );
    let withdrawn: EventsRead = v.owner(events::READ, &server, home());
    assert!(withdrawn.types[0].binding.is_none());
    let _: () = v.owner(events::BIND, &bind, home());
    items.lock().unwrap().push(event("notes"));
    let duplicate = v.owner_answer(events::LIST, &server, home());
    assert!(!matches!(duplicate, CallAnswer::Done { .. }));
    let _: ServerAnswer = v.owner(verbs::DISABLE, &server, home());
    let next = activate(&mut v, &args);
    assert_eq!(server.server, next.server);
    let stale: EventsRead = v.owner(events::READ, &next, home());
    assert!(stale.waiting_slate.is_none());
    assert!(stale.types[0].stale && stale.types[0].binding.is_none());
    rejected(&mut v, &bind);
    items.lock().unwrap().pop();
    let fresh = listing(&mut v, &next);
    let draft = slate_seen(&mut v, fresh.waiting_slate.unwrap());
    assert_ne!(draft.actor, subject);
    assert!(fresh.types[0].binding.is_none());
    rejected(&mut v, &bind);
}
