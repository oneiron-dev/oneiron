//! One installed, metered pack exercises named streams, nested calls and duplex lanes.
//! The port supplies only the far end. The Gate still opens the line, prices, journals,
//! acquires permits, pumps the reader and settles each call.

use super::*;
use crate::call::tests::{at, rooted::open_args};
use crate::effect::duplex::{DuplexConnection, DuplexEvent};
use crate::host::named::{End, Event, Facts, Issued, Issuer, IssuerFacts, Job, Verified};
use crate::tick::TickBudget;
use crate::walk::verbs::verbs;
use crate::{CallAnswer, CallReq, ReadState, meter};
use core_line::LineId;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{SettingPlace, SlotValue};
use core_pack_api::outside::duplex::{
    CleanEvent, Fallback, Frame as DuplexFrame, Message, Session, StepInput, StepOutput,
    StepStatus, Terminal,
};
use core_pack_api::outside::named::{
    Finished, Frame as NamedFrame, Piece, Quote, Reader, Reported,
};
use core_pack_api::outside::socket::SocketTerms;
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall, Pin,
    PortAnswer, PortCall, PortOperation, Reach, Undo,
};
use core_rows::store::{KindDecl, Shape};
use core_setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_vault::log::log_place;
use proofs_host::openings::plain;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const PACK: Name = Name::new("t3lab");
const LIMITS: Name = Name::new("budget.limits");
const READ_LIMITS: Name = Name::new("budget.limits.read");
pub const OUTER_DUPLEX: Name = Name::new("t3lab.outer_duplex");
pub const OUTER_HTTP: Name = Name::new("t3lab.outer_http");
pub const DUPLEX: Name = Name::new("t3lab.duplex");
pub const HTTP: Name = Name::new("t3lab.serve");
const WIRE_PORT: Name = Name::new("t3lab.wire");
const WIRE_SEND: Name = Name::new("t3lab.wire.send");
pub const SERVERS: Name = Name::new("t3lab.servers");
pub const CODEC: Name = Name::new("t3lab.codec");
const FORM: Name = Name::new("t3lab.form");
const SUFFIX: &str = "/chat";
pub const URL: &str = "https://t3lab.example:9443/v1";
pub const HOST: &str = "t3lab.example:9443";
pub const PLACED_ONLY: &str = "placed-only-live-token-5544332211";

#[derive(Serialize, Deserialize)]
pub enum OnOpen {
    Echo(String),
    Messages(u8),
}

#[derive(Default)]
pub struct Lane {
    pub events: VecDeque<DuplexEvent>,
    pub sent: Vec<Message>,
    pub aborted: bool,
    pub finished: bool,
    fail_at: Option<(usize, Name)>,
}

#[derive(Clone)]
pub struct Connection {
    pub generation: u64,
    pub permit: SendPermit,
    pub lane: Arc<Mutex<Lane>>,
}

impl DuplexConnection for Connection {
    fn poll(&mut self) -> Vec<DuplexEvent> {
        self.lane.lock().unwrap().events.drain(..).collect()
    }

    fn send(&mut self, message: Message) -> Result<(), Refusal> {
        let mut lane = self.lane.lock().unwrap();
        if let Some((nth, word)) = &lane.fail_at {
            if lane.sent.len() + 1 == *nth {
                return Err(Refusal::new(word.clone(), "synchronous send failure"));
            }
        }
        lane.sent.push(message);
        Ok(())
    }

    fn finish(&mut self) {
        self.lane.lock().unwrap().finished = true;
    }

    fn abort(&mut self) {
        self.lane.lock().unwrap().aborted = true;
    }
}

pub fn response(body: &[u8]) -> Vec<Event> {
    vec![
        Event::Head {
            status: 200,
            headers: Vec::new(),
        },
        Event::Chunk(body.to_vec()),
        Event::End(End::Answered),
    ]
}

#[derive(Clone, Default)]
pub struct Stream {
    permit: Option<SendPermit>,
    batches: Arc<Mutex<VecDeque<Vec<Event>>>>,
}

impl Stream {
    pub fn push(&self, events: Vec<Event>) {
        self.batches.lock().unwrap().push_back(events);
    }

    pub fn permit(&self) -> &SendPermit {
        self.permit.as_ref().expect("named send requires a permit")
    }
}

impl Job for Stream {
    fn drain(&mut self) -> Vec<Event> {
        self.batches.lock().unwrap().pop_front().unwrap_or_default()
    }
}

