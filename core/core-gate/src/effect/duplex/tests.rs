//! Focused regression tests for `core-gate` duplex broker rules:
//! 1. `cancel_duplex` never removes or orphans a non-duplex awaited `named` HTTP send.
//! 2. Synchronous `DuplexConnection::send` failure on the first message (`!sent_any`) is treated as
//!    pre-send `Unavailable` (returning the Line hold and permitting `Fallback::Http`), while a
//!    later send failure (`sent_any`) stays `CutAfterSend` with the hold in `Unknown`.

use super::{DuplexConnection, DuplexEvent};
use crate::effect::{IntentKey, LookUp, OutsidePort, SendOutcome};
use crate::host::named::{
    End as NamedEnd, Event as NamedEvent, Facts, Issued, Issuer, IssuerFacts, Job, Verified,
};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::tick::TickBudget;
use crate::{CallAnswer, CallId, CallReq, Gate, Ports, ReadState, Times, live, meter};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{SettingPlace, SlotValue};
use core_pack_api::outside::duplex::{
    self, CleanEvent, Fallback, Frame as DuplexFrame, Message, Outcome as DuplexOutcome, Session,
    StepInput, StepOutput, StepStatus,
};
use core_pack_api::outside::named::{
    Endpoint, Finished, Frame as NamedFrame, Outcome as NamedOutcome, Piece, Quote, Reader,
    Reported,
};
use core_pack_api::outside::socket::SocketTerms;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach,
    RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{KindDecl, Shape, View};
use core_secret::Keystore;
use core_setting::{CompareRule, KeyDecl, PlaceKind, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const PACK: Name = Name::new("duptest");
const BUDGET: Name = Name::new("budget");
const LIMITS: Name = Name::new("budget.limits");
const READ_LIMITS: Name = Name::new("budget.limits.read");
const HTTP_SEND: Name = Name::new("duptest.http");
const OUTER_HTTP: Name = Name::new("duptest.outer_http");
const DUPLEX_SEND: Name = Name::new("duptest.duplex");
const WIRE_PORT: Name = Name::new("duptest.wire");
const WIRE_SEND: Name = Name::new("duptest.wire.send");
const SERVERS: Name = Name::new("duptest.servers");
const CODEC: Name = Name::new("duptest.codec");
const FORM: Name = Name::new("duptest.form");
const UNIT: Name = Name::new("duptest.credits");

const ENTRY_NAME: &str = "primary";
const SUFFIX_PATH: &str = "/exchange";
const QUOTE_AMOUNT: u64 = 5;

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn place() -> Place {
    core_vault::log::log_place()
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("test value encodes")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct DuplexArgs {
    fallback: Fallback,
    messages_on_open: u8,
}

#[derive(Clone, Debug)]
enum SendMode {
    FailFirst(Name),
    FailSecond(Name),
}

struct ScriptedConn {
    opened_emitted: bool,
    mode: SendMode,
    sends_attempted: usize,
}

impl DuplexConnection for ScriptedConn {
    fn poll(&mut self) -> Vec<DuplexEvent> {
        if !self.opened_emitted {
            self.opened_emitted = true;
            vec![DuplexEvent::Open { reused: true }]
        } else {
            Vec::new()
        }
    }

    fn send(&mut self, _message: Message) -> Result<(), Refusal> {
        self.sends_attempted += 1;
        match &self.mode {
            SendMode::FailFirst(word) => Err(Refusal::new(
                word.clone(),
                "synchronous pre-send failure on first message",
            )),
            SendMode::FailSecond(word) => {
                if self.sends_attempted == 1 {
                    Ok(())
                } else {
                    Err(Refusal::new(
                        word.clone(),
                        "synchronous failure on second message",
                    ))
                }
            }
        }
    }

    fn finish(&mut self) {}
    fn abort(&mut self) {}
}

struct GatedJob {
    events: Arc<Mutex<VecDeque<NamedEvent>>>,
}

impl Job for GatedJob {
    fn drain(&mut self) -> Vec<NamedEvent> {
        self.events.lock().unwrap().drain(..).collect()
    }
}

struct ScriptedPort {
    line: Arc<OnceLock<LineId>>,
    http_starts: Arc<AtomicUsize>,
    next_http_events: Arc<Mutex<VecDeque<Arc<Mutex<VecDeque<NamedEvent>>>>>>,
    next_send_mode: Arc<Mutex<SendMode>>,
}

impl OutsidePort for ScriptedPort {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Failed {
            why: "unused legacy send".into(),
        }
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }

    fn start_named(
        &self,
        _endpoint: &Endpoint,
        _sent_under: Id,
        _wire_bytes: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        self.http_starts.fetch_add(1, Ordering::SeqCst);
        let events = self
            .next_http_events
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| {
                Arc::new(Mutex::new(VecDeque::from([
                    NamedEvent::Head {
                        status: 200,
                        headers: Vec::new(),
                    },
                    NamedEvent::Chunk(b"http-fallback-after-dead-reuse".to_vec()),
                    NamedEvent::End(NamedEnd::Answered),
                ])))
            });
        Ok(Box::new(GatedJob { events }))
    }

    fn connect(
        &self,
        _endpoint: &Endpoint,
        _generation: u64,
        _sent_under: Id,
        _max_message_bytes: usize,
        _wire_bytes: &[u8],
    ) -> Result<Box<dyn DuplexConnection>, Refusal> {
        let mode = self.next_send_mode.lock().unwrap().clone();
        Ok(Box::new(ScriptedConn {
            opened_emitted: false,
            mode,
            sends_attempted: 0,
        }))
    }

    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        operation == Some(&WIRE_SEND)
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _: Place,
        _: Option<&Name>,
        bytes: &[u8],
        _: Moment,
    ) -> Result<meter::Quote, Refusal> {
        let named = DuplexFrame::read(bytes)
            .map(|f| f.named)
            .or_else(|_| NamedFrame::read(bytes))?;
        let line = *self.line.get().expect("credit line set");
        let row = core_line::read_line(&read.snapshot, &line).expect("line row exists");
        let key = IntentKey { call, number: 0 };
        Ok(meter::Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line,
                    amount: QUOTE_AMOUNT,
                    unit: row.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: key.sent_under(),
            client: row.issuer,
            person,
            provider: named.name,
            account: "local".into(),
            parents: Vec::new(),
            mode: meter::Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: Vec::new(),
        })
    }
}

