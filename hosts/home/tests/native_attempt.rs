//! A real Gate, routing and Chat. Only the provider is in memory.

#[path = "../src/native/attempt.rs"]
mod attempt;

use attempt::{Delivered, Evidence, Pin, State, Step, drive};
use core_gate::core_body::part_a::setting::SET;
use core_gate::effect::{Beside, LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::{CallAnswer, CallId, CallReq, Receipt, ReceiptEnd, tick::TickBudget};
use core_pack_api::base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_pack_api::decls::{
    grant::{Holder, Reach},
    setting::Value,
};
use core_pack_api::rows::{
    scope::{Moment, Place},
    store::View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint,
};
use pack_model_routing::{self as model, forms::*, verbs};
use pack_model_wire::{self as wire, Wire};
use proofs_host::{Build, Host, Vault, decode, host_account};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const SERVER: &str = "model.home.arpa";
const DECOY: &str = "decoy";
const B: &str = "Builder B";

fn id(text: &str) -> Id {
    Id::of(Purpose::new("native.attempt.test"), &[text.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn pin() -> Pin {
    Pin {
        offer: "second".into(),
        model: "own/second".into(),
        wire: "wire-second".into(),
        role: "builder".into(),
        cap: 128,
        effort: Some("medium".into()),
    }
}

fn text(text: &str) -> Part {
    Part::Text {
        text: text.into(),
        signature: None,
    }
}

fn step(now: u64) -> Step {
    let mut step = Step {
        session: id("session"),
        turn: id("turn"),
        ordinal: 1,
        operation: "plan".into(),
        digest: id("initial"),
        messages: vec![Message {
            role: Role::User,
            parts: vec![text("Make a plan.")],
        }],
        expiry: Moment(now + 900_000),
    };
    step.digest = step.digest_of();
    step
}

// Tick reports the receipt but deliberately doesn't retain the output. Observe
// the real body's outgoing bytes once, without changing its answer to Gate.
type Handoff = Arc<Mutex<Option<AttemptAnswered>>>;
struct AnswerTap(model::ModelBody, Handoff);

impl CompiledBody for AnswerTap {
    fn pin(&self) -> core_pack_api::Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let result = self.0.call(name, cx, view, input, core)?;
        if *name == verbs::ATTEMPT_FREE_UNKEPT && !result.output.is_empty() {
            let answer: AttemptAnswered = decode(&result.output);
            assert_eq!(answer.attempt, cx.act);
            assert!(self.1.lock().unwrap().replace(answer).is_none());
        }
        Ok(result)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(name, cx, view, point)
    }
}

#[derive(Default)]
struct Exchange {
    request: Option<WireRequest>,
    ready: Option<SendOutcome>,
    released: bool,
}

#[derive(Default)]
struct ProviderPort(Mutex<Exchange>);

impl OutsidePort for ProviderPort {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        panic!("expected an awaited send")
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        panic!("no look-up")
    }

    fn send_beside(&self, act: Id, bytes: &[u8]) -> Option<SendOutcome> {
        let mut exchange = self.0.lock().unwrap();
        if let Some(answer) = exchange.ready.take() {
            assert_eq!(exchange.request.as_ref().unwrap().act, act);
            exchange.released = true;
            return Some(answer);
        }
        let request = WireRequest::read(bytes).unwrap();
        assert_eq!(request.act, act);
        assert!(exchange.request.replace(request).is_none(), "second send");
        None
    }

    fn beside(&self, act: Id) -> Beside {
        let exchange = self.0.lock().unwrap();
        if exchange.released || exchange.request.as_ref().is_none_or(|r| r.act != act) {
            return Beside::No;
        }
        if exchange.ready.is_some() {
            Beside::Answered
        } else {
            Beside::Open
        }
    }
}

fn catalogue(v: &mut Vault, pin: &Pin) {
    use core_gate::core_body::part_b::checkin::{OPEN_SUDO, OpenSudoArgs};
    let (owner, at) = (v.owner_person(), Moment(v.now()));
    let login = v.host().gate().attest_fresh_login(owner, at).unwrap();
    let args = OpenSudoArgs {
        by: serde_json::from_value(json!("FreshLogin")).unwrap(),
        login: Some(login),
    };
    let opened = v.owner_answer(OPEN_SUDO, &args, home());
    v.done_or_confirmed(opened, &OPEN_SUDO);
    let set = v.set(
        None,
        wire::keys::CHAT_OWN_SERVER,
        Value::Text(SERVER.into()),
    );
    v.done_or_confirmed(set, &SET);
    let provider = Provider {
        name: "own-server".into(),
        filler: Wire::Chat.pack(),
        locality: Locality::OwnServer,
        host: Some(SERVER.into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 4096,
    };
    let _: RowsChanged = v.owner(verbs::PROVIDER_PUT, &provider, home());
    for (offer, catalogue, wire) in [
        (DECOY, "own/first", "wire-first"),
        (pin.offer.as_str(), &pin.model, &pin.wire),
    ] {
        let model = Model {
            id: catalogue.into(),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 32768,
            max_output_tokens: 4096,
            prices: Prices::default(),
            descriptions: ["Chat".into(), String::new(), String::new(), String::new()],
            scores: vec![],
            retires_at: None,
            abilities: vec![ModelAbility::Reasoning],
        };
        let row = Offer {
            name: offer.into(),
            model: model.id.clone(),
            provider: provider.name.clone(),
            wire_model: wire.into(),
            kinds: model.kinds.clone(),
            paid: PaidBy::Free,
        };
        let _: RowsChanged = v.owner(verbs::MODEL_PUT, &model, home());
        let _: RowsChanged = v.owner(verbs::OFFER_PUT, &row, home());
    }
    let offers = Value::List(vec![
        Value::Text(DECOY.into()),
        Value::Text(pin.offer.clone()),
    ]);
    let roles = Value::Map(BTreeMap::from([(pin.role.clone(), offers)]));
    let set = v.set(None, model::keys::ROLES, roles);
    v.done_or_confirmed(set, &SET);
    let _: RowsChanged = v.owner(verbs::HERE_REPORT, &(), home());
}

type Tell = Box<dyn Fn(&mut Host, CallId, Name, Vec<u8>) -> CallAnswer>;
struct Fixture {
    host: Host,
    vault: Vault,
    b: Holder,
    tell: Tell,
    port: Arc<ProviderPort>,
    output: Handoff,
    step: Step,
    state: State,
}

#[derive(Clone, Copy, PartialEq)]
enum Access {
    Admitted,
    NoGrant,
    Ask,
}

fn fixture(access: Access) -> Fixture {
    let output = Handoff::default();
    let chat = wire::declaration(Wire::Chat);
    let build = Build::default()
        .with_pack(
            model::declaration(),
            AnswerTap(model::body(), output.clone()),
        )
        .with_pack(chat.clone(), wire::body(Wire::Chat));
    let mut v = Vault::open_hosted(build);
    v.install(&model::declaration());
    v.install(&chat);
    assert!(
        chat.verbs
            .iter()
            .any(|entry| entry.name == Wire::Chat.serve() && entry.answer_not_kept)
    );
    if access != Access::Ask {
        v.never_ask_for_reversible_work();
    }
    let pin = pin();
    catalogue(&mut v, &pin);
    let person = v.let_in_by_account(B, None);
    let b = Holder::person(person);
    v.give(
        b,
        None,
        &[verbs::OFFERS, core_pack_api::decls::grant::powers::READ],
        Reach::At(home()),
    );
    if access != Access::NoGrant {
        v.give(b, None, &[verbs::ATTEMPT_FREE_UNKEPT], Reach::At(home()));
    }
    let asked = OffersAsked {
        bind: Bind::Role(pin.role),
        kind: CallKind::Generate,
    };
    let (bytes, _) = proofs_host::done(
        v.signed_in(person, verbs::OFFERS, &asked, home()),
        &verbs::OFFERS,
    );
    let shown: OffersShown = decode(&bytes);
    assert_eq!(
        shown.able.iter().map(|o| &*o.offer).collect::<Vec<_>>(),
        [DECOY, &pin.offer]
    );
    v.close();
    let port = Arc::new(ProviderPort::default());
    let mut opening = v.machine.opening();
    opening.compiled = v.build.compiled.clone();
    opening.bodies = v.build.bodies.clone();
    opening
        .ports
        .outside
        .insert(Wire::Chat.provider_port(), port.clone());
    let host = proofs_host::open(opening);
    assert_ne!(Some(person), host.gate().first_person());
    let tell = Box::new(move |host: &mut Host, call, verb, input| {
        let challenge = host.challenge(call);
        let presented = host
            .gate()
            .vouch_for_sign_in(&challenge, person, host_account(B))
            .unwrap();
        host.call(CallReq {
            call,
            verb,
            input,
            presented,
            place: home(),
            for_whom: None,
        })
    });
    Fixture {
        host,
        step: step(v.now()),
        vault: v,
        b,
        tell,
        port,
        output,
        state: State::New,
    }
}

impl Fixture {
    fn observe(&mut self, evidence: Evidence) -> Option<Delivered> {
        drive(
            &mut self.state,
            &pin(),
            &self.step,
            |id, name, bytes| {
                assert_eq!(name, verbs::ATTEMPT_FREE_UNKEPT);
                (self.tell)(&mut self.host, id, name, bytes)
            },
            evidence,
        )
    }

    fn tick(&mut self) -> Vec<Receipt> {
        self.vault.machine.later(10);
        let report = self.host.tick(TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report.receipts
    }

    fn start(&mut self) -> CallId {
        assert!(self.observe(Evidence::Waiting).is_none());
        let State::Held(call, bytes, _, held, first) = &self.state else {
            panic!("not awaiting: {:?}", self.state)
        };
        assert_eq!(first.actor, self.b);
        assert_eq!(first.end, ReceiptEnd::Held);
        assert_eq!(first.call, *call);
        assert_eq!(*held, core_gate::judge::held_of(*call));
        let call = *call;
        let frame: ActInput = decode(bytes);
        let asked: AttemptAsked = decode(&frame.args);
        assert_eq!(asked.offer, pin().offer);
        assert_eq!(asked.kind, CallKind::Generate);
        assert_eq!(asked.call.bind, Bind::Role(pin().role));
        assert_eq!(asked.call.deadline, Some(self.step.expiry));
        assert!(!asked.ends_when_held && !asked.call.nobody_waits);
        assert!(asked.call.schema.is_none() && asked.call.tools.is_empty());
        assert!(!asked.call.messages.is_empty());
        self.tick();
        call
    }

    fn check_request(&self) -> CallId {
        let exchange = self.port.0.lock().unwrap();
        let r = exchange.request.as_ref().expect("one request left");
        assert_eq!(r.number, 0);
        assert_eq!(r.destination, SERVER);
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/v1/chat/completions");
        assert!(r.query.is_empty() && r.header.is_none() && !r.is_look_up);
        assert_eq!(
            r.headers,
            [("content-type".into(), "application/json".into())]
        );
        assert_eq!(r.within_ms, Some(self.step.expiry.0 - self.vault.now()));
        assert!(r.within_ms.is_some_and(|ms| ms > 0));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&r.payload).unwrap(),
            json!({
                "model": "wire-second", "messages": [{"role":"user", "content":"Make a plan."}],
                "stream": false, "max_tokens": 128, "reasoning_effort": "medium"
            })
        );
        CallId(r.act)
    }

    fn observe_held(&mut self, call: CallId, fill: CallId, count: usize) {
        for _ in 0..count {
            let evidence = Evidence::observing(&self.state, fill);
            assert!(matches!(evidence, Evidence::Waiting));
            assert!(self.observe(evidence).is_none());
            assert!(matches!(self.state, State::Held(id, ..) if id == call));
            assert!(self.output.lock().unwrap().is_none());
            self.tick();
        }
    }

    fn release(
        &mut self,
        call: CallId,
        fill: CallId,
        outcome: SendOutcome,
    ) -> (Receipt, AttemptAnswered) {
        self.port.0.lock().unwrap().ready = Some(outcome);
        let all: Vec<_> = (0..6).flat_map(|_| self.tick()).collect();
        assert!(self.port.0.lock().unwrap().released);
        let fill_pos = all
            .iter()
            .position(|r| r.call == fill && r.outer == Some(call) && r.end == ReceiptEnd::Applied)
            .expect("fill applied receipt");
        let attempt_pos = all
            .iter()
            .position(|r| r.call == call && r.end == ReceiptEnd::Applied)
            .expect("attempt applied receipt");
        assert!(fill_pos < attempt_pos);
        let receipts: Vec<_> = all.into_iter().filter(|r| r.call == call).collect();
        assert_eq!(receipts.len(), 1, "{receipts:?}");
        let answer = self.output.lock().unwrap().take().unwrap();
        (receipts.into_iter().next().unwrap(), answer)
    }

    fn closed(&mut self) {
        assert!(matches!(self.state, State::Closed));
        assert!(
            drive(
                &mut self.state,
                &pin(),
                &self.step,
                |_, _, _| panic!("restarted"),
                Evidence::Waiting
            )
            .is_none()
        );
        self.tick();
        assert!(self.output.lock().unwrap().is_none());
    }
}

fn reply(status: u16, body: serde_json::Value) -> SendOutcome {
    let far = FarAnswer {
        status,
        body: body.to_string().into_bytes(),
        headers: vec![],
    };
    SendOutcome::Sent {
        answer: far.encode(),
    }
}

fn served_over_two_observations() {
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let fill = f.check_request();
    f.observe_held(call, fill, 2);
    let (made, answer) = f.release(
        call,
        fill,
        reply(
            200,
            json!({
                "model": "wire-second",
                "choices": [{"message":{"content":"one plan"},"finish_reason":"stop"}],
                "usage": {"prompt_tokens":9,"completion_tokens":2}
            }),
        ),
    );
    let end = || Evidence::End(Some(made.clone()), Some(answer.clone()));
    let delivered = f.observe(end()).expect("the one answer");
    assert_eq!(delivered.held, core_gate::judge::held_of(call));
    assert_eq!(delivered.first.call, call);
    assert_eq!(delivered.first.end, ReceiptEnd::Held);
    assert_eq!(delivered.made, made);
    assert_ne!(delivered.made.id, delivered.first.id);
    assert_eq!(made.actor, f.b);
    assert_eq!(made.verb, verbs::ATTEMPT_FREE_UNKEPT);
    assert_eq!(made.place, home());
    assert_eq!(made.made_with.as_ref().unwrap().model, pin().model);
    assert_eq!(delivered.answer, answer);
    assert_eq!(answer.attempt, call.0);
    assert_eq!(answer.model, pin().model);
    assert_eq!(delivered.wire, pin().wire);
    let shown = format!("{delivered:?}");
    assert!(shown.contains("AttemptAnswered {"));
    assert!(shown.contains(&delivered.made.id.0.short()));
    assert!(shown.contains(&pin().wire));
    assert!(shown.contains(&delivered.held.0.short()));
    assert!(shown.contains(&delivered.first.id.0.short()));
    let SlotAnswer::Served { parts, terminal } = answer.answer.clone() else {
        panic!()
    };
    assert_eq!(parts, [text("one plan")]);
    assert_eq!(terminal.model_answered, Some(pin().wire));
    let usage = terminal.usage.unwrap();
    assert_eq!((usage.input.total, usage.output.total), (9, 2));
    assert!(f.observe(end()).is_none());
    f.closed();
}

fn throttled_429() {
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let fill = f.check_request();
    f.observe_held(call, fill, 2);
    let (made, answer) = f.release(
        call,
        fill,
        reply(429, json!({"error":{"message":"slow down"}})),
    );
    assert!(
        matches!(&answer.answer, SlotAnswer::Failed(failure) if failure.class == FailureClass::RateLimited)
    );
    assert!(f.observe(Evidence::End(Some(made), Some(answer))).is_none());
    f.closed();
}

fn changed_bytes_under_name() {
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    f.check_request();
    let refused = drive(
        &mut f.state,
        &pin(),
        &f.step,
        |id, name, bytes| {
            assert_eq!(id, call);
            assert_eq!(name, verbs::ATTEMPT_FREE_UNKEPT);
            let mut frame: ActInput = decode(&bytes);
            let mut asked: AttemptAsked = decode(&frame.args);
            asked.call.messages[0].parts = vec![text("Different plan.")];
            frame.args = postcard::to_allocvec(&asked).unwrap();
            let answer = (f.tell)(&mut f.host, id, name, frame.encode());
            assert_eq!(
                proofs_host::refused(answer.clone()).word,
                core_gate::words::CALL_ID_REUSED
            );
            answer
        },
        Evidence::Waiting,
    );
    assert!(refused.is_none());
    f.closed();
}

fn lost_unkept_answer() {
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let fill = f.check_request();
    f.observe_held(call, fill, 2);
    let (made, answer) = f.release(
        call,
        fill,
        reply(
            200,
            json!({"choices":[{"message":{"content":"lost"},"finish_reason":"stop"}]}),
        ),
    );
    let State::Held(_, bytes, ..) = &f.state else {
        panic!()
    };
    let repeat = (f.tell)(&mut f.host, call, verbs::ATTEMPT_FREE_UNKEPT, bytes.clone());
    assert!(
        matches!(repeat, CallAnswer::Done { output, receipt } if output.is_empty() && receipt.id == made.id)
    );
    assert!(f.observe(Evidence::End(Some(made.clone()), None)).is_none());
    assert!(f.observe(Evidence::End(Some(made), Some(answer))).is_none());
    f.closed();
}

fn denial_and_check_in() {
    for access in [Access::NoGrant, Access::Ask] {
        let mut f = fixture(access);
        let result = drive(
            &mut f.state,
            &pin(),
            &f.step,
            |id, name, bytes| {
                let answer = (f.tell)(&mut f.host, id, name, bytes);
                match access {
                    Access::NoGrant => {
                        assert!(matches!(answer, CallAnswer::Refused { .. }), "{answer:?}")
                    }
                    _ => assert!(
                        matches!(&answer, CallAnswer::Held { held, receipt } if receipt.changed.contains(&core_gate::call::held_key(held))),
                        "{answer:?}"
                    ),
                }
                answer
            },
            Evidence::Waiting,
        );
        assert!(result.is_none());
        f.closed();
        assert!(f.port.0.lock().unwrap().request.is_none());
    }
}

fn uncertain_send() {
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let fill = f.check_request();
    f.observe_held(call, fill, 2);
    let (made, answer) = f.release(call, fill, SendOutcome::Unknown);
    assert!(
        matches!(&answer.answer, SlotAnswer::Failed(failure) if failure.class == FailureClass::CutAfterSend)
    );
    assert!(f.observe(Evidence::End(Some(made), Some(answer))).is_none());
    f.closed();
}

fn no_echo_or_usage_and_conflicting_echo() {
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let fill = f.check_request();
    f.observe_held(call, fill, 2);
    let (made, answer) = f.release(
        call,
        fill,
        reply(
            200,
            json!({"choices":[{"message":{"content":"a plan"},"finish_reason":"stop"}]}),
        ),
    );
    let delivered = f.observe(Evidence::End(Some(made), Some(answer))).unwrap();
    let SlotAnswer::Served { terminal, .. } = delivered.answer.answer else {
        panic!()
    };
    assert_eq!((terminal.model_answered, terminal.usage), (None, None));
    f.closed();

    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let fill = f.check_request();
    f.observe_held(call, fill, 2);
    let (made, answer) = f.release(
        call,
        fill,
        reply(
            200,
            json!({"model": "wire-first", "choices":[{"message":{"content":"wrong"},"finish_reason":"stop"}]}),
        ),
    );
    let end = || Evidence::End(Some(made.clone()), Some(answer.clone()));
    let delivered = f.observe(end()).expect("a differing echo is delivered");
    assert_eq!(delivered.wire, pin().wire);
    assert_eq!(delivered.answer.model, pin().model);
    assert_eq!(
        delivered.made.made_with.as_ref().unwrap().model,
        pin().model
    );
    let SlotAnswer::Served { terminal, .. } = delivered.answer.answer else {
        panic!()
    };
    assert_eq!(terminal.model_answered, Some("wire-first".to_string()));
    f.closed();
    assert!(f.observe(end()).is_none());
}

#[test]
fn native_attempt() {
    served_over_two_observations();
    throttled_429();
    changed_bytes_under_name();
    lost_unkept_answer();
    denial_and_check_in();
    uncertain_send();
    no_echo_or_usage_and_conflicting_echo();
}

/// The request names the pinned alias; the provider answers with what it resolved to.
#[test]
fn delivers_resolved_provider_model_echo() {
    let resolved = "wire-second-2026-08-06";
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let fill = f.check_request();
    f.observe_held(call, fill, 2);
    let (made, answer) = f.release(
        call,
        fill,
        reply(
            200,
            json!({"model": resolved, "choices":[{"message":{"content":"one plan"},"finish_reason":"stop"}]}),
        ),
    );
    let end = || Evidence::End(Some(made.clone()), Some(answer.clone()));
    let delivered = f.observe(end()).expect("the one answer");
    assert_eq!(delivered.wire, pin().wire);
    assert_eq!(delivered.made, made);
    assert_eq!(delivered.answer, answer);
    assert_eq!(delivered.answer.model, pin().model);
    let SlotAnswer::Served { terminal, .. } = delivered.answer.answer else {
        panic!()
    };
    assert_eq!(terminal.model_answered, Some(resolved.to_string()));
    f.closed();
    assert!(f.observe(end()).is_none());
}

fn sample_held() -> (Step, CallId, core_gate::HeldId, Receipt) {
    let mut f = fixture(Access::Admitted);
    let call = f.start();
    let State::Held(_, _, _, held, first) = f.state else {
        panic!("expected held state");
    };
    (f.step, call, held, first)
}

fn held_state(step: &Step, held: core_gate::HeldId, first: &Receipt) -> State {
    let mut state = State::New;
    let out = drive(
        &mut state,
        &pin(),
        step,
        |_, verb, _| {
            assert_eq!(verb, verbs::ATTEMPT_FREE_UNKEPT);
            CallAnswer::Held {
                held,
                receipt: first.clone(),
            }
        },
        Evidence::Waiting,
    );
    assert!(out.is_none());
    assert!(matches!(state, State::Held(..)));
    state
}

#[test]
fn drive_rejects_invalid_initial_inputs_without_telling() {
    let base_pin = pin();
    let base_step = step(100);
    let bad_pins = [
        Pin {
            cap: 0,
            ..base_pin.clone()
        },
        Pin {
            cap: (1 << 53) + 1,
            ..base_pin.clone()
        },
        Pin {
            wire: "bad wire".into(),
            ..base_pin.clone()
        },
        Pin {
            offer: String::new(),
            ..base_pin.clone()
        },
        Pin {
            model: String::new(),
            ..base_pin.clone()
        },
        Pin {
            role: String::new(),
            ..base_pin.clone()
        },
        Pin {
            effort: Some("ultra".into()),
            ..base_pin.clone()
        },
    ];
    for p in bad_pins {
        let mut state = State::New;
        assert!(
            drive(
                &mut state,
                &p,
                &base_step,
                |_, _, _| panic!("told"),
                Evidence::Waiting
            )
            .is_none()
        );
        assert!(matches!(state, State::Closed));
    }
    let mut empty_msgs = base_step.clone();
    empty_msgs.messages.clear();
    empty_msgs.digest = empty_msgs.digest_of();
    let mut tool_msg = base_step.clone();
    tool_msg.messages[0].role = Role::Tool;
    tool_msg.digest = tool_msg.digest_of();
    let mut wrong_digest = base_step.clone();
    wrong_digest.digest = id("mismatch");
    for s in [empty_msgs, tool_msg, wrong_digest] {
        let mut state = State::New;
        assert!(
            drive(
                &mut state,
                &base_pin,
                &s,
                |_, _, _| panic!("told"),
                Evidence::Waiting
            )
            .is_none()
        );
        assert!(matches!(state, State::Closed));
    }
}

#[test]
fn drive_rejects_local_mutations_and_refusals() {
    let (base_step, call, held, first) = sample_held();
    let mutated_pins = [
        Pin {
            offer: DECOY.into(),
            ..pin()
        },
        Pin {
            model: "own/first".into(),
            ..pin()
        },
        Pin {
            wire: "wire-first".into(),
            ..pin()
        },
        Pin {
            role: "other".into(),
            ..pin()
        },
        Pin { cap: 64, ..pin() },
        Pin {
            effort: None,
            ..pin()
        },
    ];
    for mutated in mutated_pins {
        let mut state = held_state(&base_step, held, &first);
        assert!(
            drive(
                &mut state,
                &mutated,
                &base_step,
                |_, _, _| panic!("mutated pin told"),
                Evidence::Waiting
            )
            .is_none()
        );
        assert!(matches!(state, State::Closed));
    }
    let mut changed_step = base_step.clone();
    changed_step.messages[0].parts = vec![text("Different input.")];
    changed_step.digest = changed_step.digest_of();
    let mut state = held_state(&base_step, held, &first);
    assert!(
        drive(
            &mut state,
            &pin(),
            &changed_step,
            |_, _, _| panic!("changed step told"),
            Evidence::Waiting
        )
        .is_none()
    );
    assert!(matches!(state, State::Closed));

    let mut state = held_state(&base_step, held, &first);
    let refused = drive(
        &mut state,
        &pin(),
        &base_step,
        |seen, _, _| {
            assert_eq!(seen, call);
            CallAnswer::Refused {
                refusal: Refusal::new(core_gate::call::words::KEPT_RECEIPT_MISSING, "missing"),
                receipt: None,
            }
        },
        Evidence::Waiting,
    );
    assert!(refused.is_none());
    assert!(matches!(state, State::Closed));

    let mut parked_receipt = first.clone();
    for key in &mut parked_receipt.changed {
        if key.table == core_gate::kinds::TABLE_WAITING {
            key.key = core_gate::call::parked_of(call).0.to_stored().to_vec();
        }
    }
    let mut parked_state = State::New;
    let out = drive(
        &mut parked_state,
        &pin(),
        &base_step,
        |_, _, _| CallAnswer::Held {
            held,
            receipt: parked_receipt.clone(),
        },
        Evidence::Waiting,
    );
    assert!(out.is_none());
    assert!(matches!(parked_state, State::Closed));
}
