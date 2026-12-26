//! Real-Gate + real-Host (`Beside(HttpPort)`) + real-TLS/WebSocket integration and property tests
//! for row `broker-duplex-on-an-awaited-send` using a stand-in, non-Responses two-way codec.

#[allow(dead_code)]
#[path = "../../../../packs/pack-budget-presets/src/policy.rs"]
mod policy;

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::core_body::part_b::secret as secret_verb;
use core_gate::effect::duplex::{DuplexConnection, DuplexEnd, DuplexEvent};
use core_gate::effect::rows::read_intent;
use core_gate::effect::{IntentKey, LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::host::named::{
    End as NamedEnd, Event as NamedEvent, Facts, Issued, Issuer, IssuerFacts, Job, Verified,
};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, ReadState, Times, live, meter};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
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
    RequestFrame, SigningAct, Undo, VerbDecl, Version,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_secret::SecretId;
use core_secret::broker::{Binding, Placement};
use core_setting::{CompareRule, KeyDecl, PlaceKind, Value};
use host_node::outside::{Beside, HttpPort, Network, Resolver};
use proptest::prelude::*;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer as CaIssuer, KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tungstenite::Message as WsMsg;
use tungstenite::handshake::server::{Request as WsReq, Response as WsResp};

const STANDIN: Name = Name::new("standin");
const EXCHANGE: Name = Name::new("standin.exchange");
const TWO_TURNS: Name = Name::new("standin.two_turns");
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
const BUDGET: Name = Name::new("budget");
const LIMITS: Name = Name::new("budget.limits");
const READ_LIMITS: Name = Name::new("budget.limits.read");
const CHANGE_LIMITS: Name = Name::new("budget.limits.change");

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

fn unit() -> Unit {
    Unit::new(UnitClass::Credit, UNIT)
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain test data encodes")
}

// -----------------------------------------------------------------------------------------------
// Throw-away TLS CA + scripted WebSocket test server
// -----------------------------------------------------------------------------------------------

struct TestCa {
    root_der: Vec<u8>,
    server_config: Arc<ServerConfig>,
}

impl TestCa {
    fn new(host: &str) -> Self {
        let ca_key = KeyPair::generate().expect("ca key");
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).expect("ca params");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "standin-test-ca");
        let root_der = ca_params
            .self_signed(&ca_key)
            .expect("self sign ca")
            .der()
            .to_vec();
        let issuer = CaIssuer::new(ca_params, ca_key);

        let leaf_key = KeyPair::generate().expect("leaf key");
        let leaf_params = CertificateParams::new(vec![host.to_string()]).expect("leaf params");
        let leaf_cert = leaf_params
            .signed_by(&leaf_key, &issuer)
            .expect("sign leaf")
            .der()
            .to_vec();

        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server_config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("tls versions")
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(leaf_cert)],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
            )
            .expect("server tls config");
        Self {
            root_der,
            server_config: Arc::new(server_config),
        }
    }
}

#[derive(Clone, Debug)]
struct SeenUpgrade {
    path: String,
    authorization: Option<String>,
}

#[derive(Clone)]
enum ServerBehavior {
    /// Two-way challenge/reply exchange; stays open after FINAL to serve warm reuse turns.
    TwoWayWarm,
    /// Echoes the secret credential inside a single FINAL message.
    EchoSingleSecret,
    /// Splits the secret credential across CHALLENGE and FINAL messages.
    SplitSecretAcrossMessages,
    /// Sends CHALLENGE, waits for a gate signal, then sends FINAL (for mid-exchange revocation).
    GatedMidExchange {
        challenge_sent: Arc<Mutex<Option<mpsc::Sender<()>>>>,
        release_final: Arc<Mutex<Option<mpsc::Receiver<()>>>>,
    },
    /// Drops the TCP connection immediately after receiving OPEN (cut after send).
    DropAfterOpen,
    /// Holds the connection after receiving OPEN until released or client closes (for abort/shutdown).
    HoldAfterOpen {
        opened_tx: mpsc::Sender<usize>,
        closed_tx: mpsc::Sender<usize>,
        release_rx: Arc<Mutex<BTreeMap<usize, mpsc::Receiver<String>>>>,
    },
    /// Serves a correlated socket: sends a fragmented message whose gap crosses an earlier call's
    /// deadline while the worker is mid-read, then stays open to answer a sibling follow-up.
    FragmentedCorrelated,
}

struct WsServer {
    addr: SocketAddr,
    accepts: Arc<AtomicUsize>,
    upgrades: Arc<Mutex<Vec<SeenUpgrade>>>,
    received: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl WsServer {
    fn start(tls: Arc<ServerConfig>, behavior: ServerBehavior) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");

        let accepts = Arc::new(AtomicUsize::new(0));
        let upgrades = Arc::new(Mutex::new(Vec::new()));
        let received = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let (a_c, u_c, r_c, s_c) = (
            Arc::clone(&accepts),
            Arc::clone(&upgrades),
            Arc::clone(&received),
            Arc::clone(&stop),
        );

        let handle = std::thread::spawn(move || {
            let mut conns = Vec::new();
            while !s_c.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let conn_id = a_c.fetch_add(1, Ordering::SeqCst) + 1;
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                        let tls_c = Arc::clone(&tls);
                        let u = Arc::clone(&u_c);
                        let r = Arc::clone(&r_c);
                        let s = Arc::clone(&s_c);
                        let b = behavior.clone();
                        conns.push(std::thread::spawn(move || {
                            serve_conn(conn_id, stream, tls_c, u, r, s, b);
                        }));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            for h in conns {
                let _ = h.join();
            }
        });

        Self {
            addr,
            accepts,
            upgrades,
            received,
            stop,
            handle: Some(handle),
        }
    }

    fn port(&self) -> u16 {
        self.addr.port()
    }

    fn accept_count(&self) -> usize {
        self.accepts.load(Ordering::SeqCst)
    }
}

