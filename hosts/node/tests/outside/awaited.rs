//! MW-1, an awaited send, through the base host and its real HTTP port against the loopback service: the act that
//! sends is kept waiting by the commit that journals its request, the request leaves at the tick after that commit,
//! once, and the far side's answer is handed to the same act run again (T1 to T7 of the design of the model call).

use super::*;
use core_base::register::Refusal;
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::core_body::part_b::checkin::{AnswerArgs, OpenAskSeen};
use core_gate::effect::IntentKey;
use core_gate::effect::words::{ENVELOPE_CHANGED, SEND_NOT_CONFIRMED, SEND_PAST_DEADLINE};
use core_gate::tables::keys::AWAITED_SEND_WAIT_MS;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer as BodyAnswer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version};
use core_rows::scope::Place;
use proofs_host::{Build, Vault};

const PACK: Name = Name::new("awaitcase");
const MARK: Name = Name::new("awaitcase.mark");
const FORM: Name = Name::new("awaitcase.form");
const KEEP: Name = Name::new("awaitcase.keep");
const WIRE: Name = Name::new("awaitcase.wire");
const WIRE_SEND: Name = Name::new("awaitcase.wire.send");
/// The verb that asks the far side once and waits for its answer.
const ASK: Name = Name::new("awaitcase.ask");
/// The same ask, told with a deadline of its own: fifteen minutes on the test's clock (need MW-16).
const ASK_UNTIL: Name = Name::new("awaitcase.ask_until");
const UNTIL_MS: u64 = 902_000;
/// The verb that writes the row the request is made from.
const NOTE: Name = Name::new("awaitcase.note");
const PATH: &str = "/v1/chat/completions";
/// A word of the request the body makes, and a word of the far side's answer: no stored row may keep either.
const REQUEST_WORD: &[u8] = b"a-word-of-the-request-4417";
const ANSWER_WORD: &str = "a-word-of-the-answer-9023";

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MARK, MARK, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.ports_offered = vec![PortDecl::new(WIRE, FORM, FORM).with(PortOperation::new(WIRE_SEND, Reach::EffectOutside, FORM, FORM).awaited())];
    let write = |name: Name| VerbDecl::write(name, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[KEEP]);
    d.verbs = vec![write(ASK).calling(WIRE, WIRE_SEND), write(ASK_UNTIL).calling(WIRE, WIRE_SEND), write(NOTE)];
    d.requests.shapes = vec![RequestShape { host: MAIL.into(), method: "POST".into(), path: PATH.into(), class: RequestClass::Send }];
    d
}

fn mark_key(what: &str) -> RowKey {
    RowKey::new(MARK, what.as_bytes().to_vec())
}

