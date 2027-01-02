//! One awaited send through the Gate, Beside and HttpPort to a loopback TLS peer.

use crate::tls::TestCa;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::secret as secret_verb;
use core_gate::effect::duplex::{DuplexConnection, DuplexEnd, DuplexEvent};
use core_gate::effect::rows::read_intent;
use core_gate::effect::{IntentKey, LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::effect::{SendBinding, SendPermit};
use core_gate::host::named::{
    End as NamedEnd, Event as NamedEvent, Facts, Issued, Issuer, IssuerFacts, Job, Verified,
};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tick::TickBudget;
use core_gate::{AuthorityInvalidation, AuthoritySnapshot, HomeLinkState};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, ReadState, Times, live, meter};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::InnerCall;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{Destination, RequestClass, RequestShape};
use core_pack_api::decls::setting::{SettingPlace, SlotValue};
use core_pack_api::outside::duplex::{
    self, CleanEvent, Fallback, Frame as DuplexFrame, MAX_MESSAGE_BYTES, MAX_STEPS, Message,
    Outcome as DuplexOutcome, Session, StepInput, StepOutput, StepStatus, Terminal,
};
use core_pack_api::outside::named::{
    Endpoint, Finished, Frame as NamedFrame, Piece, Quote, Reader, Reported, Transport, Usage,
};
use core_pack_api::outside::socket::SocketTerms;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, LoginUse, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach,
    RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_secret::SecretId;
use core_secret::broker::{Binding, Placement};
use core_setting::{CompareRule, KeyDecl, PlaceKind, Value};
use host_node::outside::{Beside, HttpPort, Network, Resolver};
use pack_budget_presets::{self as budget, policy};
use proofs_host::{decode, done, frame, program::wait_within, refused};
use proptest::prelude::*;
use rustls::{ServerConnection, StreamOwned};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tungstenite::Message as WsMsg;
use tungstenite::handshake::server::{Request as WsReq, Response as WsResp};

const STANDIN: Name = Name::new("standin");
const EXCHANGE: Name = Name::new("standin.exchange");
const FLOW: Name = Name::new("standin.flow");
const UNSUPPORTED_PACK: Name = Name::new("plainpack");
const UNSUPPORTED_VERB: Name = Name::new("plainpack.exchange");
const WIRE_PORT: Name = Name::new("standin.wire");
const WIRE_SEND: Name = Name::new("standin.wire.send");
const SERVERS: Name = Name::new("standin.servers");
const UNSUPPORTED_SERVERS: Name = Name::new("plainpack.servers");
const UNSUPPORTED_PORT: Name = Name::new("plainpack.wire");
const UNSUPPORTED_SEND: Name = Name::new("plainpack.wire.send");
const CODEC: Name = Name::new("standin.pingpong");
const FORM: Name = Name::new("standin.form");
const UNIT: Name = Name::new("standin.credits");
const SERVER_NAME: &str = "standin.example";
const ENTRY_NAME: &str = "primary";
const BASE_PATH: &str = "/api";
const SUFFIX_PATH: &str = "/exchange";
const LOGIN_SECRET: &str = "tok-standin-secret-0001";
const QUOTE_AMOUNT: u64 = 7;

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.awaited_duplex"), &[tag.as_bytes()])
}

fn place() -> Place {
    core_vault::log::log_place()
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain test data encodes")
}

const WAIT: Duration = Duration::from_secs(5);
const TERMS: SocketTerms = SocketTerms {
    rotate_ms: 30_000,
    lifetime_ms: 60_000,
    max_active: 2,
    stream_lanes: false,
};

/// A service driven by the test thread. Each socket is accepted explicitly, so the
/// test controls exactly when each reply, hangup or idle ping reaches the client.
struct Server {
    listener: TcpListener,
    ca: TestCa,
}

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self {
            listener,
            ca: TestCa::new(SERVER_NAME),
        }
    }

    fn host(&self) -> String {
        format!(
            "{SERVER_NAME}:{}",
            self.listener.local_addr().unwrap().port()
        )
    }

    fn network(&self) -> Network {
        Network {
            deadline: Duration::from_secs(15),
            largest_answer: 128 * 1024,
            more_trusted_roots: vec![self.ca.root_der.clone()],
            resolver: Resolver::Fixed(
                [(SERVER_NAME.into(), vec![Ipv4Addr::LOCALHOST.into()])].into(),
            ),
            ..Network::reaching_nothing()
        }
    }

    fn entry(&self, login: Option<(SecretId, Id)>, terms: Option<SocketTerms>) -> Value {
        let mut entry = BTreeMap::from([
            (
                "url".into(),
                Value::Text(format!("https://{}{BASE_PATH}", self.host())),
            ),
            ("transport".into(), Value::Text("sse".into())),
        ]);
        if let Some((secret, account)) = login {
            entry.insert("login".into(), Value::Text(secret.0.to_hex()));
            entry.insert("account".into(), Value::Text(account.to_hex()));
        }
        if let Some(terms) = terms {
            entry.insert("socket".into(), terms.value());
        }
        Value::Map(entry)
    }

    fn no_more_connections(&self) {
        assert_eq!(
            self.listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }

    fn accept(&self, mut drive: impl FnMut(), login: bool) -> Result<Peer, tungstenite::Error> {
        let tcp = wait_within(WAIT, "loopback connection", || {
            drive();
            match self.listener.accept() {
                Ok((tcp, _)) => Some(tcp),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => None,
                Err(e) => panic!("accept: {e}"),
            }
        });
        tcp.set_nonblocking(false).unwrap();
        tcp.set_read_timeout(Some(WAIT)).unwrap();
        tcp.set_write_timeout(Some(WAIT)).unwrap();
        let tls = ServerConnection::new(self.ca.server_config.clone()).unwrap();
        let stream = StreamOwned::new(tls, tcp);
        let ws = tungstenite::accept_hdr(stream, |req: &WsReq, resp: WsResp| {
            assert_eq!(req.uri().path(), format!("{BASE_PATH}{SUFFIX_PATH}"));
            let auth = req
                .headers()
                .get("authorization")
                .map(|h| h.to_str().unwrap());
            assert_eq!(auth, login.then_some("Bearer tok-standin-secret-0001"));
            Ok(resp)
        });
        match ws {
            Ok(ws) => {
                ws.get_ref()
                    .get_ref()
                    .set_read_timeout(Some(Duration::from_millis(5)))
                    .unwrap();
                Ok(Peer(ws))
            }
            Err(tungstenite::HandshakeError::Failure(e)) => Err(e),
            Err(tungstenite::HandshakeError::Interrupted(_)) => {
                panic!("blocking TLS handshake interrupted")
            }
        }
    }
}