struct AllowIssuer;

impl Issuer for AllowIssuer {
    fn reads(&self) -> Name {
        READ_LIMITS
    }

    fn issue(
        &self,
        _read: &Verified,
        facts: &Facts,
        context: &IssuerFacts,
    ) -> Result<Issued, Refusal> {
        Ok(Issued {
            scope: context.place,
            amount: context.amount,
            unit: Unit::new(context.line.class, context.line.unit.clone()),
            evidence: encode(&(facts.sent_under, context.amount)),
        })
    }
}

struct SimpleReader(Vec<u8>);

impl Reader for SimpleReader {
    fn head(&mut self, status: u16, _headers: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        if status != 200 {
            return Err(Refusal::new(duplex::words::UNAVAILABLE, "non-200 status"));
        }
        Ok(Vec::new())
    }

    fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal> {
        self.0.extend_from_slice(chunk);
        Ok(Vec::new())
    }

    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        Ok((
            Vec::new(),
            Finished {
                answer: self.0,
                reported: Reported::default(),
            },
        ))
    }
}

struct TestBody(Name);

fn budget_decl() -> Declaration {
    let mut d = Declaration::new(BUDGET, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(LIMITS, LIMITS, Shape::Table)];
    d.verbs = vec![VerbDecl::read(READ_LIMITS, FORM, FORM)];
    d.grant_asked.powers.insert(READ_LIMITS);
    d
}

