//! End-to-end security proof for `seat-no-unpriced-way-out`:
//! Before Oneiron sends any model request or priced effect, require current authority for that
//! quote and a live, bounded take on the Line, all the way to the last in-memory recording host
//! port across all three exits (model routing's `call_port`, model wire's `send` / `send_named`,
//! and Gate's `send_on_started` -> `broker::send_beside` / `step/named.rs`).
//!
//! Uses fresh temporary homes and vaults apiece, real Gate and grants, a local executable stand-in
//! (fenced Python Code Mode and a local executable harness script), and in-memory recording
//! outside ports only (no live network, cash, device, provider, or house vault).

#[path = "../src/inference.rs"]
mod inference;

use core_gate::core_body::part_a::scope as core_scope;
use core_gate::core_body::part_a::setting::SET;
use core_gate::core_body::part_b::checkin::{self, AnswerArgs};
use core_gate::core_body::part_b::line::{LineArgs, LineSeen, READ as LINE_READ};
use core_gate::core_body::part_b::secret;
use core_gate::effect::{
    IntentKey, IntentOutcome, LookUp, OutsidePort, RequestFrame, SendOutcome, WireRequest,
    rows::read_intent,
};
use core_gate::host::named::{
    End as NamedEnd, Event as NamedEvent, Facts as NamedFacts, Issuer as NamedIssuer,
    IssuerFacts as NamedIssuerFacts, Job as NamedJob, Line as NamedLine, Verified as NamedVerified,
};
use core_gate::meter::{
    EgressDecision, EgressOutcome, Mode as MeterMode, Quote as MeterQuote, Reading,
    Stage as MeterStage, egress_decision_key,
};
use core_gate::{CallAnswer, CallId, ReadState, Times};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, pack_holder, powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::outside::named::{
    Endpoint, Frame as NamedFrame, Quote as NamedQuote, Reported as NamedReported,
    Transport as NamedTransport,
};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::runner::FENCE_IN_PROGRAM;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    EffectDecl, FarAnswer, HookOutcome, HookPoint, InnerCall, LoginUse, MoneyOut, PayerLine, Pin,
    PortCall, PortDecl, PortOperation, Quote as PackQuote, Reach as PortReach, Undo, VerbDecl,
    Version,
};
use host_home::linked;
use host_job_unit::{Backend, Cause, End as UnitEnd, Error as UnitError, Observation, Plan};
use host_node::fenced_code::FencedPython;
use host_node::outside::local_scope::{self, LocalScope, UNIT as SCOPE_UNIT, UnitSpec};
use pack_budget_presets::policy::{
    Change, Class, Entry, Kind, Limit, LineKey, Scope as PolicyScope, Snapshot,
};
use pack_code_mode::forms::{CodeSource, Execute, RunAnswer, RunState};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_gpu_jobs::forms as gpu_forms;
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu_verbs};
use pack_model_routing::forms::{
    AttemptAsked, Bind, CacheWindows, CallAnswered, CallAsked, CallKind, ChooseAsked, Chosen,
    FailureClass, Locality, LoginHandle, Message, Model, ModelAbility, ModelDescribed, OfferRow,
    PaidBy, Part, Prices, Provider, Role, RowsChanged,
};
use pack_model_routing::quote::{AtMost, largest_cost, output_tokens_at_most, settled_cost};
use pack_model_routing::{keys as model_keys, verbs as model_verbs, words as model_words};
use pack_model_wire::{Wire, keys as wire_keys};
use pack_notes::forms as note_forms;
use pack_tasks::forms as task_forms;
use proofs_host::{
    Build, KeyHandle, ProofKind, Reach, Reply, SettingPlace, Vault, decode, done, log_place,
    refused,
};
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};

const TAKE: u64 = 7;
const MODEL_NAME: &str = "egress-bud";
const SYNTHETIC_SECRET: &str = "syn-cred-egress-9f8e7d6c5b4a";
const CREDIT_UNIT: Name = Name::new("seat.egress.credit");
const SCHED_UNIT: Name = Name::new("seat.egress.sched_credit");
const CASH_UNIT: Name = Name::new("seat.egress.micro_usd");
const COMPUTE_UNIT: Name = Name::new("second");

const FIX_PACK: Name = Name::new("egressfix");
const FIX_PORT: Name = Name::new("egressfix.port");
const FIX_OP_SEND: Name = Name::new("egressfix.port.send");
const FIX_OP_METERED: Name = Name::new("egressfix.port.metered");
const FIX_FORM: Name = Name::new("egressfix.form");
const FIX_EFF: Name = Name::new("egressfix.eff");
const FIX_PAY_NO_HOLD: Name = Name::new("egressfix.pay_no_hold");
const FIX_PRICED_EFFECT: Name = Name::new("egressfix.priced_effect");
const FIX_METERED_NO_HOLD: Name = Name::new("egressfix.metered_no_hold");
const FIX_SCHED_JOB: Name = Name::new("egressfix.scheduled_send");
const FIX_SCHED_PRICE: Name = Name::new("egressfix.sched_price");
const FIX_COMPACT: Name = Name::new("egressfix.compact");
const FIX_HOST: &str = "pay.fixture.invalid";

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.seat_egress"), &[tag.as_bytes()])
}

fn world_place(tag: &str) -> Place {
    Place::whole_world(id(tag))
}

fn sub_place(world_tag: &str, facet_tag: &str) -> Place {
    Place {
        facet: Axis::One(id(facet_tag)),
        ..world_place(world_tag)
    }
}

fn text_part(s: &str) -> Part {
    Part::Text {
        text: s.into(),
        signature: None,
    }
}

fn chat_call(bind: Bind, prompt: &str) -> CallAsked {
    CallAsked {
        bind,
        messages: vec![Message {
            role: Role::User,
            parts: vec![text_part(prompt)],
        }],
        tools: vec![],
        params: [("max_output_tokens".into(), "64".into())].into(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    }
}

fn line_seen(v: &mut Vault, line: LineId) -> LineSeen {
    v.owner(LINE_READ, &LineArgs { line }, log_place())
}

fn times_now(v: &Vault) -> Times {
    let now = Moment(v.now());
    Times {
        authority: now,
        recording: now,
    }
}

fn read_meter(v: &mut Vault, effect: Id) -> Option<Reading> {
    let now = times_now(v);
    v.host().gate().read_metered(effect, now).unwrap()
}

fn open_decisions(v: &mut Vault, effect: Id) -> Vec<EgressDecision> {
    let now = times_now(v);
    v.host().gate().open_egress_decisions(effect, now).unwrap()
}

fn set_vault(v: &mut Vault, key: Name, value: Value) {
    let ans = v.set(None, key, value);
    v.done_or_confirmed(ans, &SET);
}

fn set_item_cap(v: &mut Vault, line: LineId, cap: i64) {
    let slot = core_gate::core_body::part_a::setting::SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&line),
        value: Value::Int(cap),
    };
    let ans = v.owner_answer(SET, &slot, log_place());
    v.done_or_confirmed(ans, &SET);
}

fn post_limits(
    v: &mut Vault,
    source: &str,
    place: Place,
    replaces: Option<&Entry>,
    limits: Vec<Limit>,
) -> Entry {
    let change = Change {
        source: source.into(),
        place,
        revision: replaces.map_or(1, |e| e.change.revision + 1),
        replaces: replaces.map(|e| e.signed.act),
        words: format!("signed limit {source}"),
        spoken_at: Moment(v.now()),
        limits,
    };
    v.owner(pack_budget_presets::verbs::LIMITS_CHANGE, &change, place)
}

fn credit_limit(
    provider: &str,
    payer: Id,
    place: Place,
    cap: u64,
    person: Option<Id>,
    tree: Option<Id>,
    slots: Option<u32>,
) -> Limit {
    Limit {
        scope: PolicyScope {
            line: LineKey {
                provider: provider.into(),
                payer,
                class: Class::Credit,
                unit: CREDIT_UNIT,
            },
            place,
            account: None,
            person,
            tree,
            project: None,
            purpose: None,
        },
        aliases: vec![],
        owner: payer,
        kind: Kind::Ceiling,
        from: Moment(1),
        until: Moment(1_000_000_000),
        zone: "UTC".into(),
        windows: vec![],
        cap,
        max_price: None,
        slots,
        permission: id("limit-grant"),
    }
}

fn compute_authority_limit(payer: Id, place: Place, cap: u64, person: Option<Id>) -> Limit {
    Limit {
        scope: PolicyScope {
            line: LineKey {
                provider: "linux-scope".into(),
                payer,
                class: Class::ComputeSeconds,
                unit: COMPUTE_UNIT,
            },
            place,
            account: None,
            person,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec![],
        owner: payer,
        kind: Kind::Authority,
        from: Moment(1),
        until: Moment(1_000_000_000),
        zone: "UTC".into(),
        windows: vec![],
        cap,
        max_price: None,
        slots: None,
        permission: id("compute-grant"),
    }
}

// ---------------------------------------------------------------------------
// In-memory recording outside port (zero live network, records every byte)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RecordedWire {
    exit: &'static str,
    act: Id,
    destination: String,
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    placed_header: Option<(String, Vec<u8>)>,
    payload: Vec<u8>,
    raw_bytes_len: usize,
}

#[derive(Clone)]
enum ScriptedReply {
    ChatSse {
        text: String,
    },
    ChatJson {
        text: String,
    },
    HttpError {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    CutAfterDelta {
        prefix: String,
    },
    PlainOk {
        body: Vec<u8>,
    },
}

struct InMemoryJob {
    events: Mutex<VecDeque<NamedEvent>>,
}

impl NamedJob for InMemoryJob {
    fn drain(&mut self) -> Vec<NamedEvent> {
        let mut guard = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        guard.drain(..).collect()
    }
}

fn chat_sse_events(text: &str) -> VecDeque<NamedEvent> {
    let body = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}\n\n\
         data: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n\
         data: {{\"choices\":[],\"usage\":{{\"prompt_tokens\":10,\"completion_tokens\":4}}}}\n\n\
         data: [DONE]\n\n",
        json!(text)
    );
    VecDeque::from([
        NamedEvent::Head {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
        },
        NamedEvent::Chunk(body.into_bytes()),
        NamedEvent::End(NamedEnd::Answered),
    ])
}

fn chat_json_far(text: &str) -> Vec<u8> {
    let body = json!({
        "id": "cmpl-1",
        "object": "chat.completion",
        "model": MODEL_NAME,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": text},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 4}
    })
    .to_string();
    FarAnswer {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: body.into_bytes(),
    }
    .encode()
}

struct RecordingPortState {
    records: Vec<RecordedWire>,
    quoted_keys: Vec<IntentKey>,
    script: VecDeque<ScriptedReply>,
    default_line: Option<LineId>,
    provider_lines: BTreeMap<String, LineId>,
    person_parents: BTreeMap<Id, Vec<Id>>,
    amount: u64,
    fail_quote: bool,
    meter_named: bool,
    meter_legacy_send: bool,
    meter_fix_op: bool,
}

#[derive(Clone)]
struct RecordingPort {
    wire: Wire,
    state: Arc<Mutex<RecordingPortState>>,
}

impl RecordingPort {
    fn new(wire: Wire, default_line: Option<LineId>, amount: u64) -> Self {
        Self {
            wire,
            state: Arc::new(Mutex::new(RecordingPortState {
                records: Vec::new(),
                quoted_keys: Vec::new(),
                script: VecDeque::new(),
                default_line,
                provider_lines: BTreeMap::new(),
                person_parents: BTreeMap::new(),
                amount,
                fail_quote: false,
                meter_named: true,
                meter_legacy_send: false,
                meter_fix_op: true,
            })),
        }
    }

    fn set_default_line(&self, line: LineId) {
        self.state.lock().unwrap().default_line = Some(line);
    }

    fn set_provider_line(&self, provider: &str, line: LineId) {
        self.state
            .lock()
            .unwrap()
            .provider_lines
            .insert(provider.to_string(), line);
    }

    fn set_parents(&self, person: Id, parents: Vec<Id>) {
        self.state
            .lock()
            .unwrap()
            .person_parents
            .insert(person, parents);
    }

    fn set_meter_legacy_send(&self, enabled: bool) {
        self.state.lock().unwrap().meter_legacy_send = enabled;
    }

    fn set_amount(&self, amount: u64) {
        self.state.lock().unwrap().amount = amount;
    }

    fn set_fail_quote(&self, fail: bool) {
        self.state.lock().unwrap().fail_quote = fail;
    }

    fn push_reply(&self, reply: ScriptedReply) {
        self.state.lock().unwrap().script.push_back(reply);
    }

    fn records(&self) -> Vec<RecordedWire> {
        self.state.lock().unwrap().records.clone()
    }

    fn total_bytes(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .records
            .iter()
            .map(|r| r.raw_bytes_len)
            .sum()
    }

    fn send_count(&self) -> usize {
        self.state.lock().unwrap().records.len()
    }

    fn last_quoted(&self) -> Option<IntentKey> {
        self.state.lock().unwrap().quoted_keys.last().copied()
    }

    fn record_wire(&self, exit: &'static str, act: Id, bytes: &[u8]) {
        let parsed = WireRequest::read(bytes);
        let rec = match parsed {
            Some(w) => RecordedWire {
                exit,
                act,
                destination: w.destination,
                method: w.method,
                path: w.path,
                headers: w.headers,
                placed_header: w.header,
                payload: w.payload,
                raw_bytes_len: bytes.len(),
            },
            None => RecordedWire {
                exit,
                act,
                destination: String::new(),
                method: String::new(),
                path: String::new(),
                headers: vec![],
                placed_header: None,
                payload: bytes.to_vec(),
                raw_bytes_len: bytes.len(),
            },
        };
        self.state.lock().unwrap().records.push(rec);
    }
}

impl OutsidePort for RecordingPort {
    fn meters_operation(&self, op: Option<&Name>) -> bool {
        let guard = self.state.lock().unwrap();
        if op == Some(&self.wire.name("provider.named_send")) {
            return guard.meter_named;
        }
        if op == Some(&self.wire.name("provider.send")) {
            return guard.meter_legacy_send;
        }
        if op == Some(&FIX_OP_METERED) {
            return guard.meter_fix_op;
        }
        false
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _place: Place,
        op: Option<&Name>,
        bytes: &[u8],
        _now: Moment,
    ) -> Result<MeterQuote, Refusal> {
        let mut guard = self.state.lock().unwrap();
        let key = IntentKey { call, number: 0 };
        guard.quoted_keys.push(key);
        if guard.fail_quote {
            return Err(Refusal::new(
                Name::new("gate.meter_unavailable"),
                "scripted meter_quote failure",
            ));
        }
        let (provider, account) = if let Ok(frame) = NamedFrame::read(bytes) {
            let acct = frame
                .request
                .login
                .map_or_else(|| "local".into(), |h| h.account.to_hex());
            (frame.name, acct)
        } else if let Some(frame) = RequestFrame::read(bytes) {
            let acct = frame
                .login
                .map_or_else(|| "local".into(), |h| h.account.to_hex());
            (frame.host, acct)
        } else {
            let _ = op;
            ("fixture".into(), "local".into())
        };
        let line_id = guard
            .provider_lines
            .get(&provider)
            .copied()
            .or(guard.default_line)
            .ok_or_else(|| Refusal::new(Name::new("gate.meter_unavailable"), "no line bound"))?;
        let row = core_line::read_line(&read.snapshot, &line_id)
            .ok_or_else(|| Refusal::new(Name::new("gate.meter_unavailable"), "line missing"))?;
        let parents = guard
            .person_parents
            .get(&person)
            .cloned()
            .unwrap_or_default();
        Ok(MeterQuote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line: line_id,
                    amount: guard.amount,
                    unit: row.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: key.sent_under(),
            client: row.issuer,
            person,
            provider,
            account,
            parents,
            mode: MeterMode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
        })
    }