/// The body: `ask` makes its request of the source row (when there is one), calls its awaited send, waits on it,
/// and once it is handed the answer writes the far side's status and the answer's length: no word of either.
struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<BodyAnswer, Refusal> {
        let put = |what: &str, value: &Vec<u8>| Batch::new().put(Draft::of(mark_key(what), MARK, cx.place, value));
        match name.as_str() {
            "awaitcase.note" => Ok(BodyAnswer { batch: put("source", &b" from the source".to_vec()), ..BodyAnswer::default() }),
            "awaitcase.ask" | "awaitcase.ask_until" => {
                let mut body = REQUEST_WORD.to_vec();
                body.extend(view.get(&mark_key("source")).and_then(|row| row.read::<Vec<u8>>()).unwrap_or_default());
                let request = RequestFrame { host: MAIL.into(), method: "POST".into(), path: PATH.into(), body, ..RequestFrame::default() };
                let send = PortCall::new(WIRE, WIRE_SEND);
                let send = if *name == ASK_UNTIL { send.until(core_rows::scope::Moment(UNTIL_MS)) } else { send };
                match core.call_port(&send, &request.encode(), None) {
                    PortAnswer::Held(held) => Ok(BodyAnswer::waiting_on(held)),
                    PortAnswer::Answered(answer) => {
                        let far = FarAnswer::read(&answer).ok_or_else(|| Refusal::new(Name::new("awaitcase.no_answer"), "the answer is not in the contract's form"))?;
                        let heard = postcard::to_allocvec(&(far.status, far.body.len() as u64)).expect("plain data");
                        Ok(BodyAnswer { batch: put("heard", &heard), output: heard, ..BodyAnswer::default() })
                    }
                    PortAnswer::Refused(refusal) => Err(refusal),
                    other => Err(Refusal::new(Name::new("awaitcase.answered_otherwise"), format!("{other:?}"))),
                }
            }
            _ => Err(Refusal::new(Name::new("awaitcase.no_such_verb"), "not a verb of awaitcase")),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.awaited"), &[b"home world"]))
}

fn routes() -> Vec<Route> {
    vec![Route::new("POST", PATH, |_| Answer::new(200, ANSWER_WORD))]
}

fn with_pack(opening: Opening) -> Opening {
    Opening { compiled: vec![declaration()], bodies: vec![Arc::new(Body)], ..opening }
}

/// The host of a test, the pack in its build and the server's name led to the service.
fn opened(m: &Machine, service: &Service, deadline: Duration) -> Host {
    open(with_pack(reaching(m, service, None, deadline)))
}

fn install(m: &Machine, host: &mut Host) {
    let installed = host.call_with_this_machines_key(CallId::of(&[b"install"]), Name::new("pack.install"), frame(declaration().encode()), core_vault::log::log_place());
    assert!(matches!(installed, Some(CallAnswer::Done { .. })), "the Owner's install is done: {installed:?}");
    tick(m, host, 1_100);
}

fn call(host: &mut Host, name: &str, verb: Name) -> CallAnswer {
    host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), verb, frame(Vec::new()), home()).expect("this machine keeps the Owner's key")
}

/// The Owner asks once: the act is kept waiting on its send, and nothing has left yet.
fn ask(m: &Machine, host: &mut Host, service: &Service, at: u64) -> CallId {
    m.at(at);
    let CallAnswer::Held { receipt, .. } = call(host, "ask", ASK) else { panic!("the asker waits on its send") };
    assert_eq!(receipt.end, ReceiptEnd::Held);
    assert!(service.seen().is_empty(), "nothing leaves inside the call");
    receipt.call
}

/// Ticks at each moment, with every receipt they land and every refusal they report.
fn ticks(m: &Machine, host: &mut Host, at: &[u64]) -> (Vec<Receipt>, Vec<Refusal>) {
    let (mut receipts, mut refused) = (Vec::new(), Vec::new());
    for at in at {
        m.at(*at);
        let report = host.tick(TickBudget::default());
        receipts.extend(report.receipts);
        refused.extend(report.refused);
    }
    (receipts, refused)
}

fn ended_with(receipts: &[Receipt], call: CallId) -> Option<(ReceiptEnd, Option<Name>)> {
    receipts.iter().rev().find(|r| r.call == call && matches!(r.end, ReceiptEnd::Applied | ReceiptEnd::Refused | ReceiptEnd::Dropped)).map(|r| (r.end, r.word.clone()))
}

fn heard(m: &Machine) -> Option<(u16, u64)> {
    m.closed_store().snapshot().get(&mark_key("heard")).and_then(|row| row.read::<Vec<u8>>()).and_then(|bytes| postcard::from_bytes(&bytes).ok())
}

fn no_word_stored(m: &Machine) -> bool {
    !m.a_stored_row_holds(REQUEST_WORD) && !m.a_stored_row_holds(ANSWER_WORD.as_bytes())
}

#[test]
fn t2_no_stored_row_of_any_machine_holds_a_word_of_the_request_or_of_the_answer_once_the_act_has_ended() {
    let (m, service) = (Machine::new(), Service::start(routes()));
    let mut host = opened(&m, &service, ANSWERED);
    install(&m, &mut host);
    let asked = ask(&m, &mut host, &service, 2_000);
    let (receipts, _) = ticks(&m, &mut host, &[2_100, 2_200, 2_300]);
    assert_eq!(ended_with(&receipts, asked), Some((ReceiptEnd::Applied, None)), "{receipts:?}");
    host.close();
    assert_eq!(heard(&m), Some((200, ANSWER_WORD.len() as u64)));
    assert!(no_word_stored(&m), "a stored row keeps a word of the request or of the answer");
}

