//! Paid reads spend once. Replay must keep the original price, scrubbed answer and hold.

use super::issuer::{at, decode, done, encode, host, owner_request, tick};
use core_base::register::{Name, Refusal};
use core_base::{Id, Purpose};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::{Loss, SlotValue, Value};
use core_gate::effect::{FirstAnswer, LookUp, OutsidePort, SendOutcome, paid_read_of};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::{CallAnswer, CallId, Gate, Ports};
use core_line::{HeldFor, HoldStage, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Cost, Declaration, EffectDecl,
    FarAnswer, HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, PortCall, PortDecl, PortOperation,
    Quote, Reach, RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::scope::Place;
use core_rows::store::{Expected, RowKey, View};
use core_secret::Keystore;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const PACK: Name = Name::new("finder");
const SEARCH: Name = Name::new("finder.search");
const SEARCH_ON_A_LINE: Name = Name::new("finder.search_on_a_line");
// Priced per credit. Each search costs two credits.
const SEARCH_PRICED: Name = Name::new("finder.search_priced");
const SEARCH_AND_SEND: Name = Name::new("finder.search_and_send");
const DESCRIBE: Name = Name::new("finder.describe");
const EXIT: Name = Name::new("finder.exit");
const ASK: Name = Name::new("finder.exit.ask");
const SEND: Name = Name::new("finder.exit.send");
const FORM: Name = Name::new("finder.form");
const USE: Name = Name::new("finder.use");
const UNIT: Name = Name::new("finder.unit.cents");
const PRICE: Name = Name::new("finder.price");
const TURNED_AWAY: Name = Name::new("finder.turned_away");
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
    d.requests.shapes = [
        ("/search", RequestClass::Pay),
        ("/notify", RequestClass::Write),
    ]
    .map(|(path, class)| RequestShape {
        host: "api.finder.example".into(),
        method: "POST".into(),
        path: path.into(),
        class,
    })
    .into();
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
    let on_a_line = |name| {
        let mut verb = write(name).calling(EXIT, ASK);
        verb.losses = vec![Loss::MoneyLeaving];
        verb.money = Some(MoneyOut {
            quote: Quote::Input { unit: UNIT },
            payer: PayerLine::Input,
        });
        verb
    };
    let mut priced = write(SEARCH_PRICED).calling(EXIT, ASK);
    priced.losses = vec![Loss::MoneyLeaving];
    priced.money = Some(MoneyOut {
        quote: Quote::Setting {
            key: PRICE,
            unit: UNIT,
        },
        payer: PayerLine::OfPlaceIfPresent,
    });
    d.verbs = vec![
        write(SEARCH).calling(EXIT, ASK),
        on_a_line(SEARCH_ON_A_LINE),
        priced,
        on_a_line(SEARCH_AND_SEND).calling(EXIT, SEND),
        VerbDecl::read(DESCRIBE, FORM, FORM),
    ];
    d.words.error_words = vec![TURNED_AWAY];
    d
}

