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
/// Priced by `finder.price` per credit (2 credits per search), optional place line.
const SEARCH_PRICED: Name = Name::new("finder.search_priced");
/// Mixed act: paid read costing 7 plus a journalled outside effect on the same hold.
const SEARCH_AND_SEND: Name = Name::new("finder.search_and_send");
/// Plain read verb (unrelated to a pending paid search).
const DESCRIBE: Name = Name::new("finder.describe");
const EXIT: Name = Name::new("finder.exit");
const ASK: Name = Name::new("finder.exit.ask");
const SEND: Name = Name::new("finder.exit.send");
const FORM: Name = Name::new("finder.form");
const USE: Name = Name::new("finder.use");
const UNIT: Name = Name::new("finder.unit.cents");
const PRICE: Name = Name::new("finder.price");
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
    let send = PortOperation::new(SEND, Reach::EffectOutside, FORM, FORM);
    d.ports_offered = vec![PortDecl::new(EXIT, FORM, FORM).with(ask).with(send)];
    d.requests.shapes = vec![
        RequestShape {
            host: "api.finder.example".into(),
            method: "POST".into(),
            path: "/search".into(),
            class: RequestClass::Pay,
        },
        RequestShape {
            host: "api.finder.example".into(),
            method: "POST".into(),
            path: "/notify".into(),
            class: RequestClass::Write,
        },
    ];
    d.keys = vec![core_decls::setting::KeyDecl::new(
        PRICE,
        Value::Int(8_000),
        Value::Int(8_000),
        core_decls::setting::CompareRule::NotComparable,
    )];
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
    let mut priced = write(SEARCH_PRICED).calling(EXIT, ASK);
    priced.losses = vec![Loss::MoneyLeaving];
    priced.money = Some(MoneyOut {
        quote: Quote::Setting {
            key: PRICE,
            unit: UNIT,
        },
        payer: PayerLine::OfPlaceIfPresent,
    });
    let mut mixed = write(SEARCH_AND_SEND)
        .calling(EXIT, ASK)
        .calling(EXIT, SEND);
    mixed.losses = vec![Loss::MoneyLeaving];
    mixed.money = Some(MoneyOut {
        quote: Quote::Input { unit: UNIT },
        payer: PayerLine::Input,
    });
    let describe = VerbDecl::read(DESCRIBE, FORM, FORM);
    d.verbs = vec![
        write(SEARCH).calling(EXIT, ASK),
        on_a_line,
        priced,
        mixed,
        write(BOAST),
        describe,
    ];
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
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = Answer::default();
        if name == &DESCRIBE {
            answer.output = b"finder-described".to_vec();
            return Ok(answer);
        }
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
        if name == &SEARCH_AND_SEND {
            let notify = RequestFrame {
                host: "api.finder.example".into(),
                method: "POST".into(),
                path: "/notify".into(),
                body: b"followup".to_vec(),
                ..Default::default()
            };
            let _ = core.call_port(&PortCall::new(EXIT, SEND), &notify.encode(), None);
        }
        let amount = if name == &SEARCH_PRICED {
            let unit_price = cx
                .settings
                .get(&PRICE)
                .and_then(Value::as_int)
                .and_then(|v| u64::try_from(v).ok())
                .expect("finder.price");
            2 * unit_price
        } else {
            COST
        };
        answer.cost = Some(Cost::actual(UNIT, amount));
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
    Some(Cost::actual(UNIT, COST))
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

/// Defect 2: changing the pricing Setting (`finder.price`) between a stop-before-commit paid read
/// and its retry retains the original purchase pricing basis (16,000, not 20,000).
#[test]
fn changing_price_setting_before_retry_keeps_original_purchase_pricing_basis() {
    let mut b = Bench::new();
    let priced_search = |b: &mut Bench, call: &str| {
        let input = ActInput {
            args: b"grey herons".to_vec(),
            ..Default::default()
        };
        b.told(call, SEARCH_PRICED, &input, home())
    };
    b.body.stale.store(true, Ordering::SeqCst);
    assert_eq!(
        refused(priced_search(&mut b, "retry-uncovered")).as_str(),
        "gate.stale"
    );
    let set_price = |b: &mut Bench, val: i64| {
        let slot = SlotValue {
            key: PRICE,
            place: core_decls::setting::SettingPlace::Vault,
            value: Value::Int(val),
        };
        b.host("setting.set", encode(&slot));
    };
    set_price(&mut b, 10_000);
    let (_, receipt) = done(priced_search(&mut b, "retry-uncovered"));
    assert_eq!(b.far.sends(), 1, "retry paid nothing a second time");
    assert_eq!(
        receipt.cost,
        Some(Cost::actual(UNIT, 16_000)),
        "retried purchase keeps original 2 * 8,000 basis"
    );
    let (_, fresh) = done(priced_search(&mut b, "fresh"));
    assert_eq!(b.far.sends(), 2);
    assert_eq!(fresh.cost, Some(Cost::actual(UNIT, 20_000)));
}