impl Drop for WsServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn serve_conn(
    conn_id: usize,
    stream: TcpStream,
    tls: Arc<ServerConfig>,
    upgrades: Arc<Mutex<Vec<SeenUpgrade>>>,
    received: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    behavior: ServerBehavior,
) {
    let Ok(conn) = ServerConnection::new(tls) else {
        return;
    };
    let tls_stream = StreamOwned::new(conn, stream);
    let captured = Arc::new(Mutex::new(None));
    let cap_cb = Arc::clone(&captured);
    let Ok(mut ws) = tungstenite::accept_hdr(tls_stream, move |req: &WsReq, resp: WsResp| {
        let path = req.uri().path().to_string();
        let authorization = req
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        *cap_cb.lock().unwrap() = Some(SeenUpgrade {
            path,
            authorization,
        });
        Ok(resp)
    }) else {
        return;
    };
    if let Some(seen) = captured.lock().unwrap().take() {
        upgrades.lock().unwrap().push(seen);
    }

    match behavior {
        ServerBehavior::TwoWayWarm => {
            let mut turn = 0usize;
            while !stop.load(Ordering::Acquire) {
                let msg = match ws.read() {
                    Ok(WsMsg::Text(t)) => t.to_string(),
                    Ok(WsMsg::Ping(p)) => {
                        let _ = ws.send(WsMsg::Pong(p));
                        continue;
                    }
                    Ok(WsMsg::Pong(_)) => continue,
                    _ => break,
                };
                received.lock().unwrap().push(msg.clone());
                turn += 1;
                if msg.starts_with("OPEN|") {
                    let challenge = format!("CHALLENGE:{conn_id}-{turn}");
                    if ws.send(WsMsg::Text(challenge.into())).is_err() {
                        break;
                    }
                    let reply = loop {
                        match ws.read() {
                            Ok(WsMsg::Text(t)) => break t.to_string(),
                            Ok(WsMsg::Pong(_)) => continue,
                            _ => return,
                        }
                    };
                    received.lock().unwrap().push(reply.clone());
                    let final_msg = format!("FINAL:ok:{msg}:{reply}");
                    if ws.send(WsMsg::Text(final_msg.into())).is_err() {
                        break;
                    }
                    // Send a keepalive Ping on the warm socket between turns to verify the
                    // single-reader pump answers Pong without deadlocking outbound writes.
                    if ws.send(WsMsg::Ping(b"keepalive".to_vec().into())).is_err() {
                        break;
                    }
                }
            }
        }
        ServerBehavior::EchoSingleSecret => {
            if let Ok(WsMsg::Text(t)) = ws.read() {
                received.lock().unwrap().push(t.to_string());
                let _ = ws.send(WsMsg::Text(
                    format!("FINAL:before-{LOGIN_SECRET}-after").into(),
                ));
            }
        }
        ServerBehavior::SplitSecretAcrossMessages => {
            if let Ok(WsMsg::Text(t)) = ws.read() {
                received.lock().unwrap().push(t.to_string());
                let (head, tail) = LOGIN_SECRET.split_at(11);
                let _ = ws.send(WsMsg::Text(format!("CHALLENGE:{head}").into()));
                if let Ok(WsMsg::Text(reply)) = ws.read() {
                    received.lock().unwrap().push(reply.to_string());
                    // Frame `<tail>` contiguously after `<head>` (no intervening prefix) so
                    // `clean_inbound_message`'s cross-message boundary check must trigger before
                    // message 2 can reach `session_step`.
                    let _ = ws.send(WsMsg::Text(format!("{tail}-done").into()));
                }
            }
        }
        ServerBehavior::GatedMidExchange {
            challenge_sent,
            release_final,
        } => {
            if let Ok(WsMsg::Text(t)) = ws.read() {
                received.lock().unwrap().push(t.to_string());
                let _ = ws.send(WsMsg::Text("CHALLENGE:mid".into()));
                if let Ok(WsMsg::Text(reply)) = ws.read() {
                    received.lock().unwrap().push(reply.to_string());
                    if let Some(tx) = challenge_sent.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                    if let Some(rx) = release_final.lock().unwrap().take() {
                        let _ = rx.recv_timeout(Duration::from_secs(5));
                    }
                    let _ = ws.send(WsMsg::Text("FINAL:should-never-deliver".into()));
                }
            }
        }
        ServerBehavior::DropAfterOpen => {
            if let Ok(WsMsg::Text(t)) = ws.read() {
                received.lock().unwrap().push(t.to_string());
                // Hard-drop the TCP connection without a WebSocket Close frame.
                let _ = ws.get_mut().get_mut().shutdown(Shutdown::Both);
            }
        }
        ServerBehavior::HoldAfterOpen {
            opened_tx,
            closed_tx,
            release_rx,
        } => {
            if let Ok(WsMsg::Text(t)) = ws.read() {
                received.lock().unwrap().push(t.to_string());
                let _ = opened_tx.send(conn_id);
                let rx = release_rx.lock().unwrap().remove(&conn_id);
                let _ = ws
                    .get_mut()
                    .get_mut()
                    .set_read_timeout(Some(Duration::from_millis(25)));
                loop {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    if let Some(rx) = &rx
                        && let Ok(final_text) = rx.try_recv()
                    {
                        let _ = ws.send(WsMsg::Text(format!("FINAL:{final_text}").into()));
                        break;
                    }
                    match ws.read() {
                        Ok(WsMsg::Close(_)) => break,
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(e))
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Err(_) => break,
                    }
                }
                let _ = closed_tx.send(conn_id);
            }
        }
        ServerBehavior::FragmentedCorrelated => {
            for _ in 0..2 {
                match ws.read() {
                    Ok(WsMsg::Text(t)) => received.lock().unwrap().push(t.to_string()),
                    _ => return,
                }
            }
            // Write RFC 6455 unmasked server fragment 1 (FIN=0, opcode=Text), sleep past the
            // short-deadline call's deadline while the worker is blocked inside `ws.read_step()`,
            // then write continuation fragment 2 (FIN=1, opcode=Continuation).
            let frag1 = b"PART1-";
            let frag2 = b"PART2";
            let mut f1 = Vec::with_capacity(2 + frag1.len());
            f1.push(0x01);
            f1.push(frag1.len() as u8);
            f1.extend_from_slice(frag1);
            if ws.get_mut().write_all(&f1).is_err() || ws.get_mut().flush().is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
            let mut f2 = Vec::with_capacity(2 + frag2.len());
            f2.push(0x80);
            f2.push(frag2.len() as u8);
            f2.extend_from_slice(frag2);
            if ws.get_mut().write_all(&f2).is_err() || ws.get_mut().flush().is_err() {
                return;
            }
            while !stop.load(Ordering::Acquire) {
                match ws.read() {
                    Ok(WsMsg::Text(t)) => {
                        let s = t.to_string();
                        received.lock().unwrap().push(s.clone());
                        if s == "FOLLOWUP_B" {
                            let _ = ws.send(WsMsg::Text("REPLY_B".into()));
                            break;
                        }
                    }
                    Ok(WsMsg::Ping(p)) => {
                        let _ = ws.send(WsMsg::Pong(p));
                    }
                    Ok(WsMsg::Pong(_)) => {}
                    _ => break,
                }
            }
        }
    }
}

