//! A named send that is awaited by the act that asked for it: the ceiling the Owner set is taken before it leaves and
//! looked at again at the launch, it leaves once, and what was lost after its first byte is neither sent again nor
//! given back.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::secret::{RequestClass, RequestShape};
use core_decls::setting::Value;
use core_gate::call::read_held;
use core_gate::core_body::part_b::line::OPEN;
use core_gate::effect::rows::read_intent;
use core_gate::effect::{IntentKey, IntentOutcome, IntentState, LookUp, OutsidePort, SendOutcome};
use core_gate::host::Clock;
use core_gate::host::named::*;
use core_gate::open::vault_place;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Ports, ReadState, Times, judge, live, meter};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_pack_api::outside::named::*;
use core_pack_api::*;
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use laboratory::*;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

const MODEL: Name = Name::new("model");
const GENERATE: Name = Name::new("model.generate");
const SLOT: Name = Name::new("model.slot");
const ASK: Name = Name::new("model.slot.run");
const WIRE: Name = Name::new("wire");
const FILL: Name = Name::new("wire.fill");
const SEND: Name = Name::new("wire.send");
const POST: Name = Name::new("wire.send.post");
const SERVERS: Name = Name::new("wire.servers");
const CREDITS: Name = Name::new("wire.credits");
const BUDGET: Name = Name::new("budget");
/// The table and the read of it that the Gate hands an issuer: these two names and no others.
const CAP: Name = Name::new("budget.limits");
const READ: Name = Name::new("budget.limits.read");
const CHANGE: Name = Name::new("budget.limits.change");
const AMOUNT: u64 = 7;

/// What the host's side saw and what it says next.
#[derive(Default)]
struct Far {
    line: Mutex<Option<LineId>>,
    call: Mutex<Option<CallId>>,
    events: Mutex<Vec<Event>>,
    launches: Mutex<usize>,
    handed: Mutex<Vec<Outcome>>,
    /// The host's own clock from its next open on; none, and a tick knows no time but its own.
    clock: Mutex<Option<Arc<Running>>>,
}

/// A host's own clock: it goes on while a tick runs, so what a tick does is later than the tick's own time.
#[derive(Default)]
struct Running(AtomicU64);

impl Clock for Running {
    fn now(&self) -> Times {
        at(self.0.fetch_add(1, SeqCst))
    }
}

fn server() -> Value {
    let text = |text: &str| Value::Text(text.into());
    let url = text("https://sample.invalid/api");
    Value::Map([("url".into(), url), ("transport".into(), text("sse"))].into())
}

fn frame() -> Frame {
    let ep = Endpoint::parse(&server()).unwrap();
    Frame {
        key: SERVERS,
        name: "sample".into(),
        digest: ep.digest,
        transport: ep.transport,
        request: RequestFrame {
            path: ep.path("/produce").unwrap(),
            host: ep.host,
            method: "POST".into(),
            body: b"request".to_vec(),
            ..Default::default()
        },
        quote: outside::named::Quote {
            model: "test".into(),
            context_tokens: 4,
            max_output_tokens: 3,
        },
    }
}

struct Line(Arc<Far>);

impl Job for Line {
    fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut *self.0.events.lock().unwrap())
    }
}

impl OutsidePort for Line {
    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        operation == Some(&POST)
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _: Place,
        _: Option<&Name>,
        _: &[u8],
        _: Moment,
    ) -> Result<meter::Quote, Refusal> {
        let line = self.0.line.lock().unwrap().unwrap();
        let row = core_line::read_line(&read.snapshot, &line).unwrap();
        let hold = HoldRequest {
            line,
            amount: AMOUNT,
            unit: Unit::new(UnitClass::Credit, CREDITS),
            held_for: HeldFor::Act(call.0),
        };
        Ok(meter::Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold,
            },
            effect: IntentKey { call, number: 0 }.sent_under(),
            person,
            provider: "sample".into(),
            account: "test".into(),
            parents: vec![],
            mode: meter::Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
            client: row.issuer,
        })
    }

    fn start_named(&self, _: &Endpoint, _: Id, _: &[u8]) -> Result<Box<dyn Job>, Refusal> {
        *self.0.launches.lock().unwrap() += 1;
        Ok(Box::new(Line(self.0.clone())))
    }

    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        panic!("nothing here is sent the ordinary way")
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        panic!("nothing here is looked up")
    }
}