    fn start_named(
        &self,
        _endpoint: &Endpoint,
        sent_under: Id,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn NamedJob>, Refusal> {
        self.record_wire("start_named", sent_under, wire_bytes);
        let next = self
            .state
            .lock()
            .unwrap()
            .script
            .pop_front()
            .unwrap_or_else(|| ScriptedReply::ChatSse {
                text: "ok-named".into(),
            });
        let events = match next {
            ScriptedReply::ChatSse { text } => chat_sse_events(&text),
            ScriptedReply::HttpError {
                status,
                headers,
                body,
            } => VecDeque::from([
                NamedEvent::Head { status, headers },
                NamedEvent::Chunk(body.into_bytes()),
                NamedEvent::End(NamedEnd::Answered),
            ]),
            ScriptedReply::CutAfterDelta { prefix } => {
                let partial = format!(
                    "data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}\n\n",
                    json!(prefix)
                );
                VecDeque::from([
                    NamedEvent::Head {
                        status: 200,
                        headers: vec![("content-type".into(), "text/event-stream".into())],
                    },
                    NamedEvent::Chunk(partial.into_bytes()),
                ])
            }
            ScriptedReply::ChatJson { text } => {
                let body = json!({
                    "id": "cmpl-1",
                    "object": "chat.completion",
                    "model": MODEL_NAME,
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": text},
                        "finish_reason": "stop"
                    }],
                    "usage": {"prompt_tokens": 10, "completion_tokens": 4}
                })
                .to_string();
                VecDeque::from([
                    NamedEvent::Head {
                        status: 200,
                        headers: vec![("content-type".into(), "application/json".into())],
                    },
                    NamedEvent::Chunk(body.into_bytes()),
                    NamedEvent::End(NamedEnd::Answered),
                ])
            }
            ScriptedReply::PlainOk { body } => VecDeque::from([
                NamedEvent::Head {
                    status: 200,
                    headers: vec![("content-type".into(), "application/json".into())],
                },
                NamedEvent::Chunk(body),
                NamedEvent::End(NamedEnd::Answered),
            ]),
        };
        Ok(Box::new(InMemoryJob {
            events: Mutex::new(events),
        }))
    }

    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.record_wire("send", act, request);
        let next = self
            .state
            .lock()
            .unwrap()
            .script
            .pop_front()
            .unwrap_or_else(|| ScriptedReply::ChatJson {
                text: "ok-legacy".into(),
            });
        match next {
            ScriptedReply::ChatJson { text } | ScriptedReply::ChatSse { text } => {
                SendOutcome::Sent {
                    answer: chat_json_far(&text),
                }
            }
            ScriptedReply::HttpError {
                status,
                headers,
                body,
            } => SendOutcome::Sent {
                answer: FarAnswer {
                    status,
                    headers,
                    body: body.into_bytes(),
                }
                .encode(),
            },
            ScriptedReply::PlainOk { body } => SendOutcome::Sent {
                answer: FarAnswer {
                    status: 200,
                    headers: vec![],
                    body,
                }
                .encode(),
            },
            ScriptedReply::CutAfterDelta { .. } => SendOutcome::Unknown,
        }
    }

    fn send_beside(&self, act: Id, request: &[u8]) -> Option<SendOutcome> {
        self.record_wire("send_beside", act, request);
        let next = self
            .state
            .lock()
            .unwrap()
            .script
            .pop_front()
            .unwrap_or_else(|| ScriptedReply::ChatJson {
                text: "ok-beside".into(),
            });
        let out = match next {
            ScriptedReply::ChatJson { text } | ScriptedReply::ChatSse { text } => {
                SendOutcome::Sent {
                    answer: chat_json_far(&text),
                }
            }
            ScriptedReply::HttpError {
                status,
                headers,
                body,
            } => SendOutcome::Sent {
                answer: FarAnswer {
                    status,
                    headers,
                    body: body.into_bytes(),
                }
                .encode(),
            },
            ScriptedReply::PlainOk { body } => SendOutcome::Sent {
                answer: FarAnswer {
                    status: 200,
                    headers: vec![],
                    body,
                }
                .encode(),
            },
            ScriptedReply::CutAfterDelta { .. } => SendOutcome::Unknown,
        };
        Some(out)
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

// ---------------------------------------------------------------------------
// Fixture pack exercising Exit #3, scheduled jobs, and nested compaction
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct FixArgs {
    path: String,
    login: Option<LoginHandle>,
}

fn fixture_declaration(with_schedule: bool) -> Declaration {
    use core_pack_api::decls::secret::{RequestClass, RequestShape};
    let mut d = Declaration::new(FIX_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: FIX_EFF,
        guarded: false,
    }];
    d.ports_offered = vec![
        PortDecl::new(FIX_PORT, FIX_FORM, FIX_FORM)
            .with(PortOperation::new(
                FIX_OP_SEND,
                PortReach::EffectOutside,
                FIX_FORM,
                FIX_FORM,
            ))
            .with(PortOperation::new(
                FIX_OP_METERED,
                PortReach::EffectOutside,
                FIX_FORM,
                FIX_FORM,
            )),
    ];
    d.requests.shapes = vec![
        RequestShape {
            host: FIX_HOST.into(),
            method: "POST".into(),
            path: "/charge".into(),
            class: RequestClass::Pay,
        },
        RequestShape {
            host: FIX_HOST.into(),
            method: "POST".into(),
            path: "/send".into(),
            class: RequestClass::Send,
        },
    ];
    d.keys = vec![KeyDecl::new(
        FIX_SCHED_PRICE,
        Value::Int(TAKE as i64),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )];

    let pay_no_hold = VerbDecl::write(
        FIX_PAY_NO_HOLD,
        FIX_FORM,
        FIX_FORM,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[FIX_EFF],
    )
    .calling(FIX_PORT, FIX_OP_SEND);

    let mut priced = VerbDecl::write(
        FIX_PRICED_EFFECT,
        FIX_FORM,
        FIX_FORM,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[FIX_EFF],
    )
    .calling(FIX_PORT, FIX_OP_SEND);
    priced.losses = vec![Loss::MoneyLeaving];
    priced.money = Some(MoneyOut {
        quote: PackQuote::Input { unit: CASH_UNIT },
        payer: PayerLine::Input,
    });

    let metered_no_hold = VerbDecl::write(
        FIX_METERED_NO_HOLD,
        FIX_FORM,
        FIX_FORM,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[FIX_EFF],
    )
    .calling(FIX_PORT, FIX_OP_METERED);

    let mut sched = VerbDecl::write(
        FIX_SCHED_JOB,
        FIX_FORM,
        FIX_FORM,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: FIX_SCHED_JOB,
        },
        &[FIX_EFF],
    )
    .calling(FIX_PORT, FIX_OP_SEND);
    sched.losses = vec![Loss::MoneyLeaving];
    sched.money = Some(MoneyOut {
        quote: PackQuote::Setting {
            key: FIX_SCHED_PRICE,
            unit: SCHED_UNIT,
        },
        payer: PayerLine::OfPlace,
    });

    let compact = VerbDecl::write(
        FIX_COMPACT,
        FIX_FORM,
        FIX_FORM,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: FIX_COMPACT },
        &[FIX_EFF],
    );

    d.verbs = vec![pay_no_hold, priced, metered_no_hold, sched, compact];
    if with_schedule {
        d.jobs = vec![
            JobDecl::new(
                FIX_SCHED_JOB,
                When::Every {
                    period_ms: 3_600_000,
                },
            )
            .under_power(powers::WORK)
            .paid()
            .may_be_taken_again(),
        ];
    }
    d.grant_asked.powers = [
        powers::WORK,
        FIX_SCHED_JOB,
        FIX_COMPACT,
        model_verbs::GENERATE_UNKEPT,
        model_verbs::BIND,
        model_verbs::ATTEMPT_FREE_UNKEPT,
    ]
    .into_iter()
    .collect();
    d
}

struct FixtureBody(bool);

impl CompiledBody for FixtureBody {
    fn pin(&self) -> Pin {
        fixture_declaration(self.0).pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("egressfix.bad"), "bad frame"))?;
        if *name == FIX_COMPACT {
            let asked = chat_call(Bind::Purpose("compaction".into()), "compact this span");
            let inner_in = ActInput {
                args: postcard::to_allocvec(&asked).unwrap(),
                ..Default::default()
            }
            .encode();
            return match core.call_verb(&model_verbs::GENERATE_UNKEPT, &inner_in) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Held(h) => Ok(Answer::waiting_on(h)),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
                    Name::new("egressfix.bad"),
                    "compaction answer not at hand",
                )),
            };
        }
        let (path, login) = if *name == FIX_SCHED_JOB {
            ("/send".to_string(), None)
        } else {
            let parsed: FixArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(Name::new("egressfix.bad"), "bad args"))?;
            let login = parsed.login.map(|h| LoginUse {
                login: h.login,
                account: h.account,
                destination: core_pack_api::decls::secret::Destination {
                    host: FIX_HOST.into(),
                    subdomains: false,
                },
            });
            (parsed.path, login)
        };
        let req = RequestFrame {
            host: FIX_HOST.into(),
            method: "POST".into(),
            path,
            body: b"fixture-egress-payload".to_vec(),
            login,
            ..Default::default()
        };
        let op = if *name == FIX_METERED_NO_HOLD {
            FIX_OP_METERED
        } else {
            FIX_OP_SEND
        };
        core.call_port(&PortCall::new(FIX_PORT, op), &req.encode(), None)
            .journalled()?;
        Ok(Answer {
            output: b"queued".to_vec(),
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
        Ok(vec![])
    }
}

// ---------------------------------------------------------------------------
// Vault & catalogue setup helpers (real Gate, real Home packs, real Issuer)
// ---------------------------------------------------------------------------

fn provider_row(wire: Wire, name: &str, host: &str, login: Option<LoginHandle>) -> Provider {
    Provider {
        name: name.into(),
        filler: wire.pack(),
        locality: Locality::OwnServer,
        host: Some(host.into()),
        base_path: "/v1".into(),
        login,
        codecs: [(CallKind::Generate, pack_model_wire::codecs(wire)[0].into())].into(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 0,
    }
}

fn named_server_entry(p: &Provider) -> Value {
    let scheme = if p.login.is_some() { "https" } else { "http" };
    let url = format!("{scheme}://{}{}", p.host.as_ref().unwrap(), p.base_path);
    let mut map = BTreeMap::from([
        ("url".into(), Value::Text(url)),
        ("transport".into(), Value::Text("sse".into())),
    ]);
    if let Some(h) = p.login {
        map.insert("login".into(), Value::Text(h.login.to_hex()));
        map.insert("account".into(), Value::Text(h.account.to_hex()));
    }
    Value::Map(map)
}

fn put_servers(v: &mut Vault, wire: Wire, providers: &[&Provider]) {
    let map: BTreeMap<String, Value> = providers
        .iter()
        .map(|p| (p.name.clone(), named_server_entry(p)))
        .collect();
    set_vault(v, wire.name("servers"), Value::Map(map));
}

fn put_secret(
    v: &mut Vault,
    host: &str,
    purpose: Name,
    paid: bool,
    value: &str,
    place: Place,
) -> LoginHandle {
    let account = id(&format!("acct:{host}:{purpose}"));
    let args: secret::PutArgs = serde_json::from_value(json!({
        "bindings": [{
            "account": account,
            "destination": {"host": host, "subdomains": false},
            "purpose": purpose,
        }],
        "placement": "BearerHeader",
        "paid": paid,
        "value": value.as_bytes(),
    }))
    .unwrap();
    let kept: secret::PutDone = v.owner(secret::PUT, &args, place);
    LoginHandle {
        login: kept.secret.0,
        account,
    }
}

fn open_egress_vault(
    wire: Wire,
    port: &RecordingPort,
    extra_packs: Vec<(Declaration, Arc<dyn CompiledBody + Send + Sync>)>,
    python_fence: Option<Arc<FencedPython>>,
) -> Vault {
    let home = linked::linked();
    let mut build = Build {
        compiled: home.compiled,
        bodies: home.bodies,
        named_issuer: Some(Arc::new(inference::InferenceIssuer)),
        ..Build::default()
    };
    build
        .outside
        .insert(wire.provider_port(), Arc::new(port.clone()));
    build.outside.insert(FIX_PORT, Arc::new(port.clone()));
    for (decl, body) in extra_packs {
        build.compiled.push(decl);
        build.bodies.push(body);
    }
    if let Some(py) = python_fence {
        build = build.with_in_program_runner(FENCE_IN_PROGRAM, py);
    }
    let mut v = Vault::open(build);
    for pack_name in [
        pack_model_routing::PACK,
        wire.pack(),
        pack_budget_presets::PACK,
    ] {
        let decl = v
            .build
            .compiled
            .iter()
            .find(|d| d.name == pack_name)
            .unwrap()
            .clone();
        v.install(&decl);
    }
    v.never_ask_for_reversible_work();
    v
}

fn put_model_and_offers(
    v: &mut Vault,
    place: Place,
    prices: Prices,
    routes: &[(&str, &Provider, PaidBy)],
) {
    let model = Model {
        id: format!("test/{MODEL_NAME}"),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 32_768,
        max_output_tokens: 4_096,
        prices,
        descriptions: [
            "Test model".into(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: vec![],
        retires_at: None,
        abilities: vec![ModelAbility::Streaming],
    };
    let _: RowsChanged = v.owner(model_verbs::MODEL_PUT, &model, place);
    let mut roles_map = BTreeMap::new();
    for (role, prov, paid) in routes {
        let _: RowsChanged = v.owner(model_verbs::PROVIDER_PUT, *prov, place);
        let offer = OfferRow {
            name: format!("offer-{}", prov.name),
            model: model.id.clone(),
            provider: prov.name.clone(),
            wire_model: MODEL_NAME.into(),
            kinds: vec![CallKind::Generate],
            paid: *paid,
            outside_agent: false,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };
        let _: RowsChanged = v.owner(model_verbs::OFFER_PUT, &offer, place);
        roles_map.insert((*role).into(), Value::List(vec![Value::Text(offer.name)]));
    }
    set_vault(v, model_keys::ROLES, Value::Map(roles_map));
    let _: RowsChanged = v.owner(model_verbs::HERE_REPORT, &(), place);
}

fn drive_generate(
    v: &mut Vault,
    who: Option<KeyHandle>,
    call_id: CallId,
    role: &str,
    prompt: &str,
    place: Place,
) -> CallAnswer {
    let args = chat_call(Bind::Role(role.into()), prompt);
    let frame = ActInput {
        args: postcard::to_allocvec(&args).unwrap(),
        ..Default::default()
    };
    let first = v.call_with_id(who, call_id, model_verbs::GENERATE, frame.clone(), place);
    if !matches!(first, CallAnswer::Held { .. }) {
        return first;
    }
    for _ in 0..16 {
        v.ticks_and_refusals(1);
        let next = v.call_with_id(who, call_id, model_verbs::GENERATE, frame.clone(), place);
        if !matches!(next, CallAnswer::Held { .. }) {
            return next;
        }
    }
    v.call_with_id(who, call_id, model_verbs::GENERATE, frame, place)
}

fn bytes_contain(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn b64_standard(input: &[u8]) -> Vec<u8> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(TABLE[((n >> (18 - 6 * k)) & 63) as usize]);
            } else {
                out.push(b'=');
            }
        }
    }
    out
}

fn percent_hex(input: &[u8]) -> Vec<u8> {
    input
        .iter()
        .flat_map(|b| format!("%{b:02X}").into_bytes())
        .collect()
}

fn assert_no_secret_bytes(label: &str, bytes: &[u8]) {
    let raw = SYNTHETIC_SECRET.as_bytes();
    let b64 = b64_standard(raw);
    let pct = percent_hex(raw);
    assert!(
        !bytes_contain(bytes, raw),
        "raw synthetic secret leaked into {label}"
    );
    assert!(
        !bytes_contain(bytes, &b64),
        "base64 synthetic secret leaked into {label}"
    );
    assert!(
        !bytes_contain(bytes, &pct),
        "percent-encoded synthetic secret leaked into {label}"
    );
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk_files(&p, out);
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
}