struct Peer(tungstenite::WebSocket<StreamOwned<ServerConnection, TcpStream>>);

impl Peer {
    fn read(&mut self, mut drive: impl FnMut()) -> tungstenite::Result<WsMsg> {
        wait_within(WAIT, "WebSocket message", || {
            drive();
            match self.0.read() {
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    None
                }
                result => Some(result),
            }
        })
    }

    #[track_caller]
    fn expect(&mut self, h: &mut Harness, text: &str) {
        assert_eq!(self.read(|| h.tick()).unwrap(), WsMsg::Text(text.into()));
    }

    fn send(&mut self, text: &str) {
        self.0.send(WsMsg::Text(text.into())).unwrap();
    }

    fn closed(&mut self) {
        let end = self.read(|| {});
        assert!(matches!(end, Ok(WsMsg::Close(_)) | Err(_)), "{end:?}");
    }

    fn ping(&mut self) {
        let data = b"idle".to_vec();
        self.0.send(WsMsg::Ping(data.clone().into())).unwrap();
        assert_eq!(self.read(|| {}).unwrap(), WsMsg::Pong(data.into()));
    }

    fn roundtrip(&mut self, h: &mut Harness, opening: &str, token: &str) -> String {
        self.expect(h, opening);
        self.send(&format!("CHALLENGE:{token}"));
        self.expect(h, &format!("REPLY:{token}"));
        let reply = format!("ok:{opening}:REPLY:{token}");
        self.send(&format!("FINAL:{reply}"));
        reply
    }
}

struct StandInHttpReader {
    probe: Arc<Probe>,
    buf: Vec<u8>,
}

impl Reader for StandInHttpReader {
    fn head(&mut self, status: u16, _headers: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
        if status != 200 {
            return Err(Refusal::new(
                duplex::words::UNAVAILABLE,
                "non-200 http fallback",
            ));
        }
        Ok(vec![Piece {
            event: b"http:head".to_vec(),
            content: "http:head".into(),
        }])
    }

    fn body(&mut self, chunk: &[u8]) -> Result<Vec<Piece>, Refusal> {
        self.buf.extend_from_slice(chunk);
        Ok(vec![Piece {
            event: chunk.to_vec(),
            content: String::from_utf8_lossy(chunk).into_owned(),
        }])
    }