// -----------------------------------------------------------------------------------------------
// Stand-in non-Responses pack body + budget pack + trusted issuer + port wrapper
// -----------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ExchangeArgs {
    prompt: String,
    fallback: Fallback,
    predecessor: Option<Id>,
    cursor_to_leave: Option<Vec<u8>>,
    raw_override: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TwoTurnsArgs {
    first_prompt: String,
    second_prompt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ExchangeResult {
    act: Id,
    outcome: DuplexOutcome,
}

#[derive(Default)]
struct CodecProbe {
    steps_seen: Mutex<Vec<String>>,
    http_reads: AtomicUsize,
}

struct StandInHttpReader {
    probe: Arc<CodecProbe>,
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

struct StandInBody {
    pack: Name,
    probe: Arc<CodecProbe>,
}

impl CompiledBody for StandInBody {
    fn pin(&self) -> Pin {
        pack_decl(self.pack.clone()).pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).expect("act input");
        if *name == READ_LIMITS {
            let mut entries = Vec::new();
            for (_, row) in view.scan(&LIMITS, &[]) {
                if let Some(entry) = row.read::<policy::Entry>() {
                    entries.push(entry);
                }
            }
            return Ok(Answer {
                output: encode(&entries),
                ..Answer::default()
            });
        }
        if *name == CHANGE_LIMITS {
            let change: policy::Change = postcard::from_bytes(&frame.args).expect("change");
            let entry = policy::Entry {
                change: change.clone(),
                signed: SigningAct {
                    act: cx.act,
                    at: cx.at,
                    who: cx.actor,
                },
            };
            let key = RowKey::new(LIMITS, change.source.as_bytes().to_vec());
            let mut batch = Batch::new();
            batch = match view.get(&key) {
                Some(row) => batch.expect(key.clone(), Expected::Version(row.version())),
                None => batch.expect(key.clone(), Expected::Absent),
            }
            .put(Draft::of(key, LIMITS, cx.place, &entry));
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *name == TWO_TURNS {
            let args: TwoTurnsArgs = postcard::from_bytes(&frame.args).expect("two turns args");
            let first_args = ExchangeArgs {
                prompt: args.first_prompt,
                fallback: Fallback::None,
                predecessor: None,
                cursor_to_leave: Some(b"cur-turn-1".to_vec()),
                raw_override: None,
            };
            let first_input = ActInput {
                args: encode(&first_args),
                ..ActInput::default()
            }
            .encode();
            let first_res: ExchangeResult = match core.call_verb(&EXCHANGE, &first_input) {
                core_pack_api::InnerCall::Done(out) => {
                    postcard::from_bytes(&out).expect("first result")
                }
                core_pack_api::InnerCall::Held(held) => {
                    return Ok(Answer {
                        waits_on: Some(held),
                        ..Answer::default()
                    });
                }
                core_pack_api::InnerCall::Refused(r) => return Err(r),
                core_pack_api::InnerCall::DoneNotAtHand(why) => {
                    return Err(Refusal::new(duplex::words::UNKNOWN, format!("{why:?}")));
                }
            };
            let second_args = ExchangeArgs {
                prompt: args.second_prompt,
                fallback: Fallback::None,
                predecessor: Some(first_res.act),
                cursor_to_leave: Some(b"cur-turn-2".to_vec()),
                raw_override: None,
            };
            let second_input = ActInput {
                args: encode(&second_args),
                ..ActInput::default()
            }
            .encode();
            let second_res: ExchangeResult = match core.call_verb(&EXCHANGE, &second_input) {
                core_pack_api::InnerCall::Done(out) => {
                    postcard::from_bytes(&out).expect("second result")
                }
                core_pack_api::InnerCall::Held(held) => {
                    return Ok(Answer {
                        waits_on: Some(held),
                        ..Answer::default()
                    });
                }
                core_pack_api::InnerCall::Refused(r) => return Err(r),
                core_pack_api::InnerCall::DoneNotAtHand(why) => {
                    return Err(Refusal::new(duplex::words::UNKNOWN, format!("{why:?}")));
                }
            };
            return Ok(Answer {
                output: encode(&(first_res, second_res)),
                ..Answer::default()
            });
        }
        if *name == EXCHANGE {
            if let Some(outcome) = core.duplex_outcome() {
                // One-shot consumption check: second call and named_outcome must return None.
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
            let args: ExchangeArgs = postcard::from_bytes(&frame.args).expect("exchange args");
            let bytes = match args.raw_override {
                Some(raw) => raw,
                None => build_duplex_request(cx, &SERVERS, &args)?,
            };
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
        if self.pack == STANDIN {
            Some(Box::new(StandInHttpReader {
                probe: Arc::clone(&self.probe),
                buf: Vec::new(),
            }))
        } else {
            None
        }
    }

    fn session_step(&self, input: StepInput<'_>) -> Result<StepOutput, Refusal> {
        if self.pack != STANDIN || input.frame.session.codec != CODEC {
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
                self.probe.steps_seen.lock().unwrap().push(msg.clone());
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
                self.probe.steps_seen.lock().unwrap().push(text.clone());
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
                } else if let Some(payload) = text.strip_prefix("FINAL:") {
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
                                    usage: Some(Usage {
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

/// Unmodified body that does NOT override `session_step` (tests default unsupported).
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
        if let Some(outcome) = core.duplex_outcome() {
            return Ok(Answer {
                output: encode(&ExchangeResult {
                    act: cx.act,
                    outcome,
                }),
                ..Answer::default()
            });
        }
        let frame: ActInput = postcard::from_bytes(input).expect("act input");
        let args: ExchangeArgs = postcard::from_bytes(&frame.args).expect("args");
        let bytes = build_duplex_request(cx, &UNSUPPORTED_SERVERS, &args)?;
        let call = PortCall::new(UNSUPPORTED_PORT, UNSUPPORTED_SEND);
        match core.call_port(&call, &bytes, None) {
            PortAnswer::Held(held) => Ok(Answer {
                waits_on: Some(held),
                ..Answer::default()
            }),
            PortAnswer::Refused(r) => Err(r),
            other => panic!("unexpected port answer: {other:?}"),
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
    if pack == STANDIN {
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
        d.verbs = vec![
            write(EXCHANGE).calling(WIRE_PORT, WIRE_SEND),
            write(TWO_TURNS),
        ];
    } else if pack == UNSUPPORTED_PACK {
        d.keys = vec![
            KeyDecl::new(
                UNSUPPORTED_SERVERS,
                Value::Map(BTreeMap::new()),
                Value::Map(BTreeMap::new()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault])
            .risky(),
        ];
        d.ports_offered = vec![PortDecl::new(UNSUPPORTED_PORT, FORM, FORM).with(
            PortOperation::new(UNSUPPORTED_SEND, Reach::EffectOutside, FORM, FORM).awaited(),
        )];
        d.requests.shapes = vec![RequestShape::at_the_host_a_setting_names(
            &UNSUPPORTED_SERVERS,
            "POST",
            SUFFIX_PATH,
            RequestClass::Send,
        )];
        d.verbs = vec![write(UNSUPPORTED_VERB).calling(UNSUPPORTED_PORT, UNSUPPORTED_SEND)];
    } else {
        d.kinds = vec![KindDecl::new(LIMITS, LIMITS, Shape::Table)];
        d.verbs = vec![
            VerbDecl::read(READ_LIMITS, FORM, FORM),
            write(CHANGE_LIMITS),
        ];
    }
    for v in &d.verbs {
        d.grant_asked.powers.insert(v.name.clone());
    }
    d
}

// -----------------------------------------------------------------------------------------------
// Trusted issuer + Quoted HttpPort wrapper (real Beside + real HttpPort)
// -----------------------------------------------------------------------------------------------

struct StandInIssuer;

impl Issuer for StandInIssuer {
    fn reads(&self) -> Name {
        READ_LIMITS
    }

    fn issue(
        &self,
        read: &Verified,
        facts: &Facts,
        context: &IssuerFacts,
    ) -> Result<Issued, Refusal> {
        let entries: Vec<policy::Entry> = postcard::from_bytes(&read.bytes)
            .map_err(|_| Refusal::new(Name::new("gate.meter_unavailable"), "unreadable limits"))?;
        let active: u64 = context
            .active_uses
            .iter()
            .map(|u| u.held.saturating_add(u.spent))
            .sum();
        for entry in &entries {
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
    line: LineId,
    amount: u64,
    http_starts: Arc<AtomicUsize>,
    connect_calls: Arc<AtomicUsize>,
}

impl OutsidePort for QuotedHttpPort {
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
        self.http_starts.fetch_add(1, Ordering::SeqCst);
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
        self.connect_calls.fetch_add(1, Ordering::SeqCst);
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
        let key = IntentKey { call, number: 0 };
        let row = core_line::read_line(&read.snapshot, &self.line).expect("line exists");
        Ok(meter::Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line: self.line,
                    amount: self.amount,
                    unit: row.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: key.sent_under(),
            client: row.issuer,
            person,
            provider: named.name,
            account: named
                .request
                .login
                .map_or_else(|| "local".into(), |h| h.account.to_hex()),
            parents: Vec::new(),
            mode: meter::Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: Vec::new(),
        })
    }
}

/// Unmodified port: implements `start_named` and `meter_quote`, leaves `connect` at default CLOSED.
struct UnmodifiedHostPort {
    line: LineId,
    amount: u64,
    http_starts: Arc<AtomicUsize>,
}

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
        self.http_starts.fetch_add(1, Ordering::SeqCst);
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
        // Truly unmodified part-1 host port: reads only `named::Frame`, never `duplex::Frame`.
        let named = NamedFrame::read(bytes)?;
        let key = IntentKey { call, number: 0 };
        let row = core_line::read_line(&read.snapshot, &self.line).expect("line exists");
        Ok(meter::Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line: self.line,
                    amount: self.amount,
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

// -----------------------------------------------------------------------------------------------
// Harness fixture helpers
// -----------------------------------------------------------------------------------------------

struct Harness {
    dir: tempfile::TempDir,
    probe: Arc<CodecProbe>,
    http_starts: Arc<AtomicUsize>,
    connect_calls: Arc<AtomicUsize>,
    trusted_roots: Vec<Vec<u8>>,
    line: LineId,
    clock: u64,
    seq: u64,
}

impl Harness {
    fn new(trusted_roots: Vec<Vec<u8>>) -> (Self, Gate) {
        let dir = tempfile::tempdir().expect("tempdir");
        let probe = Arc::new(CodecProbe::default());
        let http_starts = Arc::new(AtomicUsize::new(0));
        let connect_calls = Arc::new(AtomicUsize::new(0));
        let line = LineId(id("credit-line"));
        let mut h = Self {
            dir,
            probe,
            http_starts,
            connect_calls,
            trusted_roots,
            line,
            clock: 1_000,
            seq: 0,
        };
        let mut gate = h.open_gate(false);
        for pack in [STANDIN, UNSUPPORTED_PACK, BUDGET] {
            let decl = pack_decl(pack);
            h.apply_owner(&mut gate, Name::new("pack.install"), decl.encode());
            h.clock += 1;
            let _ = gate.tick(at(h.clock), TickBudget::default());
        }
        // Open credit line for the owner.
        let owner = gate.first_person().unwrap().0;
        let spec = LineSpec {
            payer: owner,
            unit: unit(),
            place: place(),
            issuer: Some(MachineId(gate.machine())),
        };
        let open_line: LineId =
            postcard::from_bytes(&h.apply_owner(&mut gate, Name::new("line.open"), encode(&spec)))
                .expect("line opened");
        h.line = open_line;
        drop(gate);
        // Reopen with QuotedHttpPort bound to the opened line id.
        let gate = h.open_gate(false);
        (h, gate)
    }

    fn open_gate(&mut self, unmodified_host: bool) -> Gate {
        let serving = Arc::new(AtomicBool::new(true));
        let port: Arc<dyn OutsidePort + Send + Sync> = if unmodified_host {
            Arc::new(UnmodifiedHostPort {
                line: self.line,
                amount: QUOTE_AMOUNT,
                http_starts: Arc::clone(&self.http_starts),
            })
        } else {
            let http = HttpPort::new(Network {
                leads_to: BTreeMap::new(),
                deadline: Duration::from_secs(15),
                largest_answer: 128 * 1024,
                more_trusted_roots: self.trusted_roots.clone(),
                resolver: Resolver::Fixed(
                    [(
                        SERVER_NAME.to_string(),
                        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
                    )]
                    .into(),
                ),
            });
            Arc::new(Beside::new(
                Arc::new(QuotedHttpPort {
                    http,
                    line: self.line,
                    amount: QUOTE_AMOUNT,
                    http_starts: Arc::clone(&self.http_starts),
                    connect_calls: Arc::clone(&self.connect_calls),
                }),
                serving,
            ))
        };

        let mut ports = Ports::default();
        ports.outside.insert(WIRE_PORT, Arc::clone(&port));
        ports.outside.insert(UNSUPPORTED_PORT, port);
        ports.named_issuer = Some(Arc::new(StandInIssuer));

        let packs = [STANDIN, UNSUPPORTED_PACK, BUDGET];
        let compiled = packs.iter().cloned().map(pack_decl).collect();
        let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = vec![
            Arc::new(StandInBody {
                pack: STANDIN,
                probe: Arc::clone(&self.probe),
            }),
            Arc::new(UnmodifiedBody),
            Arc::new(StandInBody {
                pack: BUDGET,
                probe: Arc::clone(&self.probe),
            }),
        ];

        self.clock += 100;
        Gate::open(OpenArgs {
            store: StoreAt::Folder(self.dir.path().join("data")),
            keystore: core_secret::Keystore::open(&self.dir.path().join("keys")).expect("keystore"),
            compiled,
            bodies,
            ports,
            start: Start::NoRootYet,
            first_person: "Owner".into(),
            times: at(self.clock),
        })
        .expect("gate opens")
    }

    fn next_call(&mut self, tag: &str) -> CallId {
        self.seq += 1;
        CallId::of(&[tag.as_bytes(), &self.seq.to_be_bytes()])
    }

    fn owner_req(&mut self, _gate: &Gate, verb: Name, args: Vec<u8>) -> CallReq {
        CallReq {
            call: self.next_call(verb.as_str()),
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

    fn apply_owner(&mut self, gate: &mut Gate, verb: Name, args: Vec<u8>) -> Vec<u8> {
        self.clock += 10;
        let req = self.owner_req(gate, verb, args);
        match gate.call(req, at(self.clock)) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for setup verb, got {other:?}"),
        }
    }

    fn put_login(&mut self, gate: &mut Gate, port: u16, purpose: Name) -> (SecretId, Id) {
        let account = id("acct-primary");
        let host = format!("{SERVER_NAME}:{port}");
        let args = secret_verb::PutArgs {
            bindings: vec![Binding {
                account,
                destination: Destination {
                    host,
                    subdomains: false,
                },
                purpose,
            }],
            placement: Placement::BearerHeader,
            paid: false,
            value: LOGIN_SECRET.as_bytes().to_vec(),
        };
        let out = self.apply_owner(gate, Name::new("secret.put"), encode(&args));
        let done: secret_verb::PutDone = postcard::from_bytes(&out).expect("put done");
        (done.secret, account)
    }

    fn set_server(
        &mut self,
        gate: &mut Gate,
        key: Name,
        port: u16,
        login: Option<(SecretId, Id)>,
        socket: Option<SocketTerms>,
    ) {
        let mut entry = BTreeMap::from([
            (
                "url".to_string(),
                Value::Text(format!("https://{SERVER_NAME}:{port}{BASE_PATH}")),
            ),
            ("transport".to_string(), Value::Text("sse".to_string())),
        ]);
        if let Some((sec, acct)) = login {
            entry.insert("login".to_string(), Value::Text(sec.0.to_hex()));
            entry.insert("account".to_string(), Value::Text(acct.to_hex()));
        }
        if let Some(terms) = socket {
            entry.insert("socket".to_string(), terms.value());
        }
        let slot = SlotValue {
            key,
            place: SettingPlace::Vault,
            value: Value::Map(BTreeMap::from([(
                ENTRY_NAME.to_string(),
                Value::Map(entry),
            )])),
        };
        self.apply_owner(gate, Name::new("setting.set"), encode(&slot));
    }

    fn set_budget_cap(&mut self, gate: &mut Gate, cap: u64) {
        let owner = gate.first_person().unwrap().0;
        self.clock += 10;
        let change = policy::Change {
            source: format!("cap-{}", self.clock),
            place: place(),
            revision: 1,
            replaces: None,
            words: "cap".into(),
            spoken_at: Moment(self.clock),
            limits: vec![policy::Limit {
                scope: policy::Scope {
                    line: policy::LineKey {
                        provider: ENTRY_NAME.into(),
                        payer: owner,
                        class: policy::Class::Credit,
                        unit: UNIT,
                    },
                    place: place(),
                    account: None,
                    person: None,
                    tree: None,
                    project: None,
                    purpose: None,
                },
                aliases: Vec::new(),
                owner,
                kind: policy::Kind::Ceiling,
                from: Moment(1),
                until: Moment(10_000_000),
                zone: "UTC".into(),
                windows: Vec::new(),
                cap,
                max_price: None,
                slots: None,
                permission: id("perm"),
            }],
        };
        self.apply_owner(gate, CHANGE_LIMITS, encode(&change));
    }

    fn default_terms() -> SocketTerms {
        SocketTerms {
            rotate_ms: 30_000,
            lifetime_ms: 60_000,
            max_active: 2,
            stream_lanes: false,
        }
    }

    fn drive_until_done(
        &mut self,
        gate: &mut Gate,
        req: &CallReq,
        rx: Option<&live::Receiver>,
        max_wait: Duration,
    ) -> (CallAnswer, Vec<Vec<u8>>) {
        let start = Instant::now();
        let mut observed = Vec::new();
        while start.elapsed() < max_wait {
            self.clock += 10;
            let _ = gate.tick(at(self.clock), TickBudget::default());
            if let Some(r) = rx {
                observed.extend(r.drain());
            }
            let key = IntentKey {
                call: req.call,
                number: 0,
            };
            if core_gate::call::read_waiting(&gate.store_snapshot(), &key.awaited()).is_some() {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            let ans = gate.call(req.clone(), at(self.clock));
            if !matches!(ans, CallAnswer::Held { .. }) {
                if let Some(r) = rx {
                    observed.extend(r.drain());
                }
                return (ans, observed);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("duplex call did not finish within {max_wait:?}");
    }
}

// -----------------------------------------------------------------------------------------------
// 1. Exact public test required by done.sh: `admitted_exchange`
// -----------------------------------------------------------------------------------------------

#[test]
fn admitted_exchange() {
    let ca = TestCa::new(SERVER_NAME);
    let server = WsServer::start(Arc::clone(&ca.server_config), ServerBehavior::TwoWayWarm);
    let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
    let login = h.put_login(&mut gate, server.port(), EXCHANGE);
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some(login),
        Some(Harness::default_terms()),
    );

    let args = ExchangeArgs {
        prompt: "hello-duplex".into(),
        fallback: Fallback::None,
        predecessor: None,
        cursor_to_leave: Some(b"cur-admitted".to_vec()),
        raw_override: None,
    };
    h.clock += 10;
    let req = h.owner_req(&gate, EXCHANGE, encode(&args));
    let (first_ans, rx) = live::call_observing(&mut gate, req.clone(), at(h.clock), at(h.clock));
    assert!(matches!(first_ans, CallAnswer::Held { .. }));
    let rx = rx.expect("observed duplex call must receive live preview receiver");

    // Verify durable admission persisted before any I/O.
    let key = IntentKey {
        call: req.call,
        number: 0,
    };
    assert!(read_intent(&gate.store_snapshot(), &key).unwrap().is_some());

    let (final_ans, progress) =
        h.drive_until_done(&mut gate, &req, Some(&rx), Duration::from_secs(10));
    let CallAnswer::Done { output, .. } = final_ans else {
        panic!("expected Done, got {final_ans:?}");
    };
    let result: ExchangeResult = postcard::from_bytes(&output).expect("exchange result");
    match &result.outcome {
        DuplexOutcome::Terminal(done) => {
            let text = String::from_utf8_lossy(&done.answer);
            assert!(
                text.contains("ok:OPEN|reused=false|cursor=none|prompt=hello-duplex:REPLY:1-1"),
                "unexpected final answer: {text}"
            );
            assert_eq!(done.reported.usage.unwrap().input_tokens, 5);
            assert_eq!(done.reported.usage.unwrap().output_tokens, 7);
        }
        other => panic!("expected Terminal outcome, got {other:?}"),
    }

    // Verify live cleaned progress arrived in order.
    let prog_strings: Vec<String> = progress
        .iter()
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect();
    assert!(
        prog_strings
            .iter()
            .any(|p| p.starts_with("opened:reused=false"))
    );
    assert!(prog_strings.iter().any(|p| p == "progress:CHALLENGE:1-1"));
    assert!(prog_strings.iter().any(|p| p.starts_with("final:ok:")));

    // Verify server saw exact admitted destination + placed Bearer login header + two-way messages.
    let upgrades = server.upgrades.lock().unwrap().clone();
    assert_eq!(upgrades.len(), 1);
    assert_eq!(upgrades[0].path, format!("{BASE_PATH}{SUFFIX_PATH}"));
    assert_eq!(
        upgrades[0].authorization.as_deref(),
        Some("Bearer tok-standin-secret-0001")
    );
    assert_eq!(server.received.lock().unwrap().len(), 2);

    // Verify Line hold was settled and zero secret bytes were written anywhere in the Store.
    let reading = gate
        .read_metered(key.sent_under(), at(h.clock))
        .unwrap()
        .expect("metered reading");
    assert_eq!(reading.stage, meter::Stage::Settled);
    for (_, row) in gate.store_snapshot().raw_rows() {
        assert!(
            !row.body
                .windows(LOGIN_SECRET.len())
                .any(|w| w == LOGIN_SECRET.as_bytes()),
            "secret leaked into store row {}",
            row.kind
        );
    }
}

// -----------------------------------------------------------------------------------------------
// 2. Credential stripping: single-message strip + cross-message split withholding
// -----------------------------------------------------------------------------------------------

#[test]
fn credential_stripping_single_and_cross_message() {
    // Part A: Single-message echo of placed login is stripped before reaching codec/progress/answer.
    {
        let ca = TestCa::new(SERVER_NAME);
        let server = WsServer::start(
            Arc::clone(&ca.server_config),
            ServerBehavior::EchoSingleSecret,
        );
        let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
        let login = h.put_login(&mut gate, server.port(), EXCHANGE);
        h.set_server(
            &mut gate,
            SERVERS,
            server.port(),
            Some(login),
            Some(Harness::default_terms()),
        );
        let args = ExchangeArgs {
            prompt: "strip-single".into(),
            fallback: Fallback::None,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        };
        h.clock += 10;
        let req = h.owner_req(&gate, EXCHANGE, encode(&args));
        let (_, rx) = live::call_observing(&mut gate, req.clone(), at(h.clock), at(h.clock));
        let (ans, progress) =
            h.drive_until_done(&mut gate, &req, rx.as_ref(), Duration::from_secs(10));
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected Done, got {ans:?}");
        };
        let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
        let DuplexOutcome::Terminal(done) = res.outcome else {
            panic!("expected Terminal, got {:?}", res.outcome);
        };
        let answer_str = String::from_utf8_lossy(&done.answer);
        assert!(
            !answer_str.contains(LOGIN_SECRET),
            "secret leaked: {answer_str}"
        );
        assert!(
            answer_str.contains("[redacted]"),
            "expected [redacted]: {answer_str}"
        );
        for ev in &progress {
            assert!(
                !ev.windows(LOGIN_SECRET.len())
                    .any(|w| w == LOGIN_SECRET.as_bytes())
            );
        }
        for step in h.probe.steps_seen.lock().unwrap().iter() {
            assert!(!step.contains(LOGIN_SECRET), "secret reached codec: {step}");
        }
    }

    // Part B: Cross-message split credential is detected and withheld -> Outcome::Unknown.
    {
        let (head, tail) = LOGIN_SECRET.split_at(11);
        let ca = TestCa::new(SERVER_NAME);
        let server = WsServer::start(
            Arc::clone(&ca.server_config),
            ServerBehavior::SplitSecretAcrossMessages,
        );
        let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
        let login = h.put_login(&mut gate, server.port(), EXCHANGE);
        h.set_server(
            &mut gate,
            SERVERS,
            server.port(),
            Some(login),
            Some(Harness::default_terms()),
        );
        let args = ExchangeArgs {
            prompt: "strip-cross".into(),
            fallback: Fallback::None,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        };
        h.clock += 10;
        let req = h.owner_req(&gate, EXCHANGE, encode(&args));
        let (_, rx) = live::call_observing(&mut gate, req.clone(), at(h.clock), at(h.clock));
        let (ans, progress) =
            h.drive_until_done(&mut gate, &req, rx.as_ref(), Duration::from_secs(10));
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected Done, got {ans:?}");
        };
        let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
        assert_eq!(res.outcome, DuplexOutcome::Unknown);

        // Verify the server received both OPEN and REPLY so message 2 (`<tail>-done`) was sent.
        let server_msgs = server.received.lock().unwrap().clone();
        assert_eq!(
            server_msgs.len(),
            2,
            "expected OPEN + REPLY roundtrip before split message 2: {server_msgs:?}"
        );
        assert_eq!(server_msgs[1], format!("REPLY:{head}"));

        // `clean_inbound_message` must block message 2 BEFORE it ever reaches `session_step`.
        let steps = h.probe.steps_seen.lock().unwrap().clone();
        assert!(
            steps.iter().any(|s| s == &format!("CHALLENGE:{head}")),
            "expected message 1 to reach session_step: {steps:?}"
        );
        assert!(
            !steps.iter().any(|s| s.contains(tail)),
            "message 2 containing secret tail reached session_step instead of being blocked by clean_inbound_message: {steps:?}"
        );
        let joined_steps = steps.join("");
        assert!(
            !joined_steps.contains(LOGIN_SECRET),
            "split secret reached codec: {joined_steps}"
        );

        // Live progress must never leak the secret or either split half across events.
        let joined_progress: Vec<u8> = progress.iter().flatten().copied().collect();
        for needle in [LOGIN_SECRET.as_bytes(), tail.as_bytes(), head.as_bytes()] {
            assert!(
                !joined_progress.windows(needle.len()).any(|w| w == needle),
                "split secret fragment leaked in live progress: {:?}",
                String::from_utf8_lossy(&joined_progress)
            );
        }
    }
}

// -----------------------------------------------------------------------------------------------
// 3. Warm socket reuse, cursor handoff, and scope isolation
// -----------------------------------------------------------------------------------------------

#[test]
fn warm_socket_reuse_cursor_handoff_and_scope_isolation() {
    let ca = TestCa::new(SERVER_NAME);
    let server = WsServer::start(Arc::clone(&ca.server_config), ServerBehavior::TwoWayWarm);
    let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
    let login = h.put_login(&mut gate, server.port(), EXCHANGE);
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some(login),
        Some(Harness::default_terms()),
    );

    // One run (`TWO_TURNS`) makes two sequential awaited duplex calls sharing the same run scope.
    let two = TwoTurnsArgs {
        first_prompt: "turn-one".into(),
        second_prompt: "turn-two".into(),
    };
    h.clock += 10;
    let req = h.owner_req(&gate, TWO_TURNS, encode(&two));
    assert!(matches!(
        gate.call(req.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));
    let (ans, _) = h.drive_until_done(&mut gate, &req, None, Duration::from_secs(10));
    let CallAnswer::Done { output, .. } = ans else {
        panic!("expected Done, got {ans:?}");
    };
    let (first, second): (ExchangeResult, ExchangeResult) =
        postcard::from_bytes(&output).expect("two turn results");
    let DuplexOutcome::Terminal(f1) = first.outcome else {
        panic!("first failed: {:?}", first.outcome);
    };
    let DuplexOutcome::Terminal(f2) = second.outcome else {
        panic!("second failed: {:?}", second.outcome);
    };
    let t1 = String::from_utf8_lossy(&f1.answer);
    let t2 = String::from_utf8_lossy(&f2.answer);
    assert!(
        t1.contains("reused=false|cursor=none|prompt=turn-one"),
        "{t1}"
    );
    assert!(
        t2.contains("reused=true|cursor=cur-turn-1|prompt=turn-two"),
        "second turn should reuse warm socket and receive turn-1 cursor: {t2}"
    );
    assert_eq!(
        server.accept_count(),
        1,
        "two turns in one run must share ONE upgraded WebSocket connection"
    );

    // A separate run must NOT reuse the previous run's socket or cursor!
    let other_args = ExchangeArgs {
        prompt: "other-run".into(),
        fallback: Fallback::None,
        predecessor: Some(second.act),
        cursor_to_leave: None,
        raw_override: None,
    };
    h.clock += 10;
    let req2 = h.owner_req(&gate, EXCHANGE, encode(&other_args));
    assert!(matches!(
        gate.call(req2.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));
    let (ans2, _) = h.drive_until_done(&mut gate, &req2, None, Duration::from_secs(10));
    let CallAnswer::Done { output: out2, .. } = ans2 else {
        panic!("expected Done, got {ans2:?}");
    };
    let other: ExchangeResult = postcard::from_bytes(&out2).unwrap();
    let DuplexOutcome::Terminal(f_other) = other.outcome else {
        panic!("other failed: {:?}", other.outcome);
    };
    let t_other = String::from_utf8_lossy(&f_other.answer);
    assert!(
        t_other.contains("reused=false|cursor=none|prompt=other-run"),
        "separate run must not share socket or cursor: {t_other}"
    );
    assert_eq!(server.accept_count(), 2);
}

// -----------------------------------------------------------------------------------------------
// 4. Reject malformed descriptor, missing SocketTerms, changed binding, revoked login,
//    mid-exchange revocation, and policy denial without HTTP detour
// -----------------------------------------------------------------------------------------------

#[test]
fn rejects_malformed_binding_change_revocation_and_policy_denial_before_io() {
    let ca = TestCa::new(SERVER_NAME);
    let server = WsServer::start(Arc::clone(&ca.server_config), ServerBehavior::TwoWayWarm);
    let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
    let (sec_id, acct) = h.put_login(&mut gate, server.port(), EXCHANGE);

    // A: Malformed duplex descriptor refused before intent / I/O.
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some((sec_id, acct)),
        Some(Harness::default_terms()),
    );
    let bad_args = ExchangeArgs {
        prompt: "bad".into(),
        fallback: Fallback::Http,
        predecessor: None,
        cursor_to_leave: None,
        raw_override: Some(b"\0duplex-frame.1\0corrupted".to_vec()),
    };
    h.clock += 10;
    let req_bad = h.owner_req(&gate, EXCHANGE, encode(&bad_args));
    match gate.call(req_bad, at(h.clock)) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, duplex::words::DESCRIPTOR);
        }
        other => panic!("expected Refused for malformed descriptor, got {other:?}"),
    }
    assert_eq!(server.accept_count(), 0);
    assert_eq!(h.http_starts.load(Ordering::SeqCst), 0);

    // B: Endpoint with NO SocketTerms refused before I/O (route bytes alone give no socket authority).
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some((sec_id, acct)),
        None,
    );
    let req_no_terms = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "no-terms".into(),
            fallback: Fallback::Http,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    match gate.call(req_no_terms, at(h.clock)) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_gate::effect::words::REQUEST_NOT_DECLARED);
        }
        other => panic!("expected Refused without SocketTerms, got {other:?}"),
    }
    assert_eq!(server.accept_count(), 0);
    assert_eq!(h.http_starts.load(Ordering::SeqCst), 0);

    // C: Changed binding between prepare and launch -> refused before I/O, NO HTTP detour!
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some((sec_id, acct)),
        Some(Harness::default_terms()),
    );
    let req_changed = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "binding-change".into(),
            fallback: Fallback::Http,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req_changed.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));
    // Mutate SocketTerms before tick launches the send!
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some((sec_id, acct)),
        Some(SocketTerms {
            rotate_ms: 10_000,
            lifetime_ms: 20_000,
            max_active: 1,
            stream_lanes: false,
        }),
    );
    let (ans_changed, _) =
        h.drive_until_done(&mut gate, &req_changed, None, Duration::from_secs(5));
    let CallAnswer::Done { output, .. } = ans_changed else {
        panic!("expected Done with Unavailable outcome, got {ans_changed:?}");
    };
    let res_changed: ExchangeResult = postcard::from_bytes(&output).unwrap();
    assert!(
        matches!(res_changed.outcome, DuplexOutcome::Unavailable { .. }),
        "expected Unavailable on changed binding, got {:?}",
        res_changed.outcome
    );
    assert_eq!(server.accept_count(), 0, "must reject before any I/O");
    assert_eq!(
        h.http_starts.load(Ordering::SeqCst),
        0,
        "must NOT detour to HTTP on binding failure"
    );

    // D: Policy denial (budget cap below quote) with Fallback::Http -> policy hold, ZERO I/O, ZERO HTTP detour!
    h.set_budget_cap(&mut gate, QUOTE_AMOUNT - 1);
    let req_denied = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "policy-denied".into(),
            fallback: Fallback::Http,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req_denied.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));
    // Tick several times; policy hold must NOT launch duplex or HTTP.
    for _ in 0..5 {
        h.clock += 10;
        let _ = gate.tick(at(h.clock), TickBudget::default());
    }
    assert_eq!(server.accept_count(), 0);
    assert_eq!(h.http_starts.load(Ordering::SeqCst), 0);

    // E: Revoked login before I/O -> refused before any I/O.
    h.set_budget_cap(&mut gate, 10_000);
    h.apply_owner(
        &mut gate,
        secret_verb::TAKE_BACK,
        encode(&secret_verb::SecretArgs { secret: sec_id }),
    );
    let req_revoked = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "revoked-login".into(),
            fallback: Fallback::Http,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req_revoked, at(h.clock)),
        CallAnswer::Refused { .. }
    ));
    assert_eq!(server.accept_count(), 0);
    assert_eq!(h.http_starts.load(Ordering::SeqCst), 0);
}