// ===========================================================================
// TEST 1: (a) Free & Plan calls run with NO allowance set anywhere (1 booking
//         each on the Line); (b) same call against an explicit allowance that
//         is used up is HELD with the shortfall.
// ===========================================================================
#[test]
fn free_and_plan_calls_run_with_no_allowance_and_hold_when_allowance_is_used_up() {
    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    port.set_meter_legacy_send(true);
    let mut v = open_egress_vault(wire, &port, vec![], None);
    let place = world_place("garden-a");
    let owner = v.owner_person();

    // Open UNCAPPED Credit lines per provider (NO line.cap, NO budget.limits entries anywhere!).
    let plan_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let free_line = v.open_line(
        owner,
        Unit::new(UnitClass::Credit, Name::new("seat.egress.free_credit")),
        place,
    );
    let legacy_line = v.open_line(
        owner,
        Unit::new(UnitClass::Credit, Name::new("seat.egress.legacy_credit")),
        place,
    );
    port.set_provider_line("plan-box", plan_line);
    port.set_provider_line("free-box", free_line);
    port.set_provider_line("own-free.invalid", legacy_line);

    let plan_prov = provider_row(wire, "plan-box", "127.0.0.1:18001", None);
    let free_prov = provider_row(wire, "free-box", "127.0.0.1:18002", None);
    let legacy_free_prov = provider_row(wire, "legacy-free", "own-free.invalid", None);
    put_servers(&mut v, wire, &[&plan_prov, &free_prov]);
    set_vault(
        &mut v,
        wire_keys::CHAT_OWN_SERVER,
        Value::Text("own-free.invalid".into()),
    );
    put_model_and_offers(
        &mut v,
        place,
        Prices::default(),
        &[
            ("plan", &plan_prov, PaidBy::Plan),
            ("free", &free_prov, PaidBy::Free),
            ("legacy-free", &legacy_free_prov, PaidBy::Free),
        ],
    );

    // Verify NO budget.limits exist anywhere and NO line.cap exists.
    let snap: Snapshot = v.owner(pack_budget_presets::verbs::LIMITS_READ, &(), log_place());
    assert!(snap.history.is_empty(), "no allowance set anywhere");

    // (a.1) Plan call (send_named) leaves with 1 booking on the Line.
    port.push_reply(ScriptedReply::ChatSse {
        text: "plan-reply".into(),
    });
    let plan_ans = drive_generate(&mut v, None, CallId(id("plan-1")), "plan", "hi plan", place);
    let (plan_bytes, _) = done(plan_ans, &model_verbs::GENERATE);
    let plan_out: CallAnswered = decode(&plan_bytes);
    assert_eq!(plan_out.parts, [text_part("plan-reply")]);
    assert_eq!(plan_out.served.cost, None);
    let plan_key = port.last_quoted().expect("plan quoted");
    let plan_meter = read_meter(&mut v, plan_key.sent_under()).expect("plan call booked on Line");
    assert_eq!(plan_meter.stage, MeterStage::Settled);
    assert_eq!(plan_meter.hold.charged, TAKE);
    assert_eq!(line_seen(&mut v, plan_line).spent, TAKE);
    assert_eq!(line_seen(&mut v, plan_line).held, 0);

    // (a.2) Free call (send_named) leaves with 1 booking on the Line.
    port.push_reply(ScriptedReply::ChatSse {
        text: "free-reply".into(),
    });
    let free_ans = drive_generate(&mut v, None, CallId(id("free-1")), "free", "hi free", place);
    let (free_bytes, _) = done(free_ans, &model_verbs::GENERATE);
    let free_out: CallAnswered = decode(&free_bytes);
    assert_eq!(free_out.parts, [text_part("free-reply")]);
    let free_key = port.last_quoted().expect("free quoted");
    let free_meter = read_meter(&mut v, free_key.sent_under()).expect("free call booked on Line");
    assert_eq!(free_meter.stage, MeterStage::Settled);
    assert_eq!(free_meter.hold.charged, TAKE);
    assert_eq!(line_seen(&mut v, free_line).spent, TAKE);
    assert_eq!(line_seen(&mut v, free_line).held, 0);

    // (a.3) Free call through Exit #2 legacy WireBody::send ALSO books 1 take on the Line.
    port.push_reply(ScriptedReply::ChatJson {
        text: "legacy-free-reply".into(),
    });
    let legacy_ans = drive_generate(
        &mut v,
        None,
        CallId(id("legacy-free-1")),
        "legacy-free",
        "hi legacy",
        place,
    );
    let (legacy_bytes, _) = done(legacy_ans, &model_verbs::GENERATE);
    let legacy_out: CallAnswered = decode(&legacy_bytes);
    assert_eq!(legacy_out.parts, [text_part("legacy-free-reply")]);
    assert_eq!(line_seen(&mut v, legacy_line).spent, TAKE);
    assert_eq!(line_seen(&mut v, legacy_line).held, 0);
    assert_eq!(port.send_count(), 3);

    // (b) Now explicitly set a signed allowance for `plan-box` that has 1 * TAKE remaining
    //     (total cap = 2 * TAKE because 1 * TAKE was already spent on `plan-box`).
    let lim = post_limits(
        &mut v,
        "plan-cap",
        place,
        None,
        vec![credit_limit(
            "plan-box",
            owner.0,
            place,
            2 * TAKE,
            None,
            None,
            None,
        )],
    );
    assert_eq!(lim.change.revision, 1);

    // Next plan call fits the remaining 1 * TAKE -> leaves and uses up the allowance.
    port.push_reply(ScriptedReply::ChatSse {
        text: "plan-2-ok".into(),
    });
    let plan2 = drive_generate(
        &mut v,
        None,
        CallId(id("plan-2")),
        "plan",
        "use last",
        place,
    );
    done(plan2, &model_verbs::GENERATE);
    assert_eq!(port.send_count(), 4);
    assert_eq!(line_seen(&mut v, plan_line).spent, 2 * TAKE);

    // Same plan call now that the explicit allowance is used up -> HELD with shortfall = TAKE!
    let sends_before = port.send_count();
    let asks_before = v.open_asks().len();
    let plan3_call = CallId(id("plan-3-short"));
    let plan3_ans = drive_generate(&mut v, None, plan3_call, "plan", "over cap", place);
    assert!(
        matches!(plan3_ans, CallAnswer::Held { .. }),
        "exhausted explicit allowance must hold: {plan3_ans:?}"
    );
    assert_eq!(
        port.send_count(),
        sends_before,
        "zero bytes sent when explicit allowance is used up"
    );
    assert_eq!(v.open_asks().len(), asks_before + 1);
    let held_key = port.last_quoted().expect("quoted held attempt");
    let opened = open_decisions(&mut v, held_key.sent_under());
    let held_dec = opened
        .iter()
        .find(|d| d.outcome == EgressOutcome::Held)
        .expect("sealed Held ARCH-0047 decision present");
    assert_eq!(held_dec.quote_amount, Some(TAKE));
    assert_eq!(held_dec.room, Some(0));
    assert_eq!(held_dec.shortfall, Some(TAKE));
    assert_eq!(held_dec.policy_version, 1);
}

// ===========================================================================
// TEST 2: (c) Pay-by-use with no live take sends ZERO bytes at ALL THREE
//         exits (routing's call_port, wire's send/send_named, broker's
//         send_beside) + positive metered fixture effect + integer quote math.
// ===========================================================================
#[test]
fn pay_by_use_without_live_take_sends_zero_bytes_at_all_three_exits() {
    // Integer rounding-up quote laws (no float, no negative, no wrap/overflow, no silent substitution).
    let prices = Prices {
        input: 3_000_000,
        output: 15_000_000,
        cache_read: 300_000,
        cache_write: 3_750_000,
        image: 40_000,
        audio_in_second: 100,
        audio_out_second: 200,
    };
    let max_out = output_tokens_at_most(Some(500), 4_096, true);
    assert_eq!(max_out, 500);
    assert_eq!(
        output_tokens_at_most(Some(500), 4_096, false),
        4_096,
        "uncarried output cap must not shrink the hold"
    );
    assert_eq!(
        output_tokens_at_most(Some(99_999), 4_096, true),
        4_096,
        "larger caller cap clamps to model bound"
    );
    let max_quote = largest_cost(
        &prices,
        &AtMost {
            input_tokens: 1,
            output_tokens: max_out,
            images: 2,
            audio_in_secs: 3,
            audio_out_secs: 4,
        },
    );
    // (1 + 500) * 15_000_000 / 1_000_000 = 7_515 + 2*40_000 + 3*100 + 4*200 = 88_615 micro-USD.
    assert_eq!(max_quote, 88_615);
    assert_eq!(
        largest_cost(
            &Prices {
                input: 1,
                ..Prices::default()
            },
            &AtMost {
                input_tokens: 1,
                ..AtMost::default()
            },
        ),
        1,
        "fractional micro-USD rounds UP in integer units"
    );
    assert_eq!(
        largest_cost(
            &Prices {
                input: u64::MAX,
                ..Prices::default()
            },
            &AtMost {
                input_tokens: u64::MAX,
                output_tokens: u64::MAX,
                ..AtMost::default()
            },
        ),
        u64::MAX,
        "overflow saturates high, never wraps to a small take"
    );
    assert_eq!(
        settled_cost(&prices, None, max_quote),
        max_quote,
        "missing usage settles at reserved max"
    );

    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    port.set_meter_legacy_send(true);
    let mut v = open_egress_vault(
        wire,
        &port,
        vec![(fixture_declaration(false), Arc::new(FixtureBody(false)))],
        None,
    );
    v.install(&fixture_declaration(false));
    let place = world_place("garden-c");
    let owner = v.owner_person();

    // Cash line (for pay-by-use checks) with NO signed Cash authority in budget.limits.
    let cash_line = v.open_line(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place);
    port.set_default_line(cash_line);

    let paid_prov = provider_row(wire, "paid-cloud", "127.0.0.1:18101", None);
    let cash_named_prov = provider_row(wire, "cash-named", "127.0.0.1:18102", None);
    let cash_legacy_prov = provider_row(wire, "cash-legacy", "own-cash.invalid", None);
    let paid_login = put_secret(
        &mut v,
        "api.openai.com",
        wire.serve(),
        true,
        "syn-paid-openai-key-0001",
        place,
    );
    let openai_paid_prov = provider_row(wire, "openai-paid", "api.openai.com", Some(paid_login));
    put_servers(&mut v, wire, &[&paid_prov, &cash_named_prov]);
    set_vault(
        &mut v,
        wire_keys::CHAT_OWN_SERVER,
        Value::Text("own-cash.invalid".into()),
    );
    put_model_and_offers(
        &mut v,
        place,
        prices,
        &[
            ("paid-use", &paid_prov, PaidBy::Use),
            ("cash-named", &cash_named_prov, PaidBy::Free),
            ("cash-legacy", &cash_legacy_prov, PaidBy::Free),
            ("openai-paid", &openai_paid_prov, PaidBy::Free),
        ],
    );

    // ---- EXIT 1: Model routing's call_port ----
    let attempt_args = AttemptAsked {
        offer: "offer-paid-cloud".into(),
        kind: CallKind::Generate,
        call: chat_call(Bind::Role("paid-use".into()), "buy"),
        ends_when_held: false,
    };
    // Without a `model.unit.micro_usd` line at the place, paid attempts fail before body.
    for verb in [model_verbs::ATTEMPT_PAID, model_verbs::ATTEMPT_PAID_UNKEPT] {
        let frame = ActInput {
            amount: Some(TAKE),
            args: postcard::to_allocvec(&attempt_args).unwrap(),
            ..Default::default()
        };
        let err = refused(v.owner_frame(verb, frame, place));
        assert_eq!(err.word.as_str(), "gate.no_line_of_place");
    }
    // The line covers TAKE, but not the full quote for the prompt and 64 output tokens.
    // Direct underquotes must return their holds; the walk cannot fund its rung.
    let model_cash_line = v.open_line_with_cap(
        owner,
        Unit::new(UnitClass::Cash, pack_model_routing::UNIT_MICRO_USD),
        place,
        1_000,
    );
    for verb in [model_verbs::ATTEMPT_PAID, model_verbs::ATTEMPT_PAID_UNKEPT] {
        let frame = ActInput {
            amount: Some(TAKE),
            args: postcard::to_allocvec(&attempt_args).unwrap(),
            ..Default::default()
        };
        let err = refused(v.owner_frame(verb, frame, place));
        assert_eq!(err.word, model_words::QUOTE_BELOW_COST);
    }
    assert_eq!(
        (
            line_seen(&mut v, model_cash_line).held,
            line_seen(&mut v, model_cash_line).spent
        ),
        (0, 0),
        "refused ATTEMPT_PAID returns its hold"
    );
    let walk_paid = refused(drive_generate(
        &mut v,
        None,
        CallId(id("exit1-walk")),
        "paid-use",
        "buy",
        place,
    ));
    assert_eq!(walk_paid.word, model_words::UNPAID);
    let direct_free_on_paid =
        refused(v.owner_answer(model_verbs::ATTEMPT_FREE, &attempt_args, place));
    assert_eq!(direct_free_on_paid.word, model_words::OFFER_PAID_BY_USE);
    assert_eq!(
        port.total_bytes(),
        0,
        "Exit 1 must send zero bytes without a sufficient hold"
    );

    // ---- EXIT 2a: Model wire's send_named on Cash line with no take/authority ----
    let exit2_named = drive_generate(
        &mut v,
        None,
        CallId(id("exit2-named-cash")),
        "cash-named",
        "cash named",
        place,
    );
    assert!(
        matches!(exit2_named, CallAnswer::Held { .. }),
        "Cash named send with no authority must hold: {exit2_named:?}"
    );
    // Even if approved without authority, it re-refuses and sends 0 bytes!
    v.confirm_every_open_ask();
    assert_eq!(
        port.total_bytes(),
        0,
        "Exit 2 (send_named) must send zero bytes for Cash with no take"
    );

    // ---- EXIT 2b: Model wire's legacy WireBody::send on metered Cash line with no take ----
    let exit2_legacy = drive_generate(
        &mut v,
        None,
        CallId(id("exit2-legacy-cash")),
        "cash-legacy",
        "cash legacy",
        place,
    );
    assert!(
        matches!(exit2_legacy, CallAnswer::Held { .. }),
        "Cash legacy WireBody::send with no authority must hold: {exit2_legacy:?}"
    );
    v.confirm_every_open_ask();
    assert_eq!(
        port.total_bytes(),
        0,
        "Exit 2 (WireBody::send metered Cash) must send zero bytes"
    );

    // ---- EXIT 2c: Model wire's legacy WireBody::send with a paid secret login and NO hold ----
    port.set_meter_legacy_send(false);
    let exit2_paid_login = drive_generate(
        &mut v,
        None,
        CallId(id("exit2-paid-login")),
        "openai-paid",
        "paid login no hold",
        place,
    );
    let err2c = refused(exit2_paid_login);
    assert_eq!(err2c.word, FailureClass::NotSent.word());
    assert_eq!(
        port.total_bytes(),
        0,
        "Exit 2 (WireBody::send paid login without hold) must send zero bytes"
    );

    // ---- EXIT 3: Gate's broker send_beside & meter::before_send ----
    // 3a: RequestClass::Pay WITHOUT login and WITHOUT hold -> PAID_WITHOUT_HOLD, 0 bytes!
    let (_, rec_3a) = done(
        v.owner_answer(
            FIX_PAY_NO_HOLD,
            &FixArgs {
                path: "/charge".into(),
                login: None,
            },
            place,
        ),
        &FIX_PAY_NO_HOLD,
    );
    v.ticks_and_refusals(4);
    let intent_3a = read_intent(
        &v.host().gate().store_snapshot(),
        &IntentKey {
            call: rec_3a.call,
            number: 0,
        },
    )
    .unwrap()
    .unwrap();
    assert!(
        matches!(
            intent_3a.outcome,
            Some(IntentOutcome::Failed {
                before_send: true,
                ref word,
                ..
            }) if word.as_str() == "secret.paid_without_hold"
        ),
        "RequestClass::Pay without login or hold must fail before send: {:?}",
        intent_3a.outcome
    );
    assert_eq!(
        port.total_bytes(),
        0,
        "Exit 3 (RequestClass::Pay no login no hold) must send zero bytes"
    );

    // 3b: RequestClass::Pay WITH paid login and WITHOUT hold -> PAID_WITHOUT_HOLD, 0 bytes!
    let fix_paid_login = put_secret(
        &mut v,
        FIX_HOST,
        FIX_PAY_NO_HOLD,
        true,
        "syn-fixture-paid-secret-0002",
        place,
    );
    let (_, rec_3b) = done(
        v.owner_answer(
            FIX_PAY_NO_HOLD,
            &FixArgs {
                path: "/charge".into(),
                login: Some(fix_paid_login),
            },
            place,
        ),
        &FIX_PAY_NO_HOLD,
    );
    v.ticks_and_refusals(4);
    let intent_3b = read_intent(
        &v.host().gate().store_snapshot(),
        &IntentKey {
            call: rec_3b.call,
            number: 0,
        },
    )
    .unwrap()
    .unwrap();
    assert!(
        matches!(
            intent_3b.outcome,
            Some(IntentOutcome::Failed {
                before_send: true,
                ref word,
                ..
            }) if word.as_str() == "secret.paid_without_hold"
        ),
        "{:?}",
        intent_3b.outcome
    );
    assert_eq!(
        port.total_bytes(),
        0,
        "Exit 3 (RequestClass::Pay paid login no hold) must send zero bytes"
    );

    // 3c: Metered port operation with NO hold -> refused before journalling/send, 0 bytes!
    let err_3c = refused(v.owner_answer(
        FIX_METERED_NO_HOLD,
        &FixArgs {
            path: "/send".into(),
            login: None,
        },
        place,
    ));
    assert_eq!(err_3c.word.as_str(), "gate.meter_unavailable");
    v.ticks_and_refusals(4);
    assert_eq!(
        port.total_bytes(),
        0,
        "Exit 3 (metered port with no hold) must send zero bytes"
    );

    // 3d: Priced effect WITH a hold whose cap is tightened below the hold BEFORE dispatch
    //     -> refused in before_send, 0 bytes, hold given back, sealed Denied decision!
    set_item_cap(&mut v, cash_line, 100);
    let tightened_frame = ActInput {
        payer: Some(cash_line.0),
        amount: Some(50),
        args: postcard::to_allocvec(&FixArgs {
            path: "/charge".into(),
            login: None,
        })
        .unwrap(),
        ..Default::default()
    };
    let (_, rec_3d) = done(
        v.owner_frame(FIX_PRICED_EFFECT, tightened_frame, place),
        &FIX_PRICED_EFFECT,
    );
    assert_eq!(line_seen(&mut v, cash_line).held, 50);
    set_item_cap(&mut v, cash_line, 20);
    v.ticks_and_refusals(4);
    let intent_3d = read_intent(
        &v.host().gate().store_snapshot(),
        &IntentKey {
            call: rec_3d.call,
            number: 0,
        },
    )
    .unwrap()
    .unwrap();
    assert!(
        matches!(
            intent_3d.outcome,
            Some(IntentOutcome::Failed {
                before_send: true,
                ref word,
                ..
            }) if word.as_str() == "gate.meter_no_room"
        ),
        "tightened cap before send must block in before_send: {:?}",
        intent_3d.outcome
    );
    assert_eq!(port.total_bytes(), 0, "zero bytes when cap tightened");
    assert_eq!(
        (
            line_seen(&mut v, cash_line).held,
            line_seen(&mut v, cash_line).spent
        ),
        (0, 0),
        "unsent hold returned cleanly"
    );
    let decs_3d = open_decisions(&mut v, rec_3d.call.0);
    assert!(
        decs_3d.iter().any(|d| d.outcome == EgressOutcome::Denied),
        "local sealed Denied decision recorded on tightened before_send"
    );

    // 3e: Positive metered fixture effect with live bounded take -> leaves ONCE and settles!
    set_item_cap(&mut v, cash_line, 200);
    port.push_reply(ScriptedReply::PlainOk {
        body: b"charged-ok".to_vec(),
    });
    let paid_frame = ActInput {
        payer: Some(cash_line.0),
        amount: Some(45),
        args: postcard::to_allocvec(&FixArgs {
            path: "/charge".into(),
            login: None,
        })
        .unwrap(),
        ..Default::default()
    };
    let (_, rec_3e) = done(
        v.owner_frame(FIX_PRICED_EFFECT, paid_frame, place),
        &FIX_PRICED_EFFECT,
    );
    assert_eq!(line_seen(&mut v, cash_line).held, 45);
    v.ticks(4);
    assert_eq!(
        port.send_count(),
        1,
        "admitted priced fixture effect leaves once"
    );
    assert_eq!(
        (
            line_seen(&mut v, cash_line).held,
            line_seen(&mut v, cash_line).spent
        ),
        (0, 45),
        "priced fixture effect settles its live take on the Line"
    );
    let decs_3e = open_decisions(&mut v, rec_3e.call.0);
    assert!(decs_3e.iter().any(|d| d.outcome == EgressOutcome::Admitted));
}