    fn end(self: Box<Self>) -> Result<(Vec<Piece>, Finished), Refusal> {
        self.probe.http_reads.fetch_add(1, Ordering::SeqCst);
        Ok((
            Vec::new(),
            Finished {
                answer: self.buf,
                reported: Reported {
                    usage: Some(Usage {
                        input_tokens: 2,
                        output_tokens: 3,
                        ..Usage::default()
                    }),
                    price: None,
                },
            },
        ))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ExchangeArgs {
    prompt: String,
    fallback: Fallback,
    predecessor: Option<Id>,
    cursor_to_leave: Option<Vec<u8>>,
    raw_override: Option<Vec<u8>>,
    until: Option<Moment>,
}

fn exchange(prompt: &str) -> ExchangeArgs {
    ExchangeArgs {
        prompt: prompt.into(),
        fallback: Fallback::None,
        predecessor: None,
        cursor_to_leave: None,
        raw_override: None,
        until: None,
    }
}

fn with_fallback(prompt: &str) -> ExchangeArgs {
    ExchangeArgs {
        fallback: Fallback::Http,
        ..exchange(prompt)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ExchangeResult {
    act: Id,
    outcome: DuplexOutcome,
}

impl ExchangeResult {
    #[track_caller]
    fn terminal(&self, expected: &str) -> &Finished {
        let DuplexOutcome::Terminal(done) = &self.outcome else {
            panic!("unexpected outcome: {:?}", self.outcome);
        };
        assert_eq!(done.answer, expected.as_bytes());
        done
    }
}

#[derive(Default)]
struct Probe {
    steps_seen: Mutex<Vec<String>>,
    http_reads: AtomicUsize,
    http_starts: AtomicUsize,
    permits: Mutex<Vec<SendBinding>>,
    line: OnceLock<LineId>,
}

// The two packs make identical requests. Only one supplies a session codec.
fn call_exchange(
    name: &Name,
    cx: &ActContext,
    input: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    if let Some(outcome) = core.duplex_outcome() {
        assert_eq!(core.duplex_outcome(), None);
        assert_eq!(core.named_outcome(), None);
        return Ok(Answer {
            output: encode(&ExchangeResult {
                act: cx.act,
                outcome,
            }),
            ..Answer::default()
        });
    }
    let args: ExchangeArgs = decode(&decode::<ActInput>(input).args);
    let (servers, port, send) = if *name == EXCHANGE {
        (SERVERS, WIRE_PORT, WIRE_SEND)
    } else {
        assert_eq!(*name, UNSUPPORTED_VERB);
        (UNSUPPORTED_SERVERS, UNSUPPORTED_PORT, UNSUPPORTED_SEND)
    };
    let bytes = match args.raw_override {
        Some(raw) => raw,
        None => build_duplex_request(cx, &servers, &args)?,
    };
    let mut call = PortCall::new(port, send);
    call.until = args.until;
    match core.call_port(&call, &bytes, None) {
        PortAnswer::Held(held) => Ok(Answer {
            waits_on: Some(held),
            ..Answer::default()
        }),
        PortAnswer::Refused(r) => Err(r),
        other => panic!("unexpected port answer: {other:?}"),
    }
}

struct StandInBody(Arc<Probe>);

impl CompiledBody for StandInBody {
    fn pin(&self) -> Pin {
        pack_decl(STANDIN).pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == EXCHANGE {
            return call_exchange(name, cx, input, core);
        }
        assert_eq!(*name, FLOW);
        let turns: Vec<ExchangeArgs> = decode(&decode::<ActInput>(input).args);
        let mut results = Vec::<ExchangeResult>::new();
        for mut args in turns {
            args.predecessor = results.last().map(|previous| previous.act);
            match core.call_verb(&EXCHANGE, &frame(encode(&args))) {
                InnerCall::Done(out) => results.push(decode(&out)),
                InnerCall::Held(held) => {
                    return Ok(Answer {
                        waits_on: Some(held),
                        ..Answer::default()
                    });
                }
                InnerCall::Refused(r) => return Err(r),
                InnerCall::DoneNotAtHand(why) => {
                    return Err(Refusal::new(duplex::words::UNKNOWN, format!("{why:?}")));
                }
            }
        }
        Ok(Answer {
            output: encode(&results),
            ..Answer::default()
        })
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

    fn named_reader(&self, _: &NamedFrame) -> Option<Box<dyn Reader>> {
        Some(Box::new(StandInHttpReader {
            probe: self.0.clone(),
            buf: Vec::new(),
        }))
    }

    fn session_step(&self, input: StepInput<'_>) -> Result<StepOutput, Refusal> {
        if input.frame.session.codec != CODEC {
            return Err(Refusal::new(
                duplex::words::UNSUPPORTED,
                "unsupported codec",
            ));
        }
        let meta: (String, Option<Vec<u8>>) =
            postcard::from_bytes(&input.frame.session.state).expect("codec seed");
        match input.event {
            CleanEvent::Opened { reused, cursor } => {
                let cursor_txt = cursor
                    .as_deref()
                    .map(|c| String::from_utf8_lossy(c).into_owned())
                    .unwrap_or_else(|| "none".to_string());
                let msg = format!("OPEN|reused={reused}|cursor={cursor_txt}|prompt={}", meta.0);
                self.0.steps_seen.lock().unwrap().push(msg.clone());
                Ok(StepOutput {
                    send: vec![Message::Text(msg)],
                    progress: vec![Piece {
                        event: format!("opened:reused={reused}:cursor={cursor_txt}").into_bytes(),
                        content: format!("opened:{cursor_txt}"),
                    }],
                    state: input.state.to_vec(),
                    status: StepStatus::Continue,
                })
            }
            CleanEvent::Message(Message::Text(text)) => {
                self.0.steps_seen.lock().unwrap().push(text.clone());
                if let Some(tok) = text.strip_prefix("CHALLENGE:") {
                    Ok(StepOutput {
                        send: vec![Message::Text(format!("REPLY:{tok}"))],
                        progress: vec![Piece {
                            event: format!("progress:{text}").into_bytes(),
                            content: text.clone(),
                        }],
                        state: input.state.to_vec(),
                        status: StepStatus::Continue,
                    })
                } else if let Some((payload, metered)) = text
                    .strip_prefix("FINAL:")
                    .map(|p| (p, true))
                    .or_else(|| text.strip_prefix("FINAL-EMPTY:").map(|p| (p, false)))
                {
                    Ok(StepOutput {
                        send: Vec::new(),
                        progress: vec![Piece {
                            event: format!("final:{payload}").into_bytes(),
                            content: payload.to_string(),
                        }],
                        state: Vec::new(),
                        status: StepStatus::Terminal(Terminal {
                            finished: Finished {
                                answer: payload.as_bytes().to_vec(),
                                reported: Reported {
                                    usage: metered.then_some(Usage {
                                        input_tokens: 5,
                                        output_tokens: 7,
                                        ..Usage::default()
                                    }),
                                    price: None,
                                },
                            },
                            cursor: meta.1,
                        }),
                    })
                } else if text.ends_with("-done") {
                    // Reached ONLY if a contiguous cross-message suffix was not blocked before
                    // `session_step`: return a clean Terminal so `DuplexPreview` cannot mask a
                    // missing cross-message boundary check in `clean_inbound_message`.
                    Ok(StepOutput {
                        send: Vec::new(),
                        progress: Vec::new(),
                        state: Vec::new(),
                        status: StepStatus::Terminal(Terminal {
                            finished: Finished {
                                answer: b"unblocked-tail".to_vec(),
                                reported: Reported::default(),
                            },
                            cursor: None,
                        }),
                    })
                } else {
                    Err(Refusal::new(duplex::words::STEP, "unexpected message"))
                }
            }
            CleanEvent::Message(Message::Binary(_)) => {
                Err(Refusal::new(duplex::words::STEP, "unexpected binary"))
            }
            CleanEvent::Closed => Err(Refusal::new(
                duplex::words::CUT_AFTER_SEND,
                "closed before terminal",
            )),
        }
    }
}

struct UnmodifiedBody;

impl CompiledBody for UnmodifiedBody {
    fn pin(&self) -> Pin {
        pack_decl(UNSUPPORTED_PACK).pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(*name, UNSUPPORTED_VERB);
        call_exchange(name, cx, input, core)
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
}

fn build_duplex_request(
    cx: &ActContext,
    servers_key: &Name,
    args: &ExchangeArgs,
) -> Result<Vec<u8>, Refusal> {
    let entry_val = cx
        .settings
        .get(servers_key)
        .and_then(Value::as_map)
        .and_then(|m| m.get(ENTRY_NAME))
        .ok_or_else(|| Refusal::new(duplex::words::UNAVAILABLE, "no server entry"))?;
    let ep = Endpoint::parse(entry_val)?;
    let login = ep.login.zip(ep.account).map(|(login, account)| LoginUse {
        login,
        account,
        destination: Destination {
            host: ep.host.clone(),
            subdomains: false,
        },
    });
    let named = NamedFrame {
        key: servers_key.clone(),
        name: ENTRY_NAME.into(),
        digest: ep.digest,
        transport: ep.transport,
        request: RequestFrame {
            host: ep.host.clone(),
            method: "POST".into(),
            path: ep.path(SUFFIX_PATH)?,
            body: args.prompt.as_bytes().to_vec(),
            login,
            ..RequestFrame::default()
        },
        quote: Quote {
            model: "standin-v1".into(),
            context_tokens: 4,
            max_output_tokens: 3,
        },
    };
    let session = Session {
        codec: CODEC,
        predecessor: args.predecessor,
        fallback: args.fallback,
        max_steps: 16,
        max_message_bytes: 64 * 1024,
        state: encode(&(args.prompt.clone(), args.cursor_to_leave.clone())),
    };
    DuplexFrame::new(named, session)?.encode()
}

fn pack_decl(pack: Name) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::parse(&format!("{pack}.work")).unwrap();
    d.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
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

    let (key, port, send, verb) = if pack == STANDIN {
        (SERVERS, WIRE_PORT, WIRE_SEND, EXCHANGE)
    } else {
        assert_eq!(pack, UNSUPPORTED_PACK);
        (
            UNSUPPORTED_SERVERS,
            UNSUPPORTED_PORT,
            UNSUPPORTED_SEND,
            UNSUPPORTED_VERB,
        )
    };
    let empty = Value::Map(BTreeMap::new());
    d.keys = vec![
        KeyDecl::new(
            key.clone(),
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ];
    d.ports_offered = vec![
        PortDecl::new(port.clone(), FORM, FORM)
            .with(PortOperation::new(send.clone(), Reach::EffectOutside, FORM, FORM).awaited()),
    ];
    d.requests.shapes = vec![RequestShape::at_the_host_a_setting_names(
        &key,
        "POST",
        SUFFIX_PATH,
        RequestClass::Send,
    )];
    d.verbs.push(write(verb).calling(port, send));
    if pack == STANDIN {
        d.verbs.push(write(FLOW));
    }
    d.grant_asked
        .powers
        .extend(d.verbs.iter().map(|v| v.name.clone()));
    d
}

struct StandInIssuer;

impl Issuer for StandInIssuer {
    fn reads(&self) -> Name {
        budget::verbs::LIMITS_READ
    }

    fn issue(
        &self,
        read: &Verified,
        facts: &Facts,
        context: &IssuerFacts,
    ) -> Result<Issued, Refusal> {
        let snapshot: policy::Snapshot = postcard::from_bytes(&read.bytes)
            .map_err(|_| Refusal::new(Name::new("gate.meter_unavailable"), "unreadable limits"))?;
        let active: u64 = context
            .active_uses
            .iter()
            .map(|u| u.held.saturating_add(u.spent))
            .sum();
        for entry in &snapshot.history {
            for limit in &entry.change.limits {
                if active.saturating_add(context.amount) > limit.cap {
                    return Err(Refusal::new(
                        Name::new("gate.budget_cap_exceeded"),
                        "cap exceeded",
                    ));
                }
            }
        }
        Ok(Issued {
            scope: context.place,
            amount: context.amount,
            unit: Unit::new(context.line.class, context.line.unit.clone()),
            evidence: encode(&(facts.sent_under, context.amount)),
        })
    }
}

struct QuotedHttpPort {
    http: HttpPort,
    probe: Arc<Probe>,
}

impl OutsidePort for QuotedHttpPort {
    fn serialized_egress(&self) -> bool {
        self.http.serialized_egress()
    }

    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.http.send(act, request)
    }

    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        self.http.look_up(act, request)
    }

    fn start_named(
        &self,
        endpoint: &Endpoint,
        sent_under: Id,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        self.probe.http_starts.fetch_add(1, Ordering::SeqCst);
        self.http.start_named(endpoint, sent_under, wire_bytes)
    }

    fn connect(
        &self,
        endpoint: &Endpoint,
        generation: u64,
        sent_under: Id,
        max_message_bytes: usize,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn DuplexConnection>, Refusal> {
        let permit = SendPermit::current().expect("Gate-minted SendPermit");
        assert!(permit.valid());
        self.probe.permits.lock().unwrap().push(permit.binding());
        self.http.connect(
            endpoint,
            generation,
            sent_under,
            max_message_bytes,
            wire_bytes,
        )
    }

    fn close_duplex(&self, generation: u64) {
        self.http.close_duplex(generation);
    }

    fn has_live_work(&self) -> bool {
        self.http.has_live_work()
    }

    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        matches!(operation, Some(op) if *op == WIRE_SEND || *op == UNSUPPORTED_SEND)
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
        let account = named
            .request
            .login
            .map_or_else(|| "local".into(), |h| h.account.to_hex());
        Ok(self.probe.quote(read, call, person, named.name, account))
    }
}

/// An HTTP-only host understands named frames and inherits the default closed connect.
struct UnmodifiedHostPort(Arc<Probe>);

struct CannedHttpJob(Vec<NamedEvent>);

impl Job for CannedHttpJob {
    fn drain(&mut self) -> Vec<NamedEvent> {
        std::mem::take(&mut self.0)
    }
}

impl OutsidePort for UnmodifiedHostPort {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Failed {
            why: "legacy unused".into(),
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
        self.0.http_starts.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(CannedHttpJob(vec![
            NamedEvent::Head {
                status: 200,
                headers: Vec::new(),
            },
            NamedEvent::Chunk(b"http-fallback-ok".to_vec()),
            NamedEvent::End(NamedEnd::Answered),
        ])))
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
        let named = NamedFrame::read(bytes)?;
        Ok(self.0.quote(read, call, person, named.name, "local".into()))
    }
}

impl Probe {
    fn quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        provider: String,
        account: String,
    ) -> meter::Quote {
        let line = *self.line.get().unwrap();
        let key = IntentKey { call, number: 0 };
        let row = core_line::read_line(&read.snapshot, &line).expect("line exists");
        meter::Quote {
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
            provider,
            account,
            parents: Vec::new(),
            mode: meter::Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: Vec::new(),
        }
    }
}

#[derive(PartialEq)]
enum Host {
    Normal,
    HttpOnly,
    NoCodec,
    Untrusted,
}

type Port = Arc<dyn OutsidePort + Send + Sync>;

struct Harness {
    gate: Gate,
    port: Port,
    server: Server,
    dir: tempfile::TempDir,
    probe: Arc<Probe>,
    login: (SecretId, Id),
    clock: u64,
}

fn open(
    dir: &tempfile::TempDir,
    probe: &Arc<Probe>,
    server: &Server,
    mode: &Host,
    clock: u64,
) -> (Gate, Port) {
    let port: Port = if *mode == Host::HttpOnly {
        Arc::new(UnmodifiedHostPort(probe.clone()))
    } else {
        let mut network = server.network();
        if *mode == Host::Untrusted {
            network.more_trusted_roots = vec![TestCa::new(SERVER_NAME).root_der];
        }
        let client = QuotedHttpPort {
            http: HttpPort::new(network),
            probe: probe.clone(),
        };
        Arc::new(Beside::new(
            Arc::new(client),
            Arc::new(AtomicBool::new(true)),
        ))
    };
    let mut ports = Ports::default();
    ports.outside.insert(WIRE_PORT, port.clone());
    ports.outside.insert(UNSUPPORTED_PORT, port.clone());
    ports.named_issuer = Some(Arc::new(StandInIssuer));
    let gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(dir.path().join("data")),
        keystore: core_secret::Keystore::open(&dir.path().join("keys")).unwrap(),
        compiled: declarations(),
        bodies: vec![
            Arc::new(StandInBody(probe.clone())),
            Arc::new(UnmodifiedBody),
            Arc::new(budget::body()),
        ],
        ports,
        start: Start::NoRootYet,
        first_person: "Owner".into(),
        times: at(clock),
    })
    .unwrap();
    (gate, port)
}