fn test_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("duptest.work");
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    d.keys = vec![
        KeyDecl::new(
            SERVERS,
            Value::Map(BTreeMap::new()),
            Value::Map(BTreeMap::new()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ];
    d.ports_offered = vec![
        PortDecl::new(WIRE_PORT, FORM, FORM)
            .with(PortOperation::new(WIRE_SEND, Reach::EffectOutside, FORM, FORM).awaited()),
    ];
    d.requests.shapes = vec![RequestShape::at_the_host_a_setting_names(
        &SERVERS,
        "POST",
        SUFFIX_PATH,
        RequestClass::Send,
    )];
    let write = |name| {
        VerbDecl::write(
            name,
            FORM,
            FORM,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[effect.clone()],
        )
    };
    d.verbs = vec![
        write(HTTP_SEND).calling(WIRE_PORT, WIRE_SEND),
        write(OUTER_HTTP),
        write(DUPLEX_SEND).calling(WIRE_PORT, WIRE_SEND),
    ];
    for v in &d.verbs {
        d.grant_asked.powers.insert(v.name.clone());
    }
    d
}

fn build_named_frame(cx: &ActContext) -> Result<NamedFrame, Refusal> {
    let entry_val = cx
        .settings
        .get(&SERVERS)
        .and_then(Value::as_map)
        .and_then(|m| m.get(ENTRY_NAME))
        .ok_or_else(|| Refusal::new(duplex::words::UNAVAILABLE, "no server entry"))?;
    let ep = Endpoint::parse(entry_val)?;
    Ok(NamedFrame {
        key: SERVERS,
        name: ENTRY_NAME.into(),
        digest: ep.digest,
        transport: ep.transport,
        request: RequestFrame {
            host: ep.host.clone(),
            method: "POST".into(),
            path: ep.path(SUFFIX_PATH)?,
            body: b"ping".to_vec(),
            ..RequestFrame::default()
        },
        quote: Quote {
            model: "test-v1".into(),
            context_tokens: 1,
            max_output_tokens: 1,
        },
    })
}

impl CompiledBody for TestBody {
    fn pin(&self) -> Pin {
        if self.0 == BUDGET {
            budget_decl().pin()
        } else {
            test_decl().pin()
        }
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == READ_LIMITS {
            return Ok(Answer::default());
        }
        if *name == OUTER_HTTP {
            let inner = ActInput::default().encode();
            return match core.call_verb(&HTTP_SEND, &inner) {
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Held(held) => Ok(Answer {
                    waits_on: Some(held),
                    ..Answer::default()
                }),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(why) => {
                    Err(Refusal::new(duplex::words::UNKNOWN, format!("{why:?}")))
                }
            };
        }
        if *name == HTTP_SEND {
            if let Some(outcome) = core.named_outcome() {
                return Ok(Answer {
                    output: encode(&outcome),
                    ..Answer::default()
                });
            }
            let bytes = build_named_frame(cx)?.encode();
            let call = PortCall::new(WIRE_PORT, WIRE_SEND);
            return match core.call_port(&call, &bytes, None) {
                PortAnswer::Held(held) => Ok(Answer {
                    waits_on: Some(held),
                    ..Answer::default()
                }),
                PortAnswer::Refused(r) => Err(r),
                other => panic!("unexpected port answer: {other:?}"),
            };
        }
        if *name == DUPLEX_SEND {
            if let Some(outcome) = core.duplex_outcome() {
                return Ok(Answer {
                    output: encode(&outcome),
                    ..Answer::default()
                });
            }
            let frame: ActInput = postcard::from_bytes(input).expect("act input");
            let args: DuplexArgs = postcard::from_bytes(&frame.args).expect("duplex args");
            let named = build_named_frame(cx)?;
            let session = Session {
                codec: CODEC,
                predecessor: None,
                fallback: args.fallback,
                max_steps: 8,
                max_message_bytes: 4096,
                state: vec![args.messages_on_open],
            };
            let bytes = DuplexFrame::new(named, session)?.encode()?;
            let call = PortCall::new(WIRE_PORT, WIRE_SEND);
            return match core.call_port(&call, &bytes, None) {
                PortAnswer::Held(held) => Ok(Answer {
                    waits_on: Some(held),
                    ..Answer::default()
                }),
                PortAnswer::Refused(r) => Err(r),
                other => panic!("unexpected port answer: {other:?}"),
            };
        }
        unreachable!("unexpected verb {name}")
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    fn named_reader(&self, _frame: &NamedFrame) -> Option<Box<dyn Reader>> {
        Some(Box::new(SimpleReader(Vec::new())))
    }

    fn session_step(&self, input: StepInput<'_>) -> Result<StepOutput, Refusal> {
        match input.event {
            CleanEvent::Opened { .. } => {
                let count = input.state.first().copied().unwrap_or(1);
                let send = (0..count)
                    .map(|i| Message::Text(format!("msg-{i}")))
                    .collect();
                Ok(StepOutput {
                    send,
                    progress: vec![Piece {
                        event: b"opened".to_vec(),
                        content: "opened".into(),
                    }],
                    state: input.state.to_vec(),
                    status: StepStatus::Continue,
                })
            }
            _ => Err(Refusal::new(duplex::words::STEP, "unexpected event")),
        }
    }
}

struct Bench {
    gate: Gate,
    http_starts: Arc<AtomicUsize>,
    next_http_events: Arc<Mutex<VecDeque<Arc<Mutex<VecDeque<NamedEvent>>>>>>,
    next_send_mode: Arc<Mutex<SendMode>>,
    clock: u64,
    seq: u64,
}

impl Bench {
    fn new() -> Self {
        let line = Arc::new(OnceLock::new());
        let http_starts = Arc::new(AtomicUsize::new(0));
        let next_http_events = Arc::new(Mutex::new(VecDeque::new()));
        let next_send_mode = Arc::new(Mutex::new(SendMode::FailFirst(
            duplex::words::CUT_AFTER_SEND,
        )));

        let port = Arc::new(ScriptedPort {
            line: Arc::clone(&line),
            http_starts: Arc::clone(&http_starts),
            next_http_events: Arc::clone(&next_http_events),
            next_send_mode: Arc::clone(&next_send_mode),
        });
        let mut ports = Ports::default();
        ports.outside.insert(WIRE_PORT, port);
        ports.named_issuer = Some(Arc::new(AllowIssuer));

        let decl = test_decl();
        let budget = budget_decl();
        let gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![decl.clone(), budget.clone()],
            bodies: vec![Arc::new(TestBody(PACK)), Arc::new(TestBody(BUDGET))],
            ports,
            start: Start::NoRootYet,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("gate opens");

        let mut bench = Self {
            gate,
            http_starts,
            next_http_events,
            next_send_mode,
            clock: 1_010,
            seq: 0,
        };

        bench.apply(Name::new("pack.install"), decl.encode());
        bench.tick();
        bench.apply(Name::new("pack.install"), budget.encode());
        bench.tick();

        let owner = bench.gate.first_person().unwrap().0;
        let spec = LineSpec {
            payer: owner,
            unit: Unit::new(UnitClass::Credit, UNIT),
            place: place(),
            issuer: Some(MachineId(bench.gate.machine())),
        };
        let opened: LineId =
            postcard::from_bytes(&bench.apply(Name::new("line.open"), encode(&spec)))
                .expect("line opens");
        line.set(opened).expect("line set once");

        let terms = SocketTerms {
            rotate_ms: 30_000,
            lifetime_ms: 60_000,
            max_active: 2,
            stream_lanes: false,
        };
        let entry = BTreeMap::from([
            (
                "url".to_string(),
                Value::Text("https://scripted.example:9443/api".to_string()),
            ),
            ("transport".to_string(), Value::Text("sse".to_string())),
            ("socket".to_string(), terms.value()),
        ]);
        let slot = SlotValue {
            key: SERVERS,
            place: SettingPlace::Vault,
            value: Value::Map(BTreeMap::from([(
                ENTRY_NAME.to_string(),
                Value::Map(entry),
            )])),
        };
        bench.apply(Name::new("setting.set"), encode(&slot));
        bench
    }

    fn req(&mut self, verb: Name, args: Vec<u8>) -> CallReq {
        self.seq += 1;
        CallReq {
            call: CallId::of(&[verb.as_str().as_bytes(), &self.seq.to_be_bytes()]),
            verb,
            input: ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
            presented: core_people::Presented::OneMachine,
            for_whom: None,
            place: place(),
        }
    }

    fn apply(&mut self, verb: Name, args: Vec<u8>) -> Vec<u8> {
        self.clock += 10;
        let req = self.req(verb, args);
        match self.gate.call(req, at(self.clock)) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done, got {other:?}"),
        }
    }

    fn tick(&mut self) {
        self.clock += 10;
        let _ = self.gate.tick(at(self.clock), TickBudget::default());
    }

    fn drive_done(&mut self, req: &CallReq) -> Vec<u8> {
        for _ in 0..16 {
            self.tick();
            let ans = self.gate.call(req.clone(), at(self.clock));
            if let CallAnswer::Done { output, .. } = ans {
                return output;
            }
        }
        panic!("awaited call did not finish");
    }
}

#[test]
fn cancel_duplex_does_not_orphan_non_duplex_named_send() {
    let mut b = Bench::new();

    // Case 1: Outer act waiting on a live non-duplex awaited HTTP send.
    let job_events = Arc::new(Mutex::new(VecDeque::new()));
    b.next_http_events
        .lock()
        .unwrap()
        .push_back(Arc::clone(&job_events));

    let outer_req = b.req(OUTER_HTTP, Vec::new());
    b.clock += 10;
    assert!(matches!(
        b.gate.call(outer_req.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    // Launch the non-duplex awaited HTTP send into `gate.sessions.named`.
    b.tick();
    let inner_key = live::awaited_key(&b.gate.store.snapshot(), outer_req.call)
        .expect("outer waits on inner non-duplex intent");
    assert!(
        b.gate.sessions.named.contains_key(&inner_key),
        "non-duplex HTTP job must be active in gate.sessions.named"
    );

    // Calling cancel_duplex by either outer waiting CallId or inner CallId must return Ok(None)
    // and leave the live HTTP job untouched in gate.sessions.named.
    b.clock += 10;
    assert_eq!(
        b.gate.cancel_duplex(outer_req.call, at(b.clock)).unwrap(),
        None
    );
    assert!(
        b.gate.sessions.named.contains_key(&inner_key),
        "cancel_duplex on outer waiting call must not remove non-duplex HTTP job"
    );
    b.clock += 10;
    assert_eq!(
        b.gate.cancel_duplex(inner_key.call, at(b.clock)).unwrap(),
        None
    );
    assert!(
        b.gate.sessions.named.contains_key(&inner_key),
        "cancel_duplex on direct non-duplex call must not remove HTTP job"
    );

    // Release the HTTP response and verify it completes cleanly and settles its Line hold.
    {
        let mut q = job_events.lock().unwrap();
        q.push_back(NamedEvent::Head {
            status: 200,
            headers: Vec::new(),
        });
        q.push_back(NamedEvent::Chunk(b"http-still-alive".to_vec()));
        q.push_back(NamedEvent::End(NamedEnd::Answered));
    }
    let out = b.drive_done(&outer_req);
    let outcome: NamedOutcome = postcard::from_bytes(&out).expect("named outcome");
    assert_eq!(
        outcome,
        NamedOutcome::Finished(Finished {
            answer: b"http-still-alive".to_vec(),
            reported: Reported::default(),
        })
    );
    assert_eq!(
        b.gate
            .read_metered(inner_key.sent_under(), at(b.clock))
            .unwrap()
            .unwrap()
            .stage,
        meter::Stage::Settled
    );
    assert!(b.gate.sessions.named.is_empty());

    // Case 2: Direct top-level non-duplex awaited HTTP send.
    let direct_events = Arc::new(Mutex::new(VecDeque::new()));
    b.next_http_events
        .lock()
        .unwrap()
        .push_back(Arc::clone(&direct_events));
    let direct_req = b.req(HTTP_SEND, Vec::new());
    b.clock += 10;
    assert!(matches!(
        b.gate.call(direct_req.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    b.tick();
    let direct_key = IntentKey {
        call: direct_req.call,
        number: 0,
    };
    assert!(b.gate.sessions.named.contains_key(&direct_key));
    b.clock += 10;
    assert_eq!(
        b.gate.cancel_duplex(direct_req.call, at(b.clock)).unwrap(),
        None
    );
    assert!(b.gate.sessions.named.contains_key(&direct_key));
    {
        let mut q = direct_events.lock().unwrap();
        q.push_back(NamedEvent::Head {
            status: 200,
            headers: Vec::new(),
        });
        q.push_back(NamedEvent::Chunk(b"direct-http-ok".to_vec()));
        q.push_back(NamedEvent::End(NamedEnd::Answered));
    }
    let out = b.drive_done(&direct_req);
    let outcome: NamedOutcome = postcard::from_bytes(&out).expect("direct named outcome");
    assert_eq!(
        outcome,
        NamedOutcome::Finished(Finished {
            answer: b"direct-http-ok".to_vec(),
            reported: Reported::default(),
        })
    );
    assert_eq!(
        b.gate
            .read_metered(direct_key.sent_under(), at(b.clock))
            .unwrap()
            .unwrap()
            .stage,
        meter::Stage::Settled
    );
}

#[test]
fn sync_first_send_failure_is_unavailable_and_allows_fallback() {
    let mut b = Bench::new();

    // A: Synchronous failure on first message (dead reused socket) with Fallback::None ->
    //    Outcome::Unavailable (not CutAfterSend) and Line hold returned (not Unknown).
    *b.next_send_mode.lock().unwrap() = SendMode::FailFirst(duplex::words::CUT_AFTER_SEND);
    let req_dead = b.req(
        DUPLEX_SEND,
        encode(&DuplexArgs {
            fallback: Fallback::None,
            messages_on_open: 1,
        }),
    );
    b.clock += 10;
    assert!(matches!(
        b.gate.call(req_dead.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    let out = b.drive_done(&req_dead);
    let outcome: DuplexOutcome = postcard::from_bytes(&out).expect("duplex outcome");
    assert_eq!(
        outcome,
        DuplexOutcome::Unavailable {
            word: duplex::words::UNAVAILABLE,
        }
    );
    let key_dead = IntentKey {
        call: req_dead.call,
        number: 0,
    };
    assert_eq!(
        b.gate
            .read_metered(key_dead.sent_under(), at(b.clock))
            .unwrap()
            .unwrap()
            .stage,
        meter::Stage::Returned
    );
    assert_eq!(b.http_starts.load(Ordering::SeqCst), 0);

    // B: Synchronous failure on first message (clamped message size -> STEP) with Fallback::None ->
    //    Outcome::Unavailable { word: STEP } and Line hold returned.
    *b.next_send_mode.lock().unwrap() = SendMode::FailFirst(duplex::words::STEP);
    let req_step = b.req(
        DUPLEX_SEND,
        encode(&DuplexArgs {
            fallback: Fallback::None,
            messages_on_open: 1,
        }),
    );
    b.clock += 10;
    assert!(matches!(
        b.gate.call(req_step.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    let out = b.drive_done(&req_step);
    let outcome: DuplexOutcome = postcard::from_bytes(&out).expect("duplex outcome");
    assert_eq!(
        outcome,
        DuplexOutcome::Unavailable {
            word: duplex::words::STEP,
        }
    );
    let key_step = IntentKey {
        call: req_step.call,
        number: 0,
    };
    assert_eq!(
        b.gate
            .read_metered(key_step.sent_under(), at(b.clock))
            .unwrap()
            .unwrap()
            .stage,
        meter::Stage::Returned
    );
    assert_eq!(b.http_starts.load(Ordering::SeqCst), 0);

    // C: Synchronous failure on first message with Fallback::Http -> HTTP fallback fires cleanly
    //    and settles the Line hold with Outcome::Terminal.
    *b.next_send_mode.lock().unwrap() = SendMode::FailFirst(duplex::words::CUT_AFTER_SEND);
    let req_fb = b.req(
        DUPLEX_SEND,
        encode(&DuplexArgs {
            fallback: Fallback::Http,
            messages_on_open: 1,
        }),
    );
    b.clock += 10;
    assert!(matches!(
        b.gate.call(req_fb.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    let out = b.drive_done(&req_fb);
    let outcome: DuplexOutcome = postcard::from_bytes(&out).expect("duplex outcome");
    assert_eq!(
        outcome,
        DuplexOutcome::Terminal(Finished {
            answer: b"http-fallback-after-dead-reuse".to_vec(),
            reported: Reported::default(),
        })
    );
    assert_eq!(b.http_starts.load(Ordering::SeqCst), 1);
    let key_fb = IntentKey {
        call: req_fb.call,
        number: 0,
    };
    assert_eq!(
        b.gate
            .read_metered(key_fb.sent_under(), at(b.clock))
            .unwrap()
            .unwrap()
            .stage,
        meter::Stage::Settled
    );

    // D: First message succeeds (sent_any becomes true), second message fails synchronously even
    //    with Fallback::Http -> stays CutAfterSend, meter stays Unknown, ZERO HTTP fallback!
    *b.next_send_mode.lock().unwrap() = SendMode::FailSecond(duplex::words::CUT_AFTER_SEND);
    let req_second = b.req(
        DUPLEX_SEND,
        encode(&DuplexArgs {
            fallback: Fallback::Http,
            messages_on_open: 2,
        }),
    );
    b.clock += 10;
    assert!(matches!(
        b.gate.call(req_second.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    let out = b.drive_done(&req_second);
    let outcome: DuplexOutcome = postcard::from_bytes(&out).expect("duplex outcome");
    assert_eq!(
        outcome,
        DuplexOutcome::CutAfterSend {
            word: duplex::words::CUT_AFTER_SEND,
        }
    );
    assert_eq!(
        b.http_starts.load(Ordering::SeqCst),
        1,
        "must not fall back to HTTP after an earlier message already succeeded"
    );
    let key_second = IntentKey {
        call: req_second.call,
        number: 0,
    };
    assert_eq!(
        b.gate
            .read_metered(key_second.sent_under(), at(b.clock))
            .unwrap()
            .unwrap()
            .stage,
        meter::Stage::Unknown
    );
}