// ===========================================================================
// TEST 3: Direct, Code Mode, scheduled, nested pack compaction, authorized
//         retries (one fresh booking per actual attempt), replay safety, and
//         no reissuance of an unmatched intent across durable vault reopen.
// ===========================================================================
#[test]
fn direct_code_mode_scheduled_nested_compaction_retries_and_replay_safety() {
    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    let py_dir = tempfile::tempdir().unwrap();
    let mut roots = Vec::new();
    for folder in host_node::sandbox_run::READABLE {
        if let Ok(path) = fs::canonicalize(folder)
            && !roots.iter().any(|root: &PathBuf| path.starts_with(root))
        {
            roots.push(path);
        }
    }
    let python = FencedPython::admitted(py_dir.path().to_owned(), roots).unwrap();
    let mut v = open_egress_vault(
        wire,
        &port,
        vec![(fixture_declaration(true), Arc::new(FixtureBody(true)))],
        Some(Arc::new(python)),
    );
    let code_decl = v
        .build
        .compiled
        .iter()
        .find(|d| d.name == pack_code_mode::PACK)
        .unwrap()
        .clone();
    v.install(&code_decl);
    set_vault(
        &mut v,
        pack_code_mode::keys::OUTSIDE_CODE_REVIEW,
        Value::Bool(false),
    );

    let place = world_place("garden-work");
    let owner = v.owner_person();
    let credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let sched_line: LineId = v.owner(
        core_gate::core_body::part_b::line::OPEN,
        &core_line::LineSpec {
            payer: pack_holder(&FIX_PACK).id,
            unit: Unit::new(UnitClass::Credit, SCHED_UNIT),
            place: log_place(),
            issuer: None,
        },
        log_place(),
    );
    let cash_line = v.open_line_with_cap(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place, 500);
    port.set_default_line(credit_line);

    let prov = provider_row(wire, "work-box", "127.0.0.1:18201", None);
    put_servers(&mut v, wire, &[&prov]);
    put_model_and_offers(
        &mut v,
        place,
        Prices::default(),
        &[
            ("chat", &prov, PaidBy::Plan),
            ("compaction", &prov, PaidBy::Free),
            ("choose", &prov, PaidBy::Plan),
        ],
    );
    v.give(
        pack_holder(&pack_code_mode::PACK),
        None,
        &[FIX_PRICED_EFFECT, model_verbs::GENERATE],
        Reach::At(place),
    );

    // 1. Direct call -> 1 fresh booking.
    port.push_reply(ScriptedReply::ChatSse {
        text: "direct-ok".into(),
    });
    let direct_id = CallId(id("direct-call"));
    let direct_ans = drive_generate(&mut v, None, direct_id, "chat", "direct", place);
    let (direct_bytes, direct_rec) = done(direct_ans, &model_verbs::GENERATE);
    let expected_sends = 1;
    let expected_credit_spent = TAKE;
    assert_eq!(port.send_count(), expected_sends);
    assert_eq!(line_seen(&mut v, credit_line).spent, expected_credit_spent);

    // Replay safety: re-reading completed direct call finds its outcome, NO new send or debit!
    let direct_again = drive_generate(&mut v, None, direct_id, "chat", "direct", place);
    let (again_bytes, again_rec) = done(direct_again, &model_verbs::GENERATE);
    assert_eq!((again_bytes, again_rec.id), (direct_bytes, direct_rec.id));
    assert_eq!(port.send_count(), expected_sends, "replay sent nothing");
    assert_eq!(
        line_seen(&mut v, credit_line).spent,
        expected_credit_spent,
        "replay debited nothing"
    );

    // 2. Scheduled pack job fires on tick with a real Line hold -> 1 booking on sched_line.
    port.push_reply(ScriptedReply::PlainOk {
        body: b"sched-ok".to_vec(),
    });
    v.install(&fixture_declaration(true));
    v.machine.later(5_000);
    v.ticks(4);
    let sched_sends = port.send_count() - expected_sends;
    assert_eq!(sched_sends, 1, "scheduled job fired and sent once");
    assert_eq!(line_seen(&mut v, sched_line).spent, TAKE);
    assert_eq!(line_seen(&mut v, sched_line).held, 0);
    assert_eq!(line_seen(&mut v, credit_line).spent, expected_credit_spent);

    // 3. Code Mode (real fenced Python executable) calling a priced effect -> 1 Cash booking!
    port.push_reply(ScriptedReply::PlainOk {
        body: b"codemode-ok".to_vec(),
    });
    let fix_args_bytes = postcard::to_allocvec(&FixArgs {
        path: "/charge".into(),
        login: None,
    })
    .unwrap();
    let framed_input = ActInput {
        payer: Some(cash_line.0),
        amount: Some(25),
        args: fix_args_bytes,
        ..Default::default()
    }
    .encode();
    let py_bytes: String = framed_input.iter().map(|b| format!("\\x{b:02x}")).collect();
    let exec = Execute {
        code: format!("egressfix.priced_effect(b\"{py_bytes}\")"),
        input: vec![],
        source: CodeSource::Vault,
        framed: vec![FIX_PRICED_EFFECT],
        imports: vec![FIX_PRICED_EFFECT],
        language: ProgramLanguage::Python,
    };
    let cm_ans: RunAnswer = v.owner(pack_code_mode::verbs::EXECUTE, &exec, place);
    assert_eq!(cm_ans.state, RunState::Finished, "{cm_ans:?}");
    v.ticks(4);
    assert_eq!(port.send_count(), expected_sends + 2);
    assert_eq!(line_seen(&mut v, cash_line).spent, 25);
    assert_eq!(line_seen(&mut v, cash_line).held, 0);
    assert_eq!(line_seen(&mut v, credit_line).spent, expected_credit_spent);

    // 4. Nested pack work: compaction (`egressfix.compact` -> `model.generate.unkept` with
    //    `Bind::Purpose("compaction")`) -> 1 fresh booking on Credit line!
    //    Pause further scheduled job firings by switching off `egressfix`'s schedule?
    //    No need — we track exact `port.last_quoted()` meter reading per model call!
    port.push_reply(ScriptedReply::ChatSse {
        text: "compacted-summary".into(),
    });
    let compact_call = CallId(id("nested-compaction"));
    let compact_frame = ActInput::default();
    let mut compact_ans = v.call_with_id(
        None,
        compact_call,
        FIX_COMPACT,
        compact_frame.clone(),
        place,
    );
    for _ in 0..16 {
        if !matches!(compact_ans, CallAnswer::Held { .. }) {
            break;
        }
        v.ticks(1);
        compact_ans = v.call_with_id(
            None,
            compact_call,
            FIX_COMPACT,
            compact_frame.clone(),
            place,
        );
    }
    let (compact_bytes, _) = done(compact_ans, &FIX_COMPACT);
    let compact_out: CallAnswered = decode(&compact_bytes);
    assert_eq!(compact_out.parts, [text_part("compacted-summary")]);
    let compact_key = port.last_quoted().expect("compaction booked");
    let compact_meter =
        read_meter(&mut v, compact_key.sent_under()).expect("compaction meter reading");
    assert_eq!(compact_meter.stage, MeterStage::Settled);
    assert_eq!(compact_meter.hold.charged, TAKE);

    // 5. Nested pack work: `model.choose` (calls `model.generate` nested!) -> 1 fresh booking!
    port.push_reply(ScriptedReply::ChatSse {
        text: json!({"model": format!("test/{MODEL_NAME}")}).to_string(),
    });
    let choose_args = ChooseAsked {
        task: "pick model".into(),
        models: vec![ModelDescribed {
            model: format!("test/{MODEL_NAME}"),
            description: "Test model".into(),
        }],
    };
    let choose_frame = ActInput {
        args: postcard::to_allocvec(&choose_args).unwrap(),
        ..Default::default()
    };
    let choose_id = CallId(id("nested-choose"));
    let mut choose_ans = v.call_with_id(
        None,
        choose_id,
        model_verbs::CHOOSE,
        choose_frame.clone(),
        place,
    );
    for _ in 0..16 {
        if !matches!(choose_ans, CallAnswer::Held { .. }) {
            break;
        }
        v.ticks(1);
        choose_ans = v.call_with_id(
            None,
            choose_id,
            model_verbs::CHOOSE,
            choose_frame.clone(),
            place,
        );
    }
    let (choose_bytes, _) = done(choose_ans, &model_verbs::CHOOSE);
    let chosen: Chosen = decode(&choose_bytes);
    assert_eq!(chosen.model, format!("test/{MODEL_NAME}"));
    let choose_key = port.last_quoted().expect("choose booked");
    assert_ne!(choose_key.sent_under(), compact_key.sent_under());

    // 6. Authorized retry: attempt 1 gets HTTP 503 error (1 booking); attempt 2 succeeds (1 fresh booking)!
    port.push_reply(ScriptedReply::HttpError {
        status: 503,
        headers: vec![("content-type".into(), "application/json".into())],
        body: r#"{"error":{"message":"transient overload"}}"#.into(),
    });
    let retry1 = drive_generate(&mut v, None, CallId(id("retry-1")), "chat", "try 1", place);
    let err_r1 = refused(retry1);
    assert_eq!(err_r1.word, FailureClass::ServerError.word());
    let key_r1 = port.last_quoted().expect("retry 1 booked");
    let m_r1 = read_meter(&mut v, key_r1.sent_under()).expect("retry 1 has its own meter booking");
    assert_eq!(m_r1.stage, MeterStage::Settled);
    // Clear health cooldown so authorized retry 2 runs immediately.
    let _: RowsChanged = v.owner(
        model_verbs::COOLDOWN_CLEAR,
        &pack_model_routing::forms::Named {
            name: "offer-work-box".into(),
        },
        place,
    );
    port.push_reply(ScriptedReply::ChatSse {
        text: "retry-2-ok".into(),
    });
    let retry2 = drive_generate(&mut v, None, CallId(id("retry-2")), "chat", "try 2", place);
    done(retry2, &model_verbs::GENERATE);
    let key_r2 = port.last_quoted().expect("retry 2 booked");
    assert_ne!(
        key_r1.sent_under(),
        key_r2.sent_under(),
        "authorized retry takes a distinct fresh booking"
    );
    let m_r2 = read_meter(&mut v, key_r2.sent_under()).expect("retry 2 has its own meter booking");
    assert_eq!(m_r2.stage, MeterStage::Settled);

    // 7. Restart safety: cut mid-stream, close durably, reopen THAT exact vault -> never reissues!
    port.push_reply(ScriptedReply::CutAfterDelta {
        prefix: "partial-before-crash".into(),
    });
    let crash_id = CallId(id("crash-inflight"));
    let crash_frame = ActInput {
        args: postcard::to_allocvec(&chat_call(Bind::Role("chat".into()), "crash")).unwrap(),
        ..Default::default()
    };
    let held = v.call_with_id(
        None,
        crash_id,
        model_verbs::GENERATE,
        crash_frame.clone(),
        place,
    );
    assert!(matches!(held, CallAnswer::Held { .. }));
    let named_before = port
        .records()
        .iter()
        .filter(|r| r.exit == "start_named")
        .count();
    v.ticks(2); // launches the named send, receives partial chunk, stays in flight!
    let crash_key = port.last_quoted().expect("crash attempt quoted");
    let named_after_launch = port
        .records()
        .iter()
        .filter(|r| r.exit == "start_named")
        .count();
    assert_eq!(named_after_launch, named_before + 1);

    // Reopen THAT exact vault durably without closing the stream!
    v.close_durably();
    v.reopen();
    v.ticks_and_refusals(4);

    // Must NOT reissue the unmatched intent on restart, must close as NotConfirmed, exposure kept held!
    let named_after_reopen = port
        .records()
        .iter()
        .filter(|r| r.exit == "start_named")
        .count();
    assert_eq!(
        named_after_reopen, named_after_launch,
        "never reissue an unmatched intent on restart"
    );
    let retold = v.call_with_id(None, crash_id, model_verbs::GENERATE, crash_frame, place);
    assert_eq!(refused(retold).word, model_words::NOT_CONFIRMED);
    let crash_meter =
        read_meter(&mut v, crash_key.sent_under()).expect("crash meter preserved across reopen");
    assert_eq!(crash_meter.stage, MeterStage::Unknown);
    assert_eq!(crash_meter.hold.amount, TAKE);
    assert_eq!(line_seen(&mut v, credit_line).held, TAKE);
}