/// A port handed in at open that forwards to the real HTTP port, then stops the process inside the tick: the
/// request left and the far side took it; nobody recorded what it answered.
struct ForwardsThenStops(HttpPortOf);

type HttpPortOf = host_node::outside::HttpPort;

impl OutsidePort for ForwardsThenStops {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let _ = self.0.send(act, request);
        std::panic::resume_unwind(Box::new("the machine stopped"))
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

#[test]
fn t4_a_crash_after_the_outcome_landed_loses_nothing_the_act_is_run_again_after_the_reopen_with_its_answer() {
    let (m, service) = (Machine::new(), Service::start(routes()));
    let mut host = opened(&m, &service, ANSWERED);
    install(&m, &mut host);
    let asked = ask(&m, &mut host, &service, 2_000);
    // One tick whose budget is spent on the send alone: the outcome lands and the act's next run is owed.
    m.at(2_100);
    let report = host.tick(TickBudget { max_steps: 1 });
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded), "{:?}", report.receipts);
    drop(host);

    let mut host = opened(&m, &service, ANSWERED);
    let (receipts, _) = ticks(&m, &mut host, &[3_000, 3_100, 3_200]);
    assert_eq!(service.seen().len(), 1, "nothing is sent again");
    assert!(ended_with(&receipts, asked).is_none_or(|end| end == (ReceiptEnd::Applied, None)), "{receipts:?}");
    host.close();
    assert_eq!(heard(&m), Some((200, ANSWER_WORD.len() as u64)), "the act was handed its answer after the reopen");
    assert!(no_word_stored(&m));
}

#[test]
fn t5_a_second_machine_that_receives_the_intent_sends_nothing_and_holds_only_its_digest_and_its_status() {
    let service = Service::start(routes());
    let mut first = Vault::open(Build::default().with_pack(declaration(), Body).reaching(MAIL, &service));
    first.install(&declaration());
    let mut second = first.pair_a_second_machine();
    let CallAnswer::Held { receipt, .. } = first.owner_frame(ASK, core_pack_api::ActInput::default(), home()) else { panic!("the asker waits on its send") };
    first.exchange_with(&mut second);
    second.ticks(3);
    assert!(service.seen().is_empty(), "the second machine sends nothing");
    let receipts = first.ticks(5);
    assert_eq!(ended_with(&receipts, receipt.call), Some((ReceiptEnd::Applied, None)), "{receipts:?}");
    first.exchange_with(&mut second);
    second.ticks(3);
    assert_eq!(service.seen().len(), 1, "one request in all");
    second.close();
    assert!(!second.machine.a_stored_row_holds(ANSWER_WORD.as_bytes()), "the second store holds no word of the answer");
    assert!(!second.machine.a_stored_row_holds(REQUEST_WORD), "the second store holds no word of the request");
}

/// The Owner erases the source row with Memory's erase: it is held for his own confirm, and he confirms it by hand.
/// No tick: the next tick takes the erase on before any send (the check-in's markers drain before the open intents).
fn erase_the_source(m: &Machine, host: &mut Host, at: u64) {
    m.at(at);
    let input = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&mark_key("source")).expect("plain data"), ..core_pack_api::ActInput::default() };
    let erase = host.call_with_this_machines_key(CallId::of(&[b"erase the source"]), ERASE, input.encode(), home()).expect("the Owner's key");
    assert!(matches!(erase, CallAnswer::Held { .. }), "an Owner's erase is held for his confirm: {erase:?}");
    let (listed, _) = owner_call(host, "the open asks", "checkin.open_asks", &());
    let asks: Vec<OpenAskSeen> = postcard::from_bytes(&listed).expect("the asks");
    let erases: Vec<&OpenAskSeen> = asks.iter().filter(|ask| ask.class == core_pack_api::decls::checkin::classes::ERASE).collect();
    let [ask] = erases.as_slice() else { panic!("the erase opened one ask: {asks:?}") };
    let confirm = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
    owner_call(host, "confirm the erase", "checkin.answer", &confirm);
}
