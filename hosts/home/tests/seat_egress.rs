//! Record the actual bytes crossing the host ports through model routing, model
//! wire, and scheduled or direct effects. All credentials and replies are local fixtures.

use crate::seat_window_support::chat::{
    CHAT, chat_call, completion, install, linked, measured, now as times_now, provider, register,
    role_call, text_part,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use proofs_host::openings::plain;
use proofs_host::program::{note, read, script};
use proofs_host::seats::Unit as HarnessUnit;

#[path = "local_job/mod.rs"]
mod local_job;
use core_gate::core_body::part_b::checkin::{self, AnswerArgs};
use core_gate::core_body::part_b::line::{LineArgs, LineSeen, READ as LINE_READ};
use core_gate::core_body::part_b::secret;
use core_gate::effect::{
    IntentKey, IntentOutcome, LookUp, OutsidePort, RequestFrame, SendOutcome, WireRequest,
    rows::read_intent,
};
use core_gate::host::named::{
    End as NamedEnd, Event as NamedEvent, Facts as NamedFacts, IssuerFacts as NamedIssuerFacts,
    Job as NamedJob, Line as NamedLine, Verified as NamedVerified,
};
use core_gate::meter::{
    EgressDecision, EgressOutcome, Quote as MeterQuote, Reading, Stage as MeterStage,
    egress_decision_key,
};
use core_gate::{CallAnswer, CallId, ReadState};
use core_line::{LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, pack_holder, powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::outside::named::{
    Endpoint, Frame as NamedFrame, Quote as NamedQuote, Reported as NamedReported,
    Transport as NamedTransport,
};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::View;
#[path = "local_job/fence.rs"]
mod fence;
use core_pack_api::FormWalker;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FarAnswer, HookOutcome, HookPoint, InnerCall, LoginUse, MoneyOut, PayerLine, Pin, PortCall,
    PortDecl, PortOperation, Quote as PackQuote, Reach as PortReach, Undo, VerbDecl, Version,
};
use host_job_unit::{Backend, Cause, Error as UnitError, Observation, Plan};
use host_node::outside::local_scope::{self, LocalScope};
use pack_budget_presets::policy::{
    Change, Class, Entry, Kind, Limit, LineKey, Scope as PolicyScope, Snapshot,
};
use pack_code_mode::forms::{CodeSource, Execute, RunAnswer, RunState};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_gpu_jobs::forms as gpu_forms;
use pack_gpu_jobs::{keys as gpu_keys, verbs as gpu_verbs};
use pack_model_routing::forms::{
    AttemptAsked, Bind, CallAnswered, CallKind, ChooseAsked, Chosen, FailureClass, LoginHandle,
    ModelDescribed, PaidBy, Prices, Provider, RowsChanged,
};
use pack_model_routing::quote::{AtMost, largest_cost, output_tokens_at_most, settled_cost};
use pack_model_routing::{verbs as model_verbs, words as model_words};
use pack_model_wire::keys as wire_keys;
use pack_notes::forms as note_forms;
use pack_tasks::forms as task_forms;
use proofs_host::{
    KeyHandle, ProofKind, Reach, Reply, SettingPlace, Vault, decode, done, log_place, refused,
};
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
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

fn line_seen(v: &mut Vault, line: LineId) -> LineSeen {
    v.owner(LINE_READ, &LineArgs { line }, log_place())
}

fn read_meter(v: &mut Vault, effect: Id) -> Reading {
    v.host()
        .read_metered(effect)
        .unwrap()
        .expect("effect has a meter reading")
}

fn open_decisions(v: &mut Vault, effect: Id) -> Vec<EgressDecision> {
    let now = times_now(v);
    v.host().gate().open_egress_decisions(effect, now).unwrap()
}

#[track_caller]
fn assert_room(decision: &EgressDecision, room: u64) {
    assert_eq!(decision.room, Some(room));
    assert_eq!(decision.shortfall, Some(TAKE.saturating_sub(room)));
}

fn balance(v: &mut Vault, line: LineId) -> (u64, u64) {
    let seen = line_seen(v, line);
    (seen.held, seen.spent)
}

fn set_item_cap(v: &mut Vault, line: LineId, cap: i64) {
    v.put_setting_at(
        core_line::KEY_CAP,
        core_line::cap_place(&line),
        Value::Int(cap),
    );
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

fn credit_limit(provider: &str, payer: Id, place: Place, cap: u64) -> Limit {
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
            person: None,
            tree: None,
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
        slots: None,
        permission: id("limit-grant"),
    }
}

fn cash_limit(
    provider: &str,
    payer: Id,
    place: Place,
    cap: u64,
    kind: Kind,
    permission: &str,
) -> Limit {
    let mut limit = credit_limit(provider, payer, place, cap);
    limit.scope.line.class = Class::Cash;
    limit.scope.line.unit = CASH_UNIT;
    limit.kind = kind;
    limit.permission = id(permission);
    limit
}

fn compute_authority_limit(payer: Id, place: Place, cap: u64, person: Option<Id>) -> Limit {
    let mut limit = credit_limit("linux-scope", payer, place, cap);
    limit.scope.line.class = Class::ComputeSeconds;
    limit.scope.line.unit = COMPUTE_UNIT;
    limit.scope.person = person;
    limit.kind = Kind::Authority;
    limit.permission = id("compute-grant");
    limit
}

struct RecordedWire {
    exit: &'static str,
    act: Id,
    bytes: Vec<u8>,
}

struct InMemoryJob(Vec<NamedEvent>);

impl NamedJob for InMemoryJob {
    fn drain(&mut self) -> Vec<NamedEvent> {
        std::mem::take(&mut self.0)
    }
}

enum ScriptedReply {
    ChatSse(String),
    ChatJson(String),
    HttpError {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    CutAfterDelta(String),
    PlainOk(Vec<u8>),
}

impl ScriptedReply {
    fn response(self, named: bool) -> FarAnswer {
        use ScriptedReply::*;
        let content = |mime: &str, body| FarAnswer {
            status: 200,
            headers: vec![("content-type".into(), mime.into())],
            body,
        };
        match self {
            HttpError {
                status,
                headers,
                body,
            } => FarAnswer {
                status,
                headers,
                body: body.into_bytes(),
            },
            PlainOk(body) if named => content("application/json", body),
            PlainOk(body) => FarAnswer {
                status: 200,
                body,
                ..Default::default()
            },
            CutAfterDelta(prefix) => content("text/event-stream", delta(&prefix).into_bytes()),
            ChatSse(text) if named => {
                let mut stream = delta(&text);
                stream.push_str(concat!(
                    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":4}}\n\n",
                    "data: [DONE]\n\n"
                ));
                content("text/event-stream", stream.into_bytes())
            }
            ChatSse(text) | ChatJson(text) => completion(MODEL_NAME, &text),
        }
    }
}

fn delta(text: &str) -> String {
    let event = json!({"choices":[{"delta":{"content":text}}]});
    format!("data: {event}\n\n")
}

#[derive(Default)]
struct Script {
    records: Vec<RecordedWire>,
    quoted: Option<IntentKey>,
    replies: VecDeque<ScriptedReply>,
    default_line: Option<LineId>,
    provider_lines: BTreeMap<String, LineId>,
    person_parents: BTreeMap<Id, Vec<Id>>,
    amount: u64,
    fail_quote: bool,
    meter_legacy_send: bool,
}

struct RecordingPort(Mutex<Script>);

impl RecordingPort {
    fn script(&self) -> MutexGuard<'_, Script> {
        self.0.lock().unwrap()
    }

    fn push_reply(&self, reply: ScriptedReply) {
        self.script().replies.push_back(reply);
    }

    fn total_bytes(&self) -> usize {
        self.script().records.iter().map(|r| r.bytes.len()).sum()
    }

    fn send_count(&self) -> usize {
        self.script().records.len()
    }

    fn named_count(&self) -> usize {
        self.script()
            .records
            .iter()
            .filter(|r| r.exit == "start_named")
            .count()
    }

    fn last_quoted(&self) -> IntentKey {
        self.script().quoted.expect("expected a quote")
    }

    fn record(&self, exit: &'static str, act: Id, bytes: &[u8]) -> Option<ScriptedReply> {
        let mut script = self.script();
        script.records.push(RecordedWire {
            exit,
            act,
            bytes: bytes.to_vec(),
        });
        script.replies.pop_front()
    }

    fn send_at(&self, exit: &'static str, act: Id, request: &[u8], default: &str) -> SendOutcome {
        let next = self
            .record(exit, act, request)
            .unwrap_or_else(|| ScriptedReply::ChatJson(default.into()));
        match next {
            ScriptedReply::CutAfterDelta(_) => SendOutcome::Unknown,
            reply => SendOutcome::Sent {
                answer: reply.response(false).encode(),
            },
        }
    }
}

impl OutsidePort for RecordingPort {
    fn meters_operation(&self, op: Option<&Name>) -> bool {
        op == Some(&CHAT.name("provider.named_send"))
            || op == Some(&FIX_OP_METERED)
            || op == Some(&CHAT.name("provider.send")) && self.script().meter_legacy_send
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _place: Place,
        _op: Option<&Name>,
        bytes: &[u8],
        _now: Moment,
    ) -> Result<MeterQuote, Refusal> {
        let mut guard = self.script();
        let key = IntentKey { call, number: 0 };
        guard.quoted = Some(key);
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
        assert_eq!(row.line, line_id);
        let mut quote = measured(
            row,
            call,
            key.sent_under(),
            person,
            guard.amount,
            provider,
            account,
        );
        if let Some(parents) = guard.person_parents.get(&person) {
            quote.parents.clone_from(parents);
        }
        Ok(quote)
    }

    fn start_named(
        &self,
        _endpoint: &Endpoint,
        sent_under: Id,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn NamedJob>, Refusal> {
        let reply = self
            .record("start_named", sent_under, wire_bytes)
            .unwrap_or_else(|| ScriptedReply::ChatSse("ok-named".into()));
        let cut = matches!(reply, ScriptedReply::CutAfterDelta(_));
        let FarAnswer {
            status,
            headers,
            body,
        } = reply.response(true);
        let mut events = vec![
            NamedEvent::Head { status, headers },
            NamedEvent::Chunk(body),
        ];
        if !cut {
            events.push(NamedEvent::End(NamedEnd::Answered));
        }
        Ok(Box::new(InMemoryJob(events)))
    }

    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.send_at("send", act, request, "ok-legacy")
    }

    fn send_beside(&self, act: Id, request: &[u8]) -> Option<SendOutcome> {
        Some(self.send_at("send_beside", act, request, "ok-beside"))
    }

    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct FixArgs {
    path: String,
    login: Option<LoginHandle>,
}

fn charge_frame(line: LineId, amount: u64) -> ActInput {
    let args = FixArgs {
        path: "/charge".into(),
        login: None,
    };
    ActInput {
        payer: Some(line.0),
        amount: Some(amount),
        args: postcard::to_allocvec(&args).unwrap(),
        ..Default::default()
    }
}

fn fixture_declaration(with_schedule: bool) -> Declaration {
    use core_pack_api::decls::secret::{RequestClass, RequestShape};
    let mut d = Declaration::new(FIX_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: FIX_EFF,
        guarded: false,
    }];

    let operation = |name| PortOperation::new(name, PortReach::EffectOutside, FIX_FORM, FIX_FORM);
    d.ports_offered = vec![
        PortDecl::new(FIX_PORT, FIX_FORM, FIX_FORM)
            .with(operation(FIX_OP_SEND))
            .with(operation(FIX_OP_METERED)),
    ];
    let shape = |path: &str, class| RequestShape {
        host: FIX_HOST.into(),
        method: "POST".into(),
        path: path.into(),
        class,
    };
    d.requests.shapes = vec![
        shape("/charge", RequestClass::Pay),
        shape("/send", RequestClass::Send),
    ];
    d.keys = vec![KeyDecl::new(
        FIX_SCHED_PRICE,
        Value::Int(TAKE as i64),
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )];

    let verb = |name, undo| {
        VerbDecl::write(
            name,
            FIX_FORM,
            FIX_FORM,
            classes::REVERSIBLE_WORK,
            undo,
            &[FIX_EFF],
        )
    };
    let send = |name| verb(name, Undo::OneWay).calling(FIX_PORT, FIX_OP_SEND);
    let pay_no_hold = send(FIX_PAY_NO_HOLD);
    let mut priced = send(FIX_PRICED_EFFECT);
    priced.losses = vec![Loss::MoneyLeaving];
    priced.money = Some(MoneyOut {
        quote: PackQuote::Input { unit: CASH_UNIT },
        payer: PayerLine::Input,
    });

    let metered_no_hold = verb(FIX_METERED_NO_HOLD, Undo::OneWay).calling(FIX_PORT, FIX_OP_METERED);
    let mut sched = verb(
        FIX_SCHED_JOB,
        Undo::ByVerb {
            verb: FIX_SCHED_JOB,
        },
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

    let compact = verb(FIX_COMPACT, Undo::ByVerb { verb: FIX_COMPACT });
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

            let inner_in = plain(&asked).encode();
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

fn put_servers(v: &mut Vault, providers: &[&Provider]) {
    let map: BTreeMap<String, Value> = providers
        .iter()
        .map(|p| (p.name.clone(), named_server_entry(p)))
        .collect();
    v.put_setting(CHAT.name("servers"), Value::Map(map));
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

enum Fixture<'a> {
    Models,
    Charges,
    Scheduled(&'a tempfile::TempDir),
}

fn open_egress_vault(fixture: Fixture<'_>) -> (Vault, Arc<RecordingPort>) {
    let port = Arc::new(RecordingPort(Mutex::new(Script {
        amount: TAKE,
        ..Script::default()
    })));
    let build = linked(port.clone()).with_outside(FIX_PORT, port.clone());
    let build = match fixture {
        Fixture::Models => build,
        Fixture::Charges => build.with_pack(fixture_declaration(false), FixtureBody(false)),
        Fixture::Scheduled(runs) => fence::runner(
            build.with_pack(fixture_declaration(true), FixtureBody(true)),
            runs,
            |forms| forms.bytes(FIX_FORM),
        ),
    };
    let mut v = Vault::open(build);

    install(
        &mut v,
        &[
            pack_model_routing::PACK,
            CHAT.pack(),
            pack_budget_presets::PACK,
        ],
    );
    v.never_ask_for_reversible_work();
    (v, port)
}

fn model(v: &mut Vault, place: Place, prices: Prices, offers: &[(&str, &Provider, PaidBy)]) {
    let offers: Vec<_> = offers
        .iter()
        .map(|(role, provider, paid)| (*provider, *paid, std::slice::from_ref(role)))
        .collect();
    register(v, place, MODEL_NAME, prices, &offers);
}

fn drive_generate(
    v: &mut Vault,
    who: Option<KeyHandle>,
    call_id: CallId,
    role: &str,
    prompt: &str,
    place: Place,
) -> CallAnswer {
    let frame = role_call(role, prompt);
    let invoke =
        |v: &mut Vault| v.call_with_id(who, call_id, model_verbs::GENERATE, frame.clone(), place);
    let mut answer = invoke(v);
    for _ in 0..16 {
        if !matches!(answer, CallAnswer::Held { .. }) {
            break;
        }
        v.ticks_and_refusals(1);
        answer = invoke(v);
    }
    answer
}

static ENCODED: LazyLock<[String; 2]> = LazyLock::new(|| {
    let pct = SYNTHETIC_SECRET
        .bytes()
        .map(|b| format!("%{b:02X}"))
        .collect();
    [STANDARD.encode(SYNTHETIC_SECRET), pct]
});

#[track_caller]
fn assert_no_secret_bytes(label: &str, bytes: &[u8]) {
    let [base64, percent] = &*ENCODED;
    for needle in [SYNTHETIC_SECRET, base64, percent] {
        assert!(
            !proofs_host::holds(bytes, needle.as_bytes()),
            "synthetic secret leaked into {label}"
        );
    }
}

fn check_files(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = fs::metadata(&path).unwrap();
        if kind.is_dir() {
            check_files(&path);
        } else if kind.is_file() {
            assert_no_secret_bytes(path.to_str().unwrap(), &fs::read(&path).unwrap());
        }
    }
}

#[test]
fn free_and_plan_calls_run_with_no_allowance_and_hold_when_allowance_is_used_up() {
    let (mut v, port) = open_egress_vault(Fixture::Models);
    port.script().meter_legacy_send = true;

    let place = world_place("garden-a");
    let owner = v.owner_person();

    let [plan_line, free_line, legacy_line] = [
        CREDIT_UNIT,
        Name::new("seat.egress.free_credit"),
        Name::new("seat.egress.legacy_credit"),
    ]
    .map(|unit| v.open_line(owner, Unit::new(UnitClass::Credit, unit), place));
    port.script().provider_lines.extend([
        ("plan-box".into(), plan_line),
        ("free-box".into(), free_line),
        ("own-free.invalid".into(), legacy_line),
    ]);
    let plan_prov = provider("plan-box", "127.0.0.1:18001", None);
    let free_prov = provider("free-box", "127.0.0.1:18002", None);
    let legacy_free_prov = provider("legacy-free", "own-free.invalid", None);
    put_servers(&mut v, &[&plan_prov, &free_prov]);
    v.put_setting(
        wire_keys::CHAT_OWN_SERVER,
        Value::Text("own-free.invalid".into()),
    );
    model(
        &mut v,
        place,
        Prices::default(),
        &[
            ("plan", &plan_prov, PaidBy::Plan),
            ("free", &free_prov, PaidBy::Free),
            ("legacy-free", &legacy_free_prov, PaidBy::Free),
        ],
    );

    let snap: Snapshot = v.owner(pack_budget_presets::verbs::LIMITS_READ, &(), log_place());
    assert!(snap.history.is_empty(), "no allowance set anywhere");

    for (role, line, wire) in [
        (
            "plan",
            plan_line,
            ScriptedReply::ChatSse as fn(String) -> ScriptedReply,
        ),
        ("free", free_line, ScriptedReply::ChatSse),
        ("legacy-free", legacy_line, ScriptedReply::ChatJson),
    ] {
        port.push_reply(wire(format!("{role}-reply")));
        let call = CallId(id(&format!("{role}-1")));
        let answer = drive_generate(&mut v, None, call, role, "hello", place);
        let out: CallAnswered = decode(&done(answer, &model_verbs::GENERATE).0);
        assert_eq!(out.parts, [text_part(&format!("{role}-reply"))]);
        assert_eq!(out.served.cost, None);
        let reading = read_meter(&mut v, port.last_quoted().sent_under());
        assert_eq!(reading.stage, MeterStage::Settled);
        assert_eq!(reading.hold.charged, TAKE);
        assert_eq!(balance(&mut v, line), (0, TAKE));
    }
    assert_eq!(port.send_count(), 3);

    let lim = post_limits(
        &mut v,
        "plan-cap",
        place,
        None,
        vec![credit_limit("plan-box", owner.0, place, 2 * TAKE)],
    );
    assert_eq!(lim.change.revision, 1);

    port.push_reply(ScriptedReply::ChatSse("plan-2-ok".into()));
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
    let held_key = port.last_quoted();
    let opened = open_decisions(&mut v, held_key.sent_under());
    let held_dec = opened
        .iter()
        .find(|d| d.outcome == EgressOutcome::Held)
        .expect("sealed Held ARCH-0047 decision present");
    assert_eq!(held_dec.quote_amount, Some(TAKE));
    assert_room(held_dec, 0);
    assert_eq!(held_dec.policy_version, 1);
}

#[test]
fn pay_by_use_without_live_take_sends_zero_bytes_at_all_three_exits() {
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

    for (limit, carried, expected) in [(500, false, 4096), (99_999, true, 4096)] {
        assert_eq!(output_tokens_at_most(Some(limit), 4096, carried), expected);
    }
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
    assert_eq!(max_quote, 88_615);

    for (input, output_tokens, expected) in [(1, 0, 1), (u64::MAX, u64::MAX, u64::MAX)] {
        let price = Prices {
            input,
            ..Prices::default()
        };
        let volume = AtMost {
            input_tokens: input,
            output_tokens,
            ..AtMost::default()
        };
        assert_eq!(
            largest_cost(&price, &volume),
            expected,
            "round fractions up and saturate on overflow"
        );
    }
    assert_eq!(
        settled_cost(&prices, None, max_quote),
        max_quote,
        "missing usage settles at reserved max"
    );

    let (mut v, port) = open_egress_vault(Fixture::Charges);
    port.script().meter_legacy_send = true;
    v.install(&fixture_declaration(false));
    let place = world_place("garden-c");
    let owner = v.owner_person();

    let cash_line = v.open_line(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place);
    port.script().default_line = Some(cash_line);

    let paid_prov = provider("paid-cloud", "127.0.0.1:18101", None);
    let cash_named_prov = provider("cash-named", "127.0.0.1:18102", None);
    let cash_legacy_prov = provider("cash-legacy", "own-cash.invalid", None);
    let paid_login = put_secret(
        &mut v,
        "api.openai.com",
        CHAT.serve(),
        true,
        "syn-paid-openai-key-0001",
        place,
    );
    let openai_paid_prov = provider("openai-paid", "api.openai.com", Some(paid_login));
    put_servers(&mut v, &[&paid_prov, &cash_named_prov]);
    v.put_setting(
        wire_keys::CHAT_OWN_SERVER,
        Value::Text("own-cash.invalid".into()),
    );
    model(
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

    let attempt_args = AttemptAsked {
        offer: "offer-paid-cloud".into(),
        kind: CallKind::Generate,
        call: chat_call(Bind::Role("paid-use".into()), "buy"),
        ends_when_held: false,
    };

    let attempt = |v: &mut Vault, expected: &str| {
        let frame = ActInput {
            amount: Some(TAKE),
            ..plain(&attempt_args)
        };
        for verb in [model_verbs::ATTEMPT_PAID, model_verbs::ATTEMPT_PAID_UNKEPT] {
            assert_eq!(
                refused(v.owner_frame(verb, frame.clone(), place))
                    .word
                    .as_str(),
                expected
            );
        }
    };
    attempt(&mut v, "gate.no_line_of_place");
    let model_cash_line = v.open_line_with_cap(
        owner,
        Unit::new(UnitClass::Cash, pack_model_routing::UNIT_MICRO_USD),
        place,
        1_000,
    );
    attempt(&mut v, model_words::QUOTE_BELOW_COST.as_str());
    assert_eq!(balance(&mut v, model_cash_line), (0, 0));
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

    for role in ["cash-named", "cash-legacy"] {
        let held = drive_generate(&mut v, None, CallId(id(role)), role, "cash", place);
        assert!(matches!(held, CallAnswer::Held { .. }), "{role}: {held:?}");
        v.confirm_every_open_ask();
        assert_eq!(port.total_bytes(), 0, "{role}: no authority");
    }
    port.script().meter_legacy_send = false;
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

    let blocked = |v: &mut Vault, call: CallId, expected: &str| {
        v.ticks_and_refusals(4);
        let key = IntentKey { call, number: 0 };
        let intent = read_intent(&v.host().gate().store_snapshot(), &key)
            .unwrap()
            .unwrap();
        assert!(
            matches!(&intent.outcome,
                Some(IntentOutcome::Failed{before_send:true,word,..}) if word.as_str()==expected
            ),
            "expected {expected}: {:?}",
            intent.outcome
        );
        assert_eq!(port.total_bytes(), 0, "{expected}");
    };
    for paid in [false, true] {
        let login = paid.then(|| {
            put_secret(
                &mut v,
                FIX_HOST,
                FIX_PAY_NO_HOLD,
                true,
                "syn-fixture-paid-secret-0002",
                place,
            )
        });
        let args = FixArgs {
            path: "/charge".into(),
            login,
        };
        let (_, receipt) = done(
            v.owner_answer(FIX_PAY_NO_HOLD, &args, place),
            &FIX_PAY_NO_HOLD,
        );
        blocked(&mut v, receipt.call, "secret.paid_without_hold");
    }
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

    set_item_cap(&mut v, cash_line, 100);

    let charge = |v: &mut Vault, amount| {
        let frame = charge_frame(cash_line, amount);
        let (_, receipt) = done(
            v.owner_frame(FIX_PRICED_EFFECT, frame, place),
            &FIX_PRICED_EFFECT,
        );
        assert_eq!(line_seen(v, cash_line).held, amount);
        receipt.call
    };
    let tightened = charge(&mut v, 50);
    set_item_cap(&mut v, cash_line, 20);
    blocked(&mut v, tightened, "gate.meter_no_room");
    assert_eq!(balance(&mut v, cash_line), (0, 0));
    let denied = open_decisions(&mut v, tightened.0);
    assert!(denied.iter().any(|d| d.outcome == EgressOutcome::Denied));
    set_item_cap(&mut v, cash_line, 200);
    port.push_reply(ScriptedReply::PlainOk(b"charged-ok".to_vec()));

    let paid = charge(&mut v, 45);
    v.ticks(4);
    assert_eq!(port.send_count(), 1);
    assert_eq!(balance(&mut v, cash_line), (0, 45));
    let admitted = open_decisions(&mut v, paid.0);
    assert!(
        admitted
            .iter()
            .any(|d| d.outcome == EgressOutcome::Admitted)
    );
}

#[test]
fn direct_code_mode_scheduled_nested_compaction_retries_and_replay_safety() {
    let runs = tempfile::tempdir().unwrap();
    let (mut v, port) = open_egress_vault(Fixture::Scheduled(&runs));

    install(&mut v, &[pack_code_mode::PACK]);
    v.put_setting(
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
    port.script().default_line = Some(credit_line);

    let prov = provider("work-box", "127.0.0.1:18201", None);
    put_servers(&mut v, &[&prov]);
    register(
        &mut v,
        place,
        MODEL_NAME,
        Prices::default(),
        &[(&prov, PaidBy::Plan, &["chat", "compaction", "choose"])],
    );
    v.give(
        pack_holder(&pack_code_mode::PACK),
        None,
        &[FIX_PRICED_EFFECT, model_verbs::GENERATE],
        Reach::At(place),
    );

    port.push_reply(ScriptedReply::ChatSse("direct-ok".into()));
    let direct = |v: &mut Vault| {
        let sent = drive_generate(v, None, CallId(id("direct-call")), "chat", "direct", place);
        let (bytes, receipt) = done(sent, &model_verbs::GENERATE);
        assert_eq!(port.send_count(), 1);
        assert_eq!(balance(v, credit_line), (0, TAKE));
        (bytes, receipt.id)
    };
    let first = direct(&mut v);
    assert_eq!(
        direct(&mut v),
        first,
        "replaying the same id returns its receipt"
    );
    port.push_reply(ScriptedReply::PlainOk(b"sched-ok".to_vec()));
    v.install(&fixture_declaration(true));
    v.machine.later(5_000);
    v.ticks(4);

    assert_eq!(port.send_count(), 2);
    assert_eq!(balance(&mut v, sched_line), (0, TAKE));
    assert_eq!(line_seen(&mut v, credit_line).spent, TAKE);
    port.push_reply(ScriptedReply::PlainOk(b"codemode-ok".to_vec()));
    let framed_input = charge_frame(cash_line, 25).encode();
    #[cfg(not(target_os = "macos"))]
    let (language, code) = {
        let bytes: String = framed_input.iter().map(|b| format!("\\x{b:02x}")).collect();
        (
            ProgramLanguage::Python,
            format!("egressfix.priced_effect(b\"{bytes}\")"),
        )
    };
    #[cfg(target_os = "macos")]
    let (language, code) = (
        ProgramLanguage::JavaScript,
        format!("await oneiron.egressfix.priced_effect({framed_input:?}); finish('done');"),
    );
    let exec = Execute {
        code,
        input: vec![],
        source: CodeSource::Vault,
        framed: vec![FIX_PRICED_EFFECT],
        imports: vec![FIX_PRICED_EFFECT],
        language,
    };
    let cm_ans: RunAnswer = v.owner(pack_code_mode::verbs::EXECUTE, &exec, place);
    assert_eq!(cm_ans.state, RunState::Finished, "{cm_ans:?}");
    v.ticks(4);

    assert_eq!(port.send_count(), 3);
    assert_eq!(balance(&mut v, cash_line), (0, 25));
    assert_eq!(line_seen(&mut v, credit_line).spent, TAKE);
    port.push_reply(ScriptedReply::ChatSse("compacted-summary".into()));

    let nested = |v: &mut Vault, tag: &str, verb: Name, frame: ActInput| {
        let call = CallId(id(tag));
        let invoke = |v: &mut Vault| v.call_with_id(None, call, verb.clone(), frame.clone(), place);
        let mut answer = invoke(v);
        for _ in 0..16 {
            if !matches!(answer, CallAnswer::Held { .. }) {
                break;
            }
            v.ticks(1);
            answer = invoke(v);
        }
        done(answer, &verb).0
    };
    let compact_out: CallAnswered = decode(&nested(
        &mut v,
        "nested-compaction",
        FIX_COMPACT,
        ActInput::default(),
    ));
    assert_eq!(compact_out.parts, [text_part("compacted-summary")]);
    let compact_key = port.last_quoted();
    let compact_meter = read_meter(&mut v, compact_key.sent_under());
    assert_eq!(compact_meter.stage, MeterStage::Settled);
    assert_eq!(compact_meter.hold.charged, TAKE);

    port.push_reply(ScriptedReply::ChatSse(
        json!({"model": format!("test/{MODEL_NAME}")}).to_string(),
    ));
    let choose_args = ChooseAsked {
        task: "pick model".into(),
        models: vec![ModelDescribed {
            model: format!("test/{MODEL_NAME}"),
            description: "Test model".into(),
        }],
    };

    let choose_frame = plain(&choose_args);
    let chosen: Chosen = decode(&nested(
        &mut v,
        "nested-choose",
        model_verbs::CHOOSE,
        choose_frame,
    ));
    assert_eq!(chosen.model, format!("test/{MODEL_NAME}"));
    let choose_key = port.last_quoted();
    assert_ne!(choose_key.sent_under(), compact_key.sent_under());

    port.push_reply(ScriptedReply::HttpError {
        status: 503,
        headers: vec![("content-type".into(), "application/json".into())],
        body: r#"{"error":{"message":"transient overload"}}"#.into(),
    });
    let retry1 = drive_generate(&mut v, None, CallId(id("retry-1")), "chat", "try 1", place);
    let err_r1 = refused(retry1);
    assert_eq!(err_r1.word, FailureClass::ServerError.word());
    let key_r1 = port.last_quoted();
    let m_r1 = read_meter(&mut v, key_r1.sent_under());
    assert_eq!(m_r1.stage, MeterStage::Settled);
    let _: RowsChanged = v.owner(
        model_verbs::COOLDOWN_CLEAR,
        &pack_model_routing::forms::Named {
            name: "offer-work-box".into(),
        },
        place,
    );
    port.push_reply(ScriptedReply::ChatSse("retry-2-ok".into()));
    let retry2 = drive_generate(&mut v, None, CallId(id("retry-2")), "chat", "try 2", place);
    done(retry2, &model_verbs::GENERATE);
    let key_r2 = port.last_quoted();
    assert_ne!(
        key_r1.sent_under(),
        key_r2.sent_under(),
        "authorized retry takes a distinct fresh booking"
    );
    let m_r2 = read_meter(&mut v, key_r2.sent_under());
    assert_eq!(m_r2.stage, MeterStage::Settled);

    port.push_reply(ScriptedReply::CutAfterDelta("partial-before-crash".into()));
    let crash_id = CallId(id("crash-inflight"));

    let crash_frame = role_call("chat", "crash");
    let held = v.call_with_id(
        None,
        crash_id,
        model_verbs::GENERATE,
        crash_frame.clone(),
        place,
    );
    assert!(matches!(held, CallAnswer::Held { .. }));
    let named_before = port.named_count();
    v.ticks(2);
    let crash_key = port.last_quoted();
    let named_after_launch = port.named_count();
    assert_eq!(named_after_launch, named_before + 1);
    assert_eq!(line_seen(&mut v, credit_line).held, TAKE);

    v.close_durably();
    v.reopen();
    v.ticks_and_refusals(4);

    let named_after_reopen = port.named_count();
    assert_eq!(
        named_after_reopen, named_after_launch,
        "never reissue an unmatched intent on restart"
    );
    let retold = v.call_with_id(None, crash_id, model_verbs::GENERATE, crash_frame, place);
    assert_eq!(refused(retold).word, model_words::NOT_CONFIRMED);
    let crash_meter = read_meter(&mut v, crash_key.sent_under());
    assert_eq!(crash_meter.stage, MeterStage::Unknown);
    assert_eq!(crash_meter.hold.amount, TAKE);
    assert_eq!(line_seen(&mut v, credit_line).held, TAKE);
}

struct OpaqueHarnessBackend {
    script: PathBuf,
    unit: HarnessUnit,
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
        self.unit.exec(plan)
    }

    fn observe(&self, plan: &Plan) -> Result<Observation, UnitError> {
        self.unit.observe(plan)
    }

    fn stop(&self, plan: &Plan) -> Result<(), UnitError> {
        self.unit.stop(plan)
    }
}

#[test]
fn measured_home_attempt_has_zero_cash_own_cost_and_counts_no_invented_calls() {
    let harness_dir = tempfile::tempdir().unwrap();
    let script = script(
        harness_dir.path(),
        "opaque-harness.sh",
        "#!/bin/sh\nset -eu\nout=\"$1\"\nmkdir -p \"$(dirname \"$out\")\"\n\
             printf 'opaque_internal_call=1\\nopaque_internal_call=2\\nopaque_internal_call=3\\n' > \"$out\"\n",
    );
    let backend = Arc::new(OpaqueHarnessBackend {
        script,
        unit: HarnessUnit::default(),
    });

    let (mut v, port) = open_egress_vault(Fixture::Models);

    install(
        &mut v,
        &[
            pack_talk::PACK,
            pack_notes::PACK,
            pack_tasks::PACK,
            pack_gpu_jobs::PACK,
            pack_linux_scope::PACK,
        ],
    );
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
    port.script().default_line = Some(credit_line);

    let prov = provider("home-chat", "127.0.0.1:18301", None);
    put_servers(&mut v, &[&prov]);
    model(
        &mut v,
        place,
        Prices::default(),
        &[("chat", &prov, PaidBy::Free)],
    );

    let alice = v.let_in_agent("lead-alice", None);
    let carrier = v.let_in_agent("carrier-1", None);
    v.name_agent(alice.person);
    v.name_agent(carrier.person);
    let room = v.make_room(place, &[alice.person, carrier.person]);
    let wake_map = Value::Map(BTreeMap::from([(
        place.world.to_hex(),
        Value::Map(BTreeMap::from([
            ("gap_s".into(), Value::Int(1)),
            ("per_hour".into(), Value::Int(60)),
            ("deadline_s".into(), Value::Int(300)),
        ])),
    )]));
    v.put_setting(Name::new("talk.wake.clock"), wake_map);
    let wake: note_forms::CreateArgs = read(&note(
        "observation",
        "resumed",
        "wake control decision: resumed",
        &["wake-pause"],
    ));
    let _: note_forms::Created = v.owner(pack_notes::verbs::CREATE, &wake, place);
    let fast_every = Trigger::Every {
        period_ms: 50,
        first: None,
    }
    .to_value();
    v.put_setting(gpu_keys::LOOP_PLACE_EVERY, fast_every.clone());
    v.put_setting(gpu_keys::LOOP_SERVE_EVERY, fast_every);
    for (key, value) in [
        (gpu_keys::SCOPE_FILLED_BY, Value::Text("linux-scope".into())),
        (gpu_keys::MACHINE_EXECUTION, Value::Name(Name::new("on"))),
    ] {
        v.put_setting_at(key, SettingPlace::Machine(machine_id), value);
    }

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
    let maxima = BTreeMap::from([(compute_line.0, 60)]);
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

    let mut create = task_forms::CreateArgs::line("Measured home attempt");
    create.brief.objective = "Run opaque local executable harness".into();
    let created_task: task_forms::Created = v.owner(pack_tasks::verbs::CREATE, &create, place);

    let task = created_task.task;
    let assignment = task_forms::AssignArgs {
        task,
        to: carrier.person.0,
    };
    let dispatch = task_forms::DispatchArgs {
        gives: vec![assignment],
    };
    let lead = Some(alice.key);
    let _: task_forms::Dispatched = v.done_by(lead, pack_tasks::verbs::DISPATCH, &dispatch, place);
    let query = task_forms::DispatchQuery {
        task,
        dispatch_view: true,
    };
    let get = pack_tasks::verbs::GET;
    let get_bytes = done(v.call_as(&alice.key, get.clone(), &query, place), &get).0;
    let (prefix, len_bytes) = get_bytes.split_last_chunk::<4>().unwrap();
    let (_, tail_bytes) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len_bytes) as usize);
    let assignment: gpu_forms::DispatchSeen =
        postcard::from_bytes::<Option<gpu_forms::DispatchSeen>>(tail_bytes)
            .unwrap()
            .expect("dispatch view present");

    let scope = LocalScope {
        machine: machine_id,
        place,
        room,
        lead: alice.person.0,
        mirror: harness_dir.path().join("mirror"),
        state: harness_dir.path().join("state"),
        scratch: harness_dir.path().join("scratch"),
        account: "home-acct".into(),
        line: compute_line.0,
        unit: COMPUTE_UNIT,
    };
    local_job::prepare(&scope);
    let job = local_job::Job {
        scope: &scope,
        ticket: id("home-ticket-1"),
        grant: alice_grant,
        carrier: carrier.person.0,
        label: "Run opaque local executable harness",
        cutoff_ms: 6_000,
        wait_until: Moment(v.now() + 66_000),
        deadline: Moment(v.now() + 126_000),
    };
    let note: note_forms::Created = v.done_by(lead, pack_notes::verbs::CREATE, &job.note(), place);
    let workload = v.done_by(lead, gpu_verbs::WORKLOAD_PIN, &local_job::pin(), place);
    let ticket = job.ticket_for(assignment, note.note, workload);
    let authorized: Id = v.done_by(lead, gpu_verbs::ORDER_AUTHORIZE, &ticket, place);
    assert_eq!(authorized, job.ticket);
    let redemption = gpu_forms::Redemption {
        ticket: job.ticket,
        request: note.note,
        expected: None,
    };
    let redeemed: gpu_forms::OrderOutcome = v.done_by(
        Some(carrier.key),
        gpu_verbs::ORDER_PLACE_BOUND,
        &redemption,
        place,
    );
    let order_id = redeemed.order;
    let attempt_key = Id::of(
        pack_gpu_jobs::purposes::ATTEMPT_KEY,
        &[order_id.as_bytes(), &1u16.to_be_bytes()],
    );

    let mut temp_opening = v.machine.opening();
    local_scope::install(&mut temp_opening, scope, backend.clone()).expect("local_scope installs");
    v.build.outside.extend(temp_opening.ports.outside);
    v.close_durably();
    v.reopen();

    let launched = (0..30)
        .find_map(|_| {
            v.machine.later(100);
            v.ticks_and_refusals(1);
            backend
                .unit
                .launches()
                .into_iter()
                .find(|plan| plan.request.key == attempt_key)
        })
        .expect("home attempt launched through real LocalScope");
    assert_eq!(
        line_seen(&mut v, compute_line).held,
        6,
        "reserved 6 compute seconds for 6000ms cutoff"
    );
    assert_eq!(
        balance(&mut v, cash_line),
        (0, 0),
        "measured home attempt has zero cash"
    );
    assert_eq!(
        port.send_count(),
        0,
        "opaque local harness made zero invented outside model calls"
    );

    let empty = backend.unit.end(attempt_key, Cause::Exited, Some(0), 1_400);
    v.machine.at(empty + 100);
    for _ in 0..25 {
        v.machine.later(100);
        v.ticks_and_refusals(1);
        if balance(&mut v, compute_line) == (0, 2) {
            break;
        }
    }
    assert_eq!(
        balance(&mut v, compute_line),
        (0, 2),
        "1400ms measured home attempt settles to 2 ComputeSeconds"
    );
    let home_meter = read_meter(&mut v, attempt_key);
    assert_eq!(home_meter.stage, MeterStage::Settled);
    assert_eq!(home_meter.hold.charged, 2);
    assert!(
        home_meter.cash.is_none() || home_meter.cash == Some(0),
        "measured home attempt has zero cash: {:?}",
        home_meter.cash
    );

    let result = launched.request.scratch.join("out/result.txt");
    let harness_out = fs::read_to_string(result).unwrap();
    assert_eq!(
        harness_out.lines().collect::<Vec<_>>(),
        [
            "opaque_internal_call=1",
            "opaque_internal_call=2",
            "opaque_internal_call=3"
        ]
    );

    port.push_reply(ScriptedReply::ChatSse("explicit-call-ok".into()));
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
        balance(&mut v, credit_line),
        (0, TAKE),
        "explicit call has its own separate Credit booking"
    );
    assert_eq!(
        line_seen(&mut v, compute_line).spent,
        2,
        "home attempt ComputeSeconds cost stays separate"
    );
    assert_eq!(
        balance(&mut v, cash_line),
        (0, 0),
        "zero cash spent anywhere"
    );
}

#[test]
fn contention_across_shared_provider_and_shared_person_across_places() {
    let (mut v, port) = open_egress_vault(Fixture::Models);

    let world = world_place("garden-contend");
    let place_a = sub_place("garden-contend", "place-a");
    let place_b = sub_place("garden-contend", "place-b");
    let owner = v.owner_person();

    let shared_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), world);
    let indep_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), world);
    let decoy_cash =
        v.open_line_with_cap(owner, Unit::new(UnitClass::Cash, CASH_UNIT), world, 10_000);

    port.script().provider_lines.extend([
        ("shared-prov".into(), shared_line),
        ("indep-prov".into(), indep_line),
    ]);
    let shared_prov = provider("shared-prov", "127.0.0.1:18401", None);
    let indep_prov = provider("indep-prov", "127.0.0.1:18402", None);
    put_servers(&mut v, &[&shared_prov, &indep_prov]);
    model(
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
    port.script()
        .person_parents
        .insert(child.person.0, vec![alice.person.0]);

    let maxima = BTreeMap::from([
        (shared_line.0, 1_000),
        (indep_line.0, 1_000),
        (decoy_cash.0, 1_000),
    ]);
    let servers = v.host().gate().store_snapshot().scan(
        &Name::new("setting.value"),
        format!("{}\0", CHAT.name("servers")).as_bytes(),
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

    let rev1 = post_limits(
        &mut v,
        "shared-policy",
        world,
        None,
        vec![credit_limit("shared-prov", owner.0, world, 10)],
    );

    let success = |v: &mut Vault, key, role, site, tag: &str| {
        port.push_reply(ScriptedReply::ChatSse(format!("{tag}-ok")));
        let sent = drive_generate(v, Some(key), CallId(id(tag)), role, tag, site);
        done(sent, &model_verbs::GENERATE);
    };
    let held = |v: &mut Vault, key, tag: &str| {
        let result = drive_generate(v, Some(key), CallId(id(tag)), "shared", tag, place_b);
        assert!(
            matches!(result, CallAnswer::Held { .. }),
            "{tag}: {result:?}"
        );
        let rows = open_decisions(v, port.last_quoted().sent_under());
        let held = rows
            .iter()
            .find(|row| row.outcome == EgressOutcome::Held)
            .unwrap();
        assert_eq!(held.quote_amount, Some(TAKE));
        assert_room(held, 3);
    };
    success(&mut v, alice.key, "shared", place_a, "alice-place-a");
    assert_eq!(line_seen(&mut v, shared_line).spent, TAKE);
    assert_eq!(port.send_count(), 1);
    held(&mut v, bob.key, "bob-shared-place-b");
    assert_eq!(port.send_count(), 1);
    success(&mut v, bob.key, "indep", place_b, "bob-independent");
    assert_eq!(line_seen(&mut v, indep_line).spent, TAKE);
    assert_eq!(port.send_count(), 2);
    assert_eq!(balance(&mut v, decoy_cash), (0, 0));
    assert_eq!(line_seen(&mut v, shared_line).spent, TAKE);
    post_limits(
        &mut v,
        "shared-policy",
        world,
        Some(&rev1),
        vec![credit_limit("shared-prov", owner.0, world, 30), {
            let mut tree = credit_limit("shared-prov", owner.0, world, 10);
            tree.scope.tree = Some(alice.person.0);
            tree
        }],
    );

    held(&mut v, alice.key, "alice-place-b");
    held(&mut v, child.key, "child-under-alice");
    assert_eq!(port.send_count(), 2);
    success(&mut v, bob.key, "shared", place_b, "bob-independent-person");
    assert_eq!(port.send_count(), 3);
    assert_eq!(line_seen(&mut v, shared_line).spent, 2 * TAKE);
    assert_eq!(
        balance(&mut v, decoy_cash),
        (0, 0),
        "decoy cash line untouched throughout contention"
    );
}

#[test]
fn denial_exact_approval_echoed_error_sealed_decisions_and_last_hop_secret() {
    let (mut v, port) = open_egress_vault(Fixture::Models);

    let place = world_place("garden-secret");
    let owner = v.owner_person();

    let line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    port.script().default_line = Some(line);

    let host_addr = "secret-provider.example:443";
    let login = put_secret(
        &mut v,
        host_addr,
        CHAT.serve(),
        false,
        SYNTHETIC_SECRET,
        place,
    );
    let prov = provider("secret-box", host_addr, Some(login));
    put_servers(&mut v, &[&prov]);
    model(
        &mut v,
        place,
        Prices::default(),
        &[("sec", &prov, PaidBy::Plan)],
    );

    let rev1 = post_limits(
        &mut v,
        "sec-policy",
        place,
        None,
        vec![credit_limit("secret-box", owner.0, place, 4)],
    );
    assert_eq!(rev1.change.revision, 1);

    let request = |v: &mut Vault, tag: &str, prompt: &str| {
        let call = CallId(id(tag));
        let frame = role_call("sec", prompt);
        let held = v.call_with_id(None, call, model_verbs::GENERATE, frame.clone(), place);
        assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
        let asks = v.open_asks();
        assert_eq!(asks.len(), 1);
        let ask = asks.into_iter().next().unwrap();
        (call, frame, port.last_quoted(), ask)
    };
    let (deny_id, deny_frame, deny_key, deny_ask) = request(&mut v, "sec-deny", "denied prompt");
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
    assert_room(&deny_decs[0], 4);
    assert_eq!(deny_decs[1].outcome, EgressOutcome::Denied);
    assert_eq!(deny_decs[1].policy_version, 1);
    assert_eq!(deny_decs[1].policy_digest, deny_decs[0].policy_digest);
    assert_eq!(deny_decs[1].word, Some(Name::new("gate.ask_denied")));
    let raw_dec_row = v
        .host()
        .gate()
        .store_snapshot()
        .get(&egress_decision_key(deny_key.sent_under(), 0))
        .expect("raw sealed decision row exists locally");
    assert!(
        !proofs_host::holds(&raw_dec_row.body, b"secret-box"),
        "sealed decision body hides provider outside capsule"
    );
    let d1_digest = deny_decs[0].policy_digest;

    let (appr_id, appr_frame, appr_key, appr_ask) =
        request(&mut v, "sec-approve", "approved prompt");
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

    let rev2 = post_limits(
        &mut v,
        "sec-policy",
        place,
        Some(&rev1),
        vec![credit_limit("secret-box", owner.0, place, 30)],
    );
    assert_eq!(rev2.change.revision, 2);
    port.push_reply(ScriptedReply::ChatSse("approved-and-delivered".into()));
    done(
        v.answer_ask_with(&appr_ask, Reply::ApproveOnce),
        &checkin::ANSWER,
    );

    let mut consume = || {
        v.ticks(1);
        let answer = v.call_with_id(
            None,
            appr_id,
            model_verbs::GENERATE,
            appr_frame.clone(),
            place,
        );
        (!matches!(answer, CallAnswer::Held { .. })).then_some(answer)
    };
    let appr_final = (0..16)
        .find_map(|_| consume())
        .expect("approved call completes");
    let (appr_bytes, _) = done(appr_final, &model_verbs::GENERATE);
    let appr_out: CallAnswered = decode(&appr_bytes);
    assert_eq!(appr_out.parts, [text_part("approved-and-delivered")]);
    assert_no_secret_bytes("approved result", &appr_bytes);
    assert_eq!(port.send_count(), 1, "approved call sent exactly once");

    let rec0 = {
        let script = port.script();
        let first = &script.records[0];
        assert_eq!(first.act, appr_key.sent_under());
        WireRequest::read(&first.bytes).expect("last hop WireRequest")
    };
    assert_eq!(rec0.destination, host_addr);
    assert_eq!(rec0.method, "POST");
    assert_eq!(rec0.path, "/v1/chat/completions");
    assert_eq!(
        rec0.header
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

    let [b64_secret, pct_secret] = &*ENCODED;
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
    let err_key = port.last_quoted();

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

    v.close_durably();
    for (rk, row) in v.machine.stored_rows() {
        assert_no_secret_bytes(&format!("ledger key {}", rk.table), &rk.key);
        assert_no_secret_bytes(&format!("ledger body {}", rk.table), &row.body);
    }

    check_files(&v.machine.data());
}

#[test]
fn exit2_awaited_metered_send_rechecks_limits_line_cap_and_quote_at_dispatch() {
    let (mut v, port) = open_egress_vault(Fixture::Models);
    port.script().meter_legacy_send = true;

    let place = world_place("garden-exit2-dispatch");
    let owner = v.owner_person();

    let credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let cash_line = v.open_line(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place);
    let host_credit = "own-exit2-credit.invalid";
    let host_cash = "own-exit2-cash.invalid";

    port.script().provider_lines.extend([
        (host_credit.into(), credit_line),
        (host_cash.into(), cash_line),
    ]);
    v.put_setting(wire_keys::CHAT_OWN_SERVER, Value::Text(host_credit.into()));
    let routes = [
        ("tight", host_credit),
        ("pause", host_credit),
        ("cap", host_credit),
        ("quote", host_credit),
        ("qerr", host_credit),
        ("cash-rev", host_cash),
        ("cash-ok", host_cash),
    ]
    .map(|(role, host)| (role, provider(&format!("legacy-{role}"), host, None)));
    let offers: Vec<_> = routes
        .iter()
        .map(|(role, provider)| (*role, provider, PaidBy::Free))
        .collect();
    model(&mut v, place, Prices::default(), &offers);
    let queue_legacy = |v: &mut Vault, tag: &str, role: &str, line: LineId| {
        let call_id = CallId(id(tag));

        let frame = role_call(role, tag);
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
        let key = port.last_quoted();
        let intent = read_intent(&v.host().gate().store_snapshot(), &key)
            .unwrap()
            .expect("intent written");
        assert_eq!(
            intent.operation,
            Some(CHAT.name("provider.send")),
            "{tag}: must take Exit #2 non-named WireBody::send path"
        );
        assert_eq!(read_meter(v, key.sent_under()).stage, MeterStage::Intended);
        assert_eq!(line_seen(v, line).held, TAKE);
        (call_id, frame, key)
    };

    let finish_blocked =
        |v: &mut Vault, (call_id, frame, key): (CallId, ActInput, IntentKey), line: LineId| {
            v.ticks_and_refusals(6);
            assert_eq!(port.total_bytes(), 0);
            assert_eq!(port.send_count(), 0);
            assert_eq!(balance(v, line), (0, 0));
            assert_eq!(read_meter(v, key.sent_under()).stage, MeterStage::Returned);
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
                "{:?}",
                intent.outcome
            );
            let answer = v.call_with_id(None, call_id, model_verbs::GENERATE, frame, place);
            assert_eq!(refused(answer).word, FailureClass::NotSent.word());
            assert_eq!(port.total_bytes(), 0);
            let [initial, denied]: [_; 2] = open_decisions(v, key.sent_under()).try_into().unwrap();
            assert_eq!(initial.outcome, EgressOutcome::Admitted);
            assert_eq!(denied.outcome, EgressOutcome::Denied);
            (initial, denied)
        };

    let revise = |v: &mut Vault, previous: Option<&Entry>, cap, paused: bool| {
        let limit = credit_limit(host_credit, owner.0, place, cap);
        let mut limits = vec![limit.clone()];
        if paused {
            limits.push(Limit {
                kind: Kind::Pause,
                ..limit
            });
        }
        post_limits(v, "exit2-credit", place, previous, limits)
    };
    let mut previous = None;
    for (role, cap, paused, room, version) in [("tight", 4, false, 4, 2), ("pause", 30, true, 0, 4)]
    {
        let open = revise(&mut v, previous.as_ref(), 30, false);
        let queued = queue_legacy(&mut v, &format!("exit2-{role}"), role, credit_line);
        previous = Some(revise(&mut v, Some(&open), cap, paused));
        let (initial, denied) = finish_blocked(&mut v, queued, credit_line);
        assert_eq!(initial.policy_version, version - 1);
        assert_eq!(denied.policy_version, version);
        assert_ne!(denied.policy_digest, initial.policy_digest);
        assert_room(&denied, room);
        assert_eq!(denied.word, Some(core_line::words::OVER_CAP));
    }
    revise(&mut v, previous.as_ref(), 30, false);
    set_item_cap(&mut v, credit_line, 100);
    let queued = queue_legacy(&mut v, "exit2-line-cap", "cap", credit_line);
    set_item_cap(&mut v, credit_line, 5);
    let (initial, denied) = finish_blocked(&mut v, queued, credit_line);
    assert_ne!(denied.policy_digest, initial.policy_digest);
    assert_room(&denied, 5);

    set_item_cap(&mut v, credit_line, 100);
    let queued = queue_legacy(&mut v, "exit2-quote-amt", "quote", credit_line);
    port.script().amount = TAKE * 2;
    let (_, denied) = finish_blocked(&mut v, queued, credit_line);
    assert_eq!(denied.word, Some(Name::new("gate.meter_unavailable")));
    assert_eq!(denied.quote_amount, Some(TAKE * 2));
    port.script().amount = TAKE;

    let queued = queue_legacy(&mut v, "exit2-quote-err", "qerr", credit_line);
    port.script().fail_quote = true;
    let (_, denied) = finish_blocked(&mut v, queued, credit_line);
    assert_eq!(denied.word, Some(Name::new("gate.meter_unavailable")));
    port.script().fail_quote = false;

    v.put_setting(wire_keys::CHAT_OWN_SERVER, Value::Text(host_cash.into()));
    let cash_auth = cash_limit(host_cash, owner.0, place, 50, Kind::Authority, "cash-auth");
    let cash_rev1 = post_limits(&mut v, "exit2-cash", place, None, vec![cash_auth.clone()]);
    let queued = queue_legacy(&mut v, "exit2-cash-revoke", "cash-rev", cash_line);
    let cash_rev2 = post_limits(&mut v, "exit2-cash", place, Some(&cash_rev1), vec![]);
    let (initial, denied) = finish_blocked(&mut v, queued, cash_line);
    assert_ne!(denied.policy_digest, initial.policy_digest);
    assert_room(&denied, 0);
    assert_eq!(denied.word, Some(core_line::words::OVER_CAP));

    post_limits(
        &mut v,
        "exit2-cash",
        place,
        Some(&cash_rev2),
        vec![cash_auth],
    );
    port.push_reply(ScriptedReply::ChatJson("cash-admitted".into()));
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
    assert_eq!(balance(&mut v, cash_line), (0, TAKE));
}

#[test]
fn sealed_egress_decision_room_and_shortfall_cover_pause_cash_ceiling_and_project_purpose() {
    let (mut v, port) = open_egress_vault(Fixture::Models);
    port.script().meter_legacy_send = true;

    let place = world_place("garden-decision-room");
    let owner = v.owner_person();

    let credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let legacy_credit_line = v.open_line(owner, Unit::new(UnitClass::Credit, CREDIT_UNIT), place);
    let cash_line = v.open_line(owner, Unit::new(UnitClass::Cash, CASH_UNIT), place);
    let named_prov = provider("room-named", "127.0.0.1:18201", None);
    let legacy_credit_host = "own-room-credit.invalid";
    let legacy_cash_host = "own-room-cash.invalid";
    let legacy_credit_prov = provider("room-legacy-credit", legacy_credit_host, None);
    let legacy_cash_prov = provider("room-legacy-cash", legacy_cash_host, None);

    port.script().provider_lines.extend([
        ("room-named".into(), credit_line),
        (legacy_credit_host.into(), legacy_credit_line),
        (legacy_cash_host.into(), cash_line),
    ]);
    put_servers(&mut v, &[&named_prov]);
    v.put_setting(
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(legacy_credit_host.into()),
    );
    model(
        &mut v,
        place,
        Prices::default(),
        &[
            ("named", &named_prov, PaidBy::Plan),
            ("leg-credit", &legacy_credit_prov, PaidBy::Free),
            ("leg-cash", &legacy_cash_prov, PaidBy::Free),
        ],
    );

    let credits = ["room-named", legacy_credit_host];
    let paused = credits.into_iter().flat_map(|provider| {
        let limit = credit_limit(provider, owner.0, place, 100);
        [
            limit.clone(),
            Limit {
                kind: Kind::Pause,
                ..limit
            },
        ]
    });
    let p_rev1 = post_limits(&mut v, "room-policy", place, None, paused.collect());
    for line in [credit_line, legacy_credit_line] {
        set_item_cap(&mut v, line, 200);
    }

    let denied = |v: &mut Vault, role: &str, tag: &str, room| {
        let result = drive_generate(v, None, CallId(id(tag)), role, tag, place);
        assert!(
            matches!(result, CallAnswer::Held { .. }),
            "{tag}: {result:?}"
        );
        let effect = port.last_quoted().sent_under();
        let held = open_decisions(v, effect);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].outcome, EgressOutcome::Held);
        assert_eq!(held[0].quote_amount, Some(TAKE));
        assert_room(&held[0], room);
        v.confirm_every_open_ask();
        let after = open_decisions(v, effect);
        assert_eq!(after.len(), 2);
        assert_eq!(after[1].outcome, EgressOutcome::Denied);
        assert_room(&after[1], room);
        assert_eq!(port.total_bytes(), 0);
    };
    denied(&mut v, "named", "pause-named", 0);
    denied(&mut v, "leg-credit", "pause-legacy", 0);

    v.put_setting(
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(legacy_cash_host.into()),
    );
    let cash_ceiling_only = cash_limit(
        legacy_cash_host,
        owner.0,
        place,
        100,
        Kind::Ceiling,
        "cash-ceiling-only",
    );
    post_limits(
        &mut v,
        "cash-ceiling-policy",
        place,
        None,
        vec![cash_ceiling_only],
    );
    set_item_cap(&mut v, cash_line, 200);
    denied(&mut v, "leg-cash", "cash-ceiling-only-call", 0);

    v.put_setting(
        wire_keys::CHAT_OWN_SERVER,
        Value::Text(legacy_credit_host.into()),
    );
    let scope = |v: &mut Vault, previous: &Entry, cap| {
        let mut limits = Vec::new();
        for provider in credits {
            limits.push(credit_limit(provider, owner.0, place, cap));
            for (kind, ceiling, name) in [(Kind::Ceiling, 1, "tight"), (Kind::Pause, 0, "paused")] {
                let mut project = credit_limit(provider, owner.0, place, ceiling);
                project.kind = kind;
                let mut purpose = project.clone();
                project.scope.project = Some(format!("{name}-project"));
                purpose.scope.purpose = Some(format!("{name}-purpose"));
                limits.extend([project, purpose]);
            }
        }
        post_limits(v, "room-policy", place, Some(previous), limits)
    };

    let p_rev2 = scope(&mut v, &p_rev1, 4);
    denied(&mut v, "named", "scoped-hold-named", 4);
    denied(&mut v, "leg-credit", "scoped-hold-legacy", 4);

    scope(&mut v, &p_rev2, 30);
    for (role, tag, reply) in [
        (
            "named",
            "admit-named",
            ScriptedReply::ChatSse("unscoped-named-ok".into()),
        ),
        (
            "leg-credit",
            "admit-legacy",
            ScriptedReply::ChatJson("unscoped-legacy-ok".into()),
        ),
    ] {
        port.push_reply(reply);
        let answer = drive_generate(&mut v, None, CallId(id(tag)), role, tag, place);
        done(answer, &model_verbs::GENERATE);
        let rows = open_decisions(&mut v, port.last_quoted().sent_under());
        assert_eq!(rows[0].outcome, EgressOutcome::Admitted);
        assert_room(&rows[0], 30);
    }
    assert_eq!(port.send_count(), 2);

    let snap: Snapshot = v.owner(pack_budget_presets::verbs::LIMITS_READ, &(), log_place());
    let verified = NamedVerified {
        read: pack_budget_presets::verbs::LIMITS_READ,
        bytes: postcard::to_allocvec(&snap).unwrap(),
    };
    let facts = NamedFacts {
        sent_under: id("scoped-direct"),
        key: CHAT.provider_port(),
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
        v.build
            .named_issuer
            .as_ref()
            .expect("home inference issuer")
            .issue(&verified, &facts, &ctx)
    };
    assert!(check_scope(None, None).is_ok());
    assert!(check_scope(Some("other-project"), Some("other-purpose")).is_ok());

    for (project, purpose) in [
        (Some("tight-project"), None),
        (None, Some("tight-purpose")),
        (Some("paused-project"), None),
        (None, Some("paused-purpose")),
    ] {
        assert_eq!(
            check_scope(project, purpose).unwrap_err().word,
            core_line::words::OVER_CAP
        );
    }
}