/// Defect 3: between a paid read's pending commit and the act's commit, an unrelated call reusing
/// that CallId (a plain read or a different search request) is refused with `gate.call_id_reused`
/// and cannot discard the pending paid answer.
#[test]
fn unrelated_call_reusing_pending_paid_read_call_id_cannot_discard_first_answer() {
    let mut b = Bench::new();
    b.body.stale.store(true, Ordering::SeqCst);
    assert_eq!(
        refused(b.search("act", "grey herons")).as_str(),
        "gate.stale"
    );
    assert!(matches!(
        b.first_answer("act"),
        Some(FirstAnswer::AtHand { .. })
    ));

    let describe = b.told("act", DESCRIBE, &ActInput::default(), home());
    assert_eq!(refused(describe), core_gate::words::CALL_ID_REUSED);
    let other_query = b.search("act", "night herons");
    assert_eq!(refused(other_query), core_gate::words::CALL_ID_REUSED);
    assert!(
        matches!(b.first_answer("act"), Some(FirstAnswer::AtHand { .. })),
        "pending paid answer stayed intact"
    );

    let (output, receipt) = done(b.search("act", "grey herons"));
    assert_eq!(
        (output.as_slice(), b.far.sends()),
        (&b"hits of request 1"[..], 1)
    );
    assert_eq!(receipt.cost, cost());
}

/// Defect 4: a paid read whose answer contains a public example matching a secret pattern scrubs
/// the matched span identically on the first call, across crash/stale retry, and on every
/// unchanged authorized repeat (never returning `Done` with empty bytes `[]`) while storing no raw
/// secret-pattern bytes in any table.
#[test]
fn a_paid_read_with_a_secret_pattern_replays_identical_safe_bytes_and_stores_no_raw_secret() {
    let mut b = Bench::new();
    let sample = format!("AKIA{}", "IOSFODNN7EXAMPLE");
    b.far
        .next(answered(200, &format!("public docs: {sample} end")));
    b.body.stale.store(true, Ordering::SeqCst);
    assert_eq!(
        refused(b.search("secret-hit", "aws example")).as_str(),
        "gate.stale"
    );
    assert!(
        matches!(
            b.first_answer("secret-hit"),
            Some(FirstAnswer::AtHand { .. })
        ),
        "scrubbed paid answer survives stale/crash for retry"
    );
    let (first_out, first_receipt) = done(b.search("secret-hit", "aws example"));
    let first_text = String::from_utf8(first_out.clone()).expect("utf8");
    assert!(!first_out.is_empty());
    assert!(
        !first_text.contains(&sample),
        "raw pattern scrubbed: {first_text}"
    );
    assert!(first_text.contains("public docs:") && first_text.contains("end"));

    let (repeat_out, repeat_receipt) = done(b.search("secret-hit", "aws example"));
    assert_eq!(
        repeat_out, first_out,
        "repeat returns identical safe bytes, never empty"
    );
    assert_eq!(repeat_receipt, first_receipt);
    assert_eq!(b.far.sends(), 1);

    let view = b.gate.store_snapshot();
    for (k, row) in view.raw_rows() {
        assert!(
            !row.body
                .windows(sample.len())
                .any(|w| w == sample.as_bytes()),
            "table {} must not store raw secret pattern",
            k.table
        );
    }
}

/// Defect 6: a mixed act with a same-unit hold of 50, a paid read costing 7, and a subsequent
/// journalled effect failing before sending settles the hold at exactly 7 (releasing the remaining
/// 43), NOT the full 50.
#[test]
fn mixed_paid_read_and_failed_journalled_effect_settles_at_stated_paid_read_cost() {
    let mut b = Bench::new();
    let spec = LineSpec {
        payer: b.gate.first_person().unwrap().0,
        unit: Unit::new(UnitClass::Cash, UNIT),
        place: home(),
        issuer: Some(MachineId(b.gate.machine())),
    };
    let line: LineId = decode(&b.host("line.open", encode(&spec)));
    let cap = SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&line),
        value: Value::Int(50),
    };
    b.host("setting.set", encode(&cap));

    b.far.next(answered(200, "paid hits"));
    b.far.next(SendOutcome::Failed {
        why: "refused before send".into(),
    });
    let input = ActInput {
        args: b"grey herons".to_vec(),
        payer: Some(line.0),
        amount: Some(50),
        ..Default::default()
    };
    let (out, receipt) = done(b.told("mixed", SEARCH_AND_SEND, &input, home()));
    assert_eq!(out, b"paid hits");
    assert_eq!(receipt.cost, cost());

    let report = b.gate.tick(at(b.now + 100), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(
        b.hold("mixed"),
        (HoldStage::Spent, COST, Some(COST)),
        "hold of 50 must settle at 7, not 50"
    );

    b.far.next(answered(200, "second hits"));
    let (_, _) = done(b.search_on(line, "uses-remaining-43", 43));
    assert_eq!(
        b.hold("uses-remaining-43"),
        (HoldStage::Spent, COST, Some(COST))
    );
}