/// Reads the answer: every byte is a piece, and the end closes it.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Reader for Bytes {
    fn head(&mut self, _: u16, _: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        Ok(vec![])
    }
    fn body(&mut self, bytes: &[u8]) -> Result<Vec<Piece>, Refusal> {
        self.0.extend_from_slice(bytes);
        let content = String::from_utf8(bytes.to_vec()).unwrap();
        let event = bytes.to_vec();
        Ok(vec![Piece { event, content }])
    }
    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        let usage = Usage {
            input_tokens: 4,
            output_tokens: 3,
            ..Default::default()
        };
        let reported = Reported {
            usage: Some(usage),
            price: None,
        };
        let answer = self.0;
        Ok((vec![], Finished { answer, reported }))
    }
}

/// The issuer: the ceiling the budget's read gives, or no take where there is none.
struct Ceiling;

impl Issuer for Ceiling {
    fn reads(&self) -> Name {
        READ
    }
    fn issue(&self, read: &Verified, _: &Facts, line: &IssuerFacts) -> Result<Issued, Refusal> {
        let cap: Option<u64> = decode(&read.bytes);
        let amount = cap.map_or(0, |_| line.amount);
        if cap.is_some_and(|cap| cap < line.amount) {
            let word = core_line::words::OVER_CAP;
            return Err(Refusal::new(word, "over the ceiling"));
        }
        Ok(Issued {
            scope: line.place,
            unit: Unit::new(UnitClass::Credit, CREDITS),
            amount,
            evidence: read.bytes.clone(),
        })
    }
}

fn model() -> Pack {
    let mut d = declared(MODEL, &[]);
    let run = PortOperation::new(ASK, Reach::Inside, MODEL, MODEL);
    d.ports_offered = vec![PortDecl::new(SLOT, MODEL, MODEL).with(run)];
    d.verbs = vec![writes(&MODEL, &GENERATE).calling(SLOT, ASK)];
    d.verb_marks = vec![(GENERATE, VerbMark::WatchedLive)];
    d.grant_asked.powers.insert(GENERATE);
    pack_of(d, |run| {
        let slot = PortCall::new(SLOT, ASK).filled_by(WIRE);
        match run.core.call_port(&slot, b"named", None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::Answered(output) => {
                if output == b"unknown" {
                    // Lost after it began: another try beside it is refused.
                    let again = run.core.call_port(&slot, b"another", None);
                    let conflict = Name::new("gate.meter_conflict");
                    assert!(matches!(again, PortAnswer::Refused(r) if r.word == conflict));
                }
                Ok(Answer {
                    output,
                    ..Answer::default()
                })
            }
            PortAnswer::Refused(refusal) => panic!("offered as a failure: {refusal:?}"),
            other => panic!("{other:?}"),
        }
    })
}

/// The wire's body and its reader of a named answer.
struct Wire(Arc<dyn CompiledBody + Send + Sync>);

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        self.0.call(verb, cx, view, input, core)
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
    fn named_reader(&self, _: &Frame) -> Option<Box<dyn Reader>> {
        Some(Box::<Bytes>::default())
    }
}

fn wire(far: Arc<Far>) -> Pack {
    let mut d = declared(WIRE, &[]);
    d.ports_filled = vec![SLOT];
    let post = PortOperation::new(POST, Reach::EffectOutside, WIRE, WIRE).awaited();
    d.ports_offered = vec![PortDecl::new(SEND, WIRE, WIRE).with(post)];
    let mut fill = writes(&WIRE, &FILL).filling(SLOT, ASK).calling(SEND, POST);
    fill.answer_not_kept = true;
    d.verbs = vec![fill];
    d.grant_asked.powers.insert(FILL);
    let empty = Value::Map(Default::default());
    let rule = core_decls::setting::CompareRule::NotComparable;
    let key = core_decls::setting::KeyDecl::new(SERVERS, empty.clone(), empty, rule);
    d.keys = vec![key.at(&[core_decls::setting::PlaceKind::Vault]).risky()];
    let class = RequestClass::Send;
    let shape = RequestShape::at_the_host_a_setting_names(&SERVERS, "POST", "/produce", class);
    d.requests.shapes.push(shape);
    let Pack(d, body) = pack_of(d, move |run| {
        let mut answer = Answer::default();
        if let Some(outcome) = run.core.named_outcome() {
            answer.output = match &outcome {
                Outcome::Finished(done) => done.answer.clone(),
                Outcome::Failed { .. } => b"failed".to_vec(),
                Outcome::Unknown => b"unknown".to_vec(),
            };
            far.handed.lock().unwrap().push(outcome);
            return Ok(answer);
        }
        if decode::<ActInput>(run.input).args == b"named" {
            *far.call.lock().unwrap() = Some(CallId(run.cx.act));
        }
        let post = PortCall::new(SEND, POST);
        match run.core.call_port(&post, &frame().encode(), None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(refusal) => Err(refusal),
            other => panic!("{other:?}"),
        }
    });
    Pack(d, Arc::new(Wire(body)))
}