fn declarations() -> Vec<Declaration> {
    vec![
        pack_decl(STANDIN),
        pack_decl(UNSUPPORTED_PACK),
        budget::declaration(),
    ]
}

impl Harness {
    fn new(mode: Host) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let probe = Arc::<Probe>::default();
        let server = Server::new();
        let mut clock = 1_000;
        let (mut gate, port) = open(&dir, &probe, &server, &mode, clock);
        for declaration in declarations() {
            apply(
                &mut gate,
                &mut clock,
                Name::new("pack.install"),
                declaration.encode(),
            );
            clock += 1;
            gate.tick(at(clock), TickBudget::default());
        }
        let line = LineSpec {
            payer: gate.first_person().unwrap().0,
            unit: Unit::new(UnitClass::Credit, UNIT),
            place: place(),
            issuer: Some(MachineId(gate.machine())),
        };
        probe
            .line
            .set(decode(&apply(
                &mut gate,
                &mut clock,
                Name::new("line.open"),
                encode(&line),
            )))
            .unwrap();
        let account = id("acct-primary");
        let (key, purpose) = if mode == Host::NoCodec {
            (UNSUPPORTED_SERVERS, UNSUPPORTED_VERB)
        } else {
            (SERVERS, EXCHANGE)
        };
        let args = secret_verb::PutArgs {
            bindings: vec![Binding {
                account,
                destination: Destination {
                    host: server.host(),
                    subdomains: false,
                },
                purpose,
            }],
            placement: Placement::BearerHeader,
            paid: false,
            value: LOGIN_SECRET.as_bytes().to_vec(),
        };
        let login: secret_verb::PutDone = decode(&apply(
            &mut gate,
            &mut clock,
            Name::new("secret.put"),
            encode(&args),
        ));
        let mut h = Self {
            gate,
            port,
            server,
            dir,
            probe,
            login: (login.secret, account),
            clock,
        };
        h.set_server(key, Some(TERMS));
        h
    }

    fn set_budget_cap(&mut self, cap: u64) {
        let owner = self.gate.first_person().unwrap().0;
        self.clock += 10;
        let line = policy::LineKey {
            provider: ENTRY_NAME.into(),
            payer: owner,
            class: policy::Class::Credit,
            unit: UNIT,
        };
        let change = policy::Change {
            source: format!("cap-{}", self.clock),
            place: place(),
            revision: 1,
            replaces: None,
            words: "cap".into(),
            spoken_at: Moment(self.clock),
            limits: vec![policy::Limit {
                kind: policy::Kind::Ceiling,
                from: Moment(1),
                until: Moment(10_000_000),
                ..crate::limit::authority(line, place(), cap, id("perm"))
            }],
        };
        apply(
            &mut self.gate,
            &mut self.clock,
            budget::verbs::LIMITS_CHANGE,
            encode(&change),
        );
    }

    fn set(&mut self, key: Name, place: SettingPlace, value: Value) {
        apply(
            &mut self.gate,
            &mut self.clock,
            Name::new("setting.set"),
            encode(&SlotValue { key, place, value }),
        );
    }

    fn set_server(&mut self, key: Name, terms: Option<SocketTerms>) {
        let entry = self.server.entry(Some(self.login), terms);
        self.set(
            key,
            SettingPlace::Vault,
            Value::Map(BTreeMap::from([(ENTRY_NAME.into(), entry)])),
        );
    }

    fn revoke(&mut self) {
        let args = secret_verb::SecretArgs {
            secret: self.login.0,
        };
        apply(
            &mut self.gate,
            &mut self.clock,
            secret_verb::TAKE_BACK,
            encode(&args),
        );
    }

    fn tick(&mut self) {
        self.clock += 10;
        self.gate.tick(at(self.clock), TickBudget::default());
    }

    fn peer(&mut self) -> Peer {
        let tick = || {
            self.clock += 10;
            self.gate.tick(at(self.clock), TickBudget::default());
        };
        self.server.accept(tick, true).unwrap()
    }

    fn begin(&mut self, verb: Name, args: &impl Serialize) -> CallReq {
        let req = request(&mut self.clock, verb, encode(args));
        let ans = self.gate.call(req.clone(), at(self.clock));
        assert!(matches!(ans, CallAnswer::Held { .. }), "{ans:?}");
        req
    }

    fn observe(&mut self, args: ExchangeArgs) -> (CallReq, live::Receiver) {
        let req = request(&mut self.clock, EXCHANGE, encode(&args));
        let t = at(self.clock);
        let (ans, rx) = live::call_observing(&mut self.gate, req.clone(), t, t);
        assert!(matches!(ans, CallAnswer::Held { .. }), "{ans:?}");
        (req, rx.expect("live preview receiver"))
    }

    fn finish<T: DeserializeOwned>(&mut self, req: &CallReq) -> T {
        wait_within(WAIT, "duplex call to finish", || {
            self.tick();
            if core_gate::call::read_waiting(&self.gate.store_snapshot(), &key(req).awaited())
                .is_some()
            {
                return None;
            }
            match self.gate.call(req.clone(), at(self.clock)) {
                CallAnswer::Held { .. } => None,
                answer => Some(decode(&done(answer, &req.verb).0)),
            }
        })
    }

    fn outcome(&mut self, req: &CallReq) -> DuplexOutcome {
        self.finish::<ExchangeResult>(req).outcome
    }

    fn stage(&mut self, req: &CallReq) -> meter::Stage {
        self.gate
            .read_metered(key(req).sent_under(), at(self.clock))
            .unwrap()
            .unwrap()
            .stage
    }

    fn check_io(&self, connections: usize, starts: usize) {
        assert_eq!(self.probe.permits.lock().unwrap().len(), connections);
        assert_eq!(self.probe.http_starts.load(Ordering::SeqCst), starts);
        self.server.no_more_connections();
    }
}

