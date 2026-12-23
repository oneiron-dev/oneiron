//! One bill for one effect, whichever process is lost around its last port: the proof of
//! `seat-meter-keeps-one-bill-at-the-wire`. Nothing of the Engine changes with it.
//!
//! One issuer, two proved seats, two effects on credit. The Owner's seat asks a model on a plan
//! (routing's attempt, the chat wire's send, the broker). The worker's seat buys bounded harness
//! time: an outer act pays, a nested one sends. The process that holds the vault is really lost:
//! this binary starts itself again, that process opens the SAME folders, goes on and aborts at its
//! cut. The far side keeps a book of its own in another folder, written through line by line, so
//! what was sent, debited and answered is told by the recipient, never by the issuer's receipts.
//!
//! It does NOT prove what happens to a process lost after the outcome's own commit, nor that a
//! joined build ends no bill early: the final proof (`seat-money-survives-a-bad-day`) does.

#[path = "../src/inference.rs"]
mod inference;

use core_gate::core_body::part_b::line::{LineArgs, LineSeen, READ as LINE_READ};
use core_gate::effect::{
    Beside, IntentKey, IntentOutcome, LookUp, OutsidePort, RequestFrame, SendOutcome, WireRequest,
    rows::read_intent,
};
use core_gate::meter::{Admission, End, MachineId, Mode, Quote, Reading, Stage};
use core_gate::types::Clock;
use core_gate::{CallAnswer, CallId, CallReq, Gate, ReadState, Times};
use core_line::{HeldFor, HoldRequest, HoldRow, HoldStage, IssuerRequest, LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::decls::setting::{Loss, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    FarAnswer, HookOutcome, HookPoint, InnerCall, MoneyOut, PayerLine, Pin, PortCall, PortDecl,
    PortOperation, Quote as Price, Reach as PortReach, Undo, VerbDecl, Version,
};
use host_home::linked;
use pack_model_routing::forms::{
    Bind, CacheWindows, CallAnswered, CallAsked, CallKind, Locality, Message, Model, ModelAbility,
    OfferRow, PaidBy, Part, Prices, Provider, Role, RowsChanged,
};
use pack_model_routing::{keys as model_keys, verbs as model_verbs, words as model_words};
use pack_model_wire::{Wire, keys as wire_keys};
use proofs_host::{
    Build, KeyHandle, LetIn, Reach, Vault, decode, done, log_place, output_of, refused,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const CUTS: &str = "cuts_at_the_last_port";
const UNKNOWN: &str = "unknown_keeps_the_bill";
/// Set for a process that is to be lost: the [`Life`] it leads.
const LIFE: &str = "SEAT_METER_LIFE";
/// SIGABRT.
const ABORTED: i32 = 6;

const WIRE: Wire = Wire::Chat;
/// The one server behind both offers, on the Owner's plan.
const SERVER: &str = "own-plan.invalid";
/// What the plan counts for one request; the quote books the same.
const PLAN: u64 = 7;
/// How long the far side runs one job: three begun seconds.
const RAN_MS: u64 = 2_500;
const RAN_SECONDS: u64 = RAN_MS.div_ceil(1_000);
const PLAN_UNIT: Name = Name::new("wiremeter.plan_requests");
const SECONDS: Name = Name::new("wiremeter.harness_seconds");
const CASH: Name = Name::new("wiremeter.micro_usd");

const PACK: Name = Name::new("wiremeter");
/// Pays for a job and has [`RUN`] send it.
const BUY: Name = Name::new("wiremeter.buy");
const RUN: Name = Name::new("wiremeter.run");
const PORT: Name = Name::new("wiremeter.port");
const SEND: Name = Name::new("wiremeter.port.send");
const FORM: Name = Name::new("wiremeter.form");
const RAN: Name = Name::new("wiremeter.ran");

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.seat_meter_wire"), &[tag.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn now(v: &Vault) -> Times {
    let now = Moment(v.now());
    Times {
        recording: now,
        authority: now,
    }
}

/// The act an effect's bytes leave under.
fn act_of(reading: &Reading) -> Id {
    reading.intents[0].0.sent_under()
}

/// The far side's own number for what it did for `act`.
fn evidence(act: Id) -> Id {
    id(&format!("the far side's record of {}", act.to_hex()))
}

/// The far side's answer names the act it answers.
fn answer_of(act: Id) -> Vec<u8> {
    let body = json!({
        "id": "cmpl-1",
        "object": "chat.completion",
        "model": "box-model",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": act.to_hex()},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 4}
    });
    FarAnswer {
        status: 200,
        headers: vec![("content-type".into(), "application/json".into())],
        body: body.to_string().into_bytes(),
    }
    .encode()
}

/// How many receipts of the bill moved its hold after the reservation.
fn ends(reading: &Reading) -> usize {
    let hold = core_line::hold_key(&reading.hold.hold);
    let later = reading.receipts.iter().skip(1);
    later.filter(|r| r.changed.contains(&hold)).count()
}

// ---------------------------------------------------------------------------
// The far side, its book, and the places where a process is lost
// ---------------------------------------------------------------------------

/// Where a process is lost, all of them before the outcome's commit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Cut {
    BeforeIntent,
    AfterSend,
    AfterCharge,
    HandingBack,
}