#[derive(Default)]
pub struct Wire {
    line: OnceLock<LineId>,
    amount: u64,
    pub connects: Mutex<Vec<Connection>>,
    pub closed_generations: Mutex<Vec<u64>>,
    pub fail_at: Mutex<Option<(usize, Name)>>,
    pub next: Mutex<Stream>,
    pub jobs: Mutex<Vec<Stream>>,
    pub recovered: Mutex<Option<Finished>>,
}

impl OutsidePort for Wire {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        panic!("stream operation routed to legacy send")
    }

    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }

    fn start_named(&self, _: &Endpoint, _: Id, _: &[u8]) -> Result<Box<dyn Job>, Refusal> {
        let mut stream = std::mem::take(&mut *self.next.lock().unwrap());
        stream.permit = SendPermit::current();
        self.jobs.lock().unwrap().push(stream.clone());
        Ok(Box::new(stream))
    }

    fn look_up_named(&self, _: Id, _: Id) -> Option<Finished> {
        self.recovered.lock().unwrap().clone()
    }

    fn connect(
        &self,
        _: &Endpoint,
        generation: u64,
        _: Id,
        _: usize,
        _: &[u8],
    ) -> Result<Box<dyn DuplexConnection>, Refusal> {
        let mut lane = Lane {
            fail_at: self.fail_at.lock().unwrap().take(),
            ..Lane::default()
        };
        if lane.fail_at.is_some() {
            lane.events.push_back(DuplexEvent::Open { reused: true });
        }
        let conn = Connection {
            generation,
            permit: SendPermit::current().expect("duplex launch requires a permit"),
            lane: Arc::new(Mutex::new(lane)),
        };
        self.connects.lock().unwrap().push(conn.clone());
        Ok(Box::new(conn))
    }

    fn close_duplex(&self, generation: u64) {
        self.closed_generations.lock().unwrap().push(generation);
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
        let line = *self.line.get().unwrap();
        let row = core_line::read_line(&read.snapshot, &line).unwrap();
        let effect = IntentKey { call, number: 0 }.sent_under();
        Ok(meter::Quote {
            provider: named.name,
            quantum_ms: 1,
            ..meter::Quote::for_call(row, call, person, effect, self.amount)
        })
    }
}

struct AllowIssuer;

impl Issuer for AllowIssuer {
    fn reads(&self) -> Name {
        READ_LIMITS
    }

    fn issue(&self, _: &Verified, facts: &Facts, context: &IssuerFacts) -> Result<Issued, Refusal> {
        Ok(Issued {
            scope: context.place,
            amount: context.amount,
            unit: Unit::new(context.line.class, context.line.unit.clone()),
            evidence: encode(&(facts.sent_under, context.amount)),
        })
    }
}

struct EchoReader {
    body: Vec<u8>,
    reconstruct: bool,
}

impl Reader for EchoReader {
    fn head(&mut self, status: u16, _: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        assert_eq!(status, 200);
        Ok(Vec::new())
    }

    fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal> {
        self.body.extend_from_slice(chunk);
        Ok(Vec::new())
    }

    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        let answer = if self.reconstruct {
            format!("reconstructed:{PLACED_ONLY}").into_bytes()
        } else {
            self.body
        };
        Ok((
            Vec::new(),
            Finished {
                answer,
                reported: Reported::default(),
            },
        ))
    }
}

fn budget() -> Declaration {
    let mut d = Declaration::new(Name::new("budget"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(LIMITS, LIMITS, Shape::Table)];
    d.verbs = vec![VerbDecl::read(READ_LIMITS, FORM, FORM)];
    d.grant_asked.powers.insert(READ_LIMITS);
    d
}

fn pack() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("t3lab.work");
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    let empty = Value::Map(BTreeMap::new());
    d.keys = vec![
        KeyDecl::new(SERVERS, empty.clone(), empty, CompareRule::NotComparable)
            .at(&[PlaceKind::Vault])
            .risky(),
    ];
    let op = PortOperation::new(WIRE_SEND, Reach::EffectOutside, FORM, FORM).awaited();
    d.ports_offered = vec![PortDecl::new(WIRE_PORT, FORM, FORM).with(op)];
    d.requests.shapes = vec![RequestShape::at_the_host_a_setting_names(
        &SERVERS,
        "POST",
        SUFFIX,
        RequestClass::Send,
    )];
    let write = |name| {
        VerbDecl::write(
            name,
            FORM,
            FORM,
            REVERSIBLE_WORK,
            Undo::OneWay,
            std::slice::from_ref(&effect),
        )
    };
    d.verbs = vec![
        write(OUTER_HTTP),
        write(OUTER_DUPLEX),
        write(HTTP).calling(WIRE_PORT, WIRE_SEND),
        write(DUPLEX).calling(WIRE_PORT, WIRE_SEND),
    ];
    d.grant_asked
        .powers
        .extend(d.verbs.iter().map(|v| v.name.clone()));
    d
}