// ===========================================================================
// TEST 4: Measured home attempt has ZERO cash and its own ComputeSeconds cost,
//         separate from the explicit model call inside it; opaque local
//         executable harness causes ZERO invented calls on any Line.
// ===========================================================================
struct OpaqueHarnessBackend {
    script: PathBuf,
    execs: Mutex<Vec<Id>>,
    plans: Mutex<BTreeMap<Id, Plan>>,
    obs: Mutex<BTreeMap<Id, Observation>>,
}

impl OpaqueHarnessBackend {
    fn new(dir: &Path) -> Arc<Self> {
        let script = dir.join("opaque-harness.sh");
        // Local executable stand-in: pretends to make 3 internal sub-calls to stdout/file,
        // without going through Oneiron's Gate — must produce ZERO invented bookings!
        fs::write(
            &script,
            "#!/bin/sh\nset -eu\nout=\"$1\"\nmkdir -p \"$(dirname \"$out\")\"\n\
             printf 'opaque_internal_call=1\\nopaque_internal_call=2\\nopaque_internal_call=3\\n' > \"$out\"\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        Arc::new(Self {
            script,
            execs: Mutex::new(vec![]),
            plans: Mutex::new(BTreeMap::new()),
            obs: Mutex::new(BTreeMap::new()),
        })
    }

    fn finish_measured(&self, key: Id, measured_ms: u64) -> UnitEnd {
        let plan = self.plans.lock().unwrap().get(&key).unwrap().clone();
        let empty = Moment(plan.start.0.saturating_add(measured_ms));
        let end = UnitEnd {
            key,
            unit: plan.unit.clone(),
            cause: Cause::Exited,
            exit: Some(0),
            start: plan.start,
            empty,
            release: Id::of(
                Purpose::new("test.seat_egress.home_release"),
                &[key.as_bytes(), &empty.0.to_be_bytes()],
            ),
        };
        self.obs
            .lock()
            .unwrap()
            .insert(key, Observation::Empty(end.clone()));
        end
    }
}

impl Backend for OpaqueHarnessBackend {
    fn isolate(&self, _plan: &Plan) -> Result<(), UnitError> {
        Ok(())
    }

    fn arm(&self, _plan: &Plan, _journal: &Path) -> Result<(), UnitError> {
        Ok(())
    }

    fn exec(&self, plan: &Plan) -> Result<(), UnitError> {
        let out_file = plan.request.scratch.join("out/result.txt");
        let status = Command::new(&self.script)
            .arg(&out_file)
            .status()
            .expect("local executable stand-in runs");
        assert!(status.success(), "local executable stand-in exited cleanly");
        self.execs.lock().unwrap().push(plan.request.key);
        self.plans
            .lock()
            .unwrap()
            .insert(plan.request.key, plan.clone());
        self.obs
            .lock()
            .unwrap()
            .insert(plan.request.key, Observation::Live);
        Ok(())
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        Ok(self
            .obs
            .lock()
            .unwrap()
            .get(&plan.request.key)
            .cloned()
            .unwrap_or(Observation::Live))
    }

    fn stop(&self, _plan: &Plan) -> Result<(), UnitError> {
        Ok(())
    }
}

#[test]
fn measured_home_attempt_has_zero_cash_own_cost_and_counts_no_invented_calls() {
    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    let harness_dir = tempfile::tempdir().unwrap();
    let mirror = harness_dir.path().join("mirror");
    let state_dir = harness_dir.path().join("state");
    let scratch_dir = harness_dir.path().join("scratch");
    for d in [
        mirror.join("bin"),
        mirror.join("data"),
        state_dir.clone(),
        scratch_dir.clone(),
    ] {
        fs::create_dir_all(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let entry_bytes = b"#!/bin/sh\nexit 0\n";
    let input_bytes = b"home-input";
    fs::write(mirror.join("bin/run"), entry_bytes).unwrap();
    fs::write(mirror.join("data/in.bin"), input_bytes).unwrap();
    let backend = OpaqueHarnessBackend::new(harness_dir.path());

    let mut v = open_egress_vault(wire, &port, vec![], None);
    for pack_name in [
        pack_talk::PACK,
        pack_notes::PACK,
        pack_tasks::PACK,
        pack_gpu_jobs::PACK,
        pack_linux_scope::PACK,
    ] {
        let decl = v
            .build
            .compiled
            .iter()
            .find(|d| d.name == pack_name)
            .unwrap()
            .clone();
        v.install(&decl);
    }

    let place = world_place("garden-home");
    let owner = v.owner_person();
    let machine_id = v.host().gate().machine();
    let compute_line = v.open_line_with_cap(
        owner,
        Unit::new(UnitClass::ComputeSeconds, COMPUTE_UNIT),
        place,
        60,
    );
    let credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let cash_line = v.open_line_with_cap(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place, 1000);
    port.set_default_line(credit_line);

    let prov = provider_row(wire, "home-chat", "127.0.0.1:18301", None);
    put_servers(&mut v, wire, &[&prov]);
    put_model_and_offers(
        &mut v,
        place,
        Prices::default(),
        &[("chat", &prov, PaidBy::Free)],
    );

    // Set up room, wake clock, lead & carrier, and install LocalScope on the same vault!
    let alice = v.let_in_agent("lead-alice", None);
    let carrier = v.let_in_agent("carrier-1", None);
    v.name_agent(alice.person);
    v.name_agent(carrier.person);
    let make_room_frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&()).unwrap(),
        ..Default::default()
    };
    let room: Id = decode(
        &done(
            v.owner_frame(Name::new("scope.make_room"), make_room_frame, place),
            &Name::new("scope.make_room"),
        )
        .0,
    );
    for who in [alice.person.0, carrier.person.0] {
        let add = core_scope::RoomAdd {
            room,
            who,
            history: core_scope::History::Full,
            role: None,
        };
        let add_frame = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&add).unwrap(),
            ..Default::default()
        };
        done(
            v.owner_frame(Name::new("scope.add_to_room"), add_frame, place),
            &Name::new("scope.add_to_room"),
        );
    }
    let wake_map = Value::Map(BTreeMap::from([(
        place.world.to_hex(),
        Value::Map(BTreeMap::from([
            ("gap_s".into(), Value::Int(1)),
            ("per_hour".into(), Value::Int(60)),
            ("deadline_s".into(), Value::Int(300)),
        ])),
    )]));
    set_vault(&mut v, Name::new("talk.wake.clock"), wake_map);
    let _: note_forms::Created = v.owner(
        pack_notes::verbs::CREATE,
        &note_forms::CreateArgs {
            kind: "observation".into(),
            title: "resumed".into(),
            text: "wake control decision: resumed".into(),
            tags: vec!["wake-pause".into()],
            about: vec![],
            overrides: Default::default(),
            source: Source::UserStated,
            written_from: vec![],
            origin: None,
        },
        place,
    );
    let fast_every = Trigger::Every {
        period_ms: 50,
        first: None,
    }
    .to_value();
    set_vault(&mut v, gpu_keys::LOOP_PLACE_EVERY, fast_every.clone());
    set_vault(&mut v, gpu_keys::LOOP_SERVE_EVERY, fast_every);
    let set_machine_setting = |v: &mut Vault, key: Name, value: Value| {
        let slot = core_gate::core_body::part_a::setting::SlotValue {
            key,
            place: SettingPlace::Machine(machine_id),
            value,
        };
        let ans = v.owner_answer(SET, &slot, log_place());
        v.done_or_confirmed(ans, &SET);
    };
    set_machine_setting(
        &mut v,
        gpu_keys::SCOPE_FILLED_BY,
        Value::Text("linux-scope".into()),
    );
    set_machine_setting(
        &mut v,
        gpu_keys::MACHINE_EXECUTION,
        Value::Name(Name::new("on")),
    );

    v.give(
        pack_holder(&pack_gpu_jobs::PACK),
        None,
        &[
            pack_tasks::verbs::GET,
            pack_tasks::verbs::BRIEF,
            powers::READ,
        ],
        Reach::At(place),
    );
    let lead_powers = [
        powers::READ,
        pack_tasks::verbs::GET,
        pack_tasks::verbs::BRIEF,
        pack_tasks::verbs::DISPATCH,
        pack_notes::verbs::CREATE,
        gpu_verbs::WORKLOAD_PIN,
        gpu_verbs::ORDER_AUTHORIZE,
        gpu_verbs::ORDER_READ,
        gpu_verbs::ORDER_BY_KEY,
        gpu_verbs::ORDER_BOUND,
    ];
    let mut maxima = BTreeMap::new();
    maxima.insert(compute_line.0, 60);
    let alice_grant = v
        .give_with_line_maxima(
            Holder::person(alice.person),
            Some(roles::MEMBER),
            &lead_powers,
            Reach::At(place),
            maxima,
        )
        .0;
    v.give(
        Holder::person(carrier.person),
        Some(roles::MEMBER),
        &[
            powers::READ,
            pack_tasks::verbs::GET,
            pack_tasks::verbs::BRIEF,
            gpu_verbs::ORDER_PLACE_BOUND,
            gpu_verbs::ORDER_BOUND,
            gpu_verbs::ORDER_READ,
        ],
        Reach::At(place),
    );

    // Post signed ComputeSeconds authority for home & alice.
    post_limits(
        &mut v,
        "home-compute",
        place,
        None,
        vec![
            compute_authority_limit(owner.0, place, 60, None),
            compute_authority_limit(owner.0, place, 60, Some(alice.person.0)),
        ],
    );

    // Pin workload, authorize ticket, and redeem bound order as alice / carrier BEFORE installing
    // LocalScope and enabling machine execution.
    let mut create = task_forms::CreateArgs::line("Measured home attempt");
    create.brief.objective = "Run opaque local executable harness".into();
    let created_task: task_forms::Created = v.owner(pack_tasks::verbs::CREATE, &create, place);

    done(
        v.call_as(
            &alice.key,
            pack_tasks::verbs::DISPATCH,
            &task_forms::DispatchArgs {
                gives: vec![task_forms::AssignArgs {
                    task: created_task.task,
                    to: carrier.person.0,
                }],
            },
            place,
        ),
        &pack_tasks::verbs::DISPATCH,
    );
    let get_bytes = done(
        v.call_as(
            &alice.key,
            pack_tasks::verbs::GET,
            &task_forms::DispatchQuery {
                task: created_task.task,
                dispatch_view: true,
            },
            place,
        ),
        &pack_tasks::verbs::GET,
    )
    .0;
    let (prefix, len_bytes) = get_bytes.split_last_chunk::<4>().unwrap();
    let (_, tail_bytes) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len_bytes) as usize);
    let assignment: gpu_forms::DispatchSeen =
        postcard::from_bytes::<Option<gpu_forms::DispatchSeen>>(tail_bytes)
            .unwrap()
            .expect("dispatch view present");

    let ticket_id = id("home-ticket-1");
    let note_created: note_forms::Created = decode(
        &done(
            v.call_as(
                &alice.key,
                pack_notes::verbs::CREATE,
                &note_forms::CreateArgs {
                    kind: "observation".into(),
                    title: format!("request job: ticket:{}", ticket_id.to_hex()),
                    text: format!("ticket:{}", ticket_id.to_hex()),
                    tags: vec!["request".into(), "request-job".into()],
                    about: vec![],
                    overrides: Default::default(),
                    source: Source::Generated,
                    written_from: vec![],
                    origin: None,
                },
                place,
            ),
            &pack_notes::verbs::CREATE,
        )
        .0,
    );

    let entry_hash = ContentHash::of(entry_bytes);
    let input_hash = ContentHash::of(input_bytes);
    let input_file_hash = file_hash(input_bytes);
    let spec = UnitSpec {
        entry: "bin/run".into(),
        pin: entry_hash,
        inputs: vec![("data/in.bin".into(), input_hash)],
        tasks: 16,
        grace_ms: 1_000,
    };
    let pin = gpu_forms::WorkloadPin {
        scope_form: SCOPE_UNIT,
        spec: postcard::to_allocvec(&spec).unwrap(),
        args: vec![
            "bin/run".into(),
            "local-unit".into(),
            "1".into(),
            "exact".into(),
            "data/in.bin".into(),
            hex::encode(&input_file_hash),
        ],
        outputs: vec!["out/result.txt".into()],
        network: gpu_forms::NETWORK_NONE,
        require: vec![],
        request: gpu_forms::Request {
            threads: 2,
            memory_mib: 64,
            disk_mib: 128,
            devices: vec![],
            tools: vec![],
            whole_machine: false,
        },
        retry_safe: false,
        resumable: false,
    };
    let workload: gpu_forms::WorkloadRef = decode(
        &done(
            v.call_as(&alice.key, gpu_verbs::WORKLOAD_PIN, &pin, place),
            &gpu_verbs::WORKLOAD_PIN,
        )
        .0,
    );
    let cutoff_ms = 6_000u64;
    let place_args = gpu_forms::PlaceArgs {
        workload: workload.workload,
        request: None,
        cutoff_ms: Some(cutoff_ms),
        limits: gpu_forms::Limits {
            machines: vec![machine_id],
            ..Default::default()
        },
        wishes: gpu_forms::Wishes::default(),
        class: gpu_forms::OrderClass::Normal,
        wait: gpu_forms::Wait::Until(Moment(v.now() + cutoff_ms + 60_000)),
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: Some(note_created.note),
    };
    let ticket = gpu_forms::JobTicket {
        ticket: ticket_id,
        target: gpu_forms::ReturnPath {
            place,
            lead: alice.person.0,
            carrier: carrier.person.0,
            room,
            request: note_created.note,
            task: assignment.task,
            dispatch: assignment.given,
            attempt: assignment.attempt,
            grant: alice_grant,
        },
        assignment,
        need: "Run opaque local executable harness".into(),
        prompt: "run-opaque".into(),
        difficulty: gpu_forms::Difficulty::Easy,
        deliverable: "out/result.txt".into(),
        budget: cutoff_ms.div_ceil(1_000),
        unit: "second".into(),
        deadline: Moment(v.now() + cutoff_ms + 120_000),
        entry: "bin/run".into(),
        inputs: vec![("data/in.bin".into(), input_file_hash)],
        model: "local-unit".into(),
        revision: "1".into(),
        rule: "exact".into(),
        verdict_file: "out/result.txt".into(),
        recipient: alice.person.0,
        order: place_args,
    };
    let auth_id: Id = decode(
        &done(
            v.call_as(&alice.key, gpu_verbs::ORDER_AUTHORIZE, &ticket, place),
            &gpu_verbs::ORDER_AUTHORIZE,
        )
        .0,
    );
    assert_eq!(auth_id, ticket_id);
    let redeemed: gpu_forms::OrderOutcome = decode(
        &done(
            v.call_as(
                &carrier.key,
                gpu_verbs::ORDER_PLACE_BOUND,
                &gpu_forms::Redemption {
                    ticket: ticket_id,
                    request: note_created.note,
                    expected: None,
                },
                place,
            ),
            &gpu_verbs::ORDER_PLACE_BOUND,
        )
        .0,
    );
    let order_id = redeemed.order;
    let attempt_key = Id::of(
        pack_gpu_jobs::purposes::ATTEMPT_KEY,
        &[order_id.as_bytes(), &1u16.to_be_bytes()],
    );

    // Install real LocalScope into Vault's build and reopen THAT exact vault!
    let scope = LocalScope {
        machine: machine_id,
        place,
        room,
        lead: alice.person.0,
        mirror: mirror.clone(),
        state: state_dir,
        scratch: scratch_dir.clone(),
        account: "home-acct".into(),
        line: compute_line.0,
        unit: COMPUTE_UNIT,
    };
    let mut temp_opening = v.machine.opening();
    local_scope::install(&mut temp_opening, scope, backend.clone()).expect("local_scope installs");
    v.build.outside.extend(temp_opening.ports.outside);
    v.close_durably();
    v.reopen();

    // Tick loops until our opaque local executable harness runs!
    let mut launched = false;
    for _ in 0..30 {
        v.machine.later(100);
        v.ticks_and_refusals(1);
        if backend.execs.lock().unwrap().contains(&attempt_key) {
            launched = true;
            break;
        }
    }
    assert!(launched, "home attempt launched through real LocalScope");
    assert_eq!(
        line_seen(&mut v, compute_line).held,
        6,
        "reserved 6 compute seconds for 6000ms cutoff"
    );
    assert_eq!(
        (
            line_seen(&mut v, cash_line).held,
            line_seen(&mut v, cash_line).spent
        ),
        (0, 0),
        "measured home attempt has zero cash"
    );
    assert_eq!(
        port.send_count(),
        0,
        "opaque local harness made zero invented outside model calls"
    );

    // Finish the local harness after 1400ms -> rounds up to 2 ComputeSeconds, zero cash!
    let end = backend.finish_measured(attempt_key, 1_400);
    v.machine.at(end.empty.0 + 100);
    for _ in 0..25 {
        v.machine.later(100);
        v.ticks_and_refusals(1);
        if line_seen(&mut v, compute_line).held == 0 && line_seen(&mut v, compute_line).spent == 2 {
            break;
        }
    }
    assert_eq!(
        (
            line_seen(&mut v, compute_line).held,
            line_seen(&mut v, compute_line).spent
        ),
        (0, 2),
        "1400ms measured home attempt settles to 2 ComputeSeconds"
    );
    let home_meter = read_meter(&mut v, attempt_key).expect("home attempt meter reading");
    assert_eq!(home_meter.stage, MeterStage::Settled);
    assert_eq!(home_meter.hold.charged, 2);
    assert!(
        home_meter.cash.is_none() || home_meter.cash == Some(0),
        "measured home attempt has zero cash: {:?}",
        home_meter.cash
    );
    // Verify the opaque harness actually wrote its 3 fake internal call markers on disk.
    let harness_out = fs::read_to_string(
        scratch_dir
            .join(attempt_key.to_hex())
            .join("out/result.txt"),
    )
    .or_else(|_| {
        let mut files = Vec::new();
        walk_files(&scratch_dir, &mut files);
        let found = files
            .into_iter()
            .find(|p| p.ends_with("result.txt"))
            .expect("harness wrote result.txt");
        fs::read_to_string(found)
    })
    .unwrap();
    assert!(harness_out.contains("opaque_internal_call=3"));

    // Separate explicit model call on Credit line -> its own 1 booking, separate from home attempt!
    port.push_reply(ScriptedReply::ChatSse {
        text: "explicit-call-ok".into(),
    });
    let explicit_ans = drive_generate(
        &mut v,
        None,
        CallId(id("explicit-inside-home")),
        "chat",
        "explicit model call",
        place,
    );
    done(explicit_ans, &model_verbs::GENERATE);
    assert_eq!(port.send_count(), 1, "only the 1 explicit model call sent");
    assert_eq!(
        (
            line_seen(&mut v, credit_line).held,
            line_seen(&mut v, credit_line).spent
        ),
        (0, TAKE),
        "explicit call has its own separate Credit booking"
    );
    assert_eq!(
        line_seen(&mut v, compute_line).spent,
        2,
        "home attempt ComputeSeconds cost stays separate"
    );
    assert_eq!(
        (
            line_seen(&mut v, cash_line).held,
            line_seen(&mut v, cash_line).spent
        ),
        (0, 0),
        "zero cash spent anywhere"
    );
}