fn request(clock: &mut u64, verb: Name, args: Vec<u8>) -> CallReq {
    *clock += 10;
    CallReq {
        call: CallId::of(&[verb.as_str().as_bytes(), &clock.to_be_bytes()]),
        verb,
        input: frame(args),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: place(),
    }
}

fn apply(gate: &mut Gate, clock: &mut u64, verb: Name, args: Vec<u8>) -> Vec<u8> {
    let req = request(clock, verb.clone(), args);
    done(gate.call(req, at(*clock)), &verb).0
}

fn key(req: &CallReq) -> IntentKey {
    IntentKey {
        call: req.call,
        number: 0,
    }
}

#[test]
fn admitted_exchange() {
    let mut h = Harness::new(Host::Normal);
    let (req, rx) = h.observe(ExchangeArgs {
        cursor_to_leave: Some(b"cur-admitted".to_vec()),
        ..exchange("hello-duplex")
    });
    assert!(
        read_intent(&h.gate.store_snapshot(), &key(&req))
            .unwrap()
            .is_some()
    );
    h.check_io(0, 0);

    let mut peer = h.peer();
    let reply = peer.roundtrip(
        &mut h,
        "OPEN|reused=false|cursor=none|prompt=hello-duplex",
        "1-1",
    );
    let result: ExchangeResult = h.finish(&req);
    assert_eq!(
        result.terminal(&reply).reported,
        Reported {
            usage: Some(Usage {
                input_tokens: 5,
                output_tokens: 7,
                ..Usage::default()
            }),
            price: None,
        }
    );
    let progress = rx
        .drain()
        .into_iter()
        .map(|event| String::from_utf8(event).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        progress,
        [
            "opened:reused=false:cursor=none".to_string(),
            "progress:CHALLENGE:1-1".into(),
            format!("final:{reply}"),
        ]
    );
    h.check_io(1, 0);
    assert_eq!(h.stage(&req), meter::Stage::Settled);
    for (_, row) in h.gate.store_snapshot().raw_rows() {
        assert!(
            !row.body
                .windows(LOGIN_SECRET.len())
                .any(|w| w == LOGIN_SECRET.as_bytes()),
            "leaked into {}",
            row.kind
        );
    }
    drop(h.gate);
    peer.closed();
}