#[test]
fn mid_exchange_revocation_blocks_subsequent_response() {
    let ca = TestCa::new(SERVER_NAME);
    let (ch_tx, ch_rx) = mpsc::channel();
    let (rel_tx, rel_rx) = mpsc::channel();
    let server = WsServer::start(
        Arc::clone(&ca.server_config),
        ServerBehavior::GatedMidExchange {
            challenge_sent: Arc::new(Mutex::new(Some(ch_tx))),
            release_final: Arc::new(Mutex::new(Some(rel_rx))),
        },
    );
    let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
    let (sec_id, acct) = h.put_login(&mut gate, server.port(), EXCHANGE);
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some((sec_id, acct)),
        Some(Harness::default_terms()),
    );

    let req = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "mid-revoke".into(),
            fallback: Fallback::Http,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));

    // Pump until server has received client's REPLY to CHALLENGE:mid.
    let deadline = Instant::now() + Duration::from_secs(10);
    while ch_rx.try_recv().is_err() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for challenge roundtrip"
        );
        h.clock += 10;
        let _ = gate.tick(at(h.clock), TickBudget::default());
        std::thread::sleep(Duration::from_millis(10));
    }

    // Revoke the login mid-exchange BEFORE releasing FINAL!
    h.apply_owner(
        &mut gate,
        secret_verb::TAKE_BACK,
        encode(&secret_verb::SecretArgs { secret: sec_id }),
    );
    let _ = rel_tx.send(());

    let (ans, _) = h.drive_until_done(&mut gate, &req, None, Duration::from_secs(10));
    let CallAnswer::Done { output, .. } = ans else {
        panic!("expected Done, got {ans:?}");
    };
    let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
    assert_eq!(res.outcome, DuplexOutcome::Unknown);
    assert!(
        !h.probe
            .steps_seen
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.contains("should-never-deliver")),
        "mid-exchange response must NOT be delivered after revocation"
    );
    assert_eq!(h.http_starts.load(Ordering::SeqCst), 0);
}