impl Cut {
    /// What the far side did for a request whose sender was lost here.
    fn trace(self) -> &'static [Step] {
        match self {
            Cut::BeforeIntent => &[],
            Cut::AfterSend => &[Step::Arrived],
            Cut::AfterCharge => &[Step::Arrived, Step::Debited],
            Cut::HandingBack => &[Step::Arrived, Step::Debited, Step::Answered],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Step {
    /// The host asked the price of a request that has not left.
    Quoted,
    Arrived,
    Debited,
    Answered,
    HandedBack,
    /// A look-up, counted apart: it is no send.
    Asked,
}

/// One line of the far side's book.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    act: Id,
    step: Step,
    /// By the vault's clock. A job runs [`RAN_MS`] from its debit.
    at: u64,
    units: u64,
    /// `Arrived` with a hold: the tries begun, the hold and all its line holds, as the vault showed
    /// them right before the bytes left.
    shown: Option<(u32, HoldRow, u64)>,
}

/// What the far side says when it is asked what became of a request.
#[derive(Clone, Copy)]
enum Word {
    NotThere,
    CannotTell,
    Truth,
}

/// A job a seat reserved: its call, its quote and the issuer's permit for one start.
#[derive(Clone)]
struct Job {
    req: CallReq,
    quote: Quote,
    admission: Admission,
}

/// The host's part of a metered call: a permit is handed in at the end of a tick, by a port.
#[derive(Default)]
struct Desk {
    /// The calls at the start of this tick still to come: one for each name the port stands under.
    starts: u32,
    now: Option<Times>,
    order: Option<Job>,
    told: Option<CallAnswer>,
}

struct Far {
    book: PathBuf,
    /// `None` in the process of the test itself.
    cut: Option<Cut>,
    plan: Mutex<Option<LineId>>,
    word: Mutex<Word>,
    vault: Mutex<Option<(Box<dyn View + Send>, u64)>>,
    /// The acts answered and not yet handed back.
    ready: Mutex<BTreeSet<Id>>,
    desk: Mutex<Desk>,
}

impl Far {
    fn new(book: PathBuf, cut: Option<Cut>, plan: Option<LineId>) -> Arc<Far> {
        Arc::new(Far {
            book,
            cut,
            plan: Mutex::new(plan),
            word: Mutex::new(Word::NotThere),
            vault: Mutex::default(),
            ready: Mutex::default(),
            desk: Mutex::default(),
        })
    }

    fn note(&self, act: Id, step: Step, units: u64, shown: Option<(u32, HoldRow, u64)>) {
        let at = self.vault.lock().unwrap().as_ref().map_or(0, |v| v.1);
        let entry = Entry {
            act,
            step,
            at,
            units,
            shown,
        };
        let mut line = serde_json::to_vec(&entry).unwrap();
        line.push(b'\n');
        let mut book = OpenOptions::new();
        let mut book = book.create(true).append(true).open(&self.book).unwrap();
        book.write_all(&line).unwrap();
        book.sync_all().unwrap();
    }

    fn entries(&self) -> Vec<Entry> {
        let book = std::fs::read_to_string(&self.book).unwrap();
        let read = |line| serde_json::from_str(line).unwrap();
        book.lines().map(read).collect()
    }

    fn of(&self, act: Id, step: Step) -> Vec<Entry> {
        let mut entries = self.entries();
        entries.retain(|entry| entry.act == act && entry.step == step);
        entries
    }

    fn trace(&self, act: Id) -> Vec<Step> {
        let entries = self.entries().into_iter().filter(|e| e.act == act);
        let apart = |step: &Step| !matches!(step, Step::Quoted | Step::Asked);
        entries.map(|e| e.step).filter(apart).collect()
    }

    fn last_quoted(&self) -> Id {
        let mut entries = self.entries().into_iter();
        entries.rfind(|e| e.step == Step::Quoted).unwrap().act
    }

    fn debited(&self, act: Id) -> u64 {
        self.of(act, Step::Debited).iter().map(|e| e.units).sum()
    }

    /// The run of a job, by the far side's own clock.
    fn measured(&self, act: Id) -> End {
        let runs = self.of(act, Step::Debited);
        assert_eq!(runs.len(), 1);
        End::Measured {
            evidence: evidence(act),
            start: Moment(runs[0].at),
            empty: Moment(runs[0].at + RAN_MS),
        }
    }

    /// The far side goes on with every paid request that came in, though its sender is gone.
    fn goes_on(&self) {
        let came = self.entries().into_iter();
        for paid in came.filter(|e| e.step == Step::Arrived && e.shown.is_some()) {
            if self.of(paid.act, Step::Debited).is_empty() {
                self.note(paid.act, Step::Debited, paid.units, None);
            }
            if self.of(paid.act, Step::Answered).is_empty() {
                self.note(paid.act, Step::Answered, 0, None);
            }
        }
    }

    /// Ends this process, with nothing of it left to tidy up.
    fn lost_at(&self, cut: Cut) {
        if self.cut == Some(cut) {
            std::process::abort();
        }
    }