#[test]
fn credential_stripping_single_and_cross_message() {
    let (head, tail) = LOGIN_SECRET.split_at(11);
    for split in [false, true] {
        let mut h = Harness::new(Host::Normal);
        let (req, rx) = h.observe(exchange("strip"));
        let mut peer = h.peer();
        peer.expect(&mut h, "OPEN|reused=false|cursor=none|prompt=strip");
        if split {
            peer.send(&format!("CHALLENGE:{head}"));
            peer.expect(&mut h, &format!("REPLY:{head}"));
            // No separator at the frame boundary. The codec would accept the tail as a valid final reply.
            peer.send(&format!("{tail}-done"));
        } else {
            peer.send(&format!("FINAL:before-{LOGIN_SECRET}-after"));
        }
        let result: ExchangeResult = h.finish(&req);
        let progress = String::from_utf8(rx.drain().concat()).unwrap();
        drop(h.gate);
        peer.closed();
        let steps = h.probe.steps_seen.lock().unwrap();
        assert!(!steps.join("").contains(LOGIN_SECRET));
        assert!(!progress.contains(LOGIN_SECRET));
        if split {
            assert_eq!(result.outcome, DuplexOutcome::Unknown);
            assert!(steps.contains(&format!("CHALLENGE:{head}")));
            assert!(!steps.iter().any(|s| s.contains(tail)));
            assert!(!progress.contains(head) && !progress.contains(tail));
        } else {
            result.terminal("before-[redacted]-after");
        }
    }
}

#[test]
fn warm_socket_reuse_cursor_handoff_and_scope_isolation() {
    let mut h = Harness::new(Host::Normal);
    let turns = vec![
        ExchangeArgs {
            cursor_to_leave: Some(b"cur-turn-1".to_vec()),
            ..exchange("one")
        },
        ExchangeArgs {
            cursor_to_leave: Some(b"cur-turn-2".to_vec()),
            ..exchange("two")
        },
    ];
    let req = h.begin(FLOW, &turns);
    let mut peer = h.peer();
    let first = peer.roundtrip(&mut h, "OPEN|reused=false|cursor=none|prompt=one", "1-1");
    peer.ping();
    let second = peer.roundtrip(
        &mut h,
        "OPEN|reused=true|cursor=cur-turn-1|prompt=two",
        "1-2",
    );
    let turns: Vec<ExchangeResult> = h.finish(&req);
    assert_eq!(turns.len(), 2);
    turns[0].terminal(&first);
    turns[1].terminal(&second);
    h.check_io(2, 0);

    let separate = ExchangeArgs {
        predecessor: Some(turns[1].act),
        ..exchange("other")
    };
    let req = h.begin(EXCHANGE, &separate);
    let mut other = h.peer();
    let reply = other.roundtrip(&mut h, "OPEN|reused=false|cursor=none|prompt=other", "2-1");
    h.finish::<ExchangeResult>(&req).terminal(&reply);
    h.check_io(3, 0);
}

#[test]
fn p04_pooled_duplex_second_call_and_idle_pong_survive_first_call_permit_expiry() {
    let mut h = Harness::new(Host::Normal);
    h.set_server(
        SERVERS,
        Some(SocketTerms {
            rotate_ms: 120_000,
            lifetime_ms: 240_000,
            max_active: 1,
            stream_lanes: false,
        }),
    );
    h.set(
        Name::new("gate.awaited_send_wait_ms"),
        SettingPlace::Vault,
        Value::Int(2_000),
    );
    h.set(
        core_run::KEY_LEASE_MS,
        SettingPlace::Machine(h.gate.machine()),
        Value::Int(200),
    );
    let authority = AuthoritySnapshot {
        state: HomeLinkState::Linked,
        home_term: 1,
        executor_epoch: 1,
        contact_generation: 1,
        account_epoch: 1,
        expires_at: None,
    };
    h.gate.set_authority_snapshot(authority);
    h.gate.recheck_authority(Moment(h.clock));
    let later = |prompt| ExchangeArgs {
        until: Some(Moment(120_000)),
        ..exchange(prompt)
    };
    let req = h.begin(
        FLOW,
        &vec![exchange("call-a"), later("call-b"), later("call-c")],
    );
    let mut peer = h.peer();

    for (turn, tag) in ["call-a", "call-b", "call-c"].iter().enumerate() {
        let reused = turn != 0;
        peer.expect(
            &mut h,
            &format!("OPEN|reused={reused}|cursor=none|prompt={tag}"),
        );
        h.check_io(turn + 1, 0);
        if turn == 2 {
            break;
        }
        peer.send(&format!("FINAL-EMPTY:reused={reused}|REPLY:{tag}"));
        wait_within(WAIT, "idle socket", || {
            h.tick();
            (!h.port.has_live_work()).then_some(())
        });
        h.check_io(turn + 1, 0);
        if turn == 0 {
            // The lease is checked both against elapsed wall time and the Gate's authority clock.
            std::thread::sleep(Duration::from_millis(240));
            h.clock += 10_000;
            h.gate.recheck_authority(Moment(h.clock));
            assert!(h.probe.permits.lock().unwrap()[0].expires < Moment(h.clock));
            peer.ping();
        }
    }
    let permits = h.probe.permits.lock().unwrap().clone();
    assert_ne!(permits[0].slot, permits[1].slot);
    assert_ne!(permits[1].slot, permits[2].slot);
    assert_ne!(permits[0].slot, permits[2].slot);
    h.gate
        .invalidate_authority_snapshot(AuthorityInvalidation::Wake);
    peer.closed();
    h.tick();
    h.gate.set_authority_snapshot(AuthoritySnapshot {
        contact_generation: 2,
        ..authority
    });
    let turns: Vec<ExchangeResult> = h.finish(&req);
    assert_eq!(turns.len(), 3);
    for (result, expected) in [
        (&turns[0], "reused=false|REPLY:call-a"),
        (&turns[1], "reused=true|REPLY:call-b"),
    ] {
        assert_eq!(result.terminal(expected).reported, Reported::default());
    }
    assert_eq!(turns[2].outcome, DuplexOutcome::Unknown);
    h.check_io(3, 0);
}