// ===========================================================================
// TEST 5: Contention at BOTH a shared provider AND a shared person (and parent
//         tree) across places: held loser with shortfall, independent capacity
//         still usable, and NO spill, top-up, or cash substitute.
// ===========================================================================
#[test]
fn contention_across_shared_provider_and_shared_person_across_places() {
    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    let mut v = open_egress_vault(wire, &port, vec![], None);
    let world = world_place("garden-contend");
    let place_a = sub_place("garden-contend", "place-a");
    let place_b = sub_place("garden-contend", "place-b");
    let owner = v.owner_person();

    let shared_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), world);
    let indep_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), world);
    let decoy_cash =
        v.open_line_with_cap(owner, Unit::new(UnitClass::Cash, CASH_UNIT), world, 10_000);
    port.set_provider_line("shared-prov", shared_line);
    port.set_provider_line("indep-prov", indep_line);

    let shared_prov = provider_row(wire, "shared-prov", "127.0.0.1:18401", None);
    let indep_prov = provider_row(wire, "indep-prov", "127.0.0.1:18402", None);
    put_servers(&mut v, wire, &[&shared_prov, &indep_prov]);
    put_model_and_offers(
        &mut v,
        world,
        Prices::default(),
        &[
            ("shared", &shared_prov, PaidBy::Plan),
            ("indep", &indep_prov, PaidBy::Plan),
        ],
    );

    let alice = v.let_in("alice", None);
    let bob = v.let_in("bob", None);
    let child = v.let_in("child-of-alice", None);
    port.set_parents(child.person.0, vec![alice.person.0]);

    let maxima = BTreeMap::from([
        (shared_line.0, 1_000),
        (indep_line.0, 1_000),
        (decoy_cash.0, 1_000),
    ]);
    // G109 reads the Vault's wire_chat.servers when binding a loopback offer. On resume
    // the Gate rechecks that read before handing back the binding. Give sight of the
    // Setting's place, not a wider reach for model calls or spending.
    let servers = v.host().gate().store_snapshot().scan(
        &Name::new("setting.value"),
        format!("{}\0", wire.name("servers")).as_bytes(),
    );
    let [(_, server_row)] = servers.as_slice() else {
        panic!("expected one Vault server setting");
    };
    for person in [alice.person, bob.person, child.person] {
        v.give(
            Holder::person(person),
            None,
            &[powers::READ],
            Reach::At(server_row.place),
        );
        v.give_with_line_maxima(
            Holder::person(person),
            Some(roles::MEMBER),
            &[],
            Reach::At(world),
            maxima.clone(),
        );
    }

    // ---- Phase 1: Shared provider contention across places (cap = 10, quote = 7) ----
    let rev1 = post_limits(
        &mut v,
        "shared-policy",
        world,
        None,
        vec![credit_limit(
            "shared-prov",
            owner.0,
            world,
            10,
            None,
            None,
            None,
        )],
    );

    // Winner: alice at place_a books 7 on shared-prov -> succeeds!
    port.push_reply(ScriptedReply::ChatSse {
        text: "alice-place-a".into(),
    });
    let a1 = drive_generate(
        &mut v,
        Some(alice.key),
        CallId(id("contend-a1")),
        "shared",
        "alice at place a",
        place_a,
    );
    done(a1, &model_verbs::GENERATE);
    assert_eq!(line_seen(&mut v, shared_line).spent, TAKE);
    assert_eq!(port.send_count(), 1);

    // Loser: bob at place_b asks for 7 on shared-prov (only 3 left) -> HELD with shortfall 4!
    let b_lost = drive_generate(
        &mut v,
        Some(bob.key),
        CallId(id("contend-b-shared")),
        "shared",
        "bob at place b",
        place_b,
    );
    assert!(
        matches!(b_lost, CallAnswer::Held { .. }),
        "bob must be held on shared provider across places: {b_lost:?}"
    );
    assert_eq!(port.send_count(), 1, "held loser sent zero bytes");
    let b_lost_key = port.last_quoted().expect("bob quoted");
    let b_decs = open_decisions(&mut v, b_lost_key.sent_under());
    let b_held = b_decs
        .iter()
        .find(|d| d.outcome == EgressOutcome::Held)
        .expect("sealed Held decision for bob");
    assert_eq!(b_held.quote_amount, Some(7));
    assert_eq!(b_held.room, Some(3));
    assert_eq!(b_held.shortfall, Some(4));

    // Independent capacity still usable: bob at place_b calls indep-prov -> runs cleanly!
    port.push_reply(ScriptedReply::ChatSse {
        text: "bob-indep-ok".into(),
    });
    let b_indep = drive_generate(
        &mut v,
        Some(bob.key),
        CallId(id("contend-b-indep")),
        "indep",
        "bob indep",
        place_b,
    );
    done(b_indep, &model_verbs::GENERATE);
    assert_eq!(line_seen(&mut v, indep_line).spent, TAKE);
    assert_eq!(port.send_count(), 2);
    // No spill, top-up, or cash substitute!
    assert_eq!(
        (
            line_seen(&mut v, decoy_cash).held,
            line_seen(&mut v, decoy_cash).spent
        ),
        (0, 0),
        "no cash substitute"
    );
    assert_eq!(
        line_seen(&mut v, shared_line).spent,
        TAKE,
        "no spill or top-up on shared provider"
    );

    // ---- Phase 2: Shared person & parent-tree contention across places ----
    // Raise shared-prov cap to 30, and set alice's tree/person cap across world to 10.
    post_limits(
        &mut v,
        "shared-policy",
        world,
        Some(&rev1),
        vec![
            credit_limit("shared-prov", owner.0, world, 30, None, None, None),
            credit_limit(
                "shared-prov",
                owner.0,
                world,
                10,
                None,
                Some(alice.person.0),
                None,
            ),
        ],
    );

    // alice ALREADY spent 7 at place_a -> alice at place_b asking for 7 is HELD (room 3, shortfall 4)!
    let a2 = drive_generate(
        &mut v,
        Some(alice.key),
        CallId(id("contend-a-place-b")),
        "shared",
        "alice at place b",
        place_b,
    );
    assert!(
        matches!(a2, CallAnswer::Held { .. }),
        "alice must be held across places under shared person/tree cap: {a2:?}"
    );
    let a2_key = port.last_quoted().expect("alice place b quoted");
    let a2_decs = open_decisions(&mut v, a2_key.sent_under());
    let a2_held = a2_decs
        .iter()
        .find(|d| d.outcome == EgressOutcome::Held)
        .expect("sealed Held decision for alice across places");
    assert_eq!(a2_held.room, Some(3));
    assert_eq!(a2_held.shortfall, Some(4));

    // child (with parent = alice) at place_b asking for 7 is ALSO HELD under alice's tree cap!
    let c1 = drive_generate(
        &mut v,
        Some(child.key),
        CallId(id("contend-child-place-b")),
        "shared",
        "child under alice tree",
        place_b,
    );
    assert!(
        matches!(c1, CallAnswer::Held { .. }),
        "child under alice's parent tree must be held: {c1:?}"
    );
    let c1_key = port.last_quoted().expect("child quoted");
    let c1_decs = open_decisions(&mut v, c1_key.sent_under());
    let c1_held = c1_decs
        .iter()
        .find(|d| d.outcome == EgressOutcome::Held)
        .expect("sealed Held decision for child");
    assert_eq!(c1_held.room, Some(3));
    assert_eq!(c1_held.shortfall, Some(4));
    assert_eq!(port.send_count(), 2, "neither alice nor child sent bytes");

    // Independent person bob at place_b on shared-prov STILL has capacity and succeeds cleanly!
    port.push_reply(ScriptedReply::ChatSse {
        text: "bob-shared-ok".into(),
    });
    let b2 = drive_generate(
        &mut v,
        Some(bob.key),
        CallId(id("contend-bob-shared-ok")),
        "shared",
        "bob independent person",
        place_b,
    );
    done(b2, &model_verbs::GENERATE);
    assert_eq!(port.send_count(), 3);
    assert_eq!(line_seen(&mut v, shared_line).spent, 2 * TAKE);
    assert_eq!(
        (
            line_seen(&mut v, decoy_cash).held,
            line_seen(&mut v, decoy_cash).spent
        ),
        (0, 0),
        "decoy cash line untouched throughout contention"
    );
}