    fn shown(&self, act: Id) -> Option<(u32, HoldRow, u64)> {
        let vault = self.vault.lock().unwrap();
        let view = &*vault.as_ref().unwrap().0;
        let key = IntentKey {
            call: CallId(act),
            number: 0,
        };
        let intent = read_intent(view, &key).unwrap().unwrap();
        let hold = core_line::read_hold_row(view, &intent.hold?).unwrap();
        let held = core_line::read_line_count(view, &hold.line).unwrap().held;
        Some((intent.tries, hold, held))
    }
}

impl OutsidePort for Far {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        let why = "every send of this far side runs beside the tick".into();
        SendOutcome::Failed { why }
    }

    fn send_beside(&self, act: Id, request: &[u8]) -> Option<SendOutcome> {
        let answer = answer_of(act);
        if self.ready.lock().unwrap().remove(&act) {
            self.lost_at(Cut::HandingBack);
            self.note(act, Step::HandedBack, 0, None);
            return Some(SendOutcome::Sent { answer });
        }
        let wire = WireRequest::read(request).unwrap();
        let units = if wire.destination == SERVER {
            PLAN
        } else {
            RAN_SECONDS
        };
        let shown = self.shown(act);
        let paid = shown.is_some();
        let came_before = !self.of(act, Step::Arrived).is_empty();
        self.note(act, Step::Arrived, units, shown);
        self.lost_at(Cut::AfterSend);
        if !paid {
            // The old way: the first answer is lost on its way back, the next one is not.
            return Some(if came_before {
                SendOutcome::Sent { answer }
            } else {
                SendOutcome::Unknown
            });
        }
        self.note(act, Step::Debited, units, None);
        self.lost_at(Cut::AfterCharge);
        self.note(act, Step::Answered, 0, None);
        self.ready.lock().unwrap().insert(act);
        None
    }

    fn beside(&self, act: Id) -> Beside {
        if self.ready.lock().unwrap().contains(&act) {
            Beside::Answered
        } else {
            Beside::No
        }
    }

    fn look_up(&self, act: Id, _: &[u8]) -> LookUp {
        self.note(act, Step::Asked, 0, None);
        let word = *self.word.lock().unwrap();
        match word {
            Word::NotThere => LookUp::NotThere,
            Word::Truth if !self.of(act, Step::Answered).is_empty() => LookUp::Sent {
                answer: answer_of(act),
            },
            Word::CannotTell | Word::Truth => LookUp::CannotTell,
        }
    }

    fn observes_vault(&self) -> bool {
        true
    }

    fn observe_vault(&self, read: &ReadState) {
        let view: Box<dyn View + Send> = Box::new(read.snapshot.clone());
        *self.vault.lock().unwrap() = Some((view, read.times.authority.0));
    }

    fn on_tick(&self, read: &ReadState) {
        let mut desk = self.desk.lock().unwrap();
        desk.starts += 1;
        desk.now = Some(read.times);
    }

    fn reconcile_tick(&self, gate: &mut Gate) {
        let mut desk = self.desk.lock().unwrap();
        if desk.starts > 0 {
            desk.starts -= 1;
            return;
        }
        let (Some(job), Some(now)) = (desk.order.take(), desk.now) else {
            return;
        };
        drop(desk);
        let told = gate.call_metered(job.req, &job.quote, &job.admission, now);
        self.desk.lock().unwrap().told = Some(told);
    }

    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        operation == Some(&WIRE.name("provider.send"))
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        _: Place,
        _: Option<&Name>,
        request: &[u8],
        _: Moment,
    ) -> Result<Quote, Refusal> {
        let effect = IntentKey { call, number: 0 }.sent_under();
        self.note(effect, Step::Quoted, PLAN, None);
        self.lost_at(Cut::BeforeIntent);
        let line = self.plan.lock().unwrap().unwrap();
        let row = core_line::read_line(&read.snapshot, &line).unwrap();
        Ok(Quote {
            request: IssuerRequest {
                issuer: row.issuer,
                generation: row.generation,
                hold: HoldRequest {
                    line,
                    amount: PLAN,
                    unit: row.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect,
            client: row.issuer,
            person,
            provider: RequestFrame::read(request).unwrap().host,
            account: "the plan".into(),
            parents: vec![],
            mode: Mode::Measured,
            quantum_ms: 1,
            units: 1,
            restrictions: vec![],
        })
    }
}

// ---------------------------------------------------------------------------
// The fixture pack: a paid act that has a nested act send
// ---------------------------------------------------------------------------

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: RAN,
        guarded: false,
    }];
    let mut send = PortOperation::new(SEND, PortReach::EffectOutside, FORM, FORM);
    send.look_up = true;
    send.safe_to_repeat = true;
    d.ports_offered = vec![PortDecl::new(PORT, FORM, FORM).with(send)];
    let verb = |name| {
        let class = classes::REVERSIBLE_WORK;
        VerbDecl::write(name, FORM, FORM, class, Undo::OneWay, &[RAN]).calling(PORT, SEND)
    };
    let mut buy = verb(BUY);
    buy.losses = vec![Loss::MoneyLeaving];
    buy.money = Some(MoneyOut {
        quote: Price::Input { unit: SECONDS },
        payer: PayerLine::Input,
    });
    d.verbs = vec![buy, verb(RUN)];
    d.grant_asked.powers.insert(RUN);
    d
}

