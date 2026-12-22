//! A paid read at the door (needs WEB-N2 and G21): a verb whose body asks a far side that charges for each request,
//! in a Gate with a scripted far side. The request leaves once for its act; the act run again is handed the first
//! answer; the receipt states the cost the body read from it, and the act's hold on a line is settled at that cost.

use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{Loss, SlotValue, Value};
use core_gate::effect::{FirstAnswer, LookUp, OutsidePort, SendOutcome, paid_read_of};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_line::{HeldFor, HoldStage, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Cost, Declaration, EffectDecl,
    FarAnswer, HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, PortCall, PortDecl, PortOperation,
    Quote, Reach, RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Expected, RowKey, View};
use core_secret::Keystore;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const PACK: Name = Name::new("finder");
/// Asks the far side and quotes no money: no line covers the read.
const SEARCH: Name = Name::new("finder.search");
/// The same on the line its caller names, for the amount its caller quotes.
const SEARCH_ON_A_LINE: Name = Name::new("finder.search_on_a_line");
/// Asks no far side and states a cost all the same.
const BOAST: Name = Name::new("finder.boast");
const EXIT: Name = Name::new("finder.exit");
const ASK: Name = Name::new("finder.exit.ask");
const FORM: Name = Name::new("finder.form");
const USE: Name = Name::new("finder.use");
const UNIT: Name = Name::new("finder.unit.cents");
const TURNED_AWAY: Name = Name::new("finder.turned_away");
/// What the far side says each request cost.
const COST: u64 = 7;

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: USE,
        guarded: false,
    }];
    let ask = PortOperation::new(ASK, Reach::ReadOutside, FORM, FORM);
    d.ports_offered = vec![PortDecl::new(EXIT, FORM, FORM).with(ask)];
    d.requests.shapes = vec![RequestShape {
        host: "api.finder.example".into(),
        method: "POST".into(),
        path: "/search".into(),
        class: RequestClass::Pay,
    }];
    let class = core_checkin::classes::REVERSIBLE_WORK;
    let write = |name: Name| VerbDecl {
        answer_not_kept: true,
        ..VerbDecl::write(name, FORM, FORM, class.clone(), Undo::Unstated, &[USE])
    };
    let mut on_a_line = write(SEARCH_ON_A_LINE).calling(EXIT, ASK);
    on_a_line.losses = vec![Loss::MoneyLeaving];
    on_a_line.money = Some(MoneyOut {
        quote: Quote::Input { unit: UNIT },
        payer: PayerLine::Input,
    });
    d.verbs = vec![write(SEARCH).calling(EXIT, ASK), on_a_line, write(BOAST)];
    d.words.error_words = vec![TURNED_AWAY];
    d
}

/// The pack's body: the question is its arguments, the far side's answer its output. `stale`: the next run lands
/// nothing, as when a row it read has changed under it.
#[derive(Default)]
struct Body {
    stale: AtomicBool,
}

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = Answer::default();
        if name != &BOAST {
            let request = RequestFrame {
                host: "api.finder.example".into(),
                method: "POST".into(),
                path: "/search".into(),
                body: decode::<ActInput>(input).args,
                ..Default::default()
            };
            let search = PortCall::new(EXIT, ASK);
            let bytes = core
                .call_port(&search, &request.encode(), None)
                .answered()?;
            let far = FarAnswer::read(&bytes).expect("the contract's form");
            if far.status != 200 {
                return Err(Refusal::new(TURNED_AWAY, far.status.to_string()));
            }
            answer.output = far.body;
        }
        answer.cost = Some(Cost {
            unit: UNIT,
            amount: COST,
        });
        if self.stale.swap(false, Ordering::SeqCst) {
            let never = RowKey::by_id(Name::new("finder.absent"), id("never"));
            answer.batch = answer.batch.expect(never, Expected::Present);
        }
        Ok(answer)
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

/// The far side: it keeps every request it is sent, and charges for each. Its answers are the scripted ones, then
/// "hits of request N".
#[derive(Default)]
struct FarSide {
    sent: Mutex<Vec<Vec<u8>>>,
    answers: Mutex<VecDeque<SendOutcome>>,
}