fn budget() -> Pack {
    let mut d = declared(BUDGET, &[READ]);
    d.kinds = vec![table(&CAP)];
    d.verbs.push(writes(&BUDGET, &CHANGE));
    d.grant_asked.powers.extend([READ, CHANGE]);
    pack_of(d, |run| match *run.verb == CHANGE {
        true => Ok(run.put(&CAP, &run.args::<u64>())),
        false => {
            let row = run.view.get(&item(&CAP));
            Ok(says(&row.and_then(|row| row.read::<u64>())))
        }
    })
}

struct Sending {
    lab: Lab,
    far: Arc<Far>,
}

impl Sending {
    fn new() -> Sending {
        let far = Arc::new(Far::default());
        let packs = vec![model(), wire(far.clone()), budget()];
        let host = far.clone();
        let ports = move || Ports {
            outside: [(SEND, Arc::new(Line(host.clone())) as Arc<_>)].into(),
            named_issuer: Some(Arc::new(Ceiling)),
            clock: host.clock.lock().unwrap().clone().map(|c| c as Arc<_>),
            ..Ports::default()
        };
        let mut lab = Lab::open_on(Rooting::Rooted, packs, Arc::new(ports));
        let spec = LineSpec {
            payer: lab.owner.0,
            unit: Unit::new(UnitClass::Credit, CREDITS),
            place: vault_place(),
            issuer: Some(lab.machine()),
        };
        *far.line.lock().unwrap() = Some(lab.read(OWNER, OPEN, &spec));
        lab.set(
            SERVERS,
            Value::Map([("sample".to_string(), server())].into()),
        );
        Sending { lab, far }
    }

    fn cap(&mut self, cap: u64) {
        self.lab.owner(CHANGE, &cap);
    }

    /// The act that asks, which waits on the send, and what its caller sees of the answer meanwhile.
    fn begin(&mut self) -> (CallReq, Option<live::Receiver>) {
        let frame = self.lab.frame(&GENERATE, encode(&()), vault_place());
        let mut req = self.lab.request(GENERATE, frame, vault_place());
        let t = self.lab.next();
        req.presented = self.lab.proof(OWNER, req.call, t);
        let (answer, seen) = live::call_observing(&mut self.lab.gate, req.clone(), t, t);
        held(answer);
        (req, seen)
    }

    fn says(&self, events: Vec<Event>) {
        self.far.events.lock().unwrap().extend(events);
    }

    fn launches(&self) -> usize {
        *self.far.launches.lock().unwrap()
    }

    fn call(&self) -> CallId {
        self.far.call.lock().unwrap().unwrap()
    }

    fn metered(&mut self) -> Option<meter::Reading> {
        let effect = IntentKey {
            call: self.call(),
            number: 0,
        };
        let t = self.lab.next();
        self.lab.gate.read_metered(effect.sent_under(), t).unwrap()
    }

    /// Ticks until the act is done: its output, the same receipt each time it is told.
    #[track_caller]
    fn ends(&mut self, req: &CallReq) -> Vec<u8> {
        for _ in 0..12 {
            self.lab.tick();
            if let CallAnswer::Done { output, receipt } = self.lab.tell(OWNER, req) {
                self.lab.tick();
                assert_eq!(done(self.lab.tell(OWNER, req)).1.id, receipt.id);
                return output;
            }
        }
        panic!("still waiting")
    }
}

fn head() -> Event {
    Event::Head {
        status: 200,
        headers: vec![],
    }
}

#[test]
fn uncovered_usage_no_take_and_no_receiver_needed() {
    let mut send = Sending::new();
    let (req, seen) = send.begin();
    drop(seen);
    send.says(vec![
        head(),
        Event::Chunk(b"bc".to_vec()),
        Event::End(End::Answered),
    ]);
    assert_eq!(send.ends(&req), b"bc");
    assert_eq!(send.launches(), 1);
    assert!(send.metered().is_none(), "no ceiling, nothing taken");
    let handed = send.far.handed.lock().unwrap();
    let [Outcome::Finished(finished)] = handed.as_slice() else {
        panic!("{handed:?}")
    };
    assert_eq!(finished.reported.usage.as_ref().unwrap().output_tokens, 3);
}