fn frame(cx: &ActContext, name: String) -> Result<NamedFrame, Refusal> {
    let entry = cx
        .settings
        .get(&SERVERS)
        .and_then(Value::as_map)
        .and_then(|m| m.get(&name))
        .expect("server entry");
    let ep = Endpoint::parse(entry)?;
    let login = ep.login.zip(ep.account).map(|(login, account)| LoginUse {
        login,
        account,
        destination: Destination {
            host: ep.host.clone(),
            subdomains: false,
        },
    });
    Ok(NamedFrame {
        key: SERVERS,
        name,
        digest: ep.digest,
        transport: ep.transport,
        request: RequestFrame {
            host: ep.host.clone(),
            method: "POST".into(),
            path: ep.path(SUFFIX)?,
            headers: vec![("content-type".into(), "application/json".into())],
            body: br#"{"prompt":"hi"}"#.to_vec(),
            login,
            ..RequestFrame::default()
        },
        quote: Quote {
            model: "t3-model".into(),
            context_tokens: 1,
            max_output_tokens: 1,
        },
    })
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

struct Body(Pin);

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let done = |output| {
            Ok(Answer {
                output,
                ..Answer::default()
            })
        };
        let waiting = |held| {
            Ok(Answer {
                waits_on: Some(held),
                ..Answer::default()
            })
        };
        if *name == OUTER_HTTP || *name == OUTER_DUPLEX {
            let inner = if *name == OUTER_HTTP { HTTP } else { DUPLEX };
            return match core.call_verb(&inner, input) {
                InnerCall::Held(held) => waiting(held),
                InnerCall::Done(output) => done(output),
                InnerCall::Refused(r) => Err(r),
                other => panic!("expected inner stream call, got {other:?}"),
            };
        }
        let act: ActInput = postcard::from_bytes(input).unwrap();
        let (bytes, until) = if *name == HTTP {
            if let Some(outcome) = core.named_outcome() {
                return done(encode(&outcome));
            }
            let (entry, until): (String, Option<u64>) = postcard::from_bytes(&act.args).unwrap();
            (frame(cx, entry)?.encode(), until)
        } else {
            assert_eq!(*name, DUPLEX);
            if let Some(outcome) = core.duplex_outcome() {
                return done(encode(&outcome));
            }
            let (open, fallback, until): (OnOpen, Fallback, Option<u64>) =
                postcard::from_bytes(&act.args).unwrap();
            let session = Session {
                codec: CODEC,
                predecessor: None,
                fallback,
                max_steps: 8,
                max_message_bytes: 4096,
                state: encode(&open),
            };
            (
                DuplexFrame::new(frame(cx, "primary".into())?, session)?.encode()?,
                until,
            )
        };
        let mut call = PortCall::new(WIRE_PORT, WIRE_SEND);
        call.until = until.map(Moment);
        match core.call_port(&call, &bytes, None) {
            PortAnswer::Held(held) => waiting(held),
            PortAnswer::Refused(r) => Err(r),
            other => panic!("expected held stream, got {other:?}"),
        }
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

    fn named_reader(&self, frame: &NamedFrame) -> Option<Box<dyn Reader>> {
        Some(Box::new(EchoReader {
            body: Vec::new(),
            reconstruct: frame.quote.model == "leak-placed-only",
        }))
    }

    fn session_step(&self, input: StepInput<'_>) -> Result<StepOutput, Refusal> {
        let mut out = StepOutput {
            send: Vec::new(),
            progress: Vec::new(),
            state: input.state.to_vec(),
            status: StepStatus::Continue,
        };
        match input.event {
            CleanEvent::Opened { .. } => match postcard::from_bytes(input.state).unwrap() {
                OnOpen::Echo(tag) => out.send.push(Message::Text(format!("open:{tag}"))),
                OnOpen::Messages(n) => {
                    out.send = (0..n).map(|i| Message::Text(format!("msg-{i}"))).collect();
                    out.progress.push(Piece {
                        event: b"opened".to_vec(),
                        content: "opened".into(),
                    });
                }
            },
            CleanEvent::Message(Message::Text(reply)) => {
                out.status = StepStatus::Terminal(Terminal {
                    finished: Finished {
                        answer: reply.into_bytes(),
                        reported: Reported::default(),
                    },
                    cursor: None,
                });
            }
            other => panic!("unexpected duplex event {other:?}"),
        }
        Ok(out)
    }
}

pub struct Bench {
    pub gate: Gate,
    pub port: Arc<Wire>,
    pub clock: u64,
    seq: u64,
}