// ===========================================================================
// TEST 6: Denial, exact app approval after hold, echoed error, local sealed
//         ARCH-0047 egress decisions with policy version & digest (safe refs
//         only outside capsule), and last-hop-only synthetic credential
//         resolution (absent from payloads, workspace, ledger, logs, errors,
//         results, and replica).
// ===========================================================================
#[test]
fn denial_exact_approval_echoed_error_sealed_decisions_and_last_hop_secret() {
    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    let mut v = open_egress_vault(wire, &port, vec![], None);
    let place = world_place("garden-secret");
    let owner = v.owner_person();

    let line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    port.set_default_line(line);

    let host_addr = "secret-provider.example:443";
    let login = put_secret(
        &mut v,
        host_addr,
        wire.serve(),
        false,
        SYNTHETIC_SECRET,
        place,
    );
    let prov = provider_row(wire, "secret-box", host_addr, Some(login));
    put_servers(&mut v, wire, &[&prov]);
    put_model_and_offers(
        &mut v,
        place,
        Prices::default(),
        &[("sec", &prov, PaidBy::Plan)],
    );

    // Policy v1: cap = 4 (< TAKE = 7) so sends are held with shortfall = 3!
    let rev1 = post_limits(
        &mut v,
        "sec-policy",
        place,
        None,
        vec![credit_limit(
            "secret-box",
            owner.0,
            place,
            4,
            None,
            None,
            None,
        )],
    );
    assert_eq!(rev1.change.revision, 1);

    // ---- 1. DENIAL ----
    let deny_id = CallId(id("sec-deny"));
    let deny_frame = ActInput {
        args: postcard::to_allocvec(&chat_call(Bind::Role("sec".into()), "denied prompt")).unwrap(),
        ..Default::default()
    };
    let held_deny = v.call_with_id(
        None,
        deny_id,
        model_verbs::GENERATE,
        deny_frame.clone(),
        place,
    );
    assert!(matches!(held_deny, CallAnswer::Held { .. }));
    let deny_key = port.last_quoted().expect("deny quoted");
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    let deny_ask = asks[0].clone();
    done(v.answer_ask_with(&deny_ask, Reply::Deny), &checkin::ANSWER);
    v.ticks_and_refusals(6);
    assert_eq!(port.send_count(), 0, "denied call sent zero bytes");
    let deny_final = v.call_with_id(None, deny_id, model_verbs::GENERATE, deny_frame, place);
    let deny_err = refused(deny_final);
    assert_eq!(deny_err.word.as_str(), "gate.ask_denied");
    assert_no_secret_bytes("denial error", deny_err.why.as_bytes());

    let deny_refs = v.host().gate().egress_decision_refs(deny_key.sent_under());
    let deny_decs = open_decisions(&mut v, deny_key.sent_under());
    assert_eq!(deny_refs.len(), 2, "Held then Denied sealed decisions");
    assert_eq!(deny_decs.len(), 2);
    assert_eq!(deny_decs[0].outcome, EgressOutcome::Held);
    assert_eq!(deny_decs[0].policy_version, 1);
    assert_eq!(deny_decs[0].room, Some(4));
    assert_eq!(deny_decs[0].shortfall, Some(3));
    assert_eq!(deny_decs[1].outcome, EgressOutcome::Denied);
    assert_eq!(deny_decs[1].policy_version, 1);
    assert_eq!(deny_decs[1].policy_digest, deny_decs[0].policy_digest);
    assert_eq!(deny_decs[1].word, Some(Name::new("gate.ask_denied")));
    // Verify raw stored bytes in `gate.local` hide plaintext provider/account details!
    let raw_dec_row = v
        .host()
        .gate()
        .store_snapshot()
        .get(&egress_decision_key(deny_key.sent_under(), 0))
        .expect("raw sealed decision row exists locally");
    assert!(
        !bytes_contain(&raw_dec_row.body, b"secret-box"),
        "sealed decision body hides provider outside capsule"
    );
    let d1_digest = deny_decs[0].policy_digest;

    // ---- 2. EXACT APP APPROVAL AFTER A HOLD ----
    let appr_id = CallId(id("sec-approve"));
    let appr_frame = ActInput {
        args: postcard::to_allocvec(&chat_call(Bind::Role("sec".into()), "approved prompt"))
            .unwrap(),
        ..Default::default()
    };
    let held_appr = v.call_with_id(
        None,
        appr_id,
        model_verbs::GENERATE,
        appr_frame.clone(),
        place,
    );
    assert!(matches!(held_appr, CallAnswer::Held { .. }));
    let appr_key = port.last_quoted().expect("approval quoted");
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    let appr_ask = asks[0].clone();

    // Wrong effect in checkin.answer MUST be refused!
    let wrong_args = AnswerArgs {
        ask: appr_ask.ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::ConfirmByHand,
        effect: id("wrong-effect"),
    };
    let wrong_ans = v.owner_answer(checkin::ANSWER, &wrong_args, log_place());
    assert!(
        matches!(wrong_ans, CallAnswer::Refused { .. }),
        "approval with wrong effect must be refused: {wrong_ans:?}"
    );
    assert_eq!(port.send_count(), 0, "wrong effect sent zero bytes");

    // Raise policy to v2 (cap = 30) and approve the EXACT (ask, effect)!
    let rev2 = post_limits(
        &mut v,
        "sec-policy",
        place,
        Some(&rev1),
        vec![credit_limit(
            "secret-box",
            owner.0,
            place,
            30,
            None,
            None,
            None,
        )],
    );
    assert_eq!(rev2.change.revision, 2);
    port.push_reply(ScriptedReply::ChatSse {
        text: "approved-and-delivered".into(),
    });
    done(
        v.answer_ask_with(&appr_ask, Reply::ApproveOnce),
        &checkin::ANSWER,
    );
    let mut appr_final = held_appr;
    for _ in 0..16 {
        v.ticks(1);
        appr_final = v.call_with_id(
            None,
            appr_id,
            model_verbs::GENERATE,
            appr_frame.clone(),
            place,
        );
        if !matches!(appr_final, CallAnswer::Held { .. }) {
            break;
        }
    }
    let (appr_bytes, _) = done(appr_final, &model_verbs::GENERATE);
    let appr_out: CallAnswered = decode(&appr_bytes);
    assert_eq!(appr_out.parts, [text_part("approved-and-delivered")]);
    assert_no_secret_bytes("approved result", &appr_bytes);
    assert_eq!(port.send_count(), 1, "approved call sent exactly once");

    // Verify last-hop-only synthetic credential placement on the recorded WireRequest!
    let rec0 = &port.records()[0];
    assert_eq!(rec0.act, appr_key.sent_under());
    assert_eq!(rec0.destination, host_addr);
    assert_eq!(rec0.method, "POST");
    assert_eq!(rec0.path, "/v1/chat/completions");
    assert_eq!(
        rec0.placed_header
            .as_ref()
            .map(|(k, v)| (k.as_str(), v.as_slice())),
        Some((
            "authorization",
            format!("Bearer {SYNTHETIC_SECRET}").as_bytes()
        )),
        "synthetic credential resolved ONLY at last hop in WireRequest.header"
    );
    assert_no_secret_bytes("wire payload", &rec0.payload);
    for (k, val) in &rec0.headers {
        assert_no_secret_bytes("wire own header name", k.as_bytes());
        assert_no_secret_bytes("wire own header value", val.as_bytes());
    }

    // Verify local sealed ARCH-0047 decisions for exact approval after hold (v1 Held -> v2 ApprovedAfterHold)!
    let appr_decs = open_decisions(&mut v, appr_key.sent_under());
    assert_eq!(
        appr_decs.len(),
        2,
        "Held then ApprovedAfterHold: {appr_decs:?}"
    );
    assert_eq!(appr_decs[0].outcome, EgressOutcome::Held);
    assert_eq!(appr_decs[0].policy_version, 1);
    assert_eq!(appr_decs[0].policy_digest, d1_digest);
    assert_eq!(appr_decs[0].shortfall, Some(3));
    assert_eq!(appr_decs[1].outcome, EgressOutcome::ApprovedAfterHold);
    assert_eq!(appr_decs[1].policy_version, 2);
    assert_ne!(appr_decs[1].policy_digest, d1_digest);
    assert_eq!(appr_decs[1].shortfall, Some(0));
    assert!(appr_decs[1].hold.is_some());
    let d2_digest = appr_decs[1].policy_digest;

    // ---- 3. ECHOED ERROR ----
    let b64_secret = String::from_utf8(b64_standard(SYNTHETIC_SECRET.as_bytes())).unwrap();
    let pct_secret = String::from_utf8(percent_hex(SYNTHETIC_SECRET.as_bytes())).unwrap();
    port.push_reply(ScriptedReply::HttpError {
        status: 500,
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("x-upstream-echo".into(), format!("hdr-{SYNTHETIC_SECRET}")),
        ],
        body: format!(
            "{{\"error\":{{\"message\":\"echoed raw={SYNTHETIC_SECRET} b64={b64_secret} pct={pct_secret}\"}}}}"
        ),
    });
    let err_id = CallId(id("sec-echoed-error"));
    let err_ans = drive_generate(&mut v, None, err_id, "sec", "trigger echo error", place);
    let echo_refusal = refused(err_ans);
    assert_no_secret_bytes("echoed refusal word", echo_refusal.word.as_str().as_bytes());
    assert_no_secret_bytes("echoed refusal why", echo_refusal.why.as_bytes());
    let err_key = port.last_quoted().expect("echo error quoted");

    let err_refs = v.host().gate().egress_decision_refs(err_key.sent_under());
    let err_decs = open_decisions(&mut v, err_key.sent_under());
    assert!(
        err_decs.iter().any(|d| d.outcome == EgressOutcome::Error
            && d.policy_version == 2
            && d.policy_digest == d2_digest),
        "local sealed ARCH-0047 Error decision must carry policy v2 & digest: {err_decs:?}"
    );
    for r in &err_refs {
        assert_no_secret_bytes("decision ref", &postcard::to_allocvec(r).unwrap());
    }
    for d in &err_decs {
        assert_no_secret_bytes("opened decision", &postcard::to_allocvec(d).unwrap());
    }

    // ---- 4. REPLICA EXCLUSION & FULL SECRET ABSENCE AUDIT ----
    let now = times_now(&v);
    let home_point = v.host().gate().home_point(now);
    assert_no_secret_bytes(
        "replica home_point",
        &postcard::to_allocvec(&home_point).unwrap(),
    );
    let snap = v.host().gate().store_snapshot();
    for rk in home_point.rows.keys() {
        assert_ne!(
            rk.table,
            core_gate::kinds::TABLE_LOCAL,
            "local sealed ARCH-0047 egress decisions must NEVER enter replica"
        );
        assert_ne!(
            rk.table,
            Name::new("gate.meter"),
            "local meter table must NEVER enter replica"
        );
        if let Some(row) = snap.get(rk) {
            assert_no_secret_bytes("replica travelling row key", &rk.key);
            assert_no_secret_bytes("replica travelling row body", &row.body);
        }
    }

    // Close durably and audit EVERY stored row in the closed vault ledger + vault files on disk!
    v.close_durably();
    for (rk, row) in v.machine.stored_rows() {
        assert_no_secret_bytes(&format!("ledger key {}", rk.table), &rk.key);
        assert_no_secret_bytes(&format!("ledger body {}", rk.table), &row.body);
    }
    let mut disk_files = Vec::new();
    walk_files(&v.machine.data(), &mut disk_files);
    for file in disk_files {
        let bytes = fs::read(&file).unwrap();
        assert_no_secret_bytes(&format!("vault disk file {}", file.display()), &bytes);
    }
}

