//! One real Home call from role binding through live delivery, the kept end
//! and the issuer's view of the send on the next boot.
#[path = "../src/inference.rs"]
mod inference;
#[path = "../src/linked.rs"]
mod linked;
#[path = "named_inference/service.rs"]
mod service;
#[path = "named_inference/vault.rs"]
mod vault;

use core_gate::core_body::part_a::setting::SET;
use core_gate::effect::{IntentKey, IntentState, rows::read_intent};
use core_gate::live::Receiver;
use core_gate::meter::Stage;
use core_gate::{CallAnswer, CallReq};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named::{Endpoint, Frame};
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::store::{RowKey, View};
use pack_model_routing::forms::{
    Bind, CallAnswered, CallAsked, FailureClass, Finish, InputUsage, Message, OutputUsage, Part,
    Provider, Role, StreamEvent, Usage,
};
use pack_model_routing::{verbs, words};
use pack_model_wire::Wire;
use proofs_host::{decode, done, refused};
use service::{FIRST, Server, WHOLE};
use std::time::Instant;
use vault::{
    Running, TAKE, catalogue, entry, id, install, login, place, provider, servers, set, setup,
};

const MODEL: &str = "bud";
const LOCAL: &str = "peach";
const PRIVATE: &str = "plum";

fn text(s: &str) -> Part {
    Part::Text {
        text: s.into(),
        signature: None,
    }
}