// -----------------------------------------------------------------------------------------------
// 5. Unmodified host/body default closed + pre-create HTTP fallback + cut after send + bad TLS
// -----------------------------------------------------------------------------------------------

#[test]
fn unmodified_defaults_pre_create_fallback_and_cut_after_send() {
    // Part A: Unmodified host port defaults CLOSED (gate.not_available_here).
    // With Fallback::None -> Unavailable and Line hold returned.
    // With Fallback::Http -> falls back cleanly to start_named and returns Terminal.
    {
        let (mut h, gate) = Harness::new(Vec::new());
        drop(gate);
        let mut gate = h.open_gate(true);
        let login = h.put_login(&mut gate, 443, EXCHANGE);
        h.set_server(
            &mut gate,
            SERVERS,
            443,
            Some(login),
            Some(Harness::default_terms()),
        );

        let req_no_fb = h.owner_req(
            &gate,
            EXCHANGE,
            encode(&ExchangeArgs {
                prompt: "unmodified-no-fb".into(),
                fallback: Fallback::None,
                predecessor: None,
                cursor_to_leave: None,
                raw_override: None,
            }),
        );
        h.clock += 10;
        assert!(matches!(
            gate.call(req_no_fb.clone(), at(h.clock)),
            CallAnswer::Held { .. }
        ));
        let (ans, _) = h.drive_until_done(&mut gate, &req_no_fb, None, Duration::from_secs(5));
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected Done, got {ans:?}");
        };
        let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
        assert_eq!(
            res.outcome,
            DuplexOutcome::Unavailable {
                word: core_gate::words::NOT_AVAILABLE_HERE,
            }
        );
        assert_eq!(h.http_starts.load(Ordering::SeqCst), 0);
        let key = IntentKey {
            call: req_no_fb.call,
            number: 0,
        };
        assert_eq!(
            gate.read_metered(key.sent_under(), at(h.clock))
                .unwrap()
                .unwrap()
                .stage,
            meter::Stage::Returned
        );

        // Now with Fallback::Http -> single fallback to start_named!
        let req_fb = h.owner_req(
            &gate,
            EXCHANGE,
            encode(&ExchangeArgs {
                prompt: "unmodified-fb".into(),
                fallback: Fallback::Http,
                predecessor: None,
                cursor_to_leave: None,
                raw_override: None,
            }),
        );
        h.clock += 10;
        assert!(matches!(
            gate.call(req_fb.clone(), at(h.clock)),
            CallAnswer::Held { .. }
        ));
        let (ans_fb, _) = h.drive_until_done(&mut gate, &req_fb, None, Duration::from_secs(5));
        let CallAnswer::Done { output, .. } = ans_fb else {
            panic!("expected Done, got {ans_fb:?}");
        };
        let res_fb: ExchangeResult = postcard::from_bytes(&output).unwrap();
        match res_fb.outcome {
            DuplexOutcome::Terminal(done) => assert_eq!(done.answer, b"http-fallback-ok"),
            other => panic!("expected Terminal via HTTP fallback, got {other:?}"),
        }
        assert_eq!(h.http_starts.load(Ordering::SeqCst), 1);
    }

    // Part B: Unmodified CompiledBody defaults session_step to UNSUPPORTED (returns hold, sends nothing).
    {
        let ca = TestCa::new(SERVER_NAME);
        let server = WsServer::start(Arc::clone(&ca.server_config), ServerBehavior::TwoWayWarm);
        let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
        let login = h.put_login(&mut gate, server.port(), UNSUPPORTED_VERB);
        h.set_server(
            &mut gate,
            UNSUPPORTED_SERVERS,
            server.port(),
            Some(login),
            Some(Harness::default_terms()),
        );
        let req = h.owner_req(
            &gate,
            UNSUPPORTED_VERB,
            encode(&ExchangeArgs {
                prompt: "unsupported-body".into(),
                fallback: Fallback::None,
                predecessor: None,
                cursor_to_leave: None,
                raw_override: None,
            }),
        );
        h.clock += 10;
        assert!(matches!(
            gate.call(req.clone(), at(h.clock)),
            CallAnswer::Held { .. }
        ));
        let (ans, _) = h.drive_until_done(&mut gate, &req, None, Duration::from_secs(10));
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected Done, got {ans:?}");
        };
        let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
        assert_eq!(
            res.outcome,
            DuplexOutcome::Unavailable {
                word: duplex::words::UNSUPPORTED,
            }
        );
        assert!(server.received.lock().unwrap().is_empty());
        let key = IntentKey {
            call: req.call,
            number: 0,
        };
        assert_eq!(
            gate.read_metered(key.sent_under(), at(h.clock))
                .unwrap()
                .unwrap()
                .stage,
            meter::Stage::Returned
        );
    }

    // Part C: Untrusted TLS certificate fails pre-create (Unavailable, zero upgrade bytes sent).
    {
        let server_ca = TestCa::new(SERVER_NAME);
        let other_ca = TestCa::new(SERVER_NAME);
        let server = WsServer::start(
            Arc::clone(&server_ca.server_config),
            ServerBehavior::TwoWayWarm,
        );
        // Host trusts ONLY other_ca, NOT server_ca!
        let (mut h, mut gate) = Harness::new(vec![other_ca.root_der.clone()]);
        let login = h.put_login(&mut gate, server.port(), EXCHANGE);
        h.set_server(
            &mut gate,
            SERVERS,
            server.port(),
            Some(login),
            Some(Harness::default_terms()),
        );
        let req = h.owner_req(
            &gate,
            EXCHANGE,
            encode(&ExchangeArgs {
                prompt: "bad-tls".into(),
                fallback: Fallback::None,
                predecessor: None,
                cursor_to_leave: None,
                raw_override: None,
            }),
        );
        h.clock += 10;
        assert!(matches!(
            gate.call(req.clone(), at(h.clock)),
            CallAnswer::Held { .. }
        ));
        let (ans, _) = h.drive_until_done(&mut gate, &req, None, Duration::from_secs(10));
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected Done, got {ans:?}");
        };
        let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
        assert!(matches!(res.outcome, DuplexOutcome::Unavailable { .. }));
        assert!(server.upgrades.lock().unwrap().is_empty());
    }

    // Part D: Server hard-drops TCP AFTER client sent OPEN (even with Fallback::Http) ->
    // CutAfterSend, ZERO HTTP fallback, ZERO retry, meter stays Unknown.
    {
        let ca = TestCa::new(SERVER_NAME);
        let server = WsServer::start(Arc::clone(&ca.server_config), ServerBehavior::DropAfterOpen);
        let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
        let login = h.put_login(&mut gate, server.port(), EXCHANGE);
        h.set_server(
            &mut gate,
            SERVERS,
            server.port(),
            Some(login),
            Some(Harness::default_terms()),
        );
        let req = h.owner_req(
            &gate,
            EXCHANGE,
            encode(&ExchangeArgs {
                prompt: "cut-after-send".into(),
                fallback: Fallback::Http,
                predecessor: None,
                cursor_to_leave: None,
                raw_override: None,
            }),
        );
        h.clock += 10;
        assert!(matches!(
            gate.call(req.clone(), at(h.clock)),
            CallAnswer::Held { .. }
        ));
        let (ans, _) = h.drive_until_done(&mut gate, &req, None, Duration::from_secs(10));
        let CallAnswer::Done { output, .. } = ans else {
            panic!("expected Done, got {ans:?}");
        };
        let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
        assert_eq!(
            res.outcome,
            DuplexOutcome::CutAfterSend {
                word: duplex::words::CUT_AFTER_SEND,
            }
        );
        assert_eq!(server.accept_count(), 1, "must NOT retry");
        assert_eq!(
            h.http_starts.load(Ordering::SeqCst),
            0,
            "must NOT fall back to HTTP after possible send"
        );
        let key = IntentKey {
            call: req.call,
            number: 0,
        };
        assert_eq!(
            gate.read_metered(key.sent_under(), at(h.clock))
                .unwrap()
                .unwrap()
                .stage,
            meter::Stage::Unknown
        );
    }
}