impl FarSide {
    fn sends(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    fn next(&self, outcome: SendOutcome) {
        self.answers.lock().unwrap().push_back(outcome);
    }
}

impl OutsidePort for FarSide {
    fn send(&self, _: Id, request: &[u8]) -> SendOutcome {
        self.sent.lock().unwrap().push(request.to_vec());
        let hits = format!("hits of request {}", self.sends());
        let scripted = self.answers.lock().unwrap().pop_front();
        scripted.unwrap_or_else(|| answered(200, &hits))
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn answered(status: u16, body: &str) -> SendOutcome {
    let far = FarAnswer {
        status,
        body: body.into(),
        ..Default::default()
    };
    SendOutcome::Sent {
        answer: far.encode(),
    }
}

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.paid_read"), &[s.as_bytes()])
}
fn at(n: u64) -> Times {
    Times {
        authority: Moment(n),
        recording: Moment(n),
    }
}
fn home() -> Place {
    Place::whole_world(id("home"))
}
fn encode<T: Serialize>(a: &T) -> Vec<u8> {
    postcard::to_allocvec(a).unwrap()
}
fn decode<T: DeserializeOwned>(b: &[u8]) -> T {
    postcard::from_bytes(b).unwrap()
}
fn cost() -> Option<Cost> {
    Some(Cost {
        unit: UNIT,
        amount: COST,
    })
}

/// A Gate with the pack installed, its body and its far side, and the moment of the next call.
struct Bench {
    gate: Gate,
    body: Arc<Body>,
    far: Arc<FarSide>,
    now: u64,
}

impl Bench {
    fn new() -> Bench {
        let (body, far) = (Arc::new(Body::default()), Arc::new(FarSide::default()));
        let mut ports = Ports::default();
        ports.outside.insert(EXIT, far.clone());
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![declaration()],
            bodies: vec![body.clone()],
            ports,
            start: Start::OwnersKey,
            first_person: "Anne".into(),
            times: at(1_000),
        })
        .unwrap();
        let mut bench = Bench {
            gate,
            body,
            far,
            now: 1_000,
        };
        bench.host("pack.install", declaration().encode());
        let report = bench.gate.tick(at(1_500), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        bench.now = 2_000;
        bench
    }

    fn told(&mut self, call: &str, verb: Name, input: &ActInput, place: Place) -> CallAnswer {
        self.now += 10;
        let call = CallId(id(call));
        let presented = self.gate.present_signing_key(call, at(self.now)).unwrap();
        let input = input.encode();
        let req = CallReq {
            call,
            verb,
            input,
            presented,
            place,
            for_whom: None,
        };
        self.gate.call(req, at(self.now))
    }

    /// A verb of the core's own that the Owner calls at the vault's own place.
    fn host(&mut self, verb: &str, args: Vec<u8>) -> Vec<u8> {
        let input = ActInput {
            args,
            ..Default::default()
        };
        let verb = Name::parse(verb).unwrap();
        let name = format!("{verb} at {}", self.now);
        done(self.told(&name, verb, &input, core_vault::log::log_place())).0
    }

    /// One telling of the act `call`: a search no line covers.
    fn search(&mut self, call: &str, question: &str) -> CallAnswer {
        let input = ActInput {
            args: question.into(),
            ..Default::default()
        };
        self.told(call, SEARCH, &input, home())
    }

    /// The Owner's line for searches, with a cap on it.
    fn line(&mut self) -> LineId {
        let spec = LineSpec {
            payer: self.gate.first_person().unwrap().0,
            unit: Unit::new(UnitClass::Cash, UNIT),
            place: home(),
            issuer: Some(MachineId(self.gate.machine())),
        };
        let line: LineId = decode(&self.host("line.open", encode(&spec)));
        let cap = SlotValue {
            key: core_line::KEY_CAP,
            place: core_line::cap_place(&line),
            value: Value::Int(1_000),
        };
        self.host("setting.set", encode(&cap));
        line
    }

    /// One telling of the act `call`: a search held for `quoted` on `line`.
    fn search_on(&mut self, line: LineId, call: &str, quoted: u64) -> CallAnswer {
        let input = ActInput {
            args: b"grey herons".to_vec(),
            payer: Some(line.0),
            amount: Some(quoted),
            ..Default::default()
        };
        self.told(call, SEARCH_ON_A_LINE, &input, home())
    }

    /// The hold of the act `call`: how far it is, what it was charged, and what its effect was said to cost.
    fn hold(&self, call: &str) -> (HoldStage, u64, Option<u64>) {
        let hold = HeldFor::Act(id(call)).hold_id();
        let row = core_line::read_hold_row(&self.gate.store_snapshot(), &hold).expect("a hold");
        (row.stage, row.charged, row.reported)
    }

    fn first_answer(&self, call: &str) -> Option<FirstAnswer> {
        let row = paid_read_of(&self.gate.store_snapshot(), &CallId(id(call)));
        row.expect("the row of the act's paid read").answer
    }
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("{other:?}"),
    }
}

fn refused(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("{other:?}"),
    }
}