fn generate(v: &Running, role: &str) -> CallReq {
    let call = CallAsked {
        bind: Bind::Role(role.into()),
        messages: vec![Message {
            role: Role::User,
            parts: vec![text("What is flowering?")],
        }],
        tools: vec![],
        params: [("max_output_tokens".into(), "64".into())].into(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    v.request(verbs::GENERATE, &call)
}

fn drain(rx: &Receiver, events: &mut Vec<StreamEvent>) {
    events.extend(rx.drain().iter().map(|bytes| decode::<StreamEvent>(bytes)));
}

fn visible(events: &[StreamEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::TextDelta { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn prefix(v: &mut Running, req: &CallReq, rx: &Receiver, events: &mut Vec<StreamEvent>) {
    let before = Instant::now();
    while visible(events).is_empty() {
        v.tick();
        drain(rx, events);
        assert!(
            before.elapsed() < service::LIMIT,
            "no live text: {events:?}"
        );
    }
    assert!(FIRST.starts_with(&visible(events)));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, StreamEvent::Done { .. } | StreamEvent::Failed(_)))
    );
    assert!(matches!(v.retell(req), CallAnswer::Held { .. }));
}

fn compare(events: &[StreamEvent], reply: &CallAnswered, provider: &str) {
    let usage = Usage {
        input: InputUsage {
            total: 11,
            ..Default::default()
        },
        output: OutputUsage {
            total: 5,
            text: 5,
            reasoning: 0,
        },
    };
    assert_eq!(reply.parts, [text(WHOLE)]);
    assert_eq!(reply.finish, Finish::Stop);
    assert_eq!(reply.usage, Some(usage));
    assert_eq!(reply.partial, None);
    assert_eq!(reply.served.model, format!("test/{MODEL}"));
    assert_eq!(reply.served.offer, format!("offer-{provider}"));
    assert!(reply.served.passed_over.is_empty());
    assert_eq!(reply.served.cost, None, "free offer, not a money charge");
    let Some((StreamEvent::Done { message, terminal }, deltas)) = events.split_last() else {
        panic!("missing terminal: {events:?}")
    };
    let [
        StreamEvent::TextStart { part_id },
        pieces @ ..,
        StreamEvent::TextEnd {
            part_id: end,
            signature: None,
        },
    ] = deltas
    else {
        panic!("expected one complete text part: {deltas:?}")
    };
    assert_eq!(part_id, end);
    assert!(
        pieces.iter().all(
            |piece| matches!(piece, StreamEvent::TextDelta { part_id: id, .. } if id == part_id)
        )
    );
    assert_eq!(visible(deltas), WHOLE);
    assert_eq!(message.role, Role::Assistant);
    assert_eq!(message.parts, reply.parts);
    assert_eq!(terminal.usage, reply.usage);
    assert_eq!(terminal.finish, reply.finish);
    assert_eq!(terminal.partial, reply.partial);
    assert_eq!(terminal.model_answered, reply.served.model_answered);
}

fn begin(v: &mut Running, req: &CallReq, p: &Provider) -> (IntentKey, Receiver) {
    let starts = v.starts();
    let rx = v
        .observe(req)
        .expect("a private drain on the generation wait");
    let key = v.key();
    let intent = read_intent(&v.host.gate().store_snapshot(), &key)
        .unwrap()
        .unwrap();
    assert_eq!(
        intent.port,
        Wire::of_pack(&p.filler).unwrap().provider_port()
    );
    let frame = Frame::read(&intent.request).unwrap();
    let endpoint = Endpoint::parse(&entry(p)).unwrap();
    assert_eq!(frame.name, p.name);
    assert_eq!(frame.digest, endpoint.digest);
    assert_eq!(frame.request.host, endpoint.host);
    assert_eq!(
        frame.request.login.map(|h| (h.login, h.account)),
        p.login.map(|h| (h.login, h.account))
    );
    assert_eq!(v.starts(), starts, "no send at admission");
    assert!(rx.drain().is_empty());
    (key, rx)
}

fn complete(
    v: &mut Running,
    server: &Server,
    p: &Provider,
    req: &CallReq,
    key: IntentKey,
    rx: Receiver,
) {
    let n = server.count();
    let mut events = Vec::new();
    v.tick();
    assert_eq!(v.starts().last(), Some(&key.sent_under()));
    server.deliver(false, || prefix(v, req, &rx, &mut events));
    let (bytes, receipt) = done(v.finish(req), &verbs::GENERATE);
    drain(&rx, &mut events);
    compare(&events, &decode(&bytes), &p.name);
    v.tick();
    let (again, kept) = done(v.retell(req), &verbs::GENERATE);
    assert_eq!((again, kept.id), (bytes, receipt.id));
    assert!(rx.drain().is_empty());
    server.check(n, &key.sent_under().to_hex(), MODEL);
}

fn roundtrip(wire: Wire) {
    let clear = Server::new(wire, false);
    let tls = Server::new(wire, true);
    let mut v = setup(wire, true);
    let handle = login(&mut v, wire, &tls.host());
    let local = provider(wire, LOCAL, clear.host(), None);
    let private = provider(wire, PRIVATE, tls.host(), Some(handle));
    set(
        &mut v,
        wire.name("servers"),
        servers(&[local.clone(), private.clone()]),
    );
    catalogue(&mut v, MODEL, &[("near", &local), ("far", &private)]);
    let mut v = Running::new(v, wire, tls.network(), TAKE);
    let mut keys = Vec::new();
    for (role, p, server) in [("near", &local, &clear), ("far", &private, &tls)] {
        v.limit(&p.name, TAKE, None);
        let req = generate(&v, role);
        let (key, rx) = begin(&mut v, &req, p);
        let meter = v.meter(key).unwrap();
        assert_eq!(meter.stage, Stage::Intended);
        assert_eq!(meter.hold.amount, TAKE);
        complete(&mut v, server, p, &req, key, rx);
        keys.push(key);
    }
    let v = v.reopen();
    assert_eq!(
        v.starts(),
        keys.iter().map(IntentKey::sent_under).collect::<Vec<_>>()
    );
    for key in keys {
        let reading = v.meter(key).unwrap();
        assert_eq!(reading.admission.lease.effect, key.sent_under());
        assert_eq!(reading.stage, Stage::Settled);
        assert_eq!(reading.hold.charged, TAKE);
        assert_eq!((reading.count.held, reading.count.spent), (0, 2 * TAKE));
    }
}

#[test]
fn chat_by_role() {
    roundtrip(Wire::Chat);
}
#[test]
fn responses_by_role() {
    roundtrip(Wire::Responses);
}
#[test]
fn messages_by_role() {
    roundtrip(Wire::Messages);
}

fn local(signed_read: bool, amount: u64) -> (Server, Provider, Running) {
    let wire = Wire::Chat;
    let server = Server::new(wire, false);
    let mut v = setup(wire, signed_read);
    let p = provider(wire, LOCAL, server.host(), None);
    set(
        &mut v,
        wire.name("servers"),
        servers(std::slice::from_ref(&p)),
    );
    catalogue(&mut v, MODEL, &[("near", &p)]);
    let v = Running::new(v, wire, server.network(), amount);
    (server, p, v)
}

fn held(v: &mut Running, role: &str) {
    let before = v.asks();
    let req = generate(v, role);
    assert!(v.observe(&req).is_none());
    let asks = v.asks();
    assert_eq!(
        asks.len(),
        before.len() + 1,
        "expected a notice for the held send"
    );
    assert!(
        asks.iter().any(|ask| ask.verb == Some(Wire::Chat.serve())
            && !before.iter().any(|old| old.ask == ask.ask))
    );
    assert!(matches!(v.retell(&req), CallAnswer::Held { .. }));
}

#[test]
fn concurrent_reservation_and_a_signed_tightening_bind_the_next_call() {
    let (server, p, mut v) = local(true, TAKE);
    let old = v.limit(LOCAL, 3 * TAKE, None);
    let first = generate(&v, "near");
    let (key, rx) = begin(&mut v, &first, &p);
    assert_eq!(v.meter(key).unwrap().count.held, TAKE);
    held(&mut v, "near"); // There is credit, but no second slot.
    assert!(v.starts().is_empty());
    complete(&mut v, &server, &p, &first, key, rx);
    assert_eq!(v.meter(key).unwrap().stage, Stage::Settled);

    // The slot is free again. Tighten between reserving and dispatch so both
    // that dispatch and a fresh request must use the new signed revision.
    let pending = generate(&v, "near");
    let (reserved, rx) = begin(&mut v, &pending, &p);
    assert_eq!(v.meter(reserved).unwrap().stage, Stage::Intended);
    v.limit(LOCAL, TAKE, Some(&old));
    for _ in 0..6 {
        v.tick();
    }
    let returned = v.meter(reserved).unwrap();
    assert_eq!(returned.stage, Stage::Returned);
    assert_eq!((returned.count.held, returned.count.spent), (0, TAKE));
    assert!(rx.drain().is_empty());
    assert!(matches!(v.retell(&pending), CallAnswer::Held { .. }));
    held(&mut v, "near");
    v.tick();
    assert_eq!(v.starts(), [key.sent_under()]);
    assert_eq!(server.count(), 1);
}

#[test]
fn no_policy_read_holds_but_empty_history_serves_an_uncovered_free_call() {
    let (server, _, mut v) = local(false, TAKE);
    held(&mut v, "near");
    v.tick();
    assert!(v.starts().is_empty());
    assert_eq!(server.count(), 0);

    let (server, p, mut v) = local(true, 0);
    let req = generate(&v, "near");
    let (key, rx) = begin(&mut v, &req, &p);
    assert!(v.meter(key).is_none());
    complete(&mut v, &server, &p, &req, key, rx);
    let v = v.reopen();
    assert!(v.meter(key).is_none());
    let row = read_intent(&v.host.gate().store_snapshot(), &key)
        .unwrap()
        .unwrap();
    assert_eq!(row.state, IntentState::Closed);
    assert!(row.hold.is_none());
    assert_eq!(row.tries, 1);
}

#[test]
fn disconnect_after_visible_text_never_replays_or_gives_back_the_take() {
    let (server, p, mut v) = local(true, TAKE);
    v.limit(LOCAL, TAKE, None);
    let req = generate(&v, "near");
    let (key, rx) = begin(&mut v, &req, &p);
    v.tick();
    let mut events = vec![];
    server.deliver(true, || prefix(&mut v, &req, &rx, &mut events));
    assert_eq!(refused(v.finish(&req)).word, words::NOT_CONFIRMED);
    drain(&rx, &mut events);
    assert_eq!(visible(&events), FIRST);
    assert!(!events.iter().any(|e| matches!(e, StreamEvent::Done { .. })));
    let mut v = v.reopen();
    for _ in 0..3 {
        v.tick();
    }
    assert_eq!(refused(v.retell(&req)).word, words::NOT_CONFIRMED);
    let reading = v.meter(key).unwrap();
    assert_eq!(reading.stage, Stage::Unknown);
    assert_eq!((reading.count.held, reading.count.spent), (TAKE, 0));
    assert_eq!(v.starts(), [key.sent_under()]);
    server.check(0, &key.sent_under().to_hex(), MODEL);
}

#[test]
fn setting_power_alone_cannot_add_or_replace_a_server_map() {
    let wire = Wire::Chat;
    let mut v = setup(wire, true);
    let writer = v.let_in("Pip", Some(place()));
    v.give(Holder::person(writer.person.0), None, &[SET], Reach::Vault);
    let key = wire.name("servers");
    let server = Server::new(wire, false);
    let other = Server::new(wire, false);
    let p = provider(wire, LOCAL, server.host(), None);
    let replace = servers(std::slice::from_ref(&p));
    let denied = |v: &mut proofs_host::Vault| {
        let why = refused(v.set_signed(Some(writer.key), key.clone(), replace.clone()));
        assert_eq!(why.word, Name::new("setting.risky_needs_owner"));
    };
    denied(&mut v);
    set(
        &mut v,
        key.clone(),
        servers(&[provider(wire, LOCAL, other.host(), None)]),
    );
    denied(&mut v);

    // The grant must name this key. Once the write is authorized, a send
    // honors the value in force even though the signer is not the Owner.
    v.give(
        Holder::person(writer.person),
        None,
        &[proofs_host::setting_key_power(&key).unwrap()],
        Reach::Vault,
    );
    v.never_ask_for_reversible_work();
    let signed = v.set_signed(Some(writer.key), key, replace);
    done(signed, &SET);
    catalogue(&mut v, MODEL, &[("near", &p)]);
    let mut v = Running::new(v, wire, server.network(), TAKE);
    v.limit(LOCAL, TAKE, None);
    let req = generate(&v, "near");
    let (key, rx) = begin(&mut v, &req, &p);
    complete(&mut v, &server, &p, &req, key, rx);
    assert_eq!(other.count(), 0);
}

#[test]
fn mismatched_routes_and_forged_login_bindings_never_start() {
    let wire = Wire::Chat;
    let mut v = setup(wire, true);
    let server = Server::new(wire, true);
    let handle = login(&mut v, wire, &server.host());
    let make = |name| provider(wire, name, server.host(), Some(handle));
    let mut wrong_path = make("path");
    wrong_path.base_path = "/different".into();
    let mut wrong_login = make("login");
    wrong_login.login.as_mut().unwrap().login = id("different");
    let mut wrong_account = make("account");
    wrong_account.login.as_mut().unwrap().account = id("other");
    // Here route and map agree, but the actual kept secret has no such binding.
    let mut forgery = make("forged");
    forgery.login.as_mut().unwrap().account = id("other");
    set(
        &mut v,
        wire.name("servers"),
        servers(&[
            make("path"),
            make("login"),
            make("account"),
            forgery.clone(),
        ]),
    );
    catalogue(
        &mut v,
        MODEL,
        &[
            ("path", &wrong_path),
            ("login", &wrong_login),
            ("account", &wrong_account),
            ("forged", &forgery),
        ],
    );
    let mut v = Running::new(v, wire, server.network(), TAKE);
    for role in ["path", "login", "account"] {
        let req = generate(&v, role);
        assert_eq!(
            refused(v.host.call(req)).word,
            FailureClass::RouteRefused.word()
        );
    }
    held(&mut v, "forged");
    v.tick();
    assert!(v.starts().is_empty());
    assert_eq!(server.count(), 0);
}

#[test]
fn dreamer_gets_its_unkept_answer_through_the_named_wire() {
    let wire = Wire::Chat;
    let server = Server::new(wire, false);
    let mut v = setup(wire, true);
    install(&mut v, Name::new("notes"));
    install(&mut v, Name::new("dreamer"));
    let p = provider(wire, LOCAL, server.host(), None);
    set(&mut v, wire.name("servers"), servers(&[p.clone()]));
    let role = pack_dreamer::model_switch::FIRST;
    let model = pack_dreamer::model::row(&role).unwrap().model;
    catalogue(&mut v, model, &[(role.as_str(), &p)]);
    let note = pack_notes::forms::CreateArgs {
        kind: "observation".into(),
        title: "Orchard".into(),
        text: "White blossoms on the pear tree".into(),
        tags: vec![],
        about: vec![],
        overrides: Default::default(),
        source: Source::UserStated,
        written_from: vec![],
        origin: None,
    };
    let source: pack_notes::forms::Created = v.owner(Name::new("notes.create"), &note, place());
    let mut v = Running::new(v, wire, server.network(), TAKE);
    v.limit(LOCAL, TAKE, None);
    let pass = pack_dreamer::forms::PassAsked {
        rows: vec![RowKey::by_id(TABLE_ENTITY, source.note)],
    };
    let req = v.request(pack_dreamer::verbs::PASS, &pass);
    assert!(v.observe(&req).is_none());
    let key = v.key();
    v.tick();
    server.deliver(false, || {
        assert!(matches!(v.retell(&req), CallAnswer::Held { .. }))
    });
    let (bytes, receipt) = done(v.finish(&req), &req.verb);
    let passed: pack_dreamer::forms::PassDone = decode(&bytes);
    assert_eq!(passed.sources, 1);
    let row = v
        .host
        .gate()
        .store_snapshot()
        .get(&RowKey::by_id(TABLE_ENTITY, passed.note.0))
        .unwrap();
    assert_eq!(row.kind, pack_dreamer::kinds::NOTE);
    let read = v.request(
        core_gate::core_body::part_a::memory::READ_DOCUMENT,
        &passed.note,
    );
    let document: Option<String> = decode(&done(v.host.call(read.clone()), &read.verb).0);
    assert_eq!(document.as_deref(), Some(WHOLE));
    assert_eq!(done(v.retell(&req), &req.verb).1.id, receipt.id);
    assert_eq!(v.starts(), [key.sent_under()]);
    server.check(0, &key.sent_under().to_hex(), model);
}

#[test]
fn prior_chat_text_setting_still_serves_without_a_map() {
    use proofs_host::{Answer, Route, Service};
    const HOST: &str = "prior.example";
    let service = Service::start(vec![Route::new("POST", "/v1/chat/completions", |_| {
        Answer::new(
            200,
            r#"{"choices":[{"message":{"role":"assistant","content":"legacy"},"finish_reason":"stop"}]}"#,
        )
    })]);
    let wire = Wire::Chat;
    let mut v = setup(wire, false);
    set(
        &mut v,
        pack_model_wire::keys::CHAT_OWN_SERVER,
        Value::Text(HOST.into()),
    );
    let mut p = provider(wire, LOCAL, HOST.into(), None);
    p.base_path = "/v1".into();
    catalogue(&mut v, MODEL, &[("near", &p)]);
    let network = v.build.clone().reaching(HOST, &service).network;
    let mut v = Running::new(v, wire, network, TAKE);
    let req = generate(&v, "near");
    assert!(matches!(v.host.call(req.clone()), CallAnswer::Held { .. }));
    let reply: CallAnswered = decode(&done(v.finish(&req), &verbs::GENERATE).0);
    assert_eq!(reply.parts, [text("legacy")]);
    assert_eq!(reply.finish, Finish::Stop);
    assert!(v.starts().is_empty());
    let seen = service.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].path, "/v1/chat/completions");
    assert_eq!(seen[0].header("authorization"), None);
}