// -----------------------------------------------------------------------------------------------
// 6. Per-call abort isolates sibling + Gate shutdown closes live sockets
// -----------------------------------------------------------------------------------------------

#[test]
fn per_call_abort_isolates_sibling_and_shutdown_closes_sockets() {
    let ca = TestCa::new(SERVER_NAME);
    let (opened_tx, opened_rx) = mpsc::channel();
    let (closed_tx, closed_rx) = mpsc::channel();
    let (rel_b_tx, rel_b_rx) = mpsc::channel();
    let release_map = Arc::new(Mutex::new(BTreeMap::from([(2usize, rel_b_rx)])));
    let server = WsServer::start(
        Arc::clone(&ca.server_config),
        ServerBehavior::HoldAfterOpen {
            opened_tx,
            closed_tx,
            release_rx: release_map,
        },
    );
    let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
    let login = h.put_login(&mut gate, server.port(), EXCHANGE);
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some(login),
        Some(Harness::default_terms()),
    );

    // Start Call A and let it open (conn_id 1).
    let req_a = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "call-a".into(),
            fallback: Fallback::None,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req_a.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));
    let deadline = Instant::now() + Duration::from_secs(10);
    while opened_rx.try_recv().is_err() {
        assert!(Instant::now() < deadline);
        h.clock += 10;
        let _ = gate.tick(at(h.clock), TickBudget::default());
        std::thread::sleep(Duration::from_millis(10));
    }

    // Start Call B and let it open (conn_id 2).
    let req_b = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "call-b".into(),
            fallback: Fallback::None,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req_b.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));
    while opened_rx.try_recv().is_err() {
        assert!(Instant::now() < deadline);
        h.clock += 10;
        let _ = gate.tick(at(h.clock), TickBudget::default());
        std::thread::sleep(Duration::from_millis(10));
    }

    // Cancel ONLY Call A!
    h.clock += 10;
    let cancelled = gate
        .cancel_duplex(req_a.call, at(h.clock))
        .expect("cancel call a");
    assert!(cancelled.is_some());
    assert_eq!(
        closed_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("conn 1 closed"),
        1
    );

    // Call A finishes with Outcome::Cancelled.
    let (ans_a, _) = h.drive_until_done(&mut gate, &req_a, None, Duration::from_secs(5));
    let CallAnswer::Done { output: out_a, .. } = ans_a else {
        panic!("expected Done for cancelled call A, got {ans_a:?}");
    };
    let res_a: ExchangeResult = postcard::from_bytes(&out_a).unwrap();
    assert_eq!(
        res_a.outcome,
        DuplexOutcome::Cancelled {
            word: duplex::words::CANCELLED,
        }
    );

    // Release Call B — Call B must complete cleanly with Outcome::Terminal undisturbed!
    rel_b_tx.send("sibling-ok".into()).unwrap();
    let (ans_b, _) = h.drive_until_done(&mut gate, &req_b, None, Duration::from_secs(5));
    let CallAnswer::Done { output: out_b, .. } = ans_b else {
        panic!("expected Done for sibling call B, got {ans_b:?}");
    };
    let res_b: ExchangeResult = postcard::from_bytes(&out_b).unwrap();
    match res_b.outcome {
        DuplexOutcome::Terminal(done) => assert_eq!(done.answer, b"sibling-ok"),
        other => panic!("sibling call B failed: {other:?}"),
    }

    // Now start Call C, wait for it to open (conn_id 3), then shut down Gate (`drop(gate)`):
    // server must observe TCP close promptly!
    let req_c = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "call-c-shutdown".into(),
            fallback: Fallback::None,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req_c, at(h.clock)),
        CallAnswer::Held { .. }
    ));
    while opened_rx.try_recv().is_err() {
        assert!(Instant::now() < deadline);
        h.clock += 10;
        let _ = gate.tick(at(h.clock), TickBudget::default());
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(gate);
    // Drain closed notifications until conn 3 arrives.
    let mut saw_conn_3 = false;
    let close_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < close_deadline {
        if let Ok(cid) = closed_rx.recv_timeout(Duration::from_millis(200))
            && cid == 3
        {
            saw_conn_3 = true;
            break;
        }
    }
    assert!(saw_conn_3, "Gate drop must close active duplex sockets");
}