#[test]
fn rejects_malformed_binding_change_revocation_and_policy_denial_before_io() {
    let mut h = Harness::new(Host::Normal);
    let malformed = ExchangeArgs {
        raw_override: Some(b"\0duplex-frame.1\0corrupted".to_vec()),
        ..with_fallback("bad")
    };
    for (terms, args, expected) in [
        (Some(TERMS), malformed, duplex::words::DESCRIPTOR),
        (
            None,
            with_fallback("no-terms"),
            core_gate::effect::words::REQUEST_NOT_DECLARED,
        ),
    ] {
        h.set_server(SERVERS, terms);
        let req = request(&mut h.clock, EXCHANGE, encode(&args));
        assert_eq!(
            refused(h.gate.call(req.clone(), at(h.clock))).word,
            expected
        );
        assert!(
            read_intent(&h.gate.store_snapshot(), &key(&req))
                .unwrap()
                .is_none()
        );
        h.check_io(0, 0);
    }
    h.set_server(SERVERS, Some(TERMS));
    let changed = h.begin(EXCHANGE, &with_fallback("binding-change"));
    h.set_server(
        SERVERS,
        Some(SocketTerms {
            rotate_ms: 10_000,
            lifetime_ms: 20_000,
            max_active: 1,
            stream_lanes: false,
        }),
    );
    assert!(matches!(
        h.outcome(&changed),
        DuplexOutcome::Unavailable { .. }
    ));
    h.check_io(0, 0);

    h.set_budget_cap(QUOTE_AMOUNT - 1);
    h.begin(EXCHANGE, &with_fallback("policy-denied"));
    for _ in 0..5 {
        h.tick();
    }
    h.check_io(0, 0);

    // A fresh line keeps the earlier policy hold from masking a revoked login.
    let mut h = Harness::new(Host::Normal);
    h.set_budget_cap(10_000);
    h.revoke();
    let req = request(
        &mut h.clock,
        EXCHANGE,
        encode(&with_fallback("revoked-login")),
    );
    refused(h.gate.call(req, at(h.clock)));
    h.check_io(0, 0);
}

#[test]
fn mid_exchange_revocation_blocks_subsequent_response() {
    let mut h = Harness::new(Host::Normal);
    let req = h.begin(EXCHANGE, &with_fallback("revoke"));
    let mut peer = h.peer();
    peer.expect(&mut h, "OPEN|reused=false|cursor=none|prompt=revoke");
    peer.send("CHALLENGE:mid");
    peer.expect(&mut h, "REPLY:mid");
    h.revoke();
    // Revocation may have already closed the connection.
    let _ = peer
        .0
        .send(WsMsg::Text("FINAL:should-never-deliver".into()));
    assert_eq!(h.outcome(&req), DuplexOutcome::Unknown);
    assert!(
        !h.probe
            .steps_seen
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.contains("should-never-deliver"))
    );
    h.check_io(1, 0);
}

#[test]
fn unmodified_defaults_pre_create_fallback_and_cut_after_send() {
    let mut h = Harness::new(Host::HttpOnly);
    let req = h.begin(EXCHANGE, &exchange("legacy"));
    assert_eq!(
        h.outcome(&req),
        DuplexOutcome::Unavailable {
            word: core_gate::words::NOT_AVAILABLE_HERE
        }
    );
    assert_eq!(h.stage(&req), meter::Stage::Returned);
    h.check_io(0, 0);

    let req = h.begin(EXCHANGE, &with_fallback("legacy"));
    h.finish::<ExchangeResult>(&req)
        .terminal("http-fallback-ok");
    h.check_io(0, 1);
    assert_eq!(h.probe.http_reads.load(Ordering::SeqCst), 1);

    let mut h = Harness::new(Host::NoCodec);
    let req = h.begin(UNSUPPORTED_VERB, &exchange("unsupported"));
    let mut peer = h.peer();
    assert_eq!(
        h.outcome(&req),
        DuplexOutcome::Unavailable {
            word: duplex::words::UNSUPPORTED
        }
    );
    assert_eq!(h.stage(&req), meter::Stage::Returned);
    h.check_io(1, 0);
    drop(h);
    peer.closed();

    let mut h = Harness::new(Host::Untrusted);
    let req = h.begin(EXCHANGE, &exchange("untrusted"));
    let handshake = h.server.accept(
        || {
            h.clock += 10;
            h.gate.tick(at(h.clock), TickBudget::default());
        },
        true,
    );
    assert!(
        handshake.is_err(),
        "untrusted TLS must stop before the upgrade"
    );
    assert!(matches!(h.outcome(&req), DuplexOutcome::Unavailable { .. }));
    h.check_io(1, 0);

    let mut h = Harness::new(Host::Normal);
    let req = h.begin(EXCHANGE, &with_fallback("cut"));
    let mut peer = h.peer();
    peer.expect(&mut h, "OPEN|reused=false|cursor=none|prompt=cut");
    peer.0.get_ref().get_ref().shutdown(Shutdown::Both).unwrap();
    assert_eq!(
        h.outcome(&req),
        DuplexOutcome::CutAfterSend {
            word: duplex::words::CUT_AFTER_SEND
        }
    );
    assert_eq!(h.stage(&req), meter::Stage::Unknown);
    h.check_io(1, 0);
}