// ===========================================================================
// TEST 6: Exit #2 non-named awaited metered send (`WireBody::send` via
//         `meter_awaited_send`) re-verifies `budget.limits`, `line.cap`, and
//         `port.meter_quote` at dispatch time before a single byte leaves.
// ===========================================================================
#[test]
fn exit2_awaited_metered_send_rechecks_limits_line_cap_and_quote_at_dispatch() {
    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    port.set_meter_legacy_send(true);
    let mut v = open_egress_vault(wire, &port, vec![], None);
    let place = world_place("garden-exit2-dispatch");
    let owner = v.owner_person();

    let credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let cash_line = v.open_line(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place);
    let host_credit = "own-exit2-credit.invalid";
    let host_cash = "own-exit2-cash.invalid";
    port.set_provider_line(host_credit, credit_line);
    port.set_provider_line(host_cash, cash_line);

    let p_tight = provider_row(wire, "legacy-tight", host_credit, None);
    let p_pause = provider_row(wire, "legacy-pause", host_credit, None);
    let p_cap = provider_row(wire, "legacy-cap", host_credit, None);
    let p_quote = provider_row(wire, "legacy-quote", host_credit, None);
    let p_qerr = provider_row(wire, "legacy-qerr", host_credit, None);
    let p_cash_rev = provider_row(wire, "legacy-cash-rev", host_cash, None);
    let p_cash_ok = provider_row(wire, "legacy-cash-ok", host_cash, None);
    set_vault(
        &mut v,
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(host_credit.into()),
    );
    put_model_and_offers(
        &mut v,
        place,
        Prices::default(),
        &[
            ("tight", &p_tight, PaidBy::Free),
            ("pause", &p_pause, PaidBy::Free),
            ("cap", &p_cap, PaidBy::Free),
            ("quote", &p_quote, PaidBy::Free),
            ("qerr", &p_qerr, PaidBy::Free),
            ("cash-rev", &p_cash_rev, PaidBy::Free),
            ("cash-ok", &p_cash_ok, PaidBy::Free),
        ],
    );

    let queue_legacy = |v: &mut Vault, tag: &str, role: &str, line: LineId| {
        let call_id = CallId(id(tag));
        let frame = ActInput {
            args: postcard::to_allocvec(&chat_call(Bind::Role(role.into()), tag)).unwrap(),
            ..Default::default()
        };
        let asks_before = v.open_asks().len();
        let ans = v.call_with_id(None, call_id, model_verbs::GENERATE, frame.clone(), place);
        assert!(
            matches!(ans, CallAnswer::Held { .. }),
            "{tag}: expected awaited hold at call time: {ans:?}"
        );
        assert_eq!(
            v.open_asks().len(),
            asks_before,
            "{tag}: admitted awaited send must not open a policy ask"
        );
        let key = port.last_quoted().expect("quoted awaited send");
        let intent = read_intent(&v.host().gate().store_snapshot(), &key)
            .unwrap()
            .expect("intent written");
        assert_eq!(
            intent.operation,
            Some(wire.name("provider.send")),
            "{tag}: must take Exit #2 non-named WireBody::send path"
        );
        assert_eq!(
            read_meter(v, key.sent_under()).unwrap().stage,
            MeterStage::Intended
        );
        assert_eq!(line_seen(v, line).held, TAKE);
        (call_id, frame, key)
    };

    let finish_blocked = |v: &mut Vault,
                          tag: &str,
                          call_id: CallId,
                          frame: ActInput,
                          key: IntentKey,
                          line: LineId| {
        v.ticks_and_refusals(6);
        assert_eq!(
            port.total_bytes(),
            0,
            "{tag}: zero bytes must leave when blocked at dispatch"
        );
        assert_eq!(port.send_count(), 0, "{tag}: zero sends recorded");
        assert_eq!(
            (line_seen(v, line).held, line_seen(v, line).spent),
            (0, 0),
            "{tag}: unsent hold must be returned cleanly"
        );
        assert_eq!(
            read_meter(v, key.sent_under()).unwrap().stage,
            MeterStage::Returned,
            "{tag}: meter must transition to Returned"
        );
        let intent = read_intent(&v.host().gate().store_snapshot(), &key)
            .unwrap()
            .unwrap();
        assert!(
            matches!(
                intent.outcome,
                Some(IntentOutcome::Failed {
                    before_send: true,
                    ..
                })
            ),
            "{tag}: intent must end Failed(before_send: true): {:?}",
            intent.outcome
        );
        let final_ans = v.call_with_id(None, call_id, model_verbs::GENERATE, frame, place);
        assert_eq!(refused(final_ans).word, FailureClass::NotSent.word());
        assert_eq!(port.total_bytes(), 0, "{tag}: still zero bytes after final");
        open_decisions(v, key.sent_under())
    };

    // ---- 1. budget.limits tightened below the hold between call and tick ----
    let rev1 = post_limits(
        &mut v,
        "exit2-credit",
        place,
        None,
        vec![credit_limit(
            host_credit,
            owner.0,
            place,
            30,
            None,
            None,
            None,
        )],
    );
    let (c1, f1, k1) = queue_legacy(&mut v, "exit2-tight", "tight", credit_line);
    let rev2 = post_limits(
        &mut v,
        "exit2-credit",
        place,
        Some(&rev1),
        vec![credit_limit(
            host_credit,
            owner.0,
            place,
            4,
            None,
            None,
            None,
        )],
    );
    let decs1 = finish_blocked(&mut v, "tightened-budget", c1, f1, k1, credit_line);
    assert_eq!(decs1.len(), 2, "Admitted(v1) then Denied(v2): {decs1:?}");
    assert_eq!(decs1[0].outcome, EgressOutcome::Admitted);
    assert_eq!(decs1[0].policy_version, 1);
    assert_eq!(decs1[1].outcome, EgressOutcome::Denied);
    assert_eq!(decs1[1].policy_version, 2);
    assert_ne!(decs1[1].policy_digest, decs1[0].policy_digest);
    assert_eq!(decs1[1].room, Some(4));
    assert_eq!(decs1[1].shortfall, Some(3));
    assert_eq!(decs1[1].word, Some(core_line::words::OVER_CAP));

    // ---- 2. budget.limits paused (Kind::Pause) between call and tick ----
    let rev3 = post_limits(
        &mut v,
        "exit2-credit",
        place,
        Some(&rev2),
        vec![credit_limit(
            host_credit,
            owner.0,
            place,
            30,
            None,
            None,
            None,
        )],
    );
    let (c2, f2, k2) = queue_legacy(&mut v, "exit2-pause", "pause", credit_line);
    let mut pause_lim = credit_limit(host_credit, owner.0, place, 30, None, None, None);
    pause_lim.kind = Kind::Pause;
    let rev4 = post_limits(
        &mut v,
        "exit2-credit",
        place,
        Some(&rev3),
        vec![
            credit_limit(host_credit, owner.0, place, 30, None, None, None),
            pause_lim,
        ],
    );
    let decs2 = finish_blocked(&mut v, "paused-budget", c2, f2, k2, credit_line);
    assert_eq!(decs2.len(), 2, "Admitted(v3) then Denied(v4): {decs2:?}");
    assert_eq!(decs2[1].outcome, EgressOutcome::Denied);
    assert_eq!(decs2[1].policy_version, 4);
    assert_eq!(decs2[1].room, Some(0));
    assert_eq!(decs2[1].shortfall, Some(TAKE));
    assert_eq!(decs2[1].word, Some(core_line::words::OVER_CAP));

    // ---- 3. line.cap tightened below the hold between call and tick ----
    let _rev5 = post_limits(
        &mut v,
        "exit2-credit",
        place,
        Some(&rev4),
        vec![credit_limit(
            host_credit,
            owner.0,
            place,
            30,
            None,
            None,
            None,
        )],
    );
    set_item_cap(&mut v, credit_line, 100);
    let (c3, f3, k3) = queue_legacy(&mut v, "exit2-line-cap", "cap", credit_line);
    set_item_cap(&mut v, credit_line, 5);
    let decs3 = finish_blocked(&mut v, "tightened-line-cap", c3, f3, k3, credit_line);
    assert_eq!(decs3.len(), 2, "Admitted then Denied: {decs3:?}");
    assert_eq!(decs3[1].outcome, EgressOutcome::Denied);
    assert_ne!(decs3[1].policy_digest, decs3[0].policy_digest);
    assert_eq!(decs3[1].room, Some(5));
    assert_eq!(decs3[1].shortfall, Some(2));

    // ---- 4. port.meter_quote changes price/amount between call and tick ----
    set_item_cap(&mut v, credit_line, 100);
    let (c4, f4, k4) = queue_legacy(&mut v, "exit2-quote-amt", "quote", credit_line);
    port.set_amount(TAKE * 2);
    let decs4 = finish_blocked(&mut v, "changed-meter-quote", c4, f4, k4, credit_line);
    assert_eq!(decs4.len(), 2, "Admitted then Denied: {decs4:?}");
    assert_eq!(decs4[1].outcome, EgressOutcome::Denied);
    assert_eq!(decs4[1].word, Some(Name::new("gate.meter_unavailable")));
    assert_eq!(decs4[1].quote_amount, Some(TAKE * 2));
    port.set_amount(TAKE);

    // ---- 5. port.meter_quote fails between call and tick ----
    let (c5, f5, k5) = queue_legacy(&mut v, "exit2-quote-err", "qerr", credit_line);
    port.set_fail_quote(true);
    let decs5 = finish_blocked(&mut v, "failing-meter-quote", c5, f5, k5, credit_line);
    assert_eq!(decs5.len(), 2, "Admitted then Denied: {decs5:?}");
    assert_eq!(decs5[1].outcome, EgressOutcome::Denied);
    assert_eq!(decs5[1].word, Some(Name::new("gate.meter_unavailable")));
    port.set_fail_quote(false);

    // ---- 6. budget.limits Cash Authority revoked between call and tick ----
    set_vault(
        &mut v,
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(host_cash.into()),
    );
    let cash_auth = Limit {
        scope: PolicyScope {
            line: LineKey {
                provider: host_cash.into(),
                payer: owner.0,
                class: Class::Cash,
                unit: CASH_UNIT,
            },
            place,
            account: None,
            person: None,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec![],
        owner: owner.0,
        kind: Kind::Authority,
        from: Moment(1),
        until: Moment(1_000_000_000),
        zone: "UTC".into(),
        windows: vec![],
        cap: 50,
        max_price: None,
        slots: None,
        permission: id("cash-auth"),
    };
    let cash_rev1 = post_limits(&mut v, "exit2-cash", place, None, vec![cash_auth.clone()]);
    let (c6, f6, k6) = queue_legacy(&mut v, "exit2-cash-revoke", "cash-rev", cash_line);
    // Revoke the Cash Authority by replacing the policy document with an empty limit list.
    let cash_rev2 = post_limits(&mut v, "exit2-cash", place, Some(&cash_rev1), vec![]);
    let decs6 = finish_blocked(&mut v, "revoked-cash-authority", c6, f6, k6, cash_line);
    assert_eq!(decs6.len(), 2, "Admitted then Denied: {decs6:?}");
    assert_eq!(decs6[1].outcome, EgressOutcome::Denied);
    assert_ne!(decs6[1].policy_digest, decs6[0].policy_digest);
    assert_eq!(decs6[1].room, Some(0));
    assert_eq!(decs6[1].shortfall, Some(TAKE));
    assert_eq!(decs6[1].word, Some(core_line::words::OVER_CAP));

    // ---- 7. Positive control: standing Cash Authority unchanged at dispatch leaves ONCE ----
    let _cash_rev3 = post_limits(
        &mut v,
        "exit2-cash",
        place,
        Some(&cash_rev2),
        vec![cash_auth],
    );
    port.push_reply(ScriptedReply::ChatJson {
        text: "cash-admitted".into(),
    });
    let ok_ans = drive_generate(
        &mut v,
        None,
        CallId(id("exit2-cash-ok")),
        "cash-ok",
        "ok cash",
        place,
    );
    let (ok_bytes, _) = done(ok_ans, &model_verbs::GENERATE);
    let ok_out: CallAnswered = decode(&ok_bytes);
    assert_eq!(ok_out.parts, [text_part("cash-admitted")]);
    assert_eq!(port.send_count(), 1, "unchanged Cash Authority leaves once");
    assert_eq!(
        (
            line_seen(&mut v, cash_line).held,
            line_seen(&mut v, cash_line).spent
        ),
        (0, TAKE)
    );
}

// ===========================================================================
// TEST 7: Sealed ARCH-0047 `EgressDecision` `room` and `shortfall` accuracy for
//         active `Kind::Pause`, `UnitClass::Cash` with `Kind::Ceiling`-only,
//         and `project`/`purpose`-scoped limits.
// ===========================================================================
#[test]
fn sealed_egress_decision_room_and_shortfall_cover_pause_cash_ceiling_and_project_purpose() {
    let wire = Wire::Chat;
    let port = RecordingPort::new(wire, None, TAKE);
    port.set_meter_legacy_send(true);
    let mut v = open_egress_vault(wire, &port, vec![], None);
    let place = world_place("garden-decision-room");
    let owner = v.owner_person();

    let credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let legacy_credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let cash_line = v.open_line(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place);
    let named_prov = provider_row(wire, "room-named", "127.0.0.1:18201", None);
    let legacy_credit_host = "own-room-credit.invalid";
    let legacy_cash_host = "own-room-cash.invalid";
    let legacy_credit_prov = provider_row(wire, "room-legacy-credit", legacy_credit_host, None);
    let legacy_cash_prov = provider_row(wire, "room-legacy-cash", legacy_cash_host, None);

    port.set_provider_line("room-named", credit_line);
    port.set_provider_line(legacy_credit_host, legacy_credit_line);
    port.set_provider_line(legacy_cash_host, cash_line);
    put_servers(&mut v, wire, &[&named_prov]);
    set_vault(
        &mut v,
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(legacy_credit_host.into()),
    );
    put_model_and_offers(
        &mut v,
        place,
        Prices::default(),
        &[
            ("named", &named_prov, PaidBy::Plan),
            ("leg-credit", &legacy_credit_prov, PaidBy::Free),
            ("leg-cash", &legacy_cash_prov, PaidBy::Free),
        ],
    );

    // ---- 1. Active Kind::Pause -> room == Some(0), shortfall == Some(TAKE) ----
    let make_pause = |provider: &str| {
        let mut lim = credit_limit(provider, owner.0, place, 100, None, None, None);
        lim.kind = Kind::Pause;
        lim
    };
    let p_rev1 = post_limits(
        &mut v,
        "room-policy",
        place,
        None,
        vec![
            credit_limit("room-named", owner.0, place, 100, None, None, None),
            make_pause("room-named"),
            credit_limit(legacy_credit_host, owner.0, place, 100, None, None, None),
            make_pause(legacy_credit_host),
        ],
    );
    set_item_cap(&mut v, credit_line, 200);
    set_item_cap(&mut v, legacy_credit_line, 200);

    for (tag, role) in [("pause-named", "named"), ("pause-legacy", "leg-credit")] {
        let held = drive_generate(&mut v, None, CallId(id(tag)), role, tag, place);
        assert!(
            matches!(held, CallAnswer::Held { .. }),
            "{tag}: active Kind::Pause must hold: {held:?}"
        );
        let key = port.last_quoted().expect("quoted pause attempt");
        let decs = open_decisions(&mut v, key.sent_under());
        assert_eq!(decs.len(), 1, "{tag}: expected 1 Held decision: {decs:?}");
        assert_eq!(decs[0].outcome, EgressOutcome::Held);
        assert_eq!(decs[0].quote_amount, Some(TAKE));
        assert_eq!(decs[0].room, Some(0));
        assert_eq!(decs[0].shortfall, Some(TAKE));

        // Even confirming the open ask while paused re-refuses with room=0, shortfall=TAKE, 0 bytes.
        v.confirm_every_open_ask();
        let decs_after = open_decisions(&mut v, key.sent_under());
        assert_eq!(
            decs_after.len(),
            2,
            "{tag}: Held then Denied: {decs_after:?}"
        );
        assert_eq!(decs_after[1].outcome, EgressOutcome::Denied);
        assert_eq!(decs_after[1].room, Some(0));
        assert_eq!(decs_after[1].shortfall, Some(TAKE));
    }
    assert_eq!(port.total_bytes(), 0, "paused sends emitted zero bytes");

    // ---- 2. UnitClass::Cash with Kind::Ceiling ONLY (no Kind::Authority) ----
    set_vault(
        &mut v,
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(legacy_cash_host.into()),
    );
    let cash_ceiling_only = Limit {
        scope: PolicyScope {
            line: LineKey {
                provider: legacy_cash_host.into(),
                payer: owner.0,
                class: Class::Cash,
                unit: CASH_UNIT,
            },
            place,
            account: None,
            person: None,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec![],
        owner: owner.0,
        kind: Kind::Ceiling,
        from: Moment(1),
        until: Moment(1_000_000_000),
        zone: "UTC".into(),
        windows: vec![],
        cap: 100,
        max_price: None,
        slots: None,
        permission: id("cash-ceiling-only"),
    };
    post_limits(
        &mut v,
        "cash-ceiling-policy",
        place,
        None,
        vec![cash_ceiling_only],
    );
    set_item_cap(&mut v, cash_line, 200);
    let cash_held = drive_generate(
        &mut v,
        None,
        CallId(id("cash-ceiling-only-call")),
        "leg-cash",
        "cash ceiling only",
        place,
    );
    assert!(
        matches!(cash_held, CallAnswer::Held { .. }),
        "Cash with Ceiling only (no Authority) must hold: {cash_held:?}"
    );
    let cash_key = port.last_quoted().expect("quoted cash ceiling attempt");
    let cash_decs = open_decisions(&mut v, cash_key.sent_under());
    assert_eq!(cash_decs.len(), 1, "Held decision: {cash_decs:?}");
    assert_eq!(cash_decs[0].outcome, EgressOutcome::Held);
    assert_eq!(cash_decs[0].quote_amount, Some(TAKE));
    assert_eq!(cash_decs[0].room, Some(0));
    assert_eq!(cash_decs[0].shortfall, Some(TAKE));
    v.confirm_every_open_ask();
    let cash_decs_after = open_decisions(&mut v, cash_key.sent_under());
    assert_eq!(cash_decs_after.len(), 2);
    assert_eq!(cash_decs_after[1].outcome, EgressOutcome::Denied);
    assert_eq!(cash_decs_after[1].room, Some(0));
    assert_eq!(cash_decs_after[1].shortfall, Some(TAKE));
    assert_eq!(
        port.total_bytes(),
        0,
        "Cash ceiling-only emitted zero bytes"
    );

    // ---- 3. project-scoped & purpose-scoped limits NOT falsely reducing room for None ----
    set_vault(
        &mut v,
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(legacy_credit_host.into()),
    );
    let scoped_limits = |provider: &str, unscoped_cap: u64| {
        let mut by_proj = credit_limit(provider, owner.0, place, 1, None, None, None);
        by_proj.scope.project = Some("tight-project".into());
        let mut by_purp = credit_limit(provider, owner.0, place, 1, None, None, None);
        by_purp.scope.purpose = Some("tight-purpose".into());
        let mut pause_proj = credit_limit(provider, owner.0, place, 0, None, None, None);
        pause_proj.kind = Kind::Pause;
        pause_proj.scope.project = Some("paused-project".into());
        let mut pause_purp = credit_limit(provider, owner.0, place, 0, None, None, None);
        pause_purp.kind = Kind::Pause;
        pause_purp.scope.purpose = Some("paused-purpose".into());
        vec![
            credit_limit(provider, owner.0, place, unscoped_cap, None, None, None),
            by_proj,
            by_purp,
            pause_proj,
            pause_purp,
        ]
    };
    let mut rev2_limits = scoped_limits("room-named", 4);
    rev2_limits.extend(scoped_limits(legacy_credit_host, 4));
    let p_rev2 = post_limits(&mut v, "room-policy", place, Some(&p_rev1), rev2_limits);

    for (tag, role) in [
        ("scoped-hold-named", "named"),
        ("scoped-hold-legacy", "leg-credit"),
    ] {
        let held = drive_generate(&mut v, None, CallId(id(tag)), role, tag, place);
        assert!(
            matches!(held, CallAnswer::Held { .. }),
            "{tag}: cap=4 < TAKE=7 must hold: {held:?}"
        );
        let key = port.last_quoted().expect("quoted scoped hold");
        let decs = open_decisions(&mut v, key.sent_under());
        assert_eq!(decs.len(), 1, "{tag}: {decs:?}");
        assert_eq!(decs[0].outcome, EgressOutcome::Held);
        assert_eq!(
            decs[0].room,
            Some(4),
            "{tag}: project/purpose-scoped cap=1 and pauses must NOT reduce room below 4"
        );
        assert_eq!(decs[0].shortfall, Some(3));
        v.confirm_every_open_ask();
    }
    assert_eq!(port.total_bytes(), 0);

    // Raise unscoped cap to 30 while keeping project/purpose cap=1 and pauses active:
    // unscoped requests (`project: None, purpose: None`) succeed with true room=30 (then 23).
    let mut rev3_limits = scoped_limits("room-named", 30);
    rev3_limits.extend(scoped_limits(legacy_credit_host, 30));
    let _p_rev3 = post_limits(&mut v, "room-policy", place, Some(&p_rev2), rev3_limits);

    port.push_reply(ScriptedReply::ChatSse {
        text: "unscoped-named-ok".into(),
    });
    let ans_named = drive_generate(
        &mut v,
        None,
        CallId(id("scoped-admit-named")),
        "named",
        "admit named",
        place,
    );
    done(ans_named, &model_verbs::GENERATE);
    let k_named = port.last_quoted().unwrap();
    let d_named = open_decisions(&mut v, k_named.sent_under());
    assert_eq!(d_named[0].outcome, EgressOutcome::Admitted);
    assert_eq!(d_named[0].room, Some(30));
    assert_eq!(d_named[0].shortfall, Some(0));

    port.push_reply(ScriptedReply::ChatJson {
        text: "unscoped-legacy-ok".into(),
    });
    let ans_legacy = drive_generate(
        &mut v,
        None,
        CallId(id("scoped-admit-legacy")),
        "leg-credit",
        "admit legacy",
        place,
    );
    done(ans_legacy, &model_verbs::GENERATE);
    let k_legacy = port.last_quoted().unwrap();
    let d_legacy = open_decisions(&mut v, k_legacy.sent_under());
    assert_eq!(d_legacy[0].outcome, EgressOutcome::Admitted);
    assert_eq!(d_legacy[0].room, Some(30));
    assert_eq!(d_legacy[0].shortfall, Some(0));
    assert_eq!(port.send_count(), 2);

    // Verify directly against the vault's live `budget.limits.read` snapshot that
    // project/purpose-scoped limits and pauses DO apply when matched and do NOT apply otherwise.
    let snap: Snapshot = v.owner(pack_budget_presets::verbs::LIMITS_READ, &(), log_place());
    let verified = NamedVerified {
        read: pack_budget_presets::verbs::LIMITS_READ,
        bytes: postcard::to_allocvec(&snap).unwrap(),
    };
    let facts = NamedFacts {
        sent_under: id("scoped-direct"),
        key: wire.provider_port(),
        name: "room-named".into(),
        digest: id("scoped-digest"),
        transport: NamedTransport::Json,
        quote: NamedQuote::default(),
        reported: NamedReported::default(),
    };
    let check_scope = |project: Option<&str>, purpose: Option<&str>| {
        let ctx = NamedIssuerFacts {
            line: NamedLine {
                provider: "room-named".into(),
                payer: owner.0,
                class: UnitClass::Credit,
                unit: CREDIT_UNIT,
                cap: Some(200),
            },
            place,
            account: Some("local".into()),
            person: Some(owner.0),
            tree: Some(owner.0),
            project: project.map(str::to_owned),
            purpose: purpose.map(str::to_owned),
            ancestors: vec![],
            at: Moment(v.now()),
            active_uses: vec![],
            amount: TAKE,
        };
        inference::InferenceIssuer.issue(&verified, &facts, &ctx)
    };
    assert!(check_scope(None, None).is_ok());
    assert!(check_scope(Some("other-project"), Some("other-purpose")).is_ok());
    assert_eq!(
        check_scope(Some("tight-project"), None).unwrap_err().word,
        core_line::words::OVER_CAP
    );
    assert_eq!(
        check_scope(None, Some("tight-purpose")).unwrap_err().word,
        core_line::words::OVER_CAP
    );
    assert_eq!(
        check_scope(Some("paused-project"), None).unwrap_err().word,
        core_line::words::OVER_CAP
    );
    assert_eq!(
        check_scope(None, Some("paused-purpose")).unwrap_err().word,
        core_line::words::OVER_CAP
    );
}