// -----------------------------------------------------------------------------------------------
// 7. Crash recovery after launch marks Unknown without replay
// -----------------------------------------------------------------------------------------------

#[test]
fn crash_recovery_after_launch_marks_unknown_without_replay() {
    let ca = TestCa::new(SERVER_NAME);
    let (opened_tx, opened_rx) = mpsc::channel();
    let (closed_tx, _closed_rx) = mpsc::channel();
    let server = WsServer::start(
        Arc::clone(&ca.server_config),
        ServerBehavior::HoldAfterOpen {
            opened_tx,
            closed_tx,
            release_rx: Arc::new(Mutex::new(BTreeMap::new())),
        },
    );
    let (mut h, mut gate) = Harness::new(vec![ca.root_der.clone()]);
    let login = h.put_login(&mut gate, server.port(), EXCHANGE);
    h.set_server(
        &mut gate,
        SERVERS,
        server.port(),
        Some(login),
        Some(Harness::default_terms()),
    );

    let req = h.owner_req(
        &gate,
        EXCHANGE,
        encode(&ExchangeArgs {
            prompt: "crash-in-flight".into(),
            fallback: Fallback::Http,
            predecessor: None,
            cursor_to_leave: None,
            raw_override: None,
        }),
    );
    h.clock += 10;
    assert!(matches!(
        gate.call(req.clone(), at(h.clock)),
        CallAnswer::Held { .. }
    ));

    // Wait until the request launched and reached the server.
    let deadline = Instant::now() + Duration::from_secs(10);
    while opened_rx.try_recv().is_err() {
        assert!(Instant::now() < deadline);
        h.clock += 10;
        let _ = gate.tick(at(h.clock), TickBudget::default());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server.accept_count(), 1);

    // Crash: drop Gate abruptly before any answer arrives, then reopen a fresh Gate!
    drop(gate);
    let mut reopened = h.open_gate(false);

    let (ans, _) = h.drive_until_done(&mut reopened, &req, None, Duration::from_secs(5));
    let CallAnswer::Done { output, .. } = ans else {
        panic!("expected Done after crash recovery, got {ans:?}");
    };
    let res: ExchangeResult = postcard::from_bytes(&output).unwrap();
    assert_eq!(res.outcome, DuplexOutcome::Unknown);
    assert_eq!(
        server.accept_count(),
        1,
        "crash recovery must NEVER replay an already-launched duplex send"
    );
    assert_eq!(
        h.http_starts.load(Ordering::SeqCst),
        0,
        "crash recovery must NEVER fall back to HTTP"
    );
    let key = IntentKey {
        call: req.call,
        number: 0,
    };
    assert_eq!(
        reopened
            .read_metered(key.sent_under(), at(h.clock))
            .unwrap()
            .unwrap()
            .stage,
        meter::Stage::Unknown
    );
}