/// The verb keeps no answer for a repeat (`answer_not_kept`), and yet this one is kept: a repeat would pay again.
#[test]
fn a_paid_read_is_answered_in_the_call_and_a_repeat_is_handed_the_first_answer() {
    let mut b = Bench::new();
    let (output, receipt) = done(b.search("act", "grey herons"));
    assert_eq!(
        (output.as_slice(), b.far.sends()),
        (&b"hits of request 1"[..], 1)
    );
    assert_eq!(receipt.cost, cost(), "the receipt states what the act paid");
    let (again, same) = done(b.search("act", "grey herons"));
    assert_eq!(
        (again, same),
        (output, receipt),
        "the first answer, under its receipt"
    );
    assert_eq!(b.far.sends(), 1, "nothing left a second time");
    let kept = b.first_answer("act");
    let status = 200;
    assert_eq!(
        kept,
        Some(FirstAnswer::NotKept { status }),
        "the call's own answer stands for it"
    );
    let (other, _) = done(b.search("another act", "grey herons"));
    assert_eq!(
        (other.as_slice(), b.far.sends()),
        (&b"hits of request 2"[..], 2),
        "one each"
    );
}

/// The act of a first run lands nothing after its read was paid for: a stale write. Told again it runs again, is
/// handed the first answer, and lands it with its cost.
#[test]
fn an_act_that_lands_nothing_after_its_paid_read_is_handed_the_first_answer_when_it_runs_again() {
    let mut b = Bench::new();
    b.body.stale.store(true, Ordering::SeqCst);
    assert_eq!(
        refused(b.search("act", "grey herons")).as_str(),
        "gate.stale"
    );
    assert!(
        matches!(b.first_answer("act"), Some(FirstAnswer::AtHand { .. })),
        "it was paid for"
    );
    let (output, receipt) = done(b.search("act", "grey herons"));
    assert_eq!(
        (output.as_slice(), b.far.sends()),
        (&b"hits of request 1"[..], 1)
    );
    assert_eq!(receipt.cost, cost());
}

/// The far side turned the search away: that is its first answer, and the act run again asks it nothing.
#[test]
fn a_far_side_that_turns_the_search_away_is_not_asked_again() {
    let mut b = Bench::new();
    b.far.next(answered(429, "slow down"));
    for _ in 0..2 {
        assert_eq!(refused(b.search("act", "grey herons")), TURNED_AWAY);
        assert_eq!(b.far.sends(), 1);
    }
}

/// A read that left and that nobody can tell the end of is not sent, and paid, a second time.
#[test]
fn a_paid_read_of_unknown_end_is_refused_and_not_sent_again() {
    let mut b = Bench::new();
    b.far.next(SendOutcome::Unknown);
    let first = refused(b.search("act", "grey herons"));
    assert_eq!(first.as_str(), "gate.read_outcome_unknown");
    let again = refused(b.search("act", "grey herons"));
    assert_eq!(
        (again.as_str(), b.far.sends()),
        ("gate.send_not_confirmed", 1)
    );
}

/// Need G21: the hold on the line is settled at the stated cost and not at the quote. A cost above the hold is
/// charged as the whole hold (LN-3), and the receipt still says what it was.
#[test]
fn the_hold_of_a_paid_read_is_settled_at_its_true_cost() {
    let mut b = Bench::new();
    let line = b.line();
    let (_, receipt) = done(b.search_on(line, "act", 50));
    assert_eq!(receipt.cost, cost());
    assert_eq!(b.hold("act"), (HoldStage::Spent, COST, Some(COST)));
    let (_, receipt) = done(b.search_on(line, "dear", 3));
    assert_eq!(receipt.cost, cost());
    assert_eq!(b.hold("dear"), (HoldStage::Spent, 3, Some(COST)));
}

/// LN-5: the hold of an act that was refused after its paid read is not given back, since money may be gone. The act
/// run again settles it at the true cost; one whose read's end nobody can tell keeps it held.
#[test]
fn the_hold_of_a_refused_act_whose_read_was_paid_is_not_given_back() {
    let mut b = Bench::new();
    let line = b.line();
    b.body.stale.store(true, Ordering::SeqCst);
    assert_eq!(refused(b.search_on(line, "act", 50)).as_str(), "gate.stale");
    assert_eq!(b.hold("act").0, HoldStage::Held);
    done(b.search_on(line, "act", 50));
    assert_eq!(b.hold("act"), (HoldStage::Spent, COST, Some(COST)));
    assert_eq!(b.far.sends(), 1, "the act run again paid nothing more");
    b.far.next(SendOutcome::Unknown);
    refused(b.search_on(line, "unknown", 50));
    assert_eq!(b.hold("unknown").0, HoldStage::Held);
    b.far.next(SendOutcome::Failed {
        why: "no route".into(),
    });
    refused(b.search_on(line, "never left", 50));
    assert_eq!(
        b.hold("never left").0,
        HoldStage::GivenBack,
        "nothing left: nothing is owed"
    );
}

/// Nobody puts a payment on a receipt that no act made: a cost with no paid read and no hold refuses the act.
#[test]
fn a_cost_of_an_act_that_paid_nothing_is_refused() {
    let mut b = Bench::new();
    let boast = b.told("act", BOAST, &ActInput::default(), home());
    assert_eq!(refused(boast), core_gate::words::COST_NOT_PAID);
}