#[test]
fn per_call_abort_isolates_sibling_and_shutdown_closes_sockets() {
    let mut h = Harness::new(Host::Normal);
    let a = h.begin(EXCHANGE, &exchange("a"));
    let mut first = h.peer();
    first.expect(&mut h, "OPEN|reused=false|cursor=none|prompt=a");
    let b = h.begin(EXCHANGE, &exchange("b"));
    let mut sibling = h.peer();
    sibling.expect(&mut h, "OPEN|reused=false|cursor=none|prompt=b");
    h.clock += 10;
    assert!(h.gate.cancel_duplex(a.call, at(h.clock)).unwrap().is_some());
    first.closed();
    assert_eq!(
        h.outcome(&a),
        DuplexOutcome::Cancelled {
            word: duplex::words::CANCELLED
        }
    );
    sibling.send("FINAL:sibling-ok");
    h.finish::<ExchangeResult>(&b).terminal("sibling-ok");

    h.begin(EXCHANGE, &exchange("c"));
    let mut last = h.peer();
    last.expect(&mut h, "OPEN|reused=false|cursor=none|prompt=c");
    h.check_io(3, 0);
    drop(h.gate);
    last.closed();
}

#[test]
fn crash_recovery_after_launch_marks_unknown_without_replay() {
    let mut h = Harness::new(Host::Normal);
    let req = h.begin(EXCHANGE, &with_fallback("crash"));
    let mut peer = h.peer();
    peer.expect(&mut h, "OPEN|reused=false|cursor=none|prompt=crash");
    h.check_io(1, 0);
    drop(h.gate);
    peer.closed();
    h.clock += 100;
    (h.gate, h.port) = open(&h.dir, &h.probe, &h.server, &Host::Normal, h.clock);
    assert_eq!(h.outcome(&req), DuplexOutcome::Unknown);
    assert_eq!(h.stage(&req), meter::Stage::Unknown);
    h.check_io(1, 0);
}

#[test]
fn correlated_socket_deadline_isolates_sibling_call() {
    let server = Server::new();
    let http = HttpPort::new(server.network());
    let entry = server.entry(
        None,
        Some(SocketTerms {
            stream_lanes: true,
            ..TERMS
        }),
    );
    let endpoint = Endpoint::parse(&entry).unwrap();
    const GENERATION: u64 = 42;
    let attach = |tag: &str, within_ms| {
        let wire = WireRequest {
            act: id(tag),
            number: 0,
            destination: endpoint.host.clone(),
            method: "POST".into(),
            path: endpoint.path(SUFFIX_PATH).unwrap(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: Vec::new(),
            is_look_up: false,
            within_ms: Some(within_ms),
        };
        http.connect(
            &endpoint,
            GENERATION,
            id(&format!("sent-{tag}")),
            64 * 1024,
            &encode(&wire),
        )
        .unwrap()
    };
    let expect = |conn: &mut Box<dyn DuplexConnection>, expected| {
        let events = wait_within(WAIT, "duplex event", || {
            let events = conn.poll();
            (!events.is_empty()).then_some(events)
        });
        assert_eq!(events, [expected]);
    };
    let mut b = attach("b", 10_000);
    let mut peer = server.accept(|| {}, false).unwrap();
    expect(&mut b, DuplexEvent::Open { reused: false });
    let mut a = attach("a", 150);
    expect(&mut a, DuplexEvent::Open { reused: true });
    b.send(Message::Text("START_B".into())).unwrap();
    a.send(Message::Text("START_A".into())).unwrap();
    let mut starts = [peer.read(|| {}).unwrap(), peer.read(|| {}).unwrap()];
    starts.sort_by_key(|msg| msg.to_string());
    assert_eq!(
        starts,
        [WsMsg::Text("START_A".into()), WsMsg::Text("START_B".into())]
    );

    // RFC 6455 text and continuation frames straddle A's deadline mid-read.
    let tls = peer.0.get_mut();
    tls.write_all(b"\x01\x06PART1-").unwrap();
    tls.flush().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    tls.write_all(b"\x80\x05PART2").unwrap();
    tls.flush().unwrap();
    expect(
        &mut b,
        DuplexEvent::Message(Message::Text("PART1-PART2".into())),
    );
    expect(&mut a, DuplexEvent::End(DuplexEnd::Cancelled));
    a.abort();

    let mut c = attach("c", 100);
    expect(&mut c, DuplexEvent::Open { reused: true });
    expect(&mut c, DuplexEvent::End(DuplexEnd::Cancelled));
    c.abort();
    b.send(Message::Text("FOLLOWUP_B".into())).unwrap();
    assert_eq!(peer.read(|| {}).unwrap(), WsMsg::Text("FOLLOWUP_B".into()));
    peer.send("REPLY_B");
    expect(
        &mut b,
        DuplexEvent::Message(Message::Text("REPLY_B".into())),
    );
    b.finish();
    http.close_duplex(GENERATION);
    server.no_more_connections();
}

proptest! {
    #[test]
    fn proptest_duplex_frame_roundtrip_and_strict_separation(
        max_steps in 1u16..=MAX_STEPS,
        max_bytes in 1u32..=MAX_MESSAGE_BYTES,
        fallback_http in any::<bool>(),
        state in prop::collection::vec(any::<u8>(), 0..128),
        body in prop::collection::vec(any::<u8>(), 0..128),
        junk in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let entry = Value::Map(BTreeMap::from([
            ("url".into(), Value::Text("https://standin.example:9443/api".into())),
            ("transport".into(), Value::Text("sse".into())),
        ]));
        let ep = Endpoint::parse(&entry).unwrap();
        let named = NamedFrame {
            key: SERVERS,
            name: ENTRY_NAME.into(),
            digest: ep.digest,
            transport: Transport::Sse,
            request: RequestFrame {
                host: ep.host.clone(),
                method: "POST".into(),
                path: ep.path(SUFFIX_PATH).unwrap(),
                body,
                ..RequestFrame::default()
            },
            quote: Quote {
                model: "standin".into(),
                context_tokens: 1,
                max_output_tokens: 1,
            },
        };
        let session = Session {
            codec: CODEC,
            predecessor: None,
            fallback: if fallback_http { Fallback::Http } else { Fallback::None },
            max_steps,
            max_message_bytes: max_bytes,
            state,
        };
        let frame = DuplexFrame::new(named.clone(), session).unwrap();
        let encoded = frame.encode().unwrap();

        prop_assert_eq!(DuplexFrame::read(&encoded), Ok(frame));
        prop_assert_eq!(RequestFrame::read(&encoded), None);
        prop_assert!(NamedFrame::read(&encoded).is_err());
        prop_assert!(DuplexFrame::read(&named.encode()).is_err());
        prop_assert!(DuplexFrame::read(&named.request.encode()).is_err());

        let mut extended = encoded;
        extended.extend_from_slice(&junk);
        prop_assert_eq!(DuplexFrame::read(&extended).unwrap_err().word, duplex::words::DESCRIPTOR);
    }
}