/// A send starts at the clock's time, and the tick it leaves in began before that. An answer that is there before that
/// tick is over ends the send in it: once, covered or not, with the report it came with, and never as unknown.
#[test]
fn an_answer_within_the_tick_its_send_left_in_settles_it() {
    for covered in [true, false] {
        let mut send = Sending::new();
        if covered {
            send.cap(AMOUNT);
        }
        let clock = Arc::new(Running((send.lab.clock + 1_000).into()));
        *send.far.clock.lock().unwrap() = Some(clock.clone());
        send.lab = send.lab.reopen();
        let (req, _seen) = send.begin();
        send.says(vec![
            head(),
            Event::Chunk(b"bc".to_vec()),
            Event::End(End::Answered),
        ]);

        let began = clock.now();
        assert!(began.authority.0 > send.lab.clock);
        send.lab.gate.tick(began, TickBudget::default());
        assert_eq!(send.launches(), 1, "covered: {covered}");
        let key = IntentKey {
            call: send.call(),
            number: 0,
        };
        let row = read_intent(&send.lab.rows(), &key).unwrap().unwrap();
        assert_eq!(row.state, IntentState::Closed, "covered: {covered}");
        assert!(
            matches!(row.outcome, Some(IntentOutcome::Sent { .. })),
            "covered: {covered}: {:?}",
            row.outcome
        );
        send.lab.clock = clock.now().authority.0;
        let metered = send.metered();
        assert_eq!(metered.is_some(), covered);
        if let Some(now) = metered {
            assert_eq!(now.stage, meter::Stage::Settled);
            assert_eq!((now.count.held, now.count.spent), (0, AMOUNT));
        }

        assert_eq!(send.ends(&req), b"bc");
        assert_eq!(send.launches(), 1);
        let handed = send.far.handed.lock().unwrap();
        assert!(
            matches!(handed.as_slice(), [Outcome::Finished(done)] if done.reported.usage.is_some()),
            "{handed:?}"
        );
    }
}

/// The Owner lowers the ceiling before the send leaves: what was taken is given back and nothing leaves, and no yes to
/// the ask it waits on lifts the ceiling.
#[test]
fn a_tighter_revision_before_launch_returns_the_take_without_offering_a_fallback() {
    let mut send = Sending::new();
    send.cap(12);
    let (req, _seen) = send.begin();
    assert_eq!(send.metered().unwrap().count.held, AMOUNT);
    send.cap(5);
    let mut nothing_left = |send: &mut Sending| {
        for _ in 0..6 {
            send.lab.tick();
        }
        let now = send.metered().unwrap();
        assert_eq!(now.stage, meter::Stage::Returned);
        assert_eq!((now.count.held, now.count.spent), (0, 0));
        assert_eq!(send.launches(), 0);
        assert!(
            send.far.handed.lock().unwrap().is_empty(),
            "no failed offer"
        );
    };
    nothing_left(&mut send);
    held(send.lab.tell(OWNER, &req));
    let waits = judge::held_of(send.call());
    assert!(read_held(&send.lab.rows(), &waits).is_some());
    done(send.lab.confirm_by_hand(waits));
    nothing_left(&mut send);
}

#[test]
fn lost_after_a_piece_is_never_resent_or_returned() {
    let mut send = Sending::new();
    send.cap(AMOUNT);
    let (req, seen) = send.begin();
    send.says(vec![head(), Event::Chunk(b"a".to_vec())]);
    send.lab.tick();
    assert_eq!(seen.unwrap().drain(), [b"a".to_vec()]);
    let before = send.metered().unwrap();
    send.lab = send.lab.reopen();
    assert_eq!(send.ends(&req), b"unknown");
    assert_eq!(send.launches(), 1);
    let after = send.metered().unwrap();
    assert_eq!(
        (after.stage, after.hold),
        (meter::Stage::Unknown, before.hold)
    );
    let not_sent = meter::End::NotSent {
        evidence: id("somebody says so"),
    };
    let t = send.lab.next();
    let lease = &before.admission.lease;
    assert!(send.lab.gate.finish_metered(lease, &not_sent, t).is_err());
    assert_eq!(send.metered().unwrap().count.held, AMOUNT);
}