// Fail the compare at commit, after the paid request has already left.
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
        let request = |path: &str, body: Vec<u8>| {
            RequestFrame {
                host: "api.finder.example".into(),
                method: "POST".into(),
                path: path.into(),
                body,
                ..Default::default()
            }
            .encode()
        };
        let search = request("/search", decode::<ActInput>(input).args);
        let result = core
            .call_port(&PortCall::new(EXIT, ASK), &search, None)
            .answered()?;
        let far = FarAnswer::read(&result).expect("a paid answer");
        if far.status != 200 {
            return Err(Refusal::new(TURNED_AWAY, far.status.to_string()));
        }
        answer.output = far.body;
        if name == &SEARCH_AND_SEND {
            let notice = request("/notify", b"followup".to_vec());
            core.call_port(&PortCall::new(EXIT, SEND), &notice, None)
                .journalled()?;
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

#[derive(Default)]
struct FarSide {
    sent: AtomicUsize,
    answers: Mutex<VecDeque<SendOutcome>>,
}

impl FarSide {
    fn sends(&self) -> usize {
        self.sent.load(Ordering::SeqCst)
    }
    fn next(&self, outcome: SendOutcome) {
        self.answers.lock().unwrap().push_back(outcome);
    }
}

impl OutsidePort for FarSide {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        let n = self.sent.fetch_add(1, Ordering::SeqCst) + 1;
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| answered(&format!("hits of request {n}")))
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn answered(body: &str) -> SendOutcome {
    let far = FarAnswer {
        status: 200,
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
fn home() -> Place {
    Place::whole_world(id("home"))
}
fn cost() -> Option<Cost> {
    Some(Cost::actual(UNIT, COST))
}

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
        tick(&mut bench.gate, 1_500);
        bench.now = 2_000;
        bench
    }

    fn told(&mut self, call: &str, verb: Name, input: &ActInput, place: Place) -> CallAnswer {
        self.now += 10;
        let req = owner_request(&self.gate, CallId(id(call)), verb, input, place, self.now);
        self.gate.call(req, at(self.now))
    }

    fn host(&mut self, verb: &str, args: Vec<u8>) -> Vec<u8> {
        self.now += 10;
        let name = format!("{verb} at {}", self.now);
        host(&mut self.gate, &name, verb, args, self.now)
    }

    fn search(&mut self, call: &str, question: &str) -> CallAnswer {
        let input = ActInput {
            args: question.into(),
            ..Default::default()
        };
        self.told(call, SEARCH, &input, home())
    }

    fn line(&mut self, ceiling: i64) -> LineId {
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
            value: Value::Int(ceiling),
        };
        self.host("setting.set", encode(&cap));
        line
    }

    fn search_on(&mut self, line: LineId, verb: Name, call: &str, quoted: u64) -> CallAnswer {
        let input = ActInput {
            args: b"grey herons".to_vec(),
            payer: Some(line.0),
            amount: Some(quoted),
            ..Default::default()
        };
        self.told(call, verb, &input, home())
    }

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

fn refused(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_hold_of_a_paid_read_is_settled_at_its_true_cost() {
    let mut b = Bench::new();
    let line = b.line(1_000);
    let (_, receipt) = done(b.search_on(line, SEARCH_ON_A_LINE, "act", 50));
    assert_eq!(receipt.cost, cost());
    assert_eq!(b.hold("act"), (HoldStage::Spent, COST, Some(COST)));
    let (_, receipt) = done(b.search_on(line, SEARCH_ON_A_LINE, "dear", 3));
    assert_eq!(receipt.cost, cost());
    assert_eq!(b.hold("dear"), (HoldStage::Spent, 3, Some(COST)));
}

// A retry retains the price quoted before the setting changed.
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
    let slot = SlotValue {
        key: PRICE,
        place: core_decls::setting::SettingPlace::Vault,
        value: Value::Int(10_000),
    };
    b.host("setting.set", encode(&slot));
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

// The pending read reserves this call ID until the original commit completes.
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

// Scrub before persisting. A replay must recover the same nonempty, safe answer.
#[test]
fn a_paid_read_with_a_secret_pattern_replays_identical_safe_bytes_and_stores_no_raw_secret() {
    let mut b = Bench::new();
    let sample = format!("AKIA{}", "IOSFODNN7EXAMPLE");
    b.far.next(answered(&format!("public docs: {sample} end")));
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

// Only the paid read settled. The unused 43 of the 50-unit hold must be released.
#[test]
fn mixed_paid_read_and_failed_journalled_effect_settles_at_stated_paid_read_cost() {
    let mut b = Bench::new();
    let line = b.line(50);
    b.far.next(answered("paid hits"));
    b.far.next(SendOutcome::Failed {
        why: "refused before send".into(),
    });
    let (out, receipt) = done(b.search_on(line, SEARCH_AND_SEND, "mixed", 50));
    assert_eq!(out, b"paid hits");
    assert_eq!(receipt.cost, cost());

    tick(&mut b.gate, b.now + 100);
    assert_eq!(b.far.sends(), 2, "one paid read and one failed send");
    assert_eq!(
        b.hold("mixed"),
        (HoldStage::Spent, COST, Some(COST)),
        "hold of 50 must settle at 7, not 50"
    );

    b.far.next(answered("second hits"));
    let (_, _) = done(b.search_on(line, SEARCH_ON_A_LINE, "uses-remaining-43", 43));
    assert_eq!(
        b.hold("uses-remaining-43"),
        (HoldStage::Spent, COST, Some(COST))
    );
}
