//! One real Home call from role binding through live delivery, the kept end
//! and the issuer's view of the send on the next boot.
#[path = "../src/inference.rs"]
mod inference;
use host_home::linked;
#[path = "named_inference/service.rs"]
mod service;
#[path = "named_inference/vault.rs"]
mod vault;

use core_gate::effect::{IntentKey, rows::read_intent};
use core_gate::live::Receiver;
use core_gate::meter::Stage;
use core_gate::{CallAnswer, CallReq};
use core_pack_api::outside::named::{Endpoint, Frame};
use pack_model_routing::forms::{
    Bind, CallAnswered, CallAsked, Finish, InputUsage, Message, OutputUsage, Part, Provider, Role,
    StreamEvent, Usage,
};
use pack_model_routing::{verbs, words};
use pack_model_wire::Wire;
use proofs_host::{decode, done, refused};
use service::{FIRST, Server, WHOLE};
use std::time::Instant;
use vault::{Running, TAKE, catalogue, entry, login, provider, servers, set, setup};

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