struct Body;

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
        let args = decode::<ActInput>(input).args;
        let mut answer = Answer {
            output: b"started".to_vec(),
            ..Answer::default()
        };
        if *name == RUN {
            let send = PortCall::new(PORT, SEND);
            core.call_port(&send, &args, None).journalled()?;
            return Ok(answer);
        }
        let inner = ActInput {
            args,
            ..ActInput::default()
        };
        match core.call_verb(&RUN, &inner.encode()) {
            InnerCall::Held(held) => answer.waits_on = Some(held),
            InnerCall::Refused(refusal) => return Err(refusal),
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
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

// ---------------------------------------------------------------------------
// The vault, and the process that is lost with it
// ---------------------------------------------------------------------------

fn build(far: &Arc<Far>) -> Build {
    let home = linked::linked();
    let mut build = Build {
        compiled: home.compiled,
        bodies: home.bodies,
        named_issuer: Some(Arc::new(inference::InferenceIssuer)),
        ..Build::default()
    };
    for port in [WIRE.provider_port(), PORT] {
        build.outside.insert(port, far.clone());
    }
    build.with_pack(declaration(), Body)
}

/// One model behind one server under two names. A call on the plan may go on to the other name when
/// the first fails; `alias` is the other name alone.
fn put_offers(v: &mut Vault) {
    v.put_setting(wire_keys::CHAT_OWN_SERVER, Value::Text(SERVER.into()));
    let model = Model {
        id: "test/box-model".into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 32_768,
        max_output_tokens: 4_096,
        prices: Prices::default(),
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
    let _: RowsChanged = v.owner(model_verbs::MODEL_PUT, &model, home());
    for name in ["box", "other-box"] {
        let codec = pack_model_wire::codecs(WIRE)[0].to_string();
        let provider = Provider {
            name: name.into(),
            filler: WIRE.pack(),
            locality: Locality::OwnServer,
            host: Some(SERVER.into()),
            base_path: "/v1".into(),
            login: None,
            codecs: [(CallKind::Generate, codec)].into(),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: true,
            max_output_tokens: 0,
        };
        let _: RowsChanged = v.owner(model_verbs::PROVIDER_PUT, &provider, home());
        let offer = OfferRow {
            name: format!("offer-{name}"),
            model: model.id.clone(),
            provider: provider.name,
            wire_model: "box-model".into(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Plan,
            outside_agent: false,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };
        let _: RowsChanged = v.owner(model_verbs::OFFER_PUT, &offer, home());
    }
    let offer = |name: &str| Value::Text(format!("offer-{name}"));
    let roles = BTreeMap::from([
        (
            "plan".into(),
            Value::List(vec![offer("box"), offer("other-box")]),
        ),
        ("alias".into(), Value::List(vec![offer("other-box")])),
    ]);
    v.put_setting(model_keys::ROLES, Value::Map(roles));
    let _: RowsChanged = v.owner(model_verbs::HERE_REPORT, &(), home());
}

/// One telling of a seat's model call. The same name, seat and role are the same act.
fn ask_model(v: &mut Vault, seat: Option<KeyHandle>, name: &str, role: &str) -> CallAnswer {
    let asked = CallAsked {
        bind: Bind::Role(role.into()),
        messages: vec![Message {
            role: Role::User,
            parts: vec![text(name)],
        }],
        tools: vec![],
        params: [("max_output_tokens".into(), "64".into())].into(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&asked).unwrap(),
        ..ActInput::default()
    };
    v.call_with_id(seat, CallId(id(name)), model_verbs::GENERATE, frame, home())
}

fn text(text: &str) -> Part {
    Part::Text {
        text: text.into(),
        signature: None,
    }
}

/// The lab's clock of a process that goes on in a vault of another's, from `1` on.
struct Later(Arc<dyn Clock + Send + Sync>, u64);

impl Clock for Later {
    fn now(&self) -> Times {
        let now = self.0.now();
        Times {
            recording: Moment(now.recording.0 + self.1),
            authority: Moment(now.authority.0 + self.1),
        }
    }
}

/// What a process that is to be lost opens, from when on, and where it ends.
#[derive(Serialize, Deserialize)]
struct Life {
    data: PathBuf,
    keys: PathBuf,
    book: PathBuf,
    now: u64,
    plan: LineId,
    cut: Cut,
}

/// Leads the [`Life`] this process was started for, and never comes back from it.
/// `false`: this process was started for none.
fn is_lost_here() -> bool {
    let Some(life) = std::env::var_os(LIFE) else {
        return false;
    };
    let life: Life = serde_json::from_str(life.to_str().unwrap()).unwrap();
    let far = Far::new(life.book, Some(life.cut), Some(life.plan));
    let (data, keys, now) = (life.data, life.keys, life.now);
    let mut v = Vault::open(build(&far).opening_with(move |opening| {
        opening.data = data.clone();
        opening.keys = keys.clone();
        opening.clock = Arc::new(Later(opening.clock.clone(), now));
    }));
    if life.cut == Cut::BeforeIntent {
        ask_model(&mut v, None, "model", "plan");
    }
    v.tick_reports(6);
    panic!("this process is lost at {:?}", life.cut);
}

/// The harness account both seats draw on.
struct Account {
    owner: Id,
    issuer: MachineId,
    line: LineId,
}

impl Account {
    /// `seconds` for the job `work`, asked by the worker's seat or the Owner's (`None`) in a call
    /// of its own name.
    fn order(
        &self,
        v: &mut Vault,
        seat: Option<LetIn>,
        call: &str,
        work: &str,
        seconds: u64,
    ) -> (CallReq, Quote) {
        let call = CallId(id(call));
        let now = now(v);
        let presented = match seat {
            Some(seat) => v.proof_of(call, &seat.key),
            None => v.host().gate().present_signing_key(call, now).unwrap(),
        };
        let input = ActInput {
            payer: Some(self.line.0),
            amount: Some(seconds),
            args: b"run".to_vec(),
            ..ActInput::default()
        };
        let req = CallReq {
            call,
            verb: BUY,
            input: input.encode(),
            presented,
            for_whom: None,
            place: home(),
        };
        let quote = Quote {
            request: IssuerRequest {
                issuer: self.issuer,
                generation: 1,
                hold: HoldRequest {
                    line: self.line,
                    amount: seconds,
                    unit: Unit::new(UnitClass::Credit, SECONDS),
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: id(&format!("the job {work}")),
            client: self.issuer,
            person: seat.map_or(self.owner, |seat| seat.person.0),
            provider: "harness".into(),
            account: "the subscription".into(),
            parents: vec![],
            mode: Mode::Job {
                maximum_ms: seconds * 1_000,
                slots: 1,
            },
            quantum_ms: 1_000,
            units: 1,
            restrictions: vec![],
        };
        (req, quote)
    }
}

struct World {
    test: &'static str,
    v: Vault,
    far: Arc<Far>,
    worker: LetIn,
    plan: LineId,
    harness: Account,
    /// Nothing here is paid in cash: this line must stay as it was opened.
    cash: LineId,
    /// The far side's, apart from the vault's.
    folder: tempfile::TempDir,
}

impl World {
    /// A rooted vault of its own for `test`, with no cap on any line.
    fn open(test: &'static str) -> World {
        let folder = tempfile::tempdir().unwrap();
        let far = Far::new(folder.path().join("book"), None, None);
        let mut v = Vault::open(build(&far));
        let routing = pack_model_routing::PACK;
        for pack in [routing, WIRE.pack(), pack_budget_presets::PACK, PACK] {
            let mut compiled = v.build.compiled.iter();
            let declared = compiled.find(|d| d.name == pack).unwrap().clone();
            v.install(&declared);
        }
        v.never_ask_for_reversible_work();
        v.keep_what_was_sent();
        let owner = v.owner_person();
        let mut line = |class, unit| v.open_line(owner, Unit::new(class, unit), home());
        let plan = line(UnitClass::Credit, PLAN_UNIT);
        let seconds = line(UnitClass::Credit, SECONDS);
        let cash = line(UnitClass::Cash, CASH);
        *far.plan.lock().unwrap() = Some(plan);
        put_offers(&mut v);
        let worker = v.let_in("Bea", None);
        v.give_with_line_maxima(
            Holder::person(worker.person),
            Some(roles::MEMBER),
            &[BUY, RUN],
            Reach::At(home()),
            [(plan.0, 60), (seconds.0, 60)].into(),
        );
        let harness = Account {
            owner: owner.0,
            issuer: MachineId(v.host().gate().machine()),
            line: seconds,
        };
        World {
            test,
            v,
            far,
            worker,
            plan,
            harness,
            cash,
            folder,
        }
    }

    /// The vault closes here; another process opens it, goes on and is lost at `cut`; then the
    /// vault is opened here again, later.
    fn lose(&mut self, cut: Cut) {
        self.v.close_durably();
        let life = Life {
            data: self.v.machine.data(),
            keys: self.v.machine.keys(),
            book: self.far.book.clone(),
            now: self.v.now(),
            plan: self.plan,
            cut,
        };
        let folder = self.folder.path();
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args([self.test, "--exact", "--nocapture"]);
        child.env(LIFE, serde_json::to_string(&life).unwrap());
        child.env("TMPDIR", folder).current_dir(folder);
        let ran = output_of(&mut child);
        let said = String::from_utf8_lossy(&ran.stderr);
        assert_eq!(ran.status.signal(), Some(ABORTED), "{cut:?}: {said}");
        self.v.machine.later(20_000);
        self.v.reopen();
    }

    fn read(&mut self, effect: Id) -> Reading {
        self.v.host().read_metered(effect).unwrap().unwrap()
    }

    /// What is held and spent on the plan, on the harness account and in cash.
    fn lines(&mut self) -> [(u64, u64); 3] {
        [self.plan, self.harness.line, self.cash].map(|line| {
            let args = LineArgs { line };
            let seen: LineSeen = self.v.owner(LINE_READ, &args, log_place());
            (seen.held, seen.spent)
        })
    }

    fn cap(&mut self, line: LineId, cap: u64) {
        let (key, at) = (core_line::KEY_CAP, core_line::cap_place(&line));
        self.v.put_setting_at(key, at, Value::Int(cap as i64));
    }

    /// A model call that is admitted: its request is journalled with its take and has not left.
    fn ask(&mut self, seat: Option<KeyHandle>, name: &str, role: &str) -> Reading {
        let told = ask_model(&mut self.v, seat, name, role);
        assert!(matches!(told, CallAnswer::Held { .. }), "{told:?}");
        let reading = self.read(self.far.last_quoted());
        assert_eq!(reading.stage, Stage::Intended);
        reading
    }

    /// The same call once it was served: the answer of that very act, the plan's units, no price.
    fn served(&mut self, seat: Option<KeyHandle>, name: &str, role: &str, before: &Reading) {
        self.v.tick_reports(8);
        self.sent_once(before);
        let told = ask_model(&mut self.v, seat, name, role);
        let (output, _) = done(told, &model_verbs::GENERATE);
        let answer: CallAnswered = decode(&output);
        let act = act_of(before);
        assert_eq!(answer.parts, [text(&act.to_hex())]);
        assert_eq!(answer.served.cost, None, "no bill for inference");
        let after = self.read(act);
        assert_eq!(after.admission, before.admission);
        let charged = (after.stage, after.hold.charged, ends(&after));
        assert_eq!(charged, (Stage::Settled, self.far.debited(act), 1));
    }

    /// The worker's seat reserves `seconds` for a job.
    fn reserve(&mut self, work: &str, seconds: u64) -> Job {
        let seat = Some(self.worker);
        let (req, quote) = self.harness.order(&mut self.v, seat, work, work, seconds);
        let admission = self.v.host().reserve_metered(&req, &quote).unwrap();
        Job {
            req,
            quote,
            admission,
        }
    }

    /// The host hands the job's permit in: its request is journalled and has not left.
    fn start(&mut self, job: &Job) -> Reading {
        self.far.desk.lock().unwrap().order = Some(job.clone());
        self.v.tick_reports(1);
        let told = self.far.desk.lock().unwrap().told.take();
        done(told.unwrap(), &BUY);
        let reading = self.read(job.quote.effect);
        assert_eq!(reading.stage, Stage::Intended);
        assert_eq!(reading.admission, job.admission);
        reading
    }

    /// The far side saw the request once. Its intent stood then, at the first try, with the whole
    /// take live on its line.
    fn sent_once(&self, before: &Reading) {
        let came = self.far.of(act_of(before), Step::Arrived).into_iter();
        let shown: Vec<_> = came.map(|entry| entry.shown).collect();
        let live = (1_u32, before.hold.clone(), before.count.held);
        assert_eq!(shown, [Some(live)]);
    }

    /// Nobody can tell how the effect ended: it is not sent again, and the first permit, the whole
    /// hold, the slot and every receipt stand, with none that ends the bill.
    fn bill_stands(&mut self, before: &Reading) {
        self.sent_once(before);
        let now = self.read(before.admission.lease.effect);
        assert_eq!(now.stage, Stage::Unknown);
        assert_eq!(now.admission, before.admission);
        assert_eq!((&now.hold, now.count), (&before.hold, before.count));
        assert_eq!((now.slots_used, ends(&now)), (before.slots_used, 0));
        assert!(now.receipts.starts_with(&before.receipts));
    }

    /// The far side's answer to the job is in: it is that act's own, and the whole hold and the
    /// slot stand until its time is measured.
    fn accepted(&mut self, before: &Reading) {
        let now = self.read(before.admission.lease.effect);
        assert_eq!((now.stage, ends(&now)), (Stage::Accepted, 0));
        assert_eq!((&now.hold, now.slots_used), (&before.hold, 1));
        let view = self.v.host().gate().store_snapshot();
        let intent = read_intent(&view, &before.intents[0].0).unwrap().unwrap();
        let answer = answer_of(act_of(before));
        assert_eq!(intent.outcome, Some(IntentOutcome::Sent { answer }));
    }

    /// The far side's evidence closes the bill at what the far side debited. It closes it once:
    /// told again it changes nothing, and no other end is taken.
    fn close(&mut self, before: &Reading, end: &End) {
        let lease = before.admission.lease.clone();
        let receipt = self.v.host().finish_metered(&lease, end).unwrap();
        let after = self.read(lease.effect);
        assert_eq!(after.admission, before.admission);
        let spent = (after.stage, after.hold.stage, after.hold.charged);
        let debited = self.far.debited(act_of(before));
        assert_eq!(spent, (Stage::Settled, HoldStage::Spent, debited));
        assert_eq!((after.slots_used, after.cash.unwrap_or(0)), (0, 0));
        assert!(after.receipts.starts_with(&before.receipts));
        assert_eq!((after.receipts.last(), ends(&after)), (Some(&receipt), 1));

        let again = self.v.host().finish_metered(&lease, end);
        assert_eq!(again.unwrap(), receipt);
        let evidence = id("another end");
        let other = self
            .v
            .host()
            .finish_metered(&lease, &End::NotSent { evidence });
        assert_eq!(other.unwrap_err().word.as_str(), "gate.meter_conflict");
        assert_eq!(self.read(lease.effect), after);
    }

    /// The far side tells what it did. The job's answer comes in by the look-up and its measured
    /// run closes its bill; the model's answer is lost for good, and the plan's invoice closes that
    /// one.
    fn reconcile(&mut self, model: &Reading, job: &Reading) {
        self.far.goes_on();
        *self.far.word.lock().unwrap() = Word::Truth;
        self.v.tick_reports(3);
        self.accepted(job);
        self.v.machine.later(5_000);
        self.close(job, &self.far.measured(act_of(job)));

        let invoice = |evidence, amount| End::Invoiced { evidence, amount };
        let (act, lease) = (act_of(model), &model.admission.lease);
        let used = invoice(evidence(act_of(job)), PLAN);
        let used = self.v.host().finish_metered(lease, &used).unwrap_err();
        assert_eq!(used.word.as_str(), "gate.meter_invalid_end");
        self.bill_stands(model);
        self.close(model, &invoice(evidence(act), self.far.debited(act)));
        self.v.tick_reports(4);
        let told = ask_model(&mut self.v, None, "model", "plan");
        assert_eq!(refused(told).word, model_words::NOT_CONFIRMED);
        for paid in [model, job] {
            assert_eq!(self.far.trace(act_of(paid)), Cut::HandingBack.trace());
        }
    }

    /// The lines stand at `lines`, and one more life of the vault sends, asks and pays nothing.
    fn stays_paid(&mut self, lines: [(u64, u64); 3]) {
        assert_eq!(self.lines(), lines);
        let book = self.far.entries();
        self.v.reopen();
        self.v.tick_reports(4);
        assert_eq!(self.lines(), lines);
        assert_eq!(self.far.entries(), book);
    }

    /// The worker's seat asks the model by the offer's other name and the plan is one unit short of
    /// it: the call waits for a yes, nothing is booked and nothing leaves.
    fn one_unit_short_by_the_other_name(&mut self, name: &str) {
        let told = ask_model(&mut self.v, Some(self.worker.key), name, "alias");
        assert!(matches!(told, CallAnswer::Held { .. }), "{told:?}");
        self.v.tick_reports(2);
        let (act, now) = (self.far.last_quoted(), now(&self.v));
        let kept = self.v.host().gate().open_egress_decisions(act, now);
        let short: Vec<_> = kept
            .unwrap()
            .iter()
            .map(|d| (d.room, d.shortfall))
            .collect();
        assert_eq!(short, [(Some(PLAN - 1), Some(1))]);
        assert_eq!(self.v.host().read_metered(act).unwrap(), None);
        assert!(self.far.trace(act).is_empty());
    }

    /// A second machine of the vault, paired while both bills are open: it can neither reserve, nor
    /// read or end them, nor send.
    fn the_standby_has_no_authority(&mut self, open: [&Reading; 2]) {
        let mut standby = self.v.pair_a_second_machine();
        let book = self.far.entries();
        standby.tick_reports(4);
        let (seat, work) = (Some(self.worker), "a job at the standby");
        let (req, quote) = self.harness.order(&mut standby, seat, work, work, 1);
        let refused = standby.host().reserve_metered(&req, &quote).unwrap_err();
        assert_eq!(refused.word.as_str(), "gate.meter_unavailable");
        for bill in open {
            let lease = &bill.admission.lease;
            assert_eq!(standby.host().read_metered(lease.effect).unwrap(), None);
            let evidence = id("the standby says so");
            let ended = standby
                .host()
                .finish_metered(lease, &End::NotSent { evidence });
            assert_eq!(ended.unwrap_err().word.as_str(), "gate.meter_conflict");
        }
        assert_eq!(self.far.entries(), book);
    }
}

// ---------------------------------------------------------------------------
// The proofs
// ---------------------------------------------------------------------------

#[test]
fn cuts_at_the_last_port() {
    if is_lost_here() {
        return;
    }
    lost_before_the_intent();
    for cut in [Cut::AfterSend, Cut::AfterCharge, Cut::HandingBack] {
        lost_with_the_request_out(cut);
    }
}

/// The model's price was asked and the job was reserved when the process was lost: no request left,
/// the call booked nothing, the job's permit is the one it had. Both then go on, once.
fn lost_before_the_intent() {
    let mut w = World::open(CUTS);
    let job = w.reserve("job", 6);
    let held = w.read(job.quote.effect);
    assert_eq!((held.stage, held.slots_used), (Stage::Held, 1));
    w.lose(Cut::BeforeIntent);
    let act = w.far.last_quoted();
    assert_eq!(w.far.entries().len(), 1, "the price, and no request");
    assert_eq!(w.v.host().read_metered(act).unwrap(), None);
    assert_eq!(w.read(job.quote.effect), held);
    let again = w.v.host().reserve_metered(&job.req, &job.quote);
    assert_eq!(again.unwrap(), job.admission);
    assert_eq!(w.lines(), [(0, 0), (6, 0), (0, 0)]);

    let model = w.ask(None, "model", "plan");
    assert_eq!(act_of(&model), act, "told again, it is the same act");
    w.served(None, "model", "plan", &model);
    let bought = w.start(&job);
    w.v.tick_reports(4);
    w.sent_once(&bought);
    w.accepted(&bought);
    w.v.machine.later(5_000);
    w.close(&bought, &w.far.measured(act_of(&bought)));
    w.stays_paid([(0, PLAN), (0, RAN_SECONDS), (0, 0)]);
}

/// The request was out when the process was lost, and the vault can only tell that it left. Each
/// effect loses a process of its own.
fn lost_with_the_request_out(cut: Cut) {
    eprintln!("lost at {cut:?}");
    let mut w = World::open(CUTS);
    let model = w.ask(None, "model", "plan");
    w.lose(cut);
    let job = w.reserve("job", 6);
    let bought = w.start(&job);
    w.lose(cut);
    for effect in [&model, &bought] {
        assert_eq!(w.far.trace(act_of(effect)), cut.trace());
        w.bill_stands(effect);
    }
    w.v.tick_reports(3);
    for effect in [&model, &bought] {
        assert_eq!(w.far.trace(act_of(effect)), cut.trace());
        w.bill_stands(effect);
    }
    // The wire declares no look-up; the job's port is asked, and its "not there" proves nothing.
    assert!(w.far.of(act_of(&model), Step::Asked).is_empty());
    assert!(!w.far.of(act_of(&bought), Step::Asked).is_empty());
    let told = ask_model(&mut w.v, None, "model", "plan");
    assert!(matches!(told, CallAnswer::Held { .. }), "{told:?}");
    w.reconcile(&model, &bought);
    w.stays_paid([(0, PLAN), (0, RAN_SECONDS), (0, 0)]);
}

#[test]
fn unknown_keeps_the_bill() {
    if is_lost_here() {
        return;
    }
    let mut w = World::open(UNKNOWN);
    // One unit short of a second model call; three seconds left beside a job of six.
    w.cap(w.plan, 2 * PLAN - 1);
    w.cap(w.harness.line, 9);
    let model = w.ask(None, "model", "plan");
    w.lose(Cut::AfterSend);
    let job = w.reserve("job", 6);
    let bought = w.start(&job);
    w.lose(Cut::AfterSend);
    let open = [&model, &bought];

    for (word, name) in [
        (Word::NotThere, "not there"),
        (Word::CannotTell, "cannot tell"),
    ] {
        *w.far.word.lock().unwrap() = word;
        // Beside them the same operation with no take, which this very word sends a second time.
        let old = CallId(id(name));
        let frame = ActInput {
            args: b"run".to_vec(),
            ..ActInput::default()
        };
        let told =
            w.v.call_with_id(Some(w.worker.key), old, RUN, frame, home());
        done(told, &RUN);
        w.v.tick_reports(4);
        assert_eq!(w.far.of(old.0, Step::Arrived).len(), 2);
        for bill in open {
            w.bill_stands(bill);
        }
        w.v.reopen();
        w.v.tick_reports(2);
        for bill in open {
            w.bill_stands(bill);
        }
    }

    // The Owner's seat asks for the same job in a call of its own, then for one that would fit the
    // line but not the one slot; the worker's asks the model by its other name.
    for (work, seconds, word) in [
        ("job", 6, "gate.meter_conflict"),
        ("another job", 3, "gate.meter_no_room"),
    ] {
        let call = format!("the Owner's {work}");
        let (req, quote) = w.harness.order(&mut w.v, None, &call, work, seconds);
        let refused = w.v.host().reserve_metered(&req, &quote).unwrap_err();
        assert_eq!(refused.word.as_str(), word);
    }
    w.one_unit_short_by_the_other_name("model by its other name");
    w.the_standby_has_no_authority(open);
    for bill in open {
        w.bill_stands(bill);
    }
    assert_eq!(w.lines(), [(PLAN, 0), (6, 0), (0, 0)]);

    w.reconcile(&model, &bought);
    // What came free is what was not spent: a valid attempt fits, and not one unit more.
    w.one_unit_short_by_the_other_name("what came free is not enough");
    w.cap(w.plan, 2 * PLAN);
    let seat = Some(w.worker.key);
    let fresh = w.ask(seat, "it fits", "alias");
    w.served(seat, "it fits", "alias", &fresh);
    let (seat, work) = (Some(w.worker), "one second too long");
    let (req, quote) = w.harness.order(&mut w.v, seat, work, work, 7);
    let refused = w.v.host().reserve_metered(&req, &quote).unwrap_err();
    assert_eq!(refused.word.as_str(), "gate.meter_no_room");
    let job = w.reserve("a job that fits", 6);
    let fresh = w.start(&job);
    w.v.tick_reports(4);
    w.sent_once(&fresh);
    w.accepted(&fresh);
    w.v.machine.later(5_000);
    w.close(&fresh, &w.far.measured(act_of(&fresh)));
    w.stays_paid([(0, 2 * PLAN), (0, 2 * RAN_SECONDS), (0, 0)]);
}