impl Bench {
    pub fn new(amount: u64) -> Self {
        let port = Arc::new(Wire {
            amount,
            ..Wire::default()
        });
        let budget = budget();
        let pack = pack();
        let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = vec![
            Arc::new(Body(pack.pin())),
            Arc::new(verbs(budget.pin(), |_| Ok(Answer::default()))),
        ];
        let mut args = open_args(vec![pack, budget], bodies);
        args.start = crate::open::Start::NoRootYet;
        args.ports.outside.insert(WIRE_PORT, port.clone());
        args.ports.named_issuer = Some(Arc::new(AllowIssuer));
        let decls = args.compiled.clone();
        let mut bench = Self {
            gate: Gate::open(args).unwrap(),
            port,
            clock: 1_010,
            seq: 0,
        };
        for decl in decls {
            bench.apply(core_pack::verbs::INSTALL, decl.encode());
            bench.tick();
        }
        let spec = LineSpec {
            payer: bench.gate.first_person().unwrap().0,
            unit: Unit::new(UnitClass::Credit, Name::new("t3lab.credits")),
            place: log_place(),
            issuer: Some(MachineId(bench.gate.machine())),
        };
        let out = bench.apply(Name::new("line.open"), encode(&spec));
        bench
            .port
            .line
            .set(postcard::from_bytes(&out).unwrap())
            .unwrap();
        bench
    }

    pub fn socket(stream_lanes: bool, rotate_ms: u32) -> Self {
        let mut b = Self::new(5);
        let terms = SocketTerms {
            rotate_ms,
            lifetime_ms: 2 * rotate_ms,
            max_active: 2,
            stream_lanes,
        };
        let entry = Value::Map(BTreeMap::from([
            ("url".into(), Value::Text(URL.into())),
            ("transport".into(), Value::Text("sse".into())),
            ("socket".into(), terms.value()),
        ]));
        b.set_vault(
            SERVERS,
            Value::Map(BTreeMap::from([("primary".into(), entry)])),
        );
        b
    }

    pub fn set_vault(&mut self, key: Name, value: Value) {
        self.apply(
            Name::new("setting.set"),
            encode(&SlotValue {
                key,
                place: SettingPlace::Vault,
                value,
            }),
        );
    }

    fn request(&mut self, verb: Name, input: ActInput) -> CallReq {
        self.seq += 1;
        CallReq {
            call: CallId::of(&[verb.as_str().as_bytes(), &self.seq.to_be_bytes()]),
            verb,
            input: input.encode(),
            presented: core_people::Presented::OneMachine,
            for_whom: None,
            place: log_place(),
        }
    }

    pub fn req(&mut self, verb: Name, args: &impl Serialize) -> CallReq {
        self.request(verb, plain(args))
    }

    fn apply(&mut self, verb: Name, args: Vec<u8>) -> Vec<u8> {
        let req = self.request(
            verb,
            ActInput {
                args,
                ..ActInput::default()
            },
        );
        self.clock += 10;
        crate::call::tests::done(self.gate.call(req, at(self.clock))).0
    }

    pub fn held(&mut self, verb: Name, args: &impl Serialize) -> CallReq {
        let req = self.req(verb, args);
        self.clock += 10;
        match self.gate.call(req.clone(), at(self.clock)) {
            CallAnswer::Held { receipt, .. } => assert_eq!(receipt.call, req.call),
            other => panic!("expected held stream, got {other:?}"),
        }
        req
    }

    pub fn tick_at(&mut self, ms: u64) {
        self.clock = ms;
        self.gate.tick(at(ms), TickBudget::default());
    }

    pub fn tick(&mut self) {
        self.tick_at(self.clock + 10);
    }

    pub fn drive<T: DeserializeOwned>(
        &mut self,
        (id, mut call): (CallId, impl FnMut(&mut Gate, Times) -> CallAnswer),
    ) -> T {
        for _ in 0..16 {
            self.tick();
            if crate::live::awaited_key(&self.gate.store.snapshot(), id).is_some() {
                continue;
            }
            // A nested call can finish one tick before its caller resumes.
            let answer = call(&mut self.gate, at(self.clock));
            if matches!(answer, CallAnswer::Held { .. }) {
                continue;
            }
            let (output, _) = crate::call::tests::done(answer);
            return postcard::from_bytes(&output).unwrap();
        }
        panic!("stream did not complete");
    }

    pub fn finish<T: DeserializeOwned>(&mut self, req: &CallReq) -> T {
        self.drive((req.call, |gate: &mut Gate, t| gate.call(req.clone(), t)))
    }
}
