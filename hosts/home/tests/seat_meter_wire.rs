//! `seat-meter-keeps-one-bill-at-the-wire`. A child dies at each point before
//! commit. The recipient syncs a separate book before every cut. Its arrivals,
//! debits and replies must agree with the vault after recovery.
//! For loss after commit see `seat-money-survives-a-bad-day`.

#[path = "../src/inference.rs"]
mod inference;

#[path = "chat_fixture/mod.rs"]
mod chat_fixture;
use chat_fixture::{CHAT as WIRE, install, now, provider, register, role_call, text_part};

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
    HookOutcome, HookPoint, InnerCall, MoneyOut, PayerLine, Pin, PortCall, PortDecl, PortOperation,
    Quote as Price, Reach as PortReach, Undo, VerbDecl, Version,
};

use pack_model_routing::forms::{CallAnswered, PaidBy, Prices};
use pack_model_routing::{verbs as model_verbs, words as model_words};
use pack_model_wire::keys as wire_keys;
use proofs_host::{
    Build, KeyHandle, LetIn, Reach, Vault, decode, done, frame, log_place, output_of, refused,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

const CUTS: &str = "cuts_at_the_last_port";
const UNKNOWN: &str = "unknown_keeps_the_bill";
const LIFE: &str = "SEAT_METER_LIFE";
const SIGABRT: i32 = 6;

const SERVER: &str = "own-plan.invalid";
const PLAN: u64 = 7;
// Harness credit pays for each begun second.
const RAN_MS: u64 = 2_500;
const RAN_SECONDS: u64 = RAN_MS.div_ceil(1_000);
const PLAN_UNIT: Name = Name::new("wiremeter.plan_requests");
const SECONDS: Name = Name::new("wiremeter.harness_seconds");
const CASH: Name = Name::new("wiremeter.micro_usd");

const PACK: Name = Name::new("wiremeter");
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

fn act_of(reading: &Reading) -> Id {
    reading.intents[0].0.sent_under()
}

fn evidence(act: Id) -> Id {
    id(&format!("the far side's record of {}", act.to_hex()))
}

fn answer_of(act: Id) -> Vec<u8> {
    chat_fixture::completion("box-model", &act.to_hex()).encode()
}

fn ends(reading: &Reading) -> usize {
    let hold = core_line::hold_key(&reading.hold.hold);
    // The first receipt reserves the hold. Only a later receipt can close it.
    reading
        .receipts
        .iter()
        .skip(1)
        .filter(|r| r.changed.contains(&hold))
        .count()
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Cut {
    BeforeIntent,
    AfterSend,
    AfterCharge,
    HandingBack,
}

impl Cut {
    fn trace(self) -> &'static [Step] {
        match self {
            Cut::BeforeIntent => &[],
            Cut::AfterSend => &[Step::Arrived],
            Cut::AfterCharge => &[Step::Arrived, Step::Debited],
            Cut::HandingBack => &[Step::Arrived, Step::Debited, Step::Answered],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
enum Step {
    Quoted,
    Arrived,
    Debited,
    Answered,
    HandedBack,
    Asked,
}

type AtSend = (u32, HoldRow, u64); // tries, live hold, total held on the line

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    act: Id,
    step: Step,
    at: u64,
    units: u64,
    shown: Option<AtSend>,
}

#[derive(Clone, Copy, Default)]
enum Lookup {
    #[default]
    NotThere,
    CannotTell,
    Truth,
}

#[derive(Clone)]
struct Job {
    req: CallReq,
    quote: Quote,
    admission: Admission,
}

#[derive(Default)]
struct Desk {
    starts: u32,
    now: Option<Times>,
    order: Option<Job>,
    told: Option<CallAnswer>,
}

#[derive(Default)]
struct Far {
    book: PathBuf,
    cut: Option<Cut>,
    plan: OnceLock<LineId>,
    lookup: Mutex<Lookup>,
    vault: Mutex<Option<(Box<dyn View + Send>, u64)>>,
    ready: Mutex<BTreeSet<Id>>,
    desk: Mutex<Desk>,
}

impl Far {
    fn note(&self, act: Id, step: Step, units: u64, shown: Option<AtSend>) {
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
        let mut open = OpenOptions::new();
        let mut book = open.create(true).append(true).open(&self.book).unwrap();
        book.write_all(&line).unwrap();
        book.sync_all().unwrap();
    }

    fn entries(&self) -> Vec<Entry> {
        let book = std::fs::read_to_string(&self.book).unwrap();
        book.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn for_act(&self, act: Id) -> impl Iterator<Item = Entry> {
        self.entries().into_iter().filter(move |e| e.act == act)
    }

    fn of(&self, act: Id, step: Step) -> impl Iterator<Item = Entry> {
        self.for_act(act).filter(move |e| e.step == step)
    }

    fn trace(&self, act: Id) -> Vec<Step> {
        let steps = self.for_act(act).map(|e| e.step);
        steps
            .filter(|s| !matches!(s, Step::Quoted | Step::Asked))
            .collect()
    }

    fn last_quoted(&self) -> Id {
        let mut entries = self.entries().into_iter();
        entries.rfind(|e| e.step == Step::Quoted).unwrap().act
    }

    fn debited(&self, act: Id) -> u64 {
        self.of(act, Step::Debited).map(|e| e.units).sum()
    }

    fn measured(&self, act: Id) -> End {
        let mut charges = self.of(act, Step::Debited);
        let start = charges.next().unwrap().at;
        assert!(charges.next().is_none());
        End::Measured {
            evidence: evidence(act),
            start: Moment(start),
            empty: Moment(start + RAN_MS),
        }
    }

    // The recipient keeps working after the sender dies.
    fn finish_pending(&self) {
        let book = self.entries();
        let mut seen: BTreeSet<_> = book.iter().map(|e| (e.act, e.step)).collect();
        let paid = |e: &Entry| e.step == Step::Arrived && e.shown.is_some();
        for entry in book.into_iter().filter(paid) {
            for (step, units) in [(Step::Debited, entry.units), (Step::Answered, 0)] {
                if seen.insert((entry.act, step)) {
                    self.note(entry.act, step, units, None);
                }
            }
        }
    }

    fn lost_at(&self, cut: Cut) {
        if self.cut == Some(cut) {
            std::process::abort();
        }
    }

    fn shown(&self, act: Id) -> Option<AtSend> {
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
        let sent = || SendOutcome::Sent {
            answer: answer_of(act),
        };
        if self.ready.lock().unwrap().remove(&act) {
            self.lost_at(Cut::HandingBack);
            self.note(act, Step::HandedBack, 0, None);
            return Some(sent());
        }
        let destination = WireRequest::read(request).unwrap().destination;
        let units = if destination == SERVER {
            PLAN
        } else {
            RAN_SECONDS
        };
        let shown = self.shown(act);
        let paid = shown.is_some();
        let repeated = !paid && self.of(act, Step::Arrived).next().is_some();
        self.note(act, Step::Arrived, units, shown);
        self.lost_at(Cut::AfterSend);
        if !paid {
            // Unmetered control drops only the first reply.
            return Some(if repeated {
                sent()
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
        match *self.lookup.lock().unwrap() {
            Lookup::NotThere => LookUp::NotThere,
            Lookup::Truth if self.of(act, Step::Answered).next().is_some() => LookUp::Sent {
                answer: answer_of(act),
            },
            Lookup::CannotTell | Lookup::Truth => LookUp::CannotTell,
        }
    }

    fn observes_vault(&self) -> bool {
        true
    }

    fn observe_vault(&self, read: &ReadState) {
        let view: Box<dyn View + Send> = Box::new(read.snapshot.clone());
        *self.vault.lock().unwrap() = Some((view, read.times.authority.0));
    }

    // Each registered port starts the tick. Submit one permit only on reconciliation.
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
        let line = *self.plan.get().unwrap();
        let row = core_line::read_line(&read.snapshot, &line).unwrap();
        assert_eq!(row.line, line);
        let provider = RequestFrame::read(request).unwrap().host;
        Ok(chat_fixture::measured(
            row,
            call,
            effect,
            person,
            PLAN,
            provider,
            "the plan".into(),
        ))
    }
}

// BUY pays, its nested RUN sends. Both sit outside the inference route.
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
        match core.call_verb(&RUN, &frame(args)) {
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

fn build(far: &Arc<Far>) -> Build {
    chat_fixture::linked(far.clone())
        .with_outside(PORT, far.clone())
        .with_pack(declaration(), Body)
}

fn put_offers(v: &mut Vault) {
    v.put_setting(wire_keys::CHAT_OWN_SERVER, Value::Text(SERVER.into()));
    let first = provider("box", SERVER, None);
    let other = provider("other-box", SERVER, None);
    register(
        v,
        home(),
        "box-model",
        Prices::default(),
        &[
            (&first, PaidBy::Plan, &["plan"]),
            (&other, PaidBy::Plan, &["plan", "alias"]),
        ],
    );
}

fn ask_model(v: &mut Vault, seat: Option<KeyHandle>, name: &str, role: &str) -> CallAnswer {
    let frame = role_call(role, name);
    v.call_with_id(seat, CallId(id(name)), model_verbs::GENERATE, frame, home())
}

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

#[derive(Serialize, Deserialize)]
struct Life {
    data: PathBuf,
    keys: PathBuf,
    book: PathBuf,
    now: u64,
    plan: LineId,
    cut: Cut,
}

fn is_lost_here() {
    let Some(life) = std::env::var_os(LIFE) else {
        return;
    };
    let life: Life = serde_json::from_str(life.to_str().unwrap()).unwrap();
    let far = Arc::new(Far {
        book: life.book,
        cut: Some(life.cut),
        plan: life.plan.into(),
        ..Far::default()
    });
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

struct Account {
    owner: Id,
    issuer: MachineId,
    line: LineId,
}

impl Account {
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
    cash: LineId,
    folder: tempfile::TempDir,
}

impl World {
    fn open(test: &'static str) -> World {
        let folder = tempfile::tempdir().unwrap();
        let far = Arc::new(Far {
            book: folder.path().join("book"),
            ..Far::default()
        });
        let mut v = Vault::open(build(&far));
        let routing = pack_model_routing::PACK;
        install(
            &mut v,
            &[routing, WIRE.pack(), pack_budget_presets::PACK, PACK],
        );
        v.never_ask_for_reversible_work();
        v.keep_what_was_sent();
        let owner = v.owner_person();
        let mut line = |class, unit| v.open_line(owner, Unit::new(class, unit), home());
        let plan = line(UnitClass::Credit, PLAN_UNIT);
        let seconds = line(UnitClass::Credit, SECONDS);
        let cash = line(UnitClass::Cash, CASH);
        far.plan.set(plan).unwrap();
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
        assert_eq!(ran.status.signal(), Some(SIGABRT), "{cut:?}: {said}");
        self.v.machine.later(20_000);
        self.v.reopen();
    }

    fn lose_pair(&mut self, cut: Cut) -> [Reading; 2] {
        let model = self.ask(None, "model", "plan");
        self.lose(cut);
        let job = self.reserve("job", 6);
        let run = self.start(&job);
        self.lose(cut);
        [model, run]
    }

    fn read(&mut self, effect: Id) -> Reading {
        self.v.host().read_metered(effect).unwrap().unwrap()
    }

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

    fn ask(&mut self, seat: Option<KeyHandle>, name: &str, role: &str) -> Reading {
        let told = ask_model(&mut self.v, seat, name, role);
        assert!(matches!(told, CallAnswer::Held { .. }), "{told:?}");
        let reading = self.read(self.far.last_quoted());
        assert_eq!(reading.stage, Stage::Intended);
        reading
    }

    fn served(&mut self, seat: Option<KeyHandle>, name: &str, role: &str, before: &Reading) {
        self.v.tick_reports(8);
        self.sent_once(before);
        let told = ask_model(&mut self.v, seat, name, role);
        let (output, _) = done(told, &model_verbs::GENERATE);
        let answer: CallAnswered = decode(&output);
        let act = act_of(before);
        assert_eq!(answer.parts, [text_part(&act.to_hex())]);
        assert_eq!(answer.served.cost, None, "no bill for inference");
        let after = self.read(act);
        assert_eq!(after.admission, before.admission);
        let charged = (after.stage, after.hold.charged, ends(&after));
        assert_eq!(charged, (Stage::Settled, self.far.debited(act), 1));
    }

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

    fn sent_once(&self, before: &Reading) {
        let shown: Vec<_> = self
            .far
            .of(act_of(before), Step::Arrived)
            .map(|entry| entry.shown)
            .collect();
        let live = (1_u32, before.hold.clone(), before.count.held);
        assert_eq!(shown, [Some(live)]);
    }

    fn bill_stands(&mut self, before: &Reading) {
        self.sent_once(before);
        let now = self.read(before.admission.lease.effect);
        assert_eq!(now.stage, Stage::Unknown);
        assert_eq!(now.admission, before.admission);
        assert_eq!((&now.hold, now.count), (&before.hold, before.count));
        assert_eq!((now.slots_used, ends(&now)), (before.slots_used, 0));
        assert!(now.receipts.starts_with(&before.receipts));
    }

    fn settle_job(&mut self, before: &Reading) {
        self.sent_once(before);
        let now = self.read(before.admission.lease.effect);
        assert_eq!((now.stage, ends(&now)), (Stage::Accepted, 0));
        assert_eq!((&now.hold, now.slots_used), (&before.hold, 1));
        let view = self.v.host().gate().store_snapshot();
        let intent = read_intent(&view, &before.intents[0].0).unwrap().unwrap();
        let answer = answer_of(act_of(before));
        assert_eq!(intent.outcome, Some(IntentOutcome::Sent { answer }));
        self.v.machine.later(5_000);
        self.close(before, &self.far.measured(act_of(before)));
    }

    fn run_job(&mut self, job: &Job) {
        let intended = self.start(job);
        self.v.tick_reports(4);
        self.settle_job(&intended);
    }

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

    fn reconcile(&mut self, model: &Reading, job: &Reading) {
        self.far.finish_pending();
        *self.far.lookup.lock().unwrap() = Lookup::Truth;
        self.v.tick_reports(3);
        self.settle_job(job);

        let invoice = |evidence, amount| End::Invoiced { evidence, amount };
        let (act, lease) = (act_of(model), &model.admission.lease);
        // Evidence that closed the job cannot be reused for a different effect.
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

    fn stays_paid(&mut self, lines: [(u64, u64); 3]) {
        assert_eq!(self.lines(), lines);
        let book = self.far.entries();
        self.v.reopen();
        self.v.tick_reports(4);
        assert_eq!(self.lines(), lines);
        assert_eq!(self.far.entries(), book);
    }

    fn alias_shortfall(&mut self, name: &str) {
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

    fn check_standby(&mut self, open: [&Reading; 2]) {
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

#[test]
fn cuts_at_the_last_port() {
    is_lost_here();
    lost_before_the_intent();
    for cut in [Cut::AfterSend, Cut::AfterCharge, Cut::HandingBack] {
        lost_with_the_request_out(cut);
    }
}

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

    w.run_job(&job);
    w.stays_paid([(0, PLAN), (0, RAN_SECONDS), (0, 0)]);
}

fn lost_with_the_request_out(cut: Cut) {
    eprintln!("lost at {cut:?}");
    let mut w = World::open(CUTS);
    let [model, job] = w.lose_pair(cut);
    let check = |w: &mut World| {
        for effect in [&model, &job] {
            assert_eq!(w.far.trace(act_of(effect)), cut.trace(), "{cut:?}");
            w.bill_stands(effect);
        }
    };
    check(&mut w);
    w.v.tick_reports(3);
    check(&mut w);
    // Only the job advertises lookup. Its "not there" is inconclusive.
    assert!(w.far.of(act_of(&model), Step::Asked).next().is_none());
    assert!(w.far.of(act_of(&job), Step::Asked).next().is_some());
    let told = ask_model(&mut w.v, None, "model", "plan");
    assert!(matches!(told, CallAnswer::Held { .. }), "{told:?}");
    w.reconcile(&model, &job);
    w.stays_paid([(0, PLAN), (0, RAN_SECONDS), (0, 0)]);
}

#[test]
fn unknown_keeps_the_bill() {
    is_lost_here();
    let mut w = World::open(UNKNOWN);
    // One unit short of a second model call; three seconds left beside a job of six.
    w.cap(w.plan, 2 * PLAN - 1);
    w.cap(w.harness.line, 9);
    let [model, bought] = w.lose_pair(Cut::AfterSend);
    let open = [&model, &bought];

    for (word, name) in [
        (Lookup::NotThere, "not there"),
        (Lookup::CannotTell, "cannot tell"),
    ] {
        *w.far.lookup.lock().unwrap() = word;
        // The same lookup result must permit a retry without metering.
        let old = CallId(id(name));
        let frame = ActInput {
            args: b"run".to_vec(),
            ..ActInput::default()
        };
        let told =
            w.v.call_with_id(Some(w.worker.key), old, RUN, frame, home());
        done(told, &RUN);
        w.v.tick_reports(4);
        assert_eq!(w.far.of(old.0, Step::Arrived).count(), 2);
        for bill in open {
            w.bill_stands(bill);
        }
        w.v.reopen();
        w.v.tick_reports(2);
        for bill in open {
            w.bill_stands(bill);
        }
    }

    // The second job fits the line but cannot take the occupied slot.
    for (work, seconds, word) in [
        ("job", 6, "gate.meter_conflict"),
        ("another job", 3, "gate.meter_no_room"),
    ] {
        let call = format!("the Owner's {work}");
        let (req, quote) = w.harness.order(&mut w.v, None, &call, work, seconds);
        let refused = w.v.host().reserve_metered(&req, &quote).unwrap_err();
        assert_eq!(refused.word.as_str(), word);
    }
    w.alias_shortfall("model by its other name");
    w.check_standby(open);
    for bill in open {
        w.bill_stands(bill);
    }
    assert_eq!(w.lines(), [(PLAN, 0), (6, 0), (0, 0)]);

    w.reconcile(&model, &bought);
    // Only the unspent amount is free again.
    w.alias_shortfall("what came free is not enough");
    w.cap(w.plan, 2 * PLAN);
    let seat = Some(w.worker.key);
    let fresh = w.ask(seat, "it fits", "alias");
    w.served(seat, "it fits", "alias", &fresh);
    let (seat, work) = (Some(w.worker), "one second too long");
    let (req, quote) = w.harness.order(&mut w.v, seat, work, work, 7);
    let refused = w.v.host().reserve_metered(&req, &quote).unwrap_err();
    assert_eq!(refused.word.as_str(), "gate.meter_no_room");
    let job = w.reserve("a job that fits", 6);
    w.run_job(&job);
    w.stays_paid([(0, 2 * PLAN), (0, 2 * RAN_SECONDS), (0, 0)]);
}