// -----------------------------------------------------------------------------------------------
// 7b. Correlated socket (`stream_lanes: true`): per-call deadline expiry isolates healthy sibling
// -----------------------------------------------------------------------------------------------

#[test]
fn correlated_socket_deadline_isolates_sibling_call() {
    let ca = TestCa::new(SERVER_NAME);
    let server = WsServer::start(
        Arc::clone(&ca.server_config),
        ServerBehavior::FragmentedCorrelated,
    );
    let http = HttpPort::new(Network {
        leads_to: BTreeMap::new(),
        deadline: Duration::from_secs(15),
        largest_answer: 128 * 1024,
        more_trusted_roots: vec![ca.root_der.clone()],
        resolver: Resolver::Fixed(
            [(
                SERVER_NAME.to_string(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            )]
            .into(),
        ),
    });

    let terms = SocketTerms {
        rotate_ms: 30_000,
        lifetime_ms: 60_000,
        max_active: 2,
        stream_lanes: true,
    };
    let entry_val = Value::Map(BTreeMap::from([
        (
            "url".to_string(),
            Value::Text(format!(
                "https://{SERVER_NAME}:{}{BASE_PATH}",
                server.port()
            )),
        ),
        ("transport".to_string(), Value::Text("sse".to_string())),
        ("socket".to_string(), terms.value()),
    ]));
    let endpoint = Endpoint::parse(&entry_val).expect("valid endpoint");
    let make_wire = |tag: &str, within_ms: u64| {
        encode(&WireRequest {
            act: id(tag),
            number: 0,
            destination: endpoint.host.clone(),
            method: "POST".into(),
            path: endpoint.path(SUFFIX_PATH).expect("valid path"),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: Vec::new(),
            is_look_up: false,
            within_ms: Some(within_ms),
        })
    };

    const GENERATION: u64 = 42;
    fn poll_for(
        conn: &mut Box<dyn DuplexConnection>,
        timeout: Duration,
        mut pred: impl FnMut(&DuplexEvent) -> bool,
    ) -> Vec<DuplexEvent> {
        let deadline = Instant::now() + timeout;
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            for ev in conn.poll() {
                let hit = pred(&ev);
                seen.push(ev);
                if hit {
                    return seen;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for duplex event; seen={seen:?}");
    }

    // Call B opens the correlated socket with a long deadline (10s).
    let mut conn_b = http
        .connect(
            &endpoint,
            GENERATION,
            id("sent-b"),
            64 * 1024,
            &make_wire("act-b", 10_000),
        )
        .expect("connect call B");
    let open_b = poll_for(&mut conn_b, Duration::from_secs(5), |ev| {
        matches!(
            ev,
            DuplexEvent::Open { reused: false } | DuplexEvent::End(_)
        )
    });
    assert!(
        open_b.contains(&DuplexEvent::Open { reused: false }),
        "expected Call B fresh Open, got {open_b:?}"
    );

    // Call A attaches to the SAME correlated socket with a short deadline (150ms).
    let mut conn_a = http
        .connect(
            &endpoint,
            GENERATION,
            id("sent-a"),
            64 * 1024,
            &make_wire("act-a", 150),
        )
        .expect("connect call A");
    let open_a = poll_for(&mut conn_a, Duration::from_secs(5), |ev| {
        matches!(ev, DuplexEvent::Open { reused: true } | DuplexEvent::End(_))
    });
    assert!(
        open_a.contains(&DuplexEvent::Open { reused: true }),
        "expected Call A reused Open on shared correlated socket, got {open_a:?}"
    );

    // Both calls send; server sends fragment 1 before Call A's 150ms deadline, sleeps 300ms
    // across Call A's deadline while `ws.read_step()` is mid-read, then sends fragment 2.
    conn_b
        .send(Message::Text("START_B".into()))
        .expect("send B");
    conn_a
        .send(Message::Text("START_A".into()))
        .expect("send A");

    let events_b = poll_for(&mut conn_b, Duration::from_secs(5), |ev| {
        matches!(ev, DuplexEvent::Message(_) | DuplexEvent::End(_))
    });
    assert!(
        events_b.contains(&DuplexEvent::Message(Message::Text("PART1-PART2".into()))),
        "healthy sibling Call B must receive full fragmented message after Call A expires; got {events_b:?}"
    );
    assert!(
        !events_b.iter().any(|ev| matches!(ev, DuplexEvent::End(_))),
        "healthy sibling Call B must not be ended when Call A expires; got {events_b:?}"
    );

    let events_a = poll_for(&mut conn_a, Duration::from_secs(5), |ev| {
        matches!(ev, DuplexEvent::End(_))
    });
    assert_eq!(
        events_a,
        vec![DuplexEvent::End(DuplexEnd::Cancelled)],
        "expired Call A must end with Cancelled and not receive post-deadline message"
    );
    conn_a.abort();

    // Attach another short-deadline Call C while socket is idle; let it expire on poll timeout.
    let mut conn_c = http
        .connect(
            &endpoint,
            GENERATION,
            id("sent-c"),
            64 * 1024,
            &make_wire("act-c", 100),
        )
        .expect("connect call C");
    let open_c = poll_for(&mut conn_c, Duration::from_secs(5), |ev| {
        matches!(ev, DuplexEvent::Open { reused: true } | DuplexEvent::End(_))
    });
    assert!(open_c.contains(&DuplexEvent::Open { reused: true }));
    let events_c = poll_for(&mut conn_c, Duration::from_secs(5), |ev| {
        matches!(ev, DuplexEvent::End(_))
    });
    assert_eq!(events_c, vec![DuplexEvent::End(DuplexEnd::Cancelled)]);
    conn_c.abort();

    // Call B must still send and receive on the exact same shared correlated socket!
    conn_b
        .send(Message::Text("FOLLOWUP_B".into()))
        .expect("send follow-up on healthy correlated socket");
    let followup_b = poll_for(&mut conn_b, Duration::from_secs(5), |ev| {
        matches!(ev, DuplexEvent::Message(_) | DuplexEvent::End(_))
    });
    assert_eq!(
        followup_b,
        vec![DuplexEvent::Message(Message::Text("REPLY_B".into()))],
        "correlated socket must remain open and usable for sibling Call B"
    );
    conn_b.finish();
    http.close_duplex(GENERATION);
    assert_eq!(
        server.accept_count(),
        1,
        "all correlated sibling calls must share ONE upgraded WebSocket without teardown"
    );
}

// -----------------------------------------------------------------------------------------------
// 8. Property tests (`proptest`) for duplex::Frame canonical encoding & corruption rejection
// -----------------------------------------------------------------------------------------------

proptest! {
    #[test]
    fn proptest_duplex_frame_roundtrip_and_strict_separation(
        max_steps in 1u16..=MAX_STEPS,
        max_bytes in 1u32..=MAX_MESSAGE_BYTES,
        fallback_http in any::<bool>(),
        state in prop::collection::vec(any::<u8>(), 0..128),
        body in prop::collection::vec(any::<u8>(), 0..128),
        junk in prop::collection::vec(any::<u8>(), 0..64),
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

        // Appending any non-empty junk to a valid frame must fail strictly with DESCRIPTOR.
        if !junk.is_empty() {
            let mut extended = encoded.clone();
            extended.extend_from_slice(&junk);
            let err = DuplexFrame::read(&extended).unwrap_err();
            prop_assert_eq!(err.word, duplex::words::DESCRIPTOR);
        }
    }
}
