//! Tests of the outside effect with a scripted port, over an in-memory Gate or a Home reopened
//! from disk. Every test counts the port's sends: none ends with two sends of an act whose verb
//! is not idempotent.

use super::rows::{KIND_SEND_WORK, read_intent};
use super::step::SEND_LEASE_MS;
use super::*;
use crate::commit;
use crate::folded::Folded;
use crate::types::{CommitPlan, Ports, ReceiptEnd};
use crate::verbs::VerbTable;
use core_checkin::{AskState, ProofKind, Reply, SettledBy, Settlement, classes};
use core_base::fingerprint::Purpose;
use core_decls::grant::{Holder, HolderKind};
use core_line::{Cap, HeldFor, HoldAnswer, HoldId, HoldRequest, HoldState, LineSpec, ThisMachine, Unit, UnitClass};
use core_machine::{MachineClass, MachineId, MachineRecord, MachineStanding, Residence};
use core_pack_api::{BodyForm, Declaration, EffectDecl, PortDecl, VerbDecl, Version};
use core_pack::Tables;
use core_people::PersonId;
use core_run::{Started, StartedUnder, TryState, WorkKind};
use core_scope::route::Route;
use core_rows::scope::{Moment, Place};
use core_rows::scope::level;
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::{KIND_CUSTODY_RECORD, PutAsk, PutBy, TABLE_CUSTODY};
use core_secret::{Keystore, SecretValue};
use core_rows::store::{Draft, Expected, RowKey};
use core_store::Store;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const P: Purpose = Purpose::new("test.g7_effect");
const MAIL: Name = Name::new("mail");
const MAIL_SEND: Name = Name::new("mail.send");
const MAIL_SEND_IDEMPOTENT: Name = Name::new("mail.send_idempotent");
const MAIL_SEND_UNKEPT: Name = Name::new("mail.send_unkept");
const SMTP: Name = Name::new("mail.smtp");
/// A made-up value for the tests: never a real key.
const FAKE_KEY: &str = "sk-trialfake-0123456789abcdefABCDEF";

pub(super) fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}
pub(super) fn place() -> Place {
    Place::whole_world(id("world"))
}
pub(super) fn person(text: &str) -> Holder {
    Holder { kind: HolderKind::Person, id: id(text) }
}
fn owner() -> PersonId {
    PersonId(id("owner"))
}
pub(super) fn times(at: u64) -> Times {
    Times { recording: Moment(at), authority: Moment(at) }
}

#[derive(Default)]
pub(crate) struct Script {
    sends: Mutex<Vec<(Id, Vec<u8>)>>,
    send_answers: Mutex<VecDeque<SendOutcome>>,
    look_ups: Mutex<Vec<Id>>,
    /// The wire request each look-up was handed.
    look_up_requests: Mutex<Vec<Vec<u8>>>,
    look_up_answers: Mutex<VecDeque<LookUp>>,
    /// Answer every send with the header the broker placed, as a careless far side would.
    echo_header: bool,
    // Capturing permits makes the port a live worker. Other scripts
    // journal the send synchronously and only defer the receipt.
    permits: Option<Mutex<std::collections::BTreeMap<Id, SendPermit>>>,
    beside: Mutex<std::collections::BTreeMap<Id, Option<SendOutcome>>>,
}

impl Script {
    pub(crate) fn new() -> Arc<Script> {
        Arc::new(Script::default())
    }
    fn worker() -> Arc<Script> {
        Arc::new(Script { permits: Some(Mutex::default()), ..Script::default() })
    }
    fn permit(&self, act: Id) -> SendPermit {
        self.permits.as_ref().expect("worker port").lock().unwrap()[&act].clone()
    }
    fn echoing() -> Arc<Script> {
        Arc::new(Script { echo_header: true, ..Script::default() })
    }
    pub(crate) fn on_send(self: &Arc<Self>, answers: Vec<SendOutcome>) -> Arc<Self> {
        self.send_answers.lock().unwrap().extend(answers);
        self.clone()
    }
    pub(crate) fn on_look_up(self: &Arc<Self>, answers: Vec<LookUp>) -> Arc<Self> {
        self.look_up_answers.lock().unwrap().extend(answers);
        self.clone()
    }
    pub(crate) fn sends_under(&self, act: Id) -> usize {
        self.sends.lock().unwrap().iter().filter(|(a, _)| *a == act).count()
    }
    pub(crate) fn sends(&self) -> usize {
        self.sends.lock().unwrap().len()
    }
    pub(crate) fn look_ups(&self) -> usize {
        self.look_ups.lock().unwrap().len()
    }
    fn hold_beside(&self, act: Id) {
        self.beside.lock().unwrap().insert(act, None);
    }
    fn finish_beside(&self, act: Id, outcome: SendOutcome) {
        self.beside.lock().unwrap().insert(act, Some(outcome));
    }
    fn last_wire(&self) -> WireRequest {
        let sends = self.sends.lock().unwrap();
        WireRequest::read(&sends.last().expect("a send was made").1).expect("the port is handed a wire request")
    }
}

impl OutsidePort for Script {
    fn send_beside(&self, act: Id, request: &[u8]) -> Option<SendOutcome> {
        let mut beside = self.beside.lock().unwrap();
        if let Some(slot) = beside.get_mut(&act) {
            if let Some(outcome) = slot.take() {
                beside.remove(&act);
                return Some(outcome);
            }
            drop(beside);
            if let Some(permits) = &self.permits {
                let permit = SendPermit::current().expect("beside send carries a permit");
                permits.lock().unwrap().insert(act, permit);
            }
            self.sends.lock().unwrap().push((act, request.to_vec()));
            return None;
        }
        drop(beside);
        Some(self.send(act, request))
    }
    fn beside(&self, act: Id) -> Beside {
        match self.beside.lock().unwrap().get(&act) {
            Some(None) => Beside::Open,
            Some(Some(_)) => Beside::Answered,
            None => Beside::No,
        }
    }
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.sends.lock().unwrap().push((act, request.to_vec()));
        if self.echo_header {
            let wire = WireRequest::read(request).expect("a wire request");
            let mut answer = b"accepted with ".to_vec();
            answer.extend(wire.header.map(|(_, v)| v).unwrap_or_default());
            return SendOutcome::Sent { answer: framed(&answer) };
        }
        self.send_answers.lock().unwrap().pop_front().unwrap_or_else(|| SendOutcome::Sent { answer: framed(b"queued as 42") })
    }
    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        self.look_ups.lock().unwrap().push(act);
        self.look_up_requests.lock().unwrap().push(request.to_vec());
        self.look_up_answers.lock().unwrap().pop_front().unwrap_or(LookUp::CannotTell)
    }
}

fn tables() -> Tables {
    tables_declaring(true)
}

fn mail_decl(send: bool) -> Declaration {
    let mut mail = Declaration::new(MAIL, Version::new(1, 0, 0));
    mail.body = BodyForm::Compiled;
    let effect = Name::new("mail.message_sent");
    mail.effects = vec![EffectDecl {
        name: effect.clone(),
        guarded: false,
    }];
    use mail::verb;
    let mut idempotent = verb(MAIL_SEND_IDEMPOTENT);
    idempotent.ports = vec![core_pack_api::PortCall::new(
        SMTP,
        Name::new("mail.smtp.send_once"),
    )];
    let mut unkept = verb(MAIL_SEND_UNKEPT);
    unkept.answer_not_kept = true;
    mail.verbs = vec![verb(MAIL_SEND), idempotent, unkept];
    let mut smtp = PortDecl::new(SMTP, Name::new("mail.message"), Name::new("mail.sent"));
    smtp.operations = vec![core_pack_api::PortOperation {
        name: Name::new("mail.smtp.send_once"),
        reach: core_pack_api::Reach::EffectOutside,
        request: Name::new("mail.message"),
        answer: Name::new("mail.sent"),
        look_up: false,
        safe_to_repeat: true,
        awaited: false,
        host_filled: false,
    }];
    mail.ports_offered = vec![smtp];
    // The pack's table of request classes (D10): its send, and the one request it reads outside with.
    let shape = |method: &str, path: &str, class| core_decls::secret::RequestShape {
        host: "smtp.example".into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    mail.requests.shapes = vec![shape(
        "GET",
        "/status",
        core_decls::secret::RequestClass::Read,
    )];
    if send {
        mail.requests.shapes.push(shape(
            "POST",
            "/send",
            core_decls::secret::RequestClass::Send,
        ));
    }
    mail
}

/// The bench's tables; `send`: the pack `mail` declares the request of its send.
fn tables_declaring(send: bool) -> Tables {
    let mut core = Declaration::new(core_pack::CORE, Version::new(0, 0, 1));
    core.body = BodyForm::Compiled;
    core.kinds = crate::kinds::kinds();
    core.keys = vec![crate::tables::keep_what_was_sent_key()];
    core_pack::put_together(&core, &[mail_decl(send)]).expect("the trial tables put together")
}

pub(super) fn gate_with(script: Option<&Arc<Script>>, joined: bool) -> Gate {
    let (store, handle) = Store::open_in_memory();
    let mut ports = Ports::default();
    if let Some(s) = script {
        ports.outside.insert(SMTP, s.clone());
    }
    // The vault's Owner, by Grant's own first commit.
    let mut folded = Folded::empty();
    folded.people.admit(owner(), core_people::PersonKind::Human);
    let (granted, _) = core_grant::rows::first_commit(
        owner(),
        Vec::new(),
        [0; 32],
        &place(),
        id("receipt"),
        &folded.people,
    )
    .expect("the first Grants are made");
    folded.grant = granted.into();
    let mut g = Gate::from_parts(
        store,
        handle,
        Keystore::in_memory(),
        folded,
        Arc::new(tables()),
        Arc::new(VerbTable::default()),
        id("machine"),
        core_rows::replica::CopyState { storage: id("copy"), joined },
        ports,
    );
    g.boot = id("boot now");
    // This machine is in the vault and its home, so that it is a line's issuer.
    let key = g.keystore.generate();
    let record = MachineRecord {
        id: MachineId(g.machine),
        key: g.keystore.public(&key).expect("a key just made is kept"),
        class: MachineClass::Yours,
        residence: Residence(6),
        standing: MachineStanding::In,
    };
    std::sync::Arc::make_mut(&mut g.folded).machine.admit(record);
    std::sync::Arc::make_mut(&mut g.folded).machine.set_home(MachineId(g.machine));
    g
}

fn gate(script: &Arc<Script>) -> Gate {
    gate_with(Some(script), true)
}

pub(super) fn header(call: &str, verb: Name, origin: Origin) -> ActHeader {
    ActHeader { call: CallId(id(call)), verb, actor: person("ada"), for_whom: person("ada"), place: place(), under: Vec::new(), origin, proved: None }
}

fn frame(payload: &[u8]) -> Vec<u8> {
    RequestFrame { host: "smtp.example".into(), method: "POST".into(), path: "/send".into(), body: payload.to_vec(), ..RequestFrame::default() }
        .encode()
}

fn request(payload: &[u8]) -> OutsideRequest {
    OutsideRequest::new(SMTP, frame(payload))
}

fn intent_plan(header: ActHeader, batch: Batch) -> CommitPlan {
    CommitPlan {
        header,
        end: ReceiptEnd::IntentWritten,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    }
}

/// The act's own commit with its intents (end "intent written"), as `call` makes it.
fn journal_act(g: &mut Gate, h: &ActHeader, requests: &[OutsideRequest], hold: Option<HoldId>, facts: &JournalFacts, at: u64) -> Receipt {
    let view = g.store.snapshot();
    let batch = journal_with(&view, h, requests, hold, facts, times(at)).expect("the intents journal");
    let plan = intent_plan(h.clone(), batch);
    commit::commit_call_at(g, plan, times(at), id("request digest")).expect("the act's commit lands").receipt
}

fn queue(g: &mut Gate, tag: &str, req: OutsideRequest, hold: Option<HoldId>, at: u64) -> Receipt {
    let h = header(tag, MAIL_SEND, Origin::Host);
    journal_act(g, &h, &[req], hold, &JournalFacts::default(), at)
}

fn failed_before_send(g: &Gate, k: IntentKey, expected: Name) {
    let row = intent(g, k);
    assert_eq!(row.state, IntentState::Closed);
    let Some(IntentOutcome::Failed { word, before_send, .. }) = row.outcome else {
        panic!("expected a failed send: {row:?}")
    };
    assert!(before_send);
    assert_eq!(word, expected);
}

fn keep_what_was_sent(g: &mut Gate) {
    let on = core_setting::set(&g.store.snapshot(), &g.tables.keys, &crate::tables::keys::KEEP_WHAT_WAS_SENT, core_setting::SettingPlace::Vault, core_decls::setting::Value::Bool(true))
        .expect("the Setting is set");
    commit_rows(g, on, 50);
}

/// A commit of rows a test sets up (a line, a hold, a custody record, an ask, a crashed try).
pub(super) fn commit_rows(g: &mut Gate, batch: Batch, at: u64) -> Receipt {
    let plan = CommitPlan {
        header: header("set up", Name::new("test.set_up"), Origin::Host),
        end: ReceiptEnd::Applied,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(g, plan, times(at)).expect("the set-up rows land").receipt
}

/// A line this machine issues and the act's one hold on it (LN-6), each in a commit of its own.
fn hold_for(g: &mut Gate, call: &str) -> HoldId {
    reserve(g, call, 500, 10_000).0
}

fn reserve(g: &mut Gate, call: &str, amount: u64, cap: u64) -> (HoldId, HoldRequest) {
    let unit = Unit::new(UnitClass::Cash, Name::new("usd"));
    let spec = LineSpec { payer: id("payer"), unit: unit.clone(), place: place(), issuer: None };
    let here = ThisMachine { machine: MachineId(g.machine), machines: &g.folded.machine };
    let (line, batch) = core_line::open_line(&g.store.snapshot(), &here, &spec, id(&format!("{call} line"))).expect("a line opens");
    commit_rows(g, batch, 10);
    let here = ThisMachine { machine: MachineId(g.machine), machines: &g.folded.machine };
    let ask = HoldRequest { line, amount, unit, held_for: HeldFor::Act(id(call)) };
    let HoldAnswer::Held { batch, hold } = core_line::hold(&g.store.snapshot(), &here, &ask, Cap::AtMost(cap), None).expect("a hold") else {
        panic!("this machine is the issuer, so the hold is written here")
    };
    commit_rows(g, batch, 11);
    (hold.hold, ask)
}

fn hold_state(g: &Gate, hold: &HoldId) -> HoldState {
    core_line::read_hold(&g.store.snapshot(), hold).expect("the hold is stored").state
}

fn intent(g: &Gate, key: IntentKey) -> IntentRow {
    read_intent(&g.store.snapshot(), &key).expect("the intent reads").expect("the intent is stored")
}

fn key(call: &str, number: u16) -> IntentKey {
    IntentKey { call: CallId(id(call)), number }
}

fn tick(g: &mut Gate, at: u64) -> EffectReport {
    work_report(g, times(at))
}

/// A try of the intent's work, claimed and started by a worker of an EARLIER boot of this
/// machine, with its "started" entry journalled; then the process "crashed".
fn crash_after_start(g: &mut Gate, k: IntentKey, at: u64) {
    let here = core_run::Here { machine: MachineId(g.machine), copy: g.copy, now: Moment(at) };
    let old = core_run::Holder::worker(MachineId(g.machine), id("old worker"), id("old boot"));
    let row = intent(g, k);
    let new = core_run::NewWork {
        work: k.work(),
        kind: WorkKind::new(KIND_SEND_WORK),
        place: place(),
        paid: row.hold.is_some(),
        named: [MachineId(g.machine)].into_iter().collect(),
        root: None,
        started_under: StartedUnder { act: k.call.0, grant: None },
        parent: None,
    };
    let (try_id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, SEND_LEASE_MS).expect("the work enqueues");
    commit_rows(g, batch, at);
    let hold = row.hold.and_then(|h| core_line::read_hold(&g.store.snapshot(), &h));
    let batch = core_run::claim(&g.store.snapshot(), &here, try_id, old, SEND_LEASE_MS, hold.as_ref()).expect("the old boot claims");
    commit_rows(g, batch, at);
    let view = g.store.snapshot();
    let tr = core_run::read_try(&view, try_id).expect("the try");
    let Started::Running(batch) = core_run::start(&view, &here, tr.reference(), &old, true, hold.as_ref()).expect("it starts") else {
        panic!("the Grant is live")
    };
    commit_rows(g, batch, at);
}

/// The owner's answer to an ask, as Check-in's `answer` would leave it, with its marker.
fn answer_ask(g: &mut Gate, ask: AskId, reply: Reply, at: u64) {
    let view = g.store.snapshot();
    let (mut row, stored) = core_checkin::read_ask(&view, ask).expect("the ask");
    row.state = AskState::Answered;
    row.settlement = Some(Settlement {
        reply,
        by: vec![owner()],
        proof: Some(ProofKind::ConfirmByHand),
        how: SettledBy::Answer,
        effect: row.act.effect,
        at: Moment(at),
    });
    let k = core_checkin::ask_key(ask);
    let batch = Batch::new()
        .expect(k.clone(), Expected::Version(stored.version()))
        .put(Draft::of(k, core_checkin::KIND_ASK, row.act.place, &row))
        .owe(core_checkin::WORK_SETTLED, ask.0.to_stored().to_vec());
    commit_rows(g, batch, at);
}

fn asks(g: &Gate) -> usize {
    g.store.snapshot().scan(&core_checkin::TABLE_ASK, &[]).len()
}

/// A far side's answer in the contract's form, taken (status 200), with this body.
fn framed(body: &[u8]) -> Vec<u8> {
    core_pack_api::FarAnswer { status: 200, body: body.to_vec(), ..Default::default() }.encode()
}

/// What an intent keeps of a taken answer once its content has left: the status.
fn status_only() -> Vec<u8> {
    framed(b"")
}

pub(super) fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn outcome_receipts(report: &EffectReport) -> Vec<&Receipt> {
    report.receipts.iter().filter(|r| r.end == ReceiptEnd::OutcomeRecorded).collect()
}

#[test]
fn ga_1_the_intents_of_one_act_land_with_the_acts_own_commit_or_not_at_all() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    let h = header("act", MAIL_SEND, Origin::Host);
    let receipt = journal_act(&mut g, &h, &[request(b"one"), request(b"two")], Some(hold), &JournalFacts::default(), 100);
    let view = g.store.snapshot();
    for n in 0..2 {
        let stored = view.get(&key("act", n).row_key()).expect("the intent is stored");
        assert_eq!(stored.stamp.basis, receipt.id.0, "the intent is written by the act's own commit");
        let row: IntentRow = stored.read_in_form().expect("it reads");
        assert_eq!(row.state, IntentState::IntentWritten);
        assert_eq!(row.hold, Some(hold), "both requests carry the act's one hold (LN-6)");
        assert_eq!((row.verb.clone(), row.actor, row.for_whom, row.place, row.port.clone()), (MAIL_SEND, person("ada"), person("ada"), place(), SMTP));
        assert_eq!(row.work, key("act", n).work());
    }
    assert_eq!(view.markers(&crate::kinds::WORK_INTENT_OPEN).len(), 2, "one marker per intent");
    // The same act journalled again lands nothing: its intents are expected absent (GA-6).
    let again = journal_with(&view, &h, &[request(b"one")], None, &JournalFacts::default(), times(101)).expect("a batch");
    let plan = intent_plan(h, again);
    assert_eq!(commit::commit_at(&mut g, plan, times(101)).unwrap_err().word, crate::words::STALE);
    assert!(journal_with(&view, &header("empty", MAIL_SEND, Origin::Host), &[], None, &JournalFacts::default(), times(1)).is_err());
    assert_eq!(script.sends(), 0, "nothing leaves at the bind");
}

#[test]
fn ga_1_the_outcome_its_receipt_and_the_cleared_marker_are_one_commit() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", request(b"hello"), Some(hold), 100);
    let report = tick(&mut g, 1_000);
    assert_eq!(script.sends_under(id("act")), 1, "sent once, under the act's id");
    let outcome = outcome_receipts(&report);
    assert_eq!(outcome.len(), 1);
    let receipt = outcome[0];
    let view = g.store.snapshot();
    let row = view.get(&key("act", 0).row_key()).expect("the intent");
    assert_eq!(row.stamp.basis, receipt.id.0, "the outcome is written by the receipt's commit");
    assert_eq!(row.read_in_form::<IntentRow>().expect("it reads").outcome, Some(IntentOutcome::Sent { answer: status_only() })); // card T12: no entry hears this outcome, so the answer's body left the intent with the outcome
    let tr_key = core_run::try_key(core_run::read_work(&view, key("act", 0).work()).expect("the work").latest().expect("a try").id);
    assert_eq!(view.get(&tr_key).expect("the try").stamp.basis, receipt.id.0, "the try is closed in the same commit");
    assert_eq!(view.get(&core_line::hold_key(&hold)).expect("the hold").stamp.basis, receipt.id.0, "the hold is settled in it");
    assert!(view.markers(&crate::kinds::WORK_INTENT_OPEN).is_empty(), "the marker is cleared");
    let seq_of = |k: &RowKey| g.store.feed_since(0).into_iter().filter(|e| &e.key == k).map(|e| e.seq).max();
    assert_eq!(seq_of(&key("act", 0).row_key()), seq_of(&crate::commit::receipt_key(&receipt.id)), "one commit number");
    // "Started" was journalled in a commit BEFORE the send, on its own.
    let started = report.receipts.iter().filter(|r| r.end == ReceiptEnd::IntentWritten).count();
    assert_eq!(started, 1, "the work, its try claimed and started, and the intent: one commit before the send (Run's enqueue_and_start)");
    assert!(tick(&mut g, 2_000).receipts.is_empty(), "a closed intent is not worked again");
    assert_eq!(script.sends(), 1);
}

#[test]
fn ga_3_a_repeat_of_the_call_finds_the_far_sides_answer_kept() {
    let script = Script::new();
    let mut g = gate(&script);
    // Card T12: the far side's bytes stay in the kept answer after the outcome only with "keep what was sent" on.
    keep_what_was_sent(&mut g);
    // The seam's own `journal` (no facts: the flag is read from the tables at the first move).
    let h = header("act", MAIL_SEND, Origin::Host);
    let batch = journal(&g.store.snapshot(), &h, &[request(b"hello")], None, times(100)).expect("the intents journal");
    let plan = intent_plan(h, batch);
    commit::commit_call_at(&mut g, plan, times(100), id("request digest")).expect("the act's commit lands");
    let receipts = work(&mut g, times(1_000));
    assert_eq!(receipts.last().map(|r| r.end), Some(ReceiptEnd::OutcomeRecorded));
    assert_eq!(intent(&g, key("act", 0)).idempotent_outside, Some(false), "frozen before the first send");
    let kept = commit::find_call(&g.store.snapshot(), &CallId(id("act"))).expect("the key of the call");
    assert_eq!(kept.end, ReceiptEnd::OutcomeRecorded);
    let answer: Vec<(u16, IntentOutcome)> = postcard::from_bytes(&kept.answer.expect("an answer is kept")).expect("it reads");
    assert_eq!(answer, vec![(0, IntentOutcome::Sent { answer: framed(b"queued as 42") })]);
    assert_eq!(script.sends(), 1);
}

/// Guards an unkept intent answer reaching the store as a repeat's kept answer.
#[test]
fn an_unkept_intent_answer_is_not_kept_for_a_repeat_of_its_call() {
    let script = Script::new();
    let mut g = gate(&script);
    keep_what_was_sent(&mut g);
    let h = header("act", MAIL_SEND_UNKEPT, Origin::Host);
    let batch = journal(&g.store.snapshot(), &h, &[request(b"hello")], None, times(100)).expect("the intents journal");
    let plan = intent_plan(h, batch);
    commit::commit_call_at(&mut g, plan, times(100), id("request digest")).expect("the act's commit lands");
    let receipts = work(&mut g, times(1_000));
    assert_eq!(receipts.last().map(|r| r.end), Some(ReceiptEnd::OutcomeRecorded));
    assert_eq!(script.sends(), 1, "the send was made once");
    let kept = commit::find_call(&g.store.snapshot(), &CallId(id("act"))).expect("the key of the call");
    assert_eq!(kept.end, ReceiptEnd::OutcomeRecorded);
    assert_eq!(kept.answer, None, "the verb's answer is not kept for a repeat");
}

#[test]
fn ln_4_a_failed_send_gives_the_hold_back() {
    let script = Script::new().on_send(vec![SendOutcome::Failed { why: "mailbox full".into() }]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", request(b"hello"), Some(hold), 100);
    tick(&mut g, 1_000);
    assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
    let row = core_line::read_hold_row(&g.store.snapshot(), &hold).expect("the hold");
    assert_eq!(row.given_back, Some(core_line::NotHappened::SurelyNotSent));
    assert!(matches!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Failed { before_send: false, .. })));
    assert_eq!(script.sends(), 1);
}

/// Old-fix property GA5: an uncertain send is retried only with proof that it was not delivered, declared idempotence, or one decision of the owner.
#[test]
fn ga_5_an_unknown_send_that_cannot_be_told_is_not_sent_again_and_the_owner_is_asked_once() {
    let script = Script::new().on_send(vec![SendOutcome::Unknown]).on_look_up(vec![LookUp::CannotTell]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", request(b"hello"), Some(hold), 100);
    let first = tick(&mut g, 1_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 1), "looked up by its id before anything else");
    let row = intent(&g, key("act", 0));
    assert_eq!(row.state, IntentState::Unknown);
    let asked = row.ask.expect("an ask is open");
    assert!(first.receipts.iter().any(|r| r.end == ReceiptEnd::Held), "the act waits for the ask");
    assert_eq!(asks(&g), 1);
    let (ask, _) = core_checkin::read_ask(&g.store.snapshot(), asked.ask).expect("the ask");
    assert_eq!(ask.rungs[0].people, vec![owner()], "the owner is asked");
    assert_eq!(hold_state(&g, &hold), HoldState::Held, "LN-5: unknown is never given back");
    for at in [2_000, 3_000] {
        let later = tick(&mut g, at);
        assert!(later.receipts.is_empty() && later.waiting == vec![key("act", 0)]);
    }
    assert_eq!((script.sends(), script.look_ups(), asks(&g)), (1, 1, 1), "no second send, no second look-up, no second ask");
}

#[test]
fn ga_5_an_idempotent_verb_is_sent_again_under_the_same_id() {
    let script = Script::new().on_send(vec![SendOutcome::Unknown, SendOutcome::Sent { answer: framed(b"queued") }]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    journal_act(&mut g, &header("act", MAIL_SEND_IDEMPOTENT, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 1), "looked up first; one send in one tick");
    assert_eq!(intent(&g, key("act", 0)).state, IntentState::IntentWritten, "it may be sent again");
    assert_eq!(asks(&g), 0, "an idempotent verb asks nobody");
    tick(&mut g, 2_000);
    assert_eq!(script.sends_under(id("act")), 2, "sent again under the same act's id");
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Sent { answer: status_only() })); // card T12: no entry hears this outcome, so the answer's body left the intent with the outcome
    assert_eq!(hold_state(&g, &hold), HoldState::Spent);
    assert_eq!(intent(&g, key("act", 0)).tries, 2);
}

#[test]
fn p04_gate_drop_releases_store_writer_lock_while_worker_holds_permit_and_authority_guard() {
    let dir = tempfile::tempdir().expect("tempdir");
    let gate = open_disk_home(&dir, None, 1);
    let permit = gate
        .send_permit(id("slot"), 1, id("request"), 1, times(2), None, None)
        .expect("send permit");
    let guard = permit.authority();
    assert!(permit.valid());

    drop(gate);
    let _reopened = open_disk_home(&dir, None, 3);
    assert!(!permit.valid());
    assert!(!permit.authority_valid());
    assert!(!guard.valid());
}

#[test]
fn p04_freeze_worker_epoch_rotation_stops_stale_writes() {
    use crate::{AuthorityInvalidation, AuthoritySnapshot};
    use std::sync::atomic::{AtomicBool, Ordering};

    // Hold the worker at enqueue. The second invocation would deliver a late success.
    #[derive(Default)]
    struct Deferred(Mutex<Option<SendPermit>>);
    impl OutsidePort for Deferred {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Sent {
                answer: framed(b"late"),
            }
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
        fn send_beside(&self, act: Id, bytes: &[u8]) -> Option<SendOutcome> {
            let mut held = self.0.lock().unwrap();
            if held.is_some() {
                return Some(self.send(act, bytes));
            }
            *held = SendPermit::current();
            None
        }
        fn beside(&self, _: Id) -> Beside {
            if self
                .0
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(SendPermit::valid)
            {
                Beside::Open
            } else {
                Beside::Answered
            }
        }
    }
    let snapshot = linked();
    for cut in 0..5 {
        let port = Arc::new(Deferred::default());
        let mut g = policy_gate(&Script::new());
        g.set_authority_snapshot(snapshot);
        g.ports.outside.insert(SMTP, port.clone());
        queue(&mut g, "paused", request(b"create"), None, 100);
        let report = tick(&mut g, 200);
        assert_eq!(report.sends, 1, "{:?}", report.refused);
        let grant = port.0.lock().unwrap().clone().unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let signal = cancelled.clone();
        grant
            .cancellation()
            .register(move || signal.store(true, Ordering::Release));
        let result = Arc::new(Mutex::new(Vec::new()));
        let observer = result.clone();
        grant.on_result(move |end| observer.lock().unwrap().push(end));
        let mut writes = Vec::new();
        if cut == 0 {
            grant.present(|| writes.push("begun")).unwrap();
        }
        assert!(grant.valid());
        let before = writes.len();
        match cut {
            0 => g.invalidate_authority_snapshot(AuthorityInvalidation::Wake),
            1 => g.set_authority_snapshot(AuthoritySnapshot {
                contact_generation: 2,
                ..snapshot
            }),
            2 => g.set_authority_snapshot(AuthoritySnapshot {
                account_epoch: 2,
                ..snapshot
            }),
            3 => {
                let here = g.machine;
                move_sender(&mut g, here, 2, 201);
                g.notify_observing_ports(times(201));
            }
            _ => {
                drop(g);
                assert!(cancelled.load(Ordering::Acquire));
                continue;
            }
        }
        assert!(cancelled.load(Ordering::Acquire));
        assert!(grant.dispatch(|| writes.push("enqueue")).is_err());
        let pooled = grant.clone();
        assert!(grant.present(|| writes.push("create")).is_none());
        assert!(pooled.present(|| writes.push("next frame")).is_none());
        assert_eq!(writes.len(), before);
        if cut == 0 {
            assert_eq!(tick(&mut g, 201).fenced, [key("paused", 0)]);
            g.set_authority_snapshot(AuthoritySnapshot {
                contact_generation: 2,
                ..snapshot
            });
        }
        assert_eq!(tick(&mut g, 202).look_ups, 1);
        assert_eq!(intent(&g, key("paused", 0)).state, IntentState::Unknown);
        assert_eq!(*result.lock().unwrap(), [ReservationEnd::StartedUnknown]);
    }

    // The issuer succeeds, the request returns 401, and the forced renewal
    // loses authority just before replay. There must be no fourth write.
    struct Issuer(Arc<Script>);
    impl OutsidePort for Issuer {
        fn send(&self, act: Id, bytes: &[u8]) -> SendOutcome {
            let permit = SendPermit::current().unwrap();
            let outcome = permit
                .present(|| self.0.send(act, bytes))
                .unwrap();
            if self.0.sends() == 3 {
                permit.cancellation().stop();
            }
            outcome
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
    }
    let token = SendOutcome::Sent {
        answer: framed(br#"{"access_token":"stand-in-access-0001","expires_in":3600}"#),
    };
    let denied = core_pack_api::FarAnswer {
        status: 401,
        ..Default::default()
    };
    let script = Script::new().on_send(vec![
        token.clone(),
        SendOutcome::Sent {
            answer: denied.encode(),
        },
        token,
    ]);
    let mut g = gate(&script);
    g.ports
        .outside
        .insert(SMTP, Arc::new(Issuer(script.clone())));
    let secret = kept_as(&mut g, broker::test_login::renewing());
    let mut request = request_with_secret(secret, "account");
    request.safe_to_repeat = Some(true);
    queue(&mut g, "renew", request, None, 100);
    let report = tick(&mut g, 200);
    assert_eq!(script.sends(), 3, "{:?}", report.refused);
    assert_eq!(intent(&g, key("renew", 0)).state, IntentState::Unknown);
}

#[test]
fn p04_durable_marker_before_first_byte_and_recovery_lookup() {
    struct StopAtWriter {
        store: Store,
        ends: Arc<Mutex<Vec<ReservationEnd>>>,
    }
    impl OutsidePort for StopAtWriter {
        fn send_beside(&self, _: Id, _: &[u8]) -> Option<SendOutcome> {
            let permit = SendPermit::current().unwrap();
            let row = read_intent(&self.store.snapshot(), &key("pending", 0))
                .unwrap()
                .unwrap();
            assert_eq!(row.tries, 1);
            assert_eq!(permit.binding().attempt, row.tries);
            assert_eq!(permit.binding().request, row.request_digest);
            let ends = self.ends.clone();
            permit.on_result(move |end| ends.lock().unwrap().push(end));
            None
        }
        fn send(&self, act: Id, _: &[u8]) -> SendOutcome {
            let view = self.store.snapshot();
            let permit = SendPermit::current().unwrap();
            let ends = self.ends.clone();
            permit.on_result(move |end| ends.lock().unwrap().push(end));
            let paid = paid_read_of(&view, &CallId(id("purchase"))).unwrap();
            let read = &reads_left_of(&view, &paid.call)[0];
            assert_eq!(act, read.sent_under());
            assert_eq!(paid.request, permit.binding().request);
            assert_eq!(paid.pricing, Some((Name::new("mail.price"), Value::Int(7))));
            assert!(paid.hold.is_some());
            assert!(paid.answer.is_none());
            SendOutcome::Unknown
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            panic!("lookup is due after restart")
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let mut g = open_disk_home(&dir, None, 1);
    let h = header("pending", MAIL_SEND, Origin::Host);
    journal_act(
        &mut g,
        &h,
        &[request(b"message")],
        None,
        &JournalFacts::default(),
        2,
    );
    let row = intent(&g, key("pending", 0));
    assert!(broker::intent_permit(&g, &row, times(3), None, None).is_err());
    drop(g);
    let mut g = open_disk_home(&dir, None, 5);
    let ends = Arc::new(Mutex::new(Vec::new()));
    g.ports.outside.insert(
        SMTP,
        Arc::new(StopAtWriter {
            store: g.store.clone(),
            ends: ends.clone(),
        }),
    );
    let hold = hold_for(&mut g, "purchase");
    let report = tick(&mut g, 20);
    assert_eq!(
        (report.sends, report.look_ups),
        (1, 0),
        "{:?}",
        report.refused
    );
    mail::allow_search(&mut g);
    let buy = header("purchase", MAIL_SEND, Origin::Host);
    let pricing = (Name::new("mail.price"), Value::Int(7));
    let read = |g: &mut Gate, number, at| {
        let act = OfItsAct {
            hold: Some(hold),
            act_request: Some(id("stable")),
            pricing: Some(&pricing),
            ..Default::default()
        };
        mail::read(g, &buy, act, number, &mail::search(b""), at).map(|r| r.answer)
    };
    assert_eq!(
        read(&mut g, 3, 30).unwrap_err().word,
        words::READ_OUTCOME_UNKNOWN
    );
    let slot = reads_left_of(&g.store.snapshot(), &buy.call)[0].sent_under();
    drop(g);
    assert_eq!(*ends.lock().unwrap(), [ReservationEnd::StartedUnknown; 2]);
    let receipt = framed(b"original");
    let found = LookUp::Sent {
        answer: receipt.clone(),
    };
    let script = Script::new().on_look_up(vec![found.clone(), found]);
    let mut g = open_disk_home(&dir, Some(&script), 40);
    mail::allow_search(&mut g);
    assert_eq!(tick(&mut g, 50).look_ups, 1);
    assert_eq!(read(&mut g, 7, 60).unwrap(), receipt);
    let late = Ok(broker::Sent {
        outcome: SendOutcome::Failed {
            why: "late callback".into(),
        },
        used: None,
        withheld: None,
    });
    super::paid::came_back(&mut g, &buy, &late, false, times(70)).unwrap();
    assert_eq!(read(&mut g, 8, 80).unwrap(), receipt);
    assert_eq!(tick(&mut g, 90).look_ups, 0);
    assert_eq!(*script.look_ups.lock().unwrap(), [h.call.0, slot]);
    assert_eq!(script.sends(), 0);
    assert_eq!(hold_state(&g, &hold), HoldState::Held);

    for (outcome, end) in [
        (
            SendOutcome::Failed {
                why: "no socket".into(),
            },
            ReservationEnd::ProvedBeforeSend,
        ),
        (
            SendOutcome::Sent { answer: receipt },
            ReservationEnd::Definitive,
        ),
    ] {
        let permit = g
            .send_permit(slot, 1, id("stable"), 1, times(100), None, None)
            .unwrap();
        let observed = ends.clone();
        permit.on_result(move |end| observed.lock().unwrap().push(end));
        broker::result(
            &permit,
            Ok(&broker::Sent {
                outcome,
                used: None,
                withheld: None,
            }),
        );
        assert_eq!(ends.lock().unwrap().pop(), Some(end));
    }
}

/// Old-fix property GA5: an uncertain send is looked up by the id of its act.
#[test]
fn ga_5_a_look_up_that_finds_it_records_the_outcome_with_no_second_send() {
    let script = Script::new().on_send(vec![SendOutcome::Unknown]).on_look_up(vec![LookUp::Sent { answer: framed(b"found 42") }]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", request(b"hello"), Some(hold), 100);
    tick(&mut g, 1_000);
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Sent { answer: status_only() })); // card T12: no entry hears this outcome, so the answer's body left the intent with the outcome
    assert_eq!(hold_state(&g, &hold), HoldState::Spent);
    tick(&mut g, 2_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 1));
}

/// Old-fix property GA7: the intent is journalled before the dispatch, and a missing outcome is never read as "not executed".
#[test]
fn ga_9_an_intent_found_after_a_crash_is_unknown_and_never_sent_by_itself() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", request(b"hello"), Some(hold), 100);
    crash_after_start(&mut g, key("act", 0), 200);
    tick(&mut g, 1_000);
    assert_eq!((script.sends(), script.look_ups()), (0, 1), "not sent: looked up by its id");
    let view = g.store.snapshot();
    let work = core_run::read_work(&view, key("act", 0).work()).expect("the work");
    assert_eq!(work.latest().expect("the try").state, TryState::Unconfirmed, "RN-9: a started try of an earlier boot is unconfirmed");
    assert_eq!(intent(&g, key("act", 0)).state, IntentState::Unknown);
    assert_eq!(hold_state(&g, &hold), HoldState::Held);
    tick(&mut g, 2_000);
    assert_eq!((script.sends(), script.look_ups(), asks(&g)), (0, 1, 1), "asked once, and still never sent");
}

fn verifiable_request(body: &[u8]) -> OutsideRequest {
    OutsideRequest {
        operation: Some(Name::new("mail.smtp.send")),
        look_up: Some(true),
        safe_to_repeat: Some(false),
        ..request(body)
    }
}

fn verified_miss() -> LookUp {
    LookUp::VerifiedNotThere {
        operation: Name::new("mail.smtp.send"),
        sender_epoch: 1,
        late_arrival_excluded: true,
    }
}

#[test]
fn ga_9_after_a_crash_a_look_up_that_does_not_find_it_lets_the_one_send_go() {
    let script = Script::new().on_look_up(vec![verified_miss()]);
    let mut g = gate(&script);
    queue(&mut g, "act", verifiable_request(b"hello"), None, 100);
    crash_after_start(&mut g, key("act", 0), 200);
    tick(&mut g, 1_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 1), "not there: intent written, and sent");
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Sent { answer: status_only() })); // card T12: no entry hears this outcome, so the answer's body left the intent with the outcome
    let work = core_run::read_work(&g.store.snapshot(), key("act", 0).work()).expect("the work");
    assert_eq!(work.tries(), 2, "the crashed try closed by the check, a next try for the send");
}

/// Old-fix property GA19: a retry carries the binding the send was first made under, the same id and request.
#[test]
fn the_owners_send_again_after_an_unknown_sends_it_once_under_the_same_id() {
    let script = Script::new().on_look_up(vec![LookUp::CannotTell, verified_miss()]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", verifiable_request(b"hello"), Some(hold), 100);
    crash_after_start(&mut g, key("act", 0), 200);
    tick(&mut g, 1_000);
    let asked = intent(&g, key("act", 0)).ask.expect("the owner is asked");
    let early = settle_unknown(
        &mut g, key("act", 0), UnknownSendSettlement::VerifiedRetry, times(1_100),
    ).unwrap_err();
    assert_eq!(early.word, words::ASK_NOT_SETTLED);
    // The owner answers a day later: the executor's lease ran out meanwhile.
    let day = 86_400_000;
    answer_ask(&mut g, asked.ask, Reply::ApproveOnce, day);
    let receipt = route_settled(&mut g, asked.ask, times(day + 100)).expect("the ask is an intent's").expect("settled");
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten);
    let view = g.store.snapshot();
    assert_eq!(core_checkin::read_ask(&view, asked.ask).expect("the ask").0.state, AskState::Spent, "the go is spent once");
    assert!(view.markers(&core_checkin::WORK_SETTLED).is_empty(), "the settled marker is cleared");
    let latest = core_run::read_work(&view, key("act", 0).work()).expect("the work").latest().cloned().expect("a try");
    assert_eq!(latest.state, TryState::WrittenOff, "RN-4: the owner's word writes the unconfirmed try off");
    assert_eq!(script.sends(), 0, "nothing is sent by the answer itself");
    tick(&mut g, day + 1_000);
    assert_eq!(script.sends_under(id("act")), 1, "sent once, under the act's id");
    assert_eq!(intent(&g, key("act", 0)).state, IntentState::Closed);
    assert_eq!(hold_state(&g, &hold), HoldState::Spent);
    let work = core_run::read_work(&g.store.snapshot(), key("act", 0).work()).expect("the work");
    assert_eq!(work.executor().map(|e| e.fence), Some(2), "taken again under the next fence before the send");
}

/// GA29: a send whose outcome is unknown and that the Owner leaves is closed as NOT CONFIRMED, never
/// as not delivered, and its hold stays held.
#[test]
fn leave_it_closes_the_intent_as_not_confirmed_and_the_hold_stays_held() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", request(b"hello"), Some(hold), 100);
    crash_after_start(&mut g, key("act", 0), 200);
    tick(&mut g, 1_000);
    let asked = intent(&g, key("act", 0)).ask.expect("the owner is asked");
    answer_ask(&mut g, asked.ask, Reply::Deny, 1_200);
    assert_eq!(
        settle_unknown(&mut g, key("act", 0), UnknownSendSettlement::VerifiedRetry, times(1_250))
            .unwrap_err().word,
        words::ASK_SETTLED_OTHERWISE,
    );
    let receipt = route_settled(&mut g, asked.ask, times(1_300)).expect("the ask is an intent's").expect("settled");
    assert_eq!((receipt.end, receipt.word.clone()), (ReceiptEnd::OutcomeRecorded, Some(words::SEND_NOT_CONFIRMED)));
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::NotConfirmed));
    assert_eq!(hold_state(&g, &hold), HoldState::Held, "LN-5: not confirmed is never zero and never given back");
    assert!(g.store.snapshot().markers(&crate::kinds::WORK_INTENT_OPEN).is_empty());
    assert!(tick(&mut g, 2_000).receipts.is_empty());
    assert_eq!(script.sends(), 0);
}

/// Need BROWSER-N6: a request of an operation declared never sent again whose end nobody can tell (a crash in the
/// middle of the send, and a look-up that cannot tell) closes NOT CONFIRMED at once: nobody is asked to send it
/// again, its hold stays held (LN-5), nothing is owed, and no later tick sends it.
#[test]
fn a_send_declared_never_sent_again_whose_end_nobody_can_tell_closes_not_confirmed_with_no_ask_and_is_not_sent_again() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    let once = OutsideRequest { never_sent_again: true, ..request(b"hello") };
    queue(&mut g, "act", once, Some(hold), 100);
    crash_after_start(&mut g, key("act", 0), 200);
    tick(&mut g, 1_000);
    assert_eq!((script.look_ups(), asks(&g)), (1, 0), "looked up once, and nobody is asked to send it again");
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::NotConfirmed));
    assert_eq!(hold_state(&g, &hold), HoldState::Held, "LN-5: not confirmed is never zero and never given back");
    assert!(g.store.snapshot().markers(&crate::kinds::WORK_INTENT_OPEN).is_empty(), "nothing is owed");
    tick(&mut g, 2_000);
    assert_eq!(script.sends(), 0, "never sent again");
}

#[test]
fn ga_10_on_a_copy_that_has_not_joined_nothing_is_sent() {
    let script = Script::new();
    let mut g = gate_with(Some(&script), false);
    queue(&mut g, "act", request(b"hello"), None, 100);
    let report = tick(&mut g, 1_000);
    assert_eq!(report.refused[0].word, crate::words::COPY_NOT_JOINED);
    assert!(report.receipts.is_empty(), "no try is made either");
    assert!(core_run::read_work(&g.store.snapshot(), key("act", 0).work()).is_none());
    assert_eq!((script.sends(), script.look_ups()), (0, 0));
}

#[test]
fn a_port_not_filled_here_is_reported_once_and_the_intent_is_left_as_it_is() {
    let mut g = gate_with(None, true);
    queue(&mut g, "act", request(b"hello"), None, 100);
    let first = tick(&mut g, 1_000);
    assert_eq!(first.receipts.len(), 1);
    assert_eq!(first.receipts[0].word, Some(crate::words::NOT_AVAILABLE_HERE));
    let second = tick(&mut g, 2_000);
    assert!(second.receipts.is_empty() && second.not_here == vec![key("act", 0)]);
    assert_eq!(intent(&g, key("act", 0)).state, IntentState::IntentWritten);
}

/// GA28: a send leaves only under what is allowed now for the payload it actually carries and the
/// route it actually takes: a route that may not carry a row the act was served is refused before
/// the port is called.
#[test]
fn a_route_that_may_not_carry_a_row_the_act_was_served_refuses_before_the_send() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    let served = CarriedRow { row: id("a private row"), place: place(), written: Moment(1), level: level::PRIVATE };
    let carried = Carried { route: Route::new(Name::new("route.provider"), Place::whole_world(id("another world")), level::PUBLIC), rows: vec![served] };
    let facts = JournalFacts { carried: Some(carried), ..JournalFacts::default() };
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &facts, 100);
    tick(&mut g, 1_000);
    assert!(matches!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Failed { before_send: true, .. })));
    let row = core_line::read_hold_row(&g.store.snapshot(), &hold).expect("the hold");
    assert_eq!(row.given_back, Some(core_line::NotHappened::RefusedBeforeSent));
    assert_eq!(script.sends(), 0);
}

fn binding(account: &str) -> Binding {
    Binding { account: id(account), destination: Destination { host: "smtp.example".into(), subdomains: false }, purpose: MAIL_SEND }
}

/// A value put into custody, its record written as a row (the core's `secret.put` would).
fn kept_secret(g: &mut Gate) -> core_secret::SecretId {
    kept_as(g, Placement::BearerHeader)
}

fn kept_as(g: &mut Gate, placement: Placement) -> core_secret::SecretId {
    let ask = PutAsk { place: place(), bindings: vec![binding("account")], placement, paid: false, by: PutBy::Owner(id("owner")), now: Moment(5) };
    let kept = core_secret::custody::put(&mut g.keystore, SecretValue::from_text(FAKE_KEY), ask).expect("the value is kept");
    let k = RowKey::by_id(TABLE_CUSTODY, kept.record.id.0);
    let batch = Batch::new().expect(k.clone(), Expected::Absent).put(Draft::of(k, KIND_CUSTODY_RECORD, place(), &kept.record));
    commit_rows(g, batch, 6);
    kept.record.id
}

fn request_with_secret(secret: core_secret::SecretId, account: &str) -> OutsideRequest {
    let bound = binding(account);
    let frame = RequestFrame {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/send".into(),
        body: b"hello".to_vec(),
        login: Some(LoginUse { login: secret.0, account: bound.account, destination: bound.destination }),
        ..RequestFrame::default()
    };
    OutsideRequest::new(SMTP, frame.encode())
}

#[test]
fn a_secret_is_placed_only_at_the_send_and_stripped_from_the_answer_before_it_is_written() {
    let script = Script::echoing();
    let mut g = gate(&script);
    let secret = kept_secret(&mut g);
    queue(&mut g, "act", request_with_secret(secret, "account"), None, 100);
    let stored = g.store.snapshot().get(&key("act", 0).row_key()).expect("the intent");
    assert!(!contains(&stored.body, FAKE_KEY.as_bytes()), "the intent holds the handle, never the value");
    tick(&mut g, 1_000);
    let wire = script.last_wire();
    let (name, value) = wire.header.expect("the broker placed the value");
    assert_eq!(name, "authorization");
    assert!(value == [b"Bearer ".as_slice(), FAKE_KEY.as_bytes()].concat(), "the port got the value in the header");
    let row = intent(&g, key("act", 0));
    let Some(IntentOutcome::Sent { answer }) = &row.outcome else { panic!("sent") };
    assert!(!contains(answer, FAKE_KEY.as_bytes()), "the answer is stripped of the value");
    assert!(matches!(row.used, Some(core_secret::custody::CustodyReceipt::Used { .. })), "the use has its receipt");
    let view = g.store.snapshot();
    for (k, r) in view.raw_rows() {
        assert!(!contains(&r.body, FAKE_KEY.as_bytes()), "no row holds the value: {}", k.table);
    }
    assert_eq!(script.sends(), 1);
}

/// GA28, for a secret: the value is placed only under a binding that is the value's own; any other
/// binding is refused before the send.
#[test]
fn a_secret_named_under_a_binding_that_is_not_the_values_is_refused_before_the_send() {
    let script = Script::new();
    let mut g = gate(&script);
    let secret = kept_secret(&mut g);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", request_with_secret(secret, "another account"), Some(hold), 100);
    let report = tick(&mut g, 1_000);
    assert_eq!(report.refused[0].word, core_secret::words::BINDING_NOT_ON_RECORD);
    assert!(matches!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Failed { before_send: true, .. })));
    assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
    assert!(core_run::read_work(&g.store.snapshot(), key("act", 0).work()).is_none(), "no try was made for it");
    assert_eq!(script.sends(), 0);
}

/// Old-fix property GA9: an answer is bound and spent only for its original act.
#[test]
fn ga_9_the_answer_of_a_held_act_is_bound_before_the_effect_and_spent_after_it() {
    let script = Script::new();
    let mut g = gate(&script);
    let held = crate::types::HeldId(id("held act"));
    let act = core_checkin::Act {
        held_act: held.0,
        effect: id("the exact effect"),
        class: classes::OUTBOUND_SEND,
        reaches: Default::default(),
        undo: core_checkin::Undo::OneWayOnceSent,
        reach: core_grant::Reach::At(place()),
        place: place(),
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let plan = core_checkin::AskPlan {
        to: core_checkin::AskTo::Ladder,
        proof: core_checkin::ProofWanted { answer: Some([ProofKind::ConfirmByHand].into_iter().collect()), quorum: None, window_ms: None },
        silence: core_checkin::Silence::Hold,
        mode: core_checkin::Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let asker = core_checkin::Asker {
        person: PersonId(id("ada")),
        kind: core_people::PersonKind::Agent,
        lineage: Default::default(),
        run: None,
        fork: None,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let ladder = core_checkin::Ladder { rungs: vec![core_checkin::Rung { kind: core_checkin::RungKind::Owners, people: vec![owner()], waits_ms: None }], skipped: Vec::new() };
    let here = core_checkin::Here { machine: g.machine, copy: g.copy.storage, now: Moment(50) };
    let (ask, batch) = core_checkin::open(&g.store.snapshot(), &plan, &act, &asker, ladder, &here).expect("the ask opens");
    commit_rows(&mut g, batch, 50);
    answer_ask(&mut g, ask.id, Reply::ApproveOnce, 60);

    let journalled = journal_act(&mut g, &header("act", MAIL_SEND, Origin::HeldResume(held)), &[request(b"hello")], None, &JournalFacts::default(), 100);
    let view = g.store.snapshot();
    let (bound, stored) = core_checkin::read_ask(&view, ask.id).expect("the ask");
    assert_eq!((bound.state, bound.bound_to), (AskState::Bound, Some(held.0)), "bound to this one act BEFORE the effect");
    assert_eq!(stored.stamp.basis, journalled.id.0, "in the act's own commit, with its intent");
    assert_eq!(intent(&g, key("act", 0)).answer_bound.map(|a| a.ask), Some(ask.id));
    let report = tick(&mut g, 1_000);
    let outcome = outcome_receipts(&report)[0];
    let view = g.store.snapshot();
    let (spent, stored) = core_checkin::read_ask(&view, ask.id).expect("the ask");
    assert_eq!(spent.state, AskState::Spent, "spent AFTER the effect");
    assert_eq!(stored.stamp.basis, outcome.id.0, "in the commit of the outcome");
    assert_eq!(script.sends(), 1);
}

#[test]
fn two_requests_of_one_act_carry_one_hold_settled_once_and_go_under_two_ids() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"one"), request(b"two")], Some(hold), &JournalFacts::default(), 100);
    let report = tick(&mut g, 1_000);
    assert_eq!(script.sends_under(id("act")), 1, "the first request goes under the act's id");
    assert_eq!(script.sends_under(key("act", 1).sent_under()), 1, "the second under an id made from it");
    let outcomes = outcome_receipts(&report);
    assert_eq!(outcomes.len(), 2);
    let hold_row = g.store.snapshot().get(&core_line::hold_key(&hold)).expect("the hold");
    assert_eq!(hold_row.stamp.basis, outcomes[1].id.0, "the one hold is settled with the act's last outcome");
    assert_eq!(hold_state(&g, &hold), HoldState::Spent);
    // The issuer's move when the act arrives again settled: a replay writes nothing (LN-3).
    let again = hold_move_for_act(&g, &g.store.snapshot(), &CallId(id("act"))).expect("the hold's move").expect("every intent has an outcome");
    assert!(again.is_empty());
    assert_eq!(script.sends(), 2);
}

/// One act with one request, sent and recorded, whose intent names the pack and the entry that
/// hear its outcome. The table of verbs of these tests is empty, so the test writes the two names
/// the first move of `work` would freeze from a verb's `on_outcome`.
fn sent_and_owed(g: &mut Gate, call: &str, at: u64) -> Vec<u8> {
    queue(g, call, request(b"hello"), None, at);
    let mut row = intent(g, key(call, 0));
    row.told = Some(super::rows::ToldTo { pack: Name::new("mail"), entry: Name::new("mail.on_outcome") });
    let row_key = key(call, 0).row_key();
    let version = g.store.snapshot().get(&row_key).expect("the intent").version();
    let frozen = Batch::new().expect(row_key, core_rows::store::Expected::Version(version)).put(super::rows::intent_draft(&row));
    commit_rows(g, frozen, at + 1);
    tick(g, at + 10);
    key(call, 0).bytes()
}

/// Card T12: the commit that records an outcome owes it to the sending pack as work in Run
/// (`run.outcome_owed`), by the pack and the entry the intent froze. With no delivery the mark has
/// two more ends, each with a receipt that says which: the pack was removed (the tick finds it),
/// and a holder let it go. After either nothing is owed and no try follows.
#[test]
fn t12_a_recorded_outcome_is_owed_as_work_in_run_and_ends_when_its_pack_is_removed_or_a_holder_lets_it_go() {
    let script = Script::new();
    let mut g = gate(&script);
    let removed = sent_and_owed(&mut g, "act", 100);
    let view = g.store.snapshot();
    assert_eq!(core_run::outcomes_owed(&view), vec![(removed.clone(), core_run::owed_work(&removed))]);
    let owed_in = view.get(&RowKey::new(core_run::TABLE_OUTCOME_OWED, removed.clone())).expect("the mark").stamp.basis;
    assert_eq!(owed_in, view.get(&key("act", 0).row_key()).expect("the intent").stamp.basis, "the mark is owed by the commit that records the outcome");
    assert!(view.markers(&crate::kinds::WORK_OUTCOME_OWED).is_empty(), "the Gate keeps no mark of its own beside Run's");
    drop(view);
    // No catalogue holds the pack: it was removed. The tick ends the mark and tells nobody.
    let report = g.tick(times(2_000), crate::tick::TickBudget::default());
    assert!(report.receipts.iter().any(|r| r.verb == crate::tick::OUTCOME_PACK_REMOVED), "{:?}", report.receipts.iter().map(|r| r.verb.clone()).collect::<Vec<_>>());
    let cancelled = |g: &Gate, request: &[u8]| core_run::read_work(&g.store.snapshot(), core_run::owed_work(request)).and_then(|w| w.outcome().cloned());
    assert!(core_run::outcomes_owed(&g.store.snapshot()).is_empty());
    assert_eq!(cancelled(&g, &removed), Some(core_run::WorkOutcome::Cancelled));

    let let_go = sent_and_owed(&mut g, "another act", 3_000);
    assert_eq!(core_run::outcomes_owed(&g.store.snapshot()).len(), 1);
    let done = crate::tick::end_owed_outcome(&mut g, &let_go, crate::tick::OUTCOME_LET_GO, times(4_000)).expect("the holder's word lands");
    assert_eq!(done.receipt.verb, crate::tick::OUTCOME_LET_GO);
    assert!(core_run::outcomes_owed(&g.store.snapshot()).is_empty());
    assert_eq!(cancelled(&g, &let_go), Some(core_run::WorkOutcome::Cancelled));
}

/// A clock that steps on by far more than a try's lease at every reading, so the moment the
/// started try is checked before the send is already past its lease.
struct AdvancingClock(Mutex<u64>);

impl crate::host::Clock for AdvancingClock {
    fn now(&self) -> Times {
        let mut at = self.0.lock().expect("the clock's lock");
        let now = times(*at);
        *at += 2_000_000;
        now
    }
}

// Guards against a stalled boot sending again once its fence no longer stands.
#[test]
fn a_started_try_past_its_lease_is_not_sent() {
    let script = Script::new();
    let mut g = gate(&script);
    queue(&mut g, "act", request(b"hello"), None, 100);
    g.ports.clock = Some(Arc::new(AdvancingClock(Mutex::new(1_000))));
    let report = tick(&mut g, 1_000);
    assert_eq!(script.sends(), 0, "nothing is sent under a fence that no longer stands");
    assert_eq!(report.fenced, vec![key("act", 0)]);
    assert!(report.refused.iter().any(|r| r.word == core_run::words::LEASE_OVER), "{:?}", report.refused);
}

fn open_disk_home(dir: &tempfile::TempDir, script: Option<&Arc<Script>>, at: u64) -> Gate {
    let mut ports = Ports::default();
    if let Some(s) = script {
        ports.outside.insert(SMTP, s.clone());
    }
    crate::open::OpenArgs::new(
        crate::open::StoreAt::Folder(dir.path().join("data")),
        Keystore::open(&dir.path().join("keys")).expect("keystore opens"),
        times(at),
    )
    .compiled(vec![mail_decl(true)])
    .ports(ports)
    .start(crate::open::Start::OwnersKey)
    .first_person("Owner")
    .open()
    .expect("sole home opens")
}

fn pair_mail_home(home: &mut Gate) -> MachineId {
    use crate::call::tests::{
        done,
        rooted::{Caller, open_args},
    };
    use crate::core_body::part_b::machine;
    use crate::open::Start;
    let mut args = open_args(vec![], vec![]);
    args.times = times(2);
    let mut peer = args.start(Start::Joining).open().unwrap();
    let link = machine::ShowLinkArgs {
        reach: core_grant::Reach::Vault,
        answer: None,
        temporary: None,
    };
    let offer = done(Caller::Owner.call(
        home,
        "mail-link",
        machine::SHOW_LINK,
        input_of(&link),
        times(3),
    ))
    .0;
    let answer = peer
        .answer_pairing(&postcard::from_bytes(&offer).unwrap(), times(4))
        .unwrap();
    done(Caller::Owner.call(
        home,
        "mail-redeem",
        machine::REDEEM,
        input_of(&answer),
        times(5),
    ));
    crate::receive::exchange(home, &mut peer, times(6));
    MachineId(peer.machine)
}

fn reconnect_mail_home(g: &mut Gate, peer: MachineId) {
    use core_replica::{BehindMove, BehindState};

    assert_eq!(g.reconnect_state().phase, crate::ReconnectPhase::Fenced);
    let exchange = crate::ReconnectExchange {
        peer,
        home_term: 1,
        cut: id("mail cut"),
        exchange_id: id("mail exchange"),
        authenticated_at: Moment(31),
        expires_at: Some(Moment(131)),
    };
    let fill = core_replica::behind::move_copy(
        &g.store.snapshot(),
        peer,
        BehindMove::Fill,
        BehindState::Behind,
        None,
    )
    .unwrap();
    commit_rows(g, fill, 31);
    let compared = core_replica::exchanged(
        &g.store.snapshot(),
        peer,
        exchange.cut,
        exchange.cut,
        exchange.authenticated_at,
    )
    .unwrap();
    commit_rows(g, compared, 31);
    let report = g
        .reconnect_and_replay(exchange, vec![], times(31), None, false)
        .unwrap();
    assert_eq!(report.phase, crate::ReconnectPhase::Ready, "{report:?}");
}

fn sent_on_retry(g: &Gate, k: IntentKey) {
    let row = intent(g, k);
    assert_eq!((row.state, row.tries), (IntentState::Closed, 2));
    assert!(row.ask.is_none() && row.again_by.is_none());
    assert!(matches!(row.outcome, Some(IntentOutcome::Sent { .. })));
}

fn reopen_started_mail(
    dir: &tempfile::TempDir,
    verb: Name,
    paired: bool,
    script: &Arc<Script>,
) -> (Gate, core_run::TryId) {
    let before = Script::new();
    before.hold_beside(id("mail"));
    let mut g = open_disk_home(dir, Some(&before), 1);
    let peer = paired.then(|| pair_mail_home(&mut g));
    journal_act(
        &mut g,
        &header("mail", verb, Origin::Host),
        &[request(b"in flight")],
        None,
        &JournalFacts::default(),
        10,
    );
    let k = key("mail", 0);
    let started = tick(&mut g, 20);
    assert_eq!(before.sends_under(k.call.0), 1, "{:?}", started.refused);
    let first = core_run::open_try_of(&g.store.snapshot(), k.work()).unwrap();
    assert_eq!(first.state(), TryState::Running);
    drop(g);

    let mut g = open_disk_home(dir, Some(script), 30);
    if let Some(peer) = peer {
        reconnect_mail_home(&mut g, peer);
    }
    assert_eq!(g.reconnect_state().phase, crate::ReconnectPhase::Ready);
    let tr = core_run::read_try(&g.store.snapshot(), first.id()).unwrap();
    assert_eq!(tr.state(), TryState::Unconfirmed);
    (g, first.id())
}

#[test]
fn p02_sole_home_idempotent_unconfirmed_try_resends_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let script = Script::new().on_look_up(vec![LookUp::CannotTell]);
    let (mut g, first) = reopen_started_mail(&dir, MAIL_SEND_IDEMPOTENT, false, &script);
    let k = key("mail", 0);
    assert!(crate::open::sole_local_copy(&g));
    assert_eq!(intent(&g, k).idempotent_outside, Some(true));

    let report = tick(&mut g, 40);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(report.waiting.is_empty());
    assert_eq!(script.look_ups(), 1);
    let view = g.store.snapshot();
    let old = core_run::read_try(&view, first).unwrap();
    assert_eq!(old.state(), TryState::Closed);
    assert_eq!(
        old.closed_as(),
        Some(&core_run::ClosedAs::Ended(core_run::EndHow::Failed {
            cause: words::SEND_OUTCOME_UNKNOWN,
        }))
    );
    let retry = report.receipts.first().unwrap();
    assert_eq!(retry.end, ReceiptEnd::IntentWritten);
    assert_eq!(retry.word, Some(words::SEND_OUTCOME_UNKNOWN));
    let work = core_run::read_work(&view, k.work()).unwrap();
    let next = core_run::read_try(&view, work.latest().unwrap().id).unwrap();
    assert_eq!(next.goes_on_from(), Some(first));
    assert_eq!(script.sends_under(k.call.0), 1);
    sent_on_retry(&g, k);
    assert!(tick(&mut g, 50).receipts.is_empty());
    assert_eq!((script.sends(), script.look_ups(), asks(&g)), (1, 1, 0));
}

#[test]
fn p02_paired_home_and_non_idempotent_unconfirmed_tries_still_wait_for_proof() {
    for (paired, verb, idempotent) in [
        (false, MAIL_SEND, false),
        (true, MAIL_SEND_IDEMPOTENT, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let script = Script::new().on_look_up(vec![LookUp::CannotTell]);
        let (mut g, first) = reopen_started_mail(&dir, verb, paired, &script);
        let k = key("mail", 0);
        assert_eq!(crate::open::sole_local_copy(&g), !paired);
        assert_eq!(intent(&g, k).idempotent_outside, Some(idempotent));

        let report = tick(&mut g, 40);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert_eq!(report.receipts.len(), 1);
        assert_eq!(report.receipts[0].end, ReceiptEnd::Held);
        let row = intent(&g, k);
        assert_eq!(row.state, IntentState::Unknown);
        assert_eq!(row.tries, 1);
        assert!(row.again_by.is_none());
        let asked = row.ask.expect("one Owner ask");
        let (ask, _) = core_checkin::read_ask(&g.store.snapshot(), asked.ask).unwrap();
        assert!(ask.state.is_waiting());
        assert_eq!(ask.rungs[0].people, g.folded.owners());

        let seq = g.seq();
        for at in [50, 60, 70] {
            let later = tick(&mut g, at);
            assert_eq!(later.waiting, vec![k]);
            assert!(later.receipts.is_empty());
            assert_eq!(g.seq(), seq);
        }
        let tr = core_run::read_try(&g.store.snapshot(), first).unwrap();
        assert_eq!(tr.state(), TryState::Unconfirmed);
        assert_eq!((script.sends(), script.look_ups(), asks(&g)), (0, 1, 1));
    }
}

#[test]
fn p02_fix_reopened_sole_home_idempotent_unknown_retries_without_loop() {
    let dir = tempfile::tempdir().unwrap();
    drop(open_disk_home(&dir, None, 1));
    let script = Script::new()
        .on_send(vec![
            SendOutcome::Unknown,
            SendOutcome::Sent {
                answer: framed(b"queued"),
            },
        ])
        .on_look_up(vec![LookUp::CannotTell]);
    let mut g = open_disk_home(&dir, Some(&script), 100);
    assert!(g.reconnected());
    assert_eq!(g.reconnect_state().phase, crate::ReconnectPhase::Ready);
    let enqueue = |g: &mut Gate, tag: &str, at| {
        let h = header(tag, MAIL_SEND_IDEMPOTENT, Origin::Host);
        journal_act(
            g,
            &h,
            &[request(tag.as_bytes())],
            None,
            &JournalFacts::default(),
            at,
        );
        key(tag, 0)
    };

    let live = enqueue(&mut g, "live", 150);
    assert!(tick(&mut g, 1_000).waiting.is_empty());
    assert_eq!((script.sends(), script.look_ups(), asks(&g)), (1, 1, 0));
    assert_eq!(intent(&g, live).state, IntentState::IntentWritten);
    assert!(tick(&mut g, 2_000).waiting.is_empty());
    assert_eq!(script.sends_under(live.sent_under()), 2);
    sent_on_retry(&g, live);
    assert_eq!(asks(&g), 0);

    // Restart with one interrupted send and another already looked up.
    let interrupted = enqueue(&mut g, "interrupted", 2_100);
    script.hold_beside(interrupted.sent_under());
    assert!(tick(&mut g, 2_200).waiting.contains(&interrupted));
    let closed = enqueue(&mut g, "closed", 2_300);
    script
        .on_send(vec![SendOutcome::Unknown])
        .on_look_up(vec![LookUp::CannotTell]);
    tick(&mut g, 2_400);
    assert_eq!(script.sends_under(interrupted.sent_under()), 1);
    assert_eq!(script.sends_under(closed.sent_under()), 1);
    assert_eq!(
        *script.look_ups.lock().unwrap(),
        [live.sent_under(), closed.sent_under()]
    );
    assert_eq!(intent(&g, closed).state, IntentState::IntentWritten);
    let open = core_run::open_try_of(&g.store.snapshot(), interrupted.work()).unwrap();
    assert_eq!(open.state(), TryState::Running);
    drop(g);

    let after = Script::new().on_look_up(vec![LookUp::CannotTell]);
    let mut g = open_disk_home(&dir, Some(&after), 3_000);
    assert!(g.reconnected() && crate::open::sole_local_copy(&g));
    let before = g.seq();
    let report = tick(&mut g, 3_100);
    assert!(g.seq() > before);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(report.waiting.is_empty());
    assert_eq!(outcome_receipts(&report).len(), 2);
    assert_eq!(*after.look_ups.lock().unwrap(), [interrupted.sent_under()]);
    assert_eq!((after.sends(), asks(&g)), (2, 0));
    for k in [interrupted, closed] {
        assert_eq!(after.sends_under(k.sent_under()), 1);
        sent_on_retry(&g, k);
    }
    let stable = g.seq();
    for at in [3_200, 3_300, 3_400] {
        assert!(tick(&mut g, at).receipts.is_empty());
        assert_eq!(g.seq(), stable);
    }
    assert_eq!((after.sends(), after.look_ups(), asks(&g)), (2, 1, 0));
}

#[test]
fn p02_fix_lookup_not_there_after_unknown_without_open_try_sends_again() {
    for (label, reopen_at) in [
        ("live_lease", 1_000u64),
        ("expired_lease", 1_000 + SEND_LEASE_MS + 10_000),
    ] {
        let dir = tempfile::tempdir().expect("tempdir");
        let first_script = Script::new()
            .on_send(vec![SendOutcome::Unknown])
            .on_look_up(vec![LookUp::CannotTell]);
        let mut g = open_disk_home(&dir, Some(&first_script), 1);
        queue(&mut g, label, verifiable_request(b"not there body"), None, 100);
        tick(&mut g, 500);
        // Simulate an intent waiting in Unknown with no open try (TryAt::None) and no ask.
        let mut row = intent(&g, key(label, 0));
        row.state = IntentState::Unknown;
        row.ask = None;
        row.again_by = None;
        let put = super::step::put_intent(&g, &row).expect("put unknown intent");
        commit_rows(&mut g, put, 600);
        drop(g);

        let second_script = Script::new()
            .on_look_up(vec![verified_miss()])
            .on_send(vec![SendOutcome::Sent {
                answer: framed(b"sent after not there"),
            }]);
        let mut g = open_disk_home(&dir, Some(&second_script), reopen_at);
        assert!(g.reconnected(), "{label}: reopened sole home is Ready");
        let work = core_run::read_work(&g.store.snapshot(), key(label, 0).work())
            .expect("work exists");
        assert!(work.open_try().is_none(), "{label}: no open try (TryAt::None)");
        assert_eq!(
            work.latest().and_then(|t| t.closed_as.as_ref()),
            Some(&core_run::ClosedAs::Ended(core_run::EndHow::Failed {
                cause: words::SEND_OUTCOME_UNKNOWN,
            }))
        );
        let before = intent(&g, key(label, 0));
        assert_eq!(before.state, IntentState::Unknown);
        assert!(before.ask.is_none() && before.again_by.is_none());

        let report = tick(&mut g, reopen_at + 100);
        assert_eq!(second_script.look_ups(), 1, "{label}: one lookup");
        assert_eq!(second_script.sends(), 1, "{label}: next send leaves");
        assert!(
            report.waiting.is_empty(),
            "{label}: must not bounce back to wait_for_proof"
        );
        sent_on_retry(&g, key(label, 0));
    }
}

// The effect laboratory with the Gate's actual risky keys and Line cap.
fn policy_gate(script: &Arc<Script>) -> Gate {
    let mut g = gate(script);
    let declarations = [
        crate::tables::account_senders_key(),
        crate::tables::not_here_age_key(),
        core_line::cap_key(),
        crate::tables::keep_what_was_sent_key(),
    ];
    let keys = core_setting::KeyTable::build_with(
        declarations.map(|decl| (core_pack::CORE, decl)),
        [(core_pack::CORE, ACCOUNT_SENDERS, sender_rule())],
    )
    .unwrap();
    let defaults = core_setting::first_commit(&keys);
    Arc::make_mut(&mut g.tables).keys = keys;
    commit_rows(&mut g, defaults, 1);
    g
}

fn profile(g: &mut Gate, made_with: crate::open::MadeWith) {
    let local = crate::open::LocalRow {
        storage: g.copy.storage,
        made_with,
        account: None,
        machine: Some(g.machine),
        pairing: None,
    };
    let local = Draft::of(
        RowKey::new(crate::kinds::TABLE_LOCAL, b"this_copy"),
        crate::kinds::KIND_LOCAL,
        place(),
        &local,
    );
    commit_rows(g, Batch::new().put(local), 10);
}

fn balances(g: &Gate, hold: HoldId, script: &Script, expected: (u64, u64, usize)) {
    let view = g.store.snapshot();
    let line = core_line::read_hold(&view, &hold).unwrap().line;
    let count = core_line::read_line_count(&view, &line).unwrap();
    assert_eq!((count.held, count.spent, script.sends()), expected);
}

fn input_of(args: &impl serde::Serialize) -> Vec<u8> {
    proofs_host::openings::plain(args).encode()
}

// Exercise the registered Setting and Check-in bodies with the lab's Grant fold.
fn run_body(g: &Gate, who: Holder, verb: Name, input: &[u8], at: u64) -> Result<Batch, Refusal> {
    let run = crate::core_body::all()
        .into_iter()
        .find(|v| v.decl.name == verb)
        .unwrap()
        .run;
    let read = g.read_state(times(at));
    let view = &read.snapshot;
    let cx = core_pack_api::ActContext {
        actor: who,
        for_whom: who,
        place: place(),
        settings: Default::default(),
        at: Moment(at),
        act: id("decision"),
        scope: core_rows::scope::ScopeValue::nothing(who.id, Moment(at)),
    };
    let facts = crate::types::CoreFacts {
        large_bytes_of: &|key| view.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(view, key, field),
        live_held_of: &|row| core_pack::catalogue::live_held(view, row),
        person_labels_of: &|person| crate::types::person_labels_of(view, person),
        ..crate::call::nested::tests::core_facts(&read)
    };
    run(&cx, view, input, &facts).map(|answer| answer.batch)
}

#[test]
fn p03_one_intention_dedup_distinct_repeat_and_conflict_reconciliation() {
    let script = Script::new();
    let mut g = policy_gate(&script);
    let hold = hold_for(&mut g, "laptop");
    let outgoing = core_setting::default_row_key(&ACCOUNT_SENDERS);
    let revision = g.store.snapshot().get(&outgoing).unwrap().version();
    let mut send = request(b"approved");
    send.bound = Some(core_pack_api::BoundEnvelope {
        row: outgoing,
        revision,
        recipients: Vec::new(),
        account: id("mailbox"),
        attachments: Vec::new(),
    });
    let laptop = header("laptop", MAIL_SEND, Origin::Host);
    let phone = header("phone", MAIL_SEND, Origin::Host);
    let reqs = std::slice::from_ref(&send);
    // A second copy submits the approval but cannot send. Its call and the
    // laptop's call then race for this approval at the account sender.
    let mut second = policy_gate(&script);
    let device = id("phone machine");
    second.machine = device;
    second.copy.storage = id("phone storage");
    profile(&mut second, crate::open::MadeWith::Joining);
    journal_act(
        &mut second,
        &phone,
        reqs,
        None,
        &JournalFacts::default(),
        90,
    );
    tick(&mut second, 91);
    let proposals = second.store.snapshot();
    assert_eq!(proposals.scan(&crate::kinds::PROPOSAL, &[]).len(), 1);
    assert!(proposals.scan(&crate::kinds::TABLE_INTENT, &[]).is_empty());
    assert!(proposals.scan(&core_line::TABLE_HOLD, &[]).is_empty());
    assert_eq!(script.sends(), 0);
    let competing = journal(&g.store.snapshot(), &phone, reqs, None, times(99)).unwrap();
    journal_act(
        &mut g,
        &laptop,
        reqs,
        Some(hold),
        &JournalFacts::default(),
        100,
    );
    let race = intent_plan(phone.clone(), competing);
    assert_eq!(
        commit::commit_at(&mut g, race, times(101))
            .unwrap_err()
            .word,
        crate::words::STALE
    );
    balances(&g, hold, &script, (500, 0, 0));
    let view = g.store.snapshot();
    let mut changed = send.clone();
    changed.request = frame(b"changed");
    let conflict = journal(&view, &phone, &[changed], None, times(102)).unwrap_err();
    assert_eq!(conflict.word, words::OBLIGATION_CONFLICT);
    assert_eq!(view.scan(&crate::kinds::OBLIGATION, &[]).len(), 1);
    assert_eq!(view.scan(&crate::kinds::TABLE_INTENT, &[]).len(), 1);
    assert_eq!(view.scan(&core_line::TABLE_HOLD, &[]).len(), 1);
    tick(&mut g, 200);
    balances(&g, hold, &script, (0, 500, 1));
    let replay = hold_move_for_act(&g, &g.store.snapshot(), &laptop.call)
        .unwrap()
        .unwrap();
    assert!(replay.is_empty());
    tick(&mut g, 201);
    balances(&g, hold, &script, (0, 500, 1));

    let run = |name| Origin::Work {
        pack: MAIL,
        work: id(name),
    };
    let tool = header("tool", MAIL_SEND, run("first"));
    journal_act(
        &mut g,
        &tool,
        &[request(b"A")],
        None,
        &JournalFacts::default(),
        300,
    );
    let other = header("tool on phone", MAIL_SEND, run("first"));
    let conflict = journal(
        &g.store.snapshot(),
        &other,
        &[request(b"B")],
        None,
        times(301),
    );
    assert_eq!(conflict.unwrap_err().word, words::OBLIGATION_CONFLICT);
    let repeat = header("repeat", MAIL_SEND, run("second"));
    journal_act(
        &mut g,
        &repeat,
        &[request(b"A")],
        None,
        &JournalFacts::default(),
        302,
    );
    assert_eq!(
        g.store
            .snapshot()
            .scan(&crate::kinds::OBLIGATION, &[])
            .len(),
        3
    );
    tick(&mut g, 400);
    balances(&g, hold, &script, (0, 500, 3));
}

fn partial_manifest(fault: &str) {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "pair");
    let act = header("pair", MAIL_SEND, Origin::Host);
    journal_act(
        &mut g,
        &act,
        &[request(b"one"), request(b"two")],
        Some(hold),
        &JournalFacts::default(),
        100,
    );
    let first = intent(&g, key("pair", 0));
    let mut last = intent(&g, key("pair", 1));
    let failed = IntentOutcome::Failed {
        word: words::SEND_FAILED,
        why: "not sent".into(),
        before_send: true,
    };
    last.state = IntentState::Closed;
    last.outcome = Some(failed.clone());
    let mut draft = intent_draft(&last);
    let overwrite = |row: &IntentRow| core_rows::form::encode(row).unwrap();
    let batch = match fault {
        "missing last" => Batch::new().delete(last.key.row_key()),
        "legacy" => Batch::new()
            .put(draft)
            .delete(RowKey::by_id(crate::kinds::MANIFEST, act.call.0)),
        "duplicate" => {
            draft.key = key("pair", 2).row_key();
            Batch::new().put(intent_draft(&last)).put(draft)
        }
        "reordered" => {
            let mut left = intent_draft(&first);
            std::mem::swap(&mut left.body, &mut draft.body);
            Batch::new().put(left).put(draft)
        }
        "wrong digest" => {
            last.request_digest = id("another");
            draft.body = overwrite(&last);
            Batch::new().put(draft)
        }
        _ => unreachable!(),
    };
    commit_rows(&mut g, batch, 101);
    balances(&g, hold, &script, (500, 0, 0));
    let mut report = EffectReport::default();
    step::record(
        &mut g,
        first,
        step::TryAt::None,
        failed,
        Batch::new(),
        Vec::new(),
        times(102),
        &mut report,
    )
    .unwrap();
    assert!(
        report
            .refused
            .iter()
            .any(|r| r.word == words::MANIFEST_INCOMPLETE || r.word == words::MANIFEST_MISMATCH),
        "{fault}"
    );
    balances(&g, hold, &script, (500, 0, 0));
    let arrived = hold_move_for_act(&g, &g.store.snapshot(), &act.call);
    assert!(matches!(arrived, Ok(None)) || arrived.unwrap_err().word == words::MANIFEST_MISMATCH);
    balances(&g, hold, &script, (500, 0, 0));
}

fn unknown_send(script: &Arc<Script>, crash: bool) -> (Gate, HoldId, AskRef) {
    let mut g = policy_gate(script);
    let hold = hold_for(&mut g, "act");
    queue(&mut g, "act", verifiable_request(b"send"), Some(hold), 100);
    balances(&g, hold, script, (500, 0, 0));
    if crash {
        crash_after_start(&mut g, key("act", 0), 150);
    }
    tick(&mut g, 200);
    balances(&g, hold, script, (500, 0, if crash { 0 } else { 1 }));
    let row = intent(&g, key("act", 0));
    assert_eq!(row.state, IntentState::Unknown);
    (g, hold, row.ask.expect("ask once"))
}

fn answer_send(g: &Gate, asked: AskRef, decision: UnknownSendSettlement, ms: u64) -> Result<Batch, Refusal> {
    use crate::core_body::part_b::checkin::*;
    let answer = AnswerArgs {
        ask: asked.ask,
        reply: match decision {
            UnknownSendSettlement::LeaveUnresolved => Reply::Deny,
            _ => Reply::ApproveOnce,
        },
        proof: ProofKind::ConfirmByHand,
        effect: asked.effect,
    };
    let input = input_of(&AnswerWithUnknownSendArgs {
        answer,
        grant_target: None,
        decision,
    });
    run_body(g, person("owner"), ANSWER, &input, ms)
}

fn check_attestation() {
    use crate::core_body::part_b::checkin;
    let script = Script::new().on_send(vec![SendOutcome::Unknown]);
    let (mut g, hold, asked) = unknown_send(&script, false);
    let k = key("act", 0);
    let mut old = intent(&g, k);
    old.reservation = None;
    let bytes = core_rows::form::encode(&old).unwrap();
    assert!(!contains(&bytes, b"reservation"));
    assert_eq!(core_rows::form::decode::<IntentRow>(&bytes).unwrap(), old);
    let (ask, _) = core_checkin::read_ask(&g.store.snapshot(), asked.ask).unwrap();
    let mut legacy = postcard::to_allocvec(&ask).unwrap();
    assert_eq!(legacy.pop(), Some(0));
    assert_eq!(
        postcard::from_bytes::<core_checkin::AskRow>(&legacy).unwrap(),
        ask
    );
    for reply in [Reply::ApproveOnce, Reply::Deny] {
        let args = checkin::AnswerArgs {
            ask: asked.ask,
            reply,
            proof: ProofKind::ConfirmByHand,
            effect: asked.effect,
        };
        assert_eq!(
            checkin::decode_answer_args(&input_of(&args)).unwrap(),
            (args, None)
        );
    }
    let attest = |attestation| UnknownSendSettlement::ConfirmedArrived { attestation };
    let bad = answer_send(&g, asked, attest(PersonId(id("stranger"))), 300).unwrap_err();
    assert_eq!(bad.word, words::ARRIVAL_ATTESTATION_UNAUTHORIZED);
    balances(&g, hold, &script, (500, 0, 1));
    let decision = attest(owner());
    let answer = answer_send(&g, asked, decision, 300).unwrap();
    commit_rows(&mut g, answer, 300);
    balances(&g, hold, &script, (500, 0, 1));
    let receipt = route_settled(&mut g, asked.ask, times(301))
        .unwrap()
        .unwrap();
    assert!(matches!(
        intent(&g, k).outcome,
        Some(IntentOutcome::Sent { .. })
    ));
    balances(&g, hold, &script, (0, 500, 1));
    assert!(answer_send(&g, asked, decision, 300).unwrap().is_empty());
    assert_eq!(
        settle_unknown(&mut g, k, decision, times(302)).unwrap().id,
        receipt.id
    );
    tick(&mut g, 400);
    balances(&g, hold, &script, (0, 500, 1));
}

fn check_reissue(acknowledged: bool, fresh: bool) {
    let script = Script::new();
    let (mut g, hold, ask) = unknown_send(&script, true);
    let k = key("act", 0);
    let old = intent(&g, k).reservation.unwrap().obligation.id;
    let new_obligation = if fresh { id("new exposure") } else { old };
    let choice = UnknownSendSettlement::RiskyReissue {
        acknowledged,
        new_obligation,
    };
    if !fresh || !acknowledged {
        let refused = answer_send(&g, ask, choice, 300).unwrap_err();
        assert_eq!(refused.word, words::REISSUE_REQUIRES_NEW_OBLIGATION);
        assert_eq!(
            core_checkin::read_ask(&g.store.snapshot(), ask.ask)
                .unwrap()
                .0
                .state,
            AskState::Open
        );
        balances(&g, hold, &script, (500, 0, 0));
        // Also verify runtime defense-in-depth if answer_unknown_send was called directly:
        let (ask_row, _) = core_checkin::read_ask(&g.store.snapshot(), ask.ask).unwrap();
        let now = core_checkin::AnswererNow {
            may_answer: true,
            live_holders: [owner()].into_iter().collect(),
        };
        let given = core_checkin::AnswerGiven {
            ask: ask.ask,
            by: owner(),
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            strength: core_people::Strength::Key,
            effect: ask.effect,
        };
        let here = core_checkin::Here {
            machine: ask_row.decides_on,
            copy: ask_row.decides_on,
            now: Moment(300),
        };
        let direct = core_checkin::ask::answer_unknown_send(
            &g.store.snapshot(),
            &given,
            &now,
            true,
            choice,
            &here,
        )
        .unwrap();
        commit_rows(&mut g, direct.batch, 300);
        let resolved = route_settled(&mut g, ask.ask, times(301)).unwrap();
        assert_eq!(
            resolved.unwrap_err().word,
            words::REISSUE_REQUIRES_NEW_OBLIGATION
        );
        assert!(intent(&g, k).ask.is_none());
        balances(&g, hold, &script, (500, 0, 0));
        return;
    }
    let answer = answer_send(&g, ask, choice, 300).unwrap();
    commit_rows(&mut g, answer, 300);
    balances(&g, hold, &script, (500, 0, 0));
    let resolved = route_settled(&mut g, ask.ask, times(301)).unwrap();
    resolved.unwrap();
    let view = g.store.snapshot();
    let work = core_run::read_work(&view, k.work()).unwrap();
    assert_eq!(work.latest().unwrap().state, TryState::WrittenOff);
    assert_eq!(view.scan(&core_line::TABLE_HOLD, &[]).len(), 2);
    assert_eq!(view.scan(&crate::kinds::OBLIGATION, &[]).len(), 2);
    balances(&g, hold, &script, (1000, 0, 0));
    assert!(route_settled(&mut g, ask.ask, times(302)).is_none());
    balances(&g, hold, &script, (1000, 0, 0));
    tick(&mut g, 400);
    assert_eq!(script.sends_under(k.sent_under()), 0);
    balances(&g, hold, &script, (500, 500, 1));
    script.on_look_up(vec![LookUp::Sent {
        answer: framed(b"late success"),
    }]);
    tick(&mut g, 500);
    balances(&g, hold, &script, (0, 1000, 1));
    assert!(
        hold_move_for_act(&g, &g.store.snapshot(), &k.call)
            .unwrap()
            .unwrap()
            .is_empty()
    );
    tick(&mut g, 600);
    balances(&g, hold, &script, (0, 1000, 1));
}

#[test]
fn p03_sealed_manifest_late_success_spurious_404_attestation_stale_port_and_reissue() {
    for fault in [
        "missing last",
        "legacy",
        "duplicate",
        "reordered",
        "wrong digest",
    ] {
        partial_manifest(fault);
    }
    check_attestation();
    check_reissue(false, true);
    check_reissue(true, false);
    check_reissue(true, true);

    let generic = core_pack_api::FarAnswer {
        status: 404,
        ..Default::default()
    };
    let miss = |epoch, excluded| LookUp::VerifiedNotThere {
        operation: Name::new("mail.smtp.send"),
        sender_epoch: epoch,
        late_arrival_excluded: excluded,
    };
    let script = Script::new()
        .on_send(vec![SendOutcome::Unknown])
        .on_look_up(vec![
            LookUp::Answered {
                answer: generic.encode(),
            },
            LookUp::NotThere,
            LookUp::CannotTell,
            miss(2, true),
            LookUp::CannotTell,
            miss(1, false),
            LookUp::CannotTell,
            verified_miss(),
        ]);
    let (mut g, hold, mut ask) = unknown_send(&script, false);
    for at in [301, 311, 321] {
        answer_ask(&mut g, ask.ask, Reply::ApproveOnce, at - 1);
        let refused = route_settled(&mut g, ask.ask, times(at))
            .unwrap()
            .unwrap_err();
        assert_eq!(refused.word, words::SEND_OUTCOME_UNKNOWN);
        let row = intent(&g, key("act", 0));
        assert_eq!(row.state, IntentState::Unknown);
        assert!(row.ask.is_none());
        balances(&g, hold, &script, (500, 0, 1));
        tick(&mut g, at + 5);
        ask = intent(&g, key("act", 0)).ask.expect("fresh ask opened");
    }
    answer_ask(&mut g, ask.ask, Reply::ApproveOnce, 330);
    route_settled(&mut g, ask.ask, times(331)).unwrap().unwrap();
    balances(&g, hold, &script, (500, 0, 1));
    tick(&mut g, 500);
    balances(&g, hold, &script, (0, 500, 2));
    assert_eq!(script.sends_under(id("act")), 2);

    let script = Script::new();
    let mut g = policy_gate(&script);
    let port = g.ports.outside.remove(&SMTP).unwrap();
    let hold = hold_for(&mut g, "parked");
    queue(&mut g, "parked", request(b"parked"), Some(hold), 100);
    tick(&mut g, 200);
    balances(&g, hold, &script, (500, 0, 0));
    set_parked_age(&mut g);
    tick(&mut g, 230);
    g.ports.outside.insert(SMTP, port);
    let review = tick(&mut g, 251);
    assert!(
        review
            .refused
            .iter()
            .any(|r| r.word == words::STALE_NOT_HERE_REVIEW && r.why.contains("51 ms"))
    );
    let row = intent(&g, key("parked", 0));
    assert_eq!(row.not_here_since, Some(Moment(200)));
    assert_eq!(row.state, IntentState::Unknown);
    balances(&g, hold, &script, (500, 0, 0));
    tick(&mut g, 300);
    assert_eq!(asks(&g), 1);
    balances(&g, hold, &script, (500, 0, 0));
    let review = row.ask.unwrap();
    let answer = answer_send(&g, review, UnknownSendSettlement::VerifiedRetry, 300).unwrap();
    commit_rows(&mut g, answer, 301);
    route_settled(&mut g, review.ask, times(302))
        .unwrap()
        .unwrap();
    balances(&g, hold, &script, (500, 0, 0));
    tick(&mut g, 303);
    balances(&g, hold, &script, (0, 500, 1));
}

fn setting(g: &Gate, who: Holder, key: Name, value: Value) -> Result<Batch, Refusal> {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    let args = SlotValue {
        key,
        place: core_setting::SettingPlace::Vault,
        value,
    };
    run_body(g, who, SET, &input_of(&args), 100)
}

fn set_parked_age(g: &mut Gate) {
    let change = setting(
        g,
        person("owner"),
        EFFECT_NOT_HERE_MAX_AGE_MS,
        Value::Int(50),
    )
    .unwrap();
    commit_rows(g, change, 220);
}

fn move_sender(g: &mut Gate, machine: Id, epoch: i64, ms: u64) {
    let batch = setting(g, person("owner"), ACCOUNT_SENDERS, sender_map(machine, epoch)).unwrap();
    commit_rows(g, batch, ms);
}

fn sender_map(machine: Id, epoch: i64) -> Value {
    senders(id("ada"), machine, epoch)
}

fn senders(account: Id, machine: Id, epoch: i64) -> Value {
    let descriptor = Value::Map(
        [
            ("machine".into(), Value::Text(machine.to_hex())),
            ("epoch".into(), Value::Int(epoch)),
        ]
        .into(),
    );
    Value::Map([(account.to_hex(), descriptor)].into())
}

#[test]
fn p03_policy_seeds_authorized_overrides_and_unauthorized_attempts() {
    let script = Script::new();
    let mut g = policy_gate(&script);
    let member = person("member");
    std::sync::Arc::make_mut(&mut g.folded)
        .people
        .admit(PersonId(member.id), core_people::PersonKind::Human);
    let me = g.machine;
    let phone = id("phone");
    let view = g.store.snapshot();
    assert_eq!(max_parked_age(&g, &view), 600_000);
    profile(&mut g, crate::open::MadeWith::OwnersKey);
    let journal_one = |g: &mut Gate, call, at| {
        queue(g, call, request(b"hello"), None, at)
    };
    journal_one(&mut g, "home", 11);
    let home = intent(&g, key("home", 0));
    let view = g.store.snapshot();
    assert_eq!(check_sender(&g, &view, &home), Ok(1));
    assert_eq!(view.scan(&crate::kinds::ACCOUNT_SENDER, &[]).len(), 1);
    for (key, value) in [
        (EFFECT_NOT_HERE_MAX_AGE_MS, Value::Int(90)),
        (ACCOUNT_SENDERS, sender_map(phone, 2)),
    ] {
        let denied = setting(&g, member, key.clone(), value.clone()).unwrap_err();
        assert_eq!(denied.word, core_setting::words::RISKY_NEEDS_OWNER);
        assert!(
            g.store
                .snapshot()
                .get(&core_setting::value_row_key(
                    &key,
                    &core_setting::SettingPlace::Vault,
                ))
                .is_none()
        );
        let change = setting(&g, person("owner"), key, value).unwrap();
        assert_eq!(commit_rows(&mut g, change, 20).end, ReceiptEnd::Applied);
    }
    let view = g.store.snapshot();
    assert_eq!(max_parked_age(&g, &view), 90);
    assert_eq!(
        account_sender(&view, id("ada")).unwrap().machine,
        Some(phone)
    );
    assert_eq!(
        check_sender(&g, &view, &home).unwrap_err().word,
        words::SENDER_EPOCH_STALE
    );
    let mut claim = home.clone();
    claim.reservation.as_mut().unwrap().sender = account_sender(&view, id("ada")).unwrap();
    let refused = check_sender(&g, &view, &claim).unwrap_err();
    assert_eq!(refused.word, words::NOT_THE_ACCOUNT_SENDER);
    journal_one(&mut g, "proposal", 21);
    let view = g.store.snapshot();
    assert_eq!(view.scan(&crate::kinds::PROPOSAL, &[]).len(), 1);
    assert!(read_intent(&view, &key("proposal", 0)).unwrap().is_none());
    assert!(
        tick(&mut g, 22)
            .refused
            .iter()
            .any(|r| r.word == words::SENDER_EPOCH_STALE)
    );
    assert_eq!(script.sends(), 0);

    let powers = [ACCOUNT_SENDERS, EFFECT_NOT_HERE_MAX_AGE_MS]
        .iter()
        .map(|k| core_grant::setting_key_power(k).unwrap())
        .collect();
    let give = core_grant::fold::Give::new(
        member,
        None,
        powers,
        core_grant::Reach::Vault,
        core_grant::GrantKind::Ordinary,
    );
    let (part, rows) = core_grant::rows::apply_on_one_machine(
        &view,
        &g.folded.grant,
        Some(owner()),
        &core_grant::fold::act_kinds::GIVE,
        &core_grant::fold::payload(&give),
        id("grant"),
        Moment(30),
        &g.folded.people,
        &core_grant::default_role_table(),
        &core_scope::ParentChain::alone(place()),
        &place(),
    )
    .unwrap();
    std::sync::Arc::make_mut(&mut g.folded).grant = part.into();
    commit_rows(&mut g, rows, 30);
    let stale = setting(&g, member, ACCOUNT_SENDERS, sender_map(me, 2)).unwrap_err();
    assert_eq!(stale.word, words::SENDER_EPOCH_STALE);
    for (key, value) in [
        (EFFECT_NOT_HERE_MAX_AGE_MS, Value::Int(30)),
        (ACCOUNT_SENDERS, sender_map(me, 3)),
    ] {
        let change = setting(&g, member, key, value).unwrap();
        assert_eq!(commit_rows(&mut g, change, 40).end, ReceiptEnd::Applied);
    }
    journal_one(&mut g, "handed back", 50);
    let view = g.store.snapshot();
    assert_eq!(max_parked_age(&g, &view), 30);
    let active = intent(&g, key("handed back", 0));
    assert_eq!(check_sender(&g, &view, &active), Ok(3));
    tick(&mut g, 60);
    assert_eq!(script.sends(), 1);
    let zero = setting(&g, member, EFFECT_NOT_HERE_MAX_AGE_MS, Value::Int(0)).unwrap();
    commit_rows(&mut g, zero, 70);
    assert_eq!(max_parked_age(&g, &g.store.snapshot()), 1);
}

mod mail;

#[test]
fn p03_two_nested_unbound_sends_in_one_outer_act_get_distinct_slots_and_replay_dedups() {
    use crate::call::FrozenOrigin;
    use crate::call::tests::{done, rooted::Caller};
    use crate::types::CarriedBy;

    let script = Script::new();
    let (mut vault, pin) = mail::installed(&script);
    vault.grant(crate::judge::pack_holder(&MAIL), &[MAIL_SEND]);
    let mut g = vault.gate;
    let send = |g: &mut Gate, ms| {
        let ans = Caller::Owner.call(g, "outer-two", mail::SEND_TWO, input_of(&()), times(ms));
        assert_eq!(done(ans).0, b"sent-two");
        let view = g.store.snapshot();
        assert_eq!(view.scan(&crate::kinds::OBLIGATION, &[]).len(), 2);
        assert_eq!(view.scan(&crate::kinds::TABLE_INTENT, &[]).len(), 2);
    };
    send(&mut g, 1_300);
    let report = g.tick(times(1_400), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(script.sends(), 2);
    send(&mut g, 1_500);
    assert_eq!(script.sends(), 2);

    let outer_call = CallId::of(&[b"outer-two"]);
    let nested_origin = |ordinal: u32, carried: Option<CarriedBy>| Origin::Nested {
        outer: outer_call,
        chain: Vec::new(),
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried,
        ordinal,
    };
    let owner_holder = Holder::person(g.first_person().unwrap().0);
    for (ord, tag) in [(0, "replay-ord-0"), (1, "replay-ord-1")] {
        let h = ActHeader {
            call: CallId(id(tag)),
            verb: MAIL_SEND,
            actor: owner_holder,
            for_whom: owner_holder,
            place: crate::open::vault_place(),
            under: Vec::new(),
            origin: nested_origin(ord, None),
            proved: None,
        };
        let conflict = journal(
            &g.store.snapshot(),
            &h,
            &[request(b"different-replay")],
            None,
            times(1_550 + u64::from(ord)),
        )
        .unwrap_err();
        assert_eq!(conflict.word, words::OBLIGATION_CONFLICT);
    }

    // 4. Freeze/thaw preserves non-zero `ordinal` on Origin::Nested.
    let ord1 = nested_origin(1, None);
    let frozen = FrozenOrigin::freeze(&ord1);
    let bytes = postcard::to_allocvec(&frozen).expect("frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&bytes)
        .expect("frozen origin decodes")
        .thaw();
    assert!(
        matches!(thawed, Origin::Nested { outer, ordinal: 1, .. } if outer == outer_call),
        "{thawed:?}"
    );

    // 5. Separately, two unbound sends inside ONE lane step (`Origin::Nested { carried: Some(lane), ordinal }`)
    //    reserve two distinct obligation slots and both send without OBLIGATION_CONFLICT, while
    //    replaying the same lane step + ordinal hits the same slot.
    let lane_script = Script::new();
    let mut lg = policy_gate(&lane_script);
    let lane = CarriedBy {
        session: core_pack_api::CarrySessionId(id("lane-session")),
        bridge: Name::new("bridge"),
        pin,
        step: CallId(id("lane-step")),
        work: id("lane-work"),
    };
    let h0 = header("lane-send-0", MAIL_SEND, nested_origin(0, Some(lane.clone())));
    let h1 = header("lane-send-1", MAIL_SEND, nested_origin(1, Some(lane.clone())));
    journal_act(&mut lg, &h0, &[request(b"lane-A")], None, &JournalFacts::default(), 100);
    journal_act(&mut lg, &h1, &[request(b"lane-B")], None, &JournalFacts::default(), 101);
    assert_eq!(lg.store.snapshot().scan(&crate::kinds::OBLIGATION, &[]).len(), 2);
    tick(&mut lg, 200);
    assert_eq!(lane_script.sends(), 2);
    let lane_replay = header("lane-replay-0", MAIL_SEND, nested_origin(0, Some(lane)));
    let lane_conflict = journal(
        &lg.store.snapshot(),
        &lane_replay,
        &[request(b"lane-A")],
        None,
        times(201),
    )
    .unwrap_err();
    assert_eq!(lane_conflict.word, words::OBLIGATION_CONFLICT);
}

fn sent(g: &Gate, key: IntentKey, hold: HoldId) {
    let row = intent(g, key);
    assert_eq!(row.state, IntentState::Closed);
    assert!(matches!(row.outcome, Some(IntentOutcome::Sent { .. })));
    assert_eq!(hold_state(g, &hold), HoldState::Spent);
}

struct WorkSend {
    key: IntentKey,
    hold: HoldId,
    slot: Id,
}

impl WorkSend {
    fn queue(g: &mut Gate, tag: &str, ms: u64) -> Self {
        let origin = Origin::Work {
            pack: MAIL,
            work: id("handoff-work"),
        };
        let hold = hold_for(g, tag);
        let h = header(tag, MAIL_SEND, origin);
        journal_act(
            g,
            &h,
            &[request(b"unsent body")],
            Some(hold),
            &JournalFacts::default(),
            ms,
        );
        let key = key(tag, 0);
        let slot = intent(g, key).reservation.unwrap().obligation.id;
        assert_eq!(hold_state(g, &hold), HoldState::Held);
        Self { key, hold, slot }
    }

    #[track_caller]
    fn released(&self, g: &Gate, script: &Script, report: &EffectReport, sends: usize) {
        assert!(
            report
                .refused
                .iter()
                .any(|r| r.word == words::SENDER_EPOCH_STALE),
            "{:?}",
            report.refused
        );
        failed_before_send(g, self.key, words::SENDER_EPOCH_STALE);
        let row = intent(g, self.key);
        assert!(!row.not_here_reported);
        assert_eq!(row.not_here_since, None);
        assert_eq!(script.sends_under(self.key.sent_under()), 0);
        assert_eq!(hold_state(g, &self.hold), HoldState::GivenBack);
        balances(g, self.hold, script, (0, 0, sends));
        let slot = RowKey::by_id(crate::kinds::OBLIGATION, self.slot);
        assert!(g.store.snapshot().get(&slot).is_none());
    }

    fn retry(self, g: &mut Gate, script: &Script, sends: usize) {
        move_sender(g, g.machine, 3, 280);
        let retry = Self::queue(g, "new sender", 290);
        assert_eq!(retry.slot, self.slot);
        let report = tick(g, 300);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert_eq!(script.sends_under(retry.key.sent_under()), 1);
        sent(g, retry.key, retry.hold);
        balances(g, retry.hold, script, (0, 500, sends));
    }
}

#[test]
fn p03_sender_handoff_lets_in_flight_and_unknown_sends_finish_and_unstrands_unsent_slot() {
    let script = Script::new().on_look_up(vec![
        LookUp::Sent {
            answer: framed(b"late arrival"),
        },
        LookUp::CannotTell,
    ]);
    let mut g = policy_gate(&script);
    profile(&mut g, crate::open::MadeWith::OwnersKey);
    let inflight = key("inflight", 0);
    let hold = hold_for(&mut g, "inflight");
    queue(&mut g, "inflight", request(b"in flight"), Some(hold), 100);
    script.hold_beside(inflight.sent_under());
    assert!(tick(&mut g, 110).waiting.contains(&inflight));
    assert_eq!(script.sends_under(inflight.sent_under()), 1);
    assert_eq!(hold_state(&g, &hold), HoldState::Held);

    let mut interrupted = |tag, at| {
        let hold = hold_for(&mut g, tag);
        queue(
            &mut g,
            tag,
            verifiable_request(tag.as_bytes()),
            Some(hold),
            at,
        );
        let mut row = intent(&g, key(tag, 0));
        row.state = IntentState::Unknown;
        row.tries = 1;
        commit_rows(&mut g, Batch::new().put(intent_draft(&row)), at + 1);
        (row.key, hold)
    };
    let (late, late_hold) = interrupted("unknown-late", 120);
    let (ask, ask_hold) = interrupted("unknown-ask", 122);
    let unsent = WorkSend::queue(&mut g, "unsent", 130);
    move_sender(&mut g, id("phone"), 2, 150);

    let report = tick(&mut g, 200);
    assert!(report.waiting.contains(&inflight));
    unsent.released(&g, &script, &report, 1);
    sent(&g, late, late_hold);
    let unknown = intent(&g, ask);
    assert_eq!(unknown.state, IntentState::Unknown);
    assert!(unknown.ask.is_some());
    assert_eq!(hold_state(&g, &ask_hold), HoldState::Held);

    script.finish_beside(
        inflight.sent_under(),
        SendOutcome::Sent {
            answer: framed(b"finished after handoff"),
        },
    );
    let report = tick(&mut g, 250);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    sent(&g, inflight, hold);
    assert_eq!(script.sends_under(inflight.sent_under()), 1);
    unsent.retry(&mut g, &script, 2);
}

const OUTGOING: Name = Name::new("mail.outgoing");

fn outgoing(key: &RowKey, content: &[u8]) -> Draft {
    Draft::of(key.clone(), OUTGOING, place(), &content.to_vec())
}

fn bound_unknown(script: &Arc<Script>, mark_sending: bool) -> (Gate, HoldId, RowKey, AskRef) {
    let mut g = policy_gate(script);
    let rk = RowKey::by_id(OUTGOING, id("outgoing"));
    commit_rows(&mut g, Batch::new().put(outgoing(&rk, b"draft")), 50);
    let revision = g.store.snapshot().get(&rk).unwrap().version();
    let hold = hold_for(&mut g, "act");
    let mut send = verifiable_request(b"bound mail");
    send.bound = Some(core_pack_api::BoundEnvelope {
        row: rk.clone(),
        revision,
        recipients: Vec::new(),
        account: id("mailbox"),
        attachments: Vec::new(),
    });
    let h = header("act", MAIL_SEND, Origin::Host);
    let mut batch = journal(&g.store.snapshot(), &h, &[send], Some(hold), times(100)).unwrap();
    if mark_sending {
        // An edit by this same commit must not invalidate its own envelope.
        batch = batch.put(outgoing(&rk, b"sending"));
    }
    commit::commit_call_at(&mut g, intent_plan(h, batch), times(100), id("bound req")).unwrap();
    assert_eq!(
        g.store.snapshot().get(&rk).unwrap().version() != revision,
        mark_sending
    );
    let k = key("act", 0);
    crash_after_start(&mut g, k, 150);
    tick(&mut g, 200);
    let ask = intent(&g, k).ask.expect("initial ask");
    (g, hold, rk, ask)
}

fn reissue(new_obligation: Id) -> UnknownSendSettlement {
    UnknownSendSettlement::RiskyReissue {
        acknowledged: true,
        new_obligation,
    }
}

fn reissued(obligation: Id) -> IntentKey {
    IntentKey {
        call: CallId::of(&[b"risky reissue", &obligation.to_stored()]),
        number: 0,
    }
}

fn resolve(
    g: &mut Gate,
    ask: AskRef,
    choice: UnknownSendSettlement,
    ms: u64,
) -> Result<Receipt, Refusal> {
    let batch = answer_send(g, ask, choice, ms).expect("decision accepted");
    commit_rows(g, batch, ms);
    route_settled(g, ask.ask, times(ms + 1)).expect("decision routed")
}

#[test]
fn p03_risky_reissue_of_bound_send_succeeds_after_original_marked_outgoing_row() {
    for edit in [None, Some(250), Some(350)] {
        let script = Script::new();
        let (mut g, hold, rk, ask) = bound_unknown(&script, true);
        let fresh = id("reissue-bound");
        let modify = |g: &mut Gate, at| {
            commit_rows(g, Batch::new().put(outgoing(&rk, b"third-party-edit")), at);
        };
        if edit == Some(250) {
            modify(&mut g, 250);
            let err = resolve(&mut g, ask, reissue(fresh), 300).unwrap_err();
            assert_eq!(err.word, words::ENVELOPE_CHANGED);
            assert!(intent(&g, key("act", 0)).reissued.is_none());
            balances(&g, hold, &script, (500, 0, 0));
            continue;
        }
        resolve(&mut g, ask, reissue(fresh), 300).unwrap();
        let k = reissued(fresh);
        assert_eq!(intent(&g, k).bound_call, Some(CallId(id("act"))));
        if edit == Some(350) {
            modify(&mut g, 350);
        }
        let report = tick(&mut g, 400);
        if edit.is_some() {
            assert!(
                report
                    .refused
                    .iter()
                    .any(|r| r.word == words::ENVELOPE_CHANGED),
                "{report:?}"
            );
            failed_before_send(&g, k, words::ENVELOPE_CHANGED);
            balances(&g, hold, &script, (500, 0, 0));
        } else {
            assert!(report.refused.is_empty(), "{:?}", report.refused);
            assert_eq!(script.sends_under(k.sent_under()), 1);
            assert!(matches!(
                intent(&g, k).outcome,
                Some(IntentOutcome::Sent { .. })
            ));
            balances(&g, hold, &script, (500, 500, 1));
        }
    }
}

// The old choice has been consumed. Only a new ask can release or increase the hold.
fn fresh_choice(
    g: &mut Gate,
    hold: HoldId,
    script: &Script,
    first: AskRef,
    sends: usize,
    choice: UnknownSendSettlement,
) {
    use UnknownSendSettlement::*;
    let k = key("act", 0);
    let recovered = intent(g, k);
    assert_eq!(recovered.state, IntentState::Unknown);
    assert!(recovered.ask.is_none() && recovered.reissued.is_none());
    assert_eq!(recovered.ask_round, 1);
    assert!(
        g.store
            .snapshot()
            .markers(&core_checkin::WORK_SETTLED)
            .into_iter()
            .all(|m| m.key != first.ask.0.to_stored())
    );
    balances(g, hold, script, (500, 0, sends));
    tick(g, 350);
    let ask = intent(g, k).ask.expect("fresh ask");
    assert_ne!(ask.ask, first.ask);
    resolve(g, ask, choice, 360).unwrap();
    let row = intent(g, k);
    match choice {
        ConfirmedArrived { .. } => {
            assert!(matches!(row.outcome, Some(IntentOutcome::Sent { .. })));
            balances(g, hold, script, (0, 500, sends));
        }
        LeaveUnresolved => {
            assert_eq!(row.outcome, Some(IntentOutcome::NotConfirmed));
            balances(g, hold, script, (500, 0, sends));
        }
        RiskyReissue { new_obligation, .. } => {
            assert_eq!(row.reissued, Some(new_obligation));
            balances(g, hold, script, (1000, 0, sends));
            tick(g, 400);
            balances(g, hold, script, (500, 500, sends + 1));
        }
        VerifiedRetry => panic!("this retry requires new evidence"),
    }
}

#[test]
fn p03_refused_unknown_send_decision_recovers_for_new_choice_and_holdless_reissue_works() {
    use UnknownSendSettlement::*;
    let script = Script::new().on_send(vec![SendOutcome::Unknown]);
    let (mut g, hold, ask) = unknown_send(&script, false);
    let old = intent(&g, key("act", 0)).reservation.unwrap().obligation.id;
    for bad in [
        RiskyReissue {
            acknowledged: false,
            new_obligation: id("unused"),
        },
        reissue(old),
    ] {
        let err = answer_send(&g, ask, bad, 300).unwrap_err();
        assert_eq!(err.word, words::REISSUE_REQUIRES_NEW_OBLIGATION);
        assert_eq!(
            core_checkin::read_ask(&g.store.snapshot(), ask.ask)
                .unwrap()
                .0
                .state,
            AskState::Open
        );
    }
    let arrived = ConfirmedArrived {
        attestation: owner(),
    };
    resolve(&mut g, ask, arrived, 300).unwrap();
    balances(&g, hold, &script, (0, 500, 1));

    for choice in [arrived, reissue(id("recovered-reissue")), LeaveUnresolved] {
        let script = Script::new()
            .on_send(vec![SendOutcome::Unknown])
            .on_look_up(vec![
                LookUp::CannotTell,
                LookUp::NotThere,
                LookUp::CannotTell,
            ]);
        let (mut g, hold, ask) = unknown_send(&script, false);
        answer_ask(&mut g, ask.ask, Reply::ApproveOnce, 300);
        let err = route_settled(&mut g, ask.ask, times(301))
            .unwrap()
            .unwrap_err();
        assert_eq!(err.word, words::SEND_OUTCOME_UNKNOWN);
        fresh_choice(&mut g, hold, &script, ask, 1, choice);
    }

    let script = Script::new().on_send(vec![SendOutcome::Unknown]);
    let mut g = policy_gate(&script);
    queue(
        &mut g,
        "holdless",
        verifiable_request(b"no hold"),
        None,
        100,
    );
    tick(&mut g, 200);
    let ask = intent(&g, key("holdless", 0)).ask.unwrap();
    let fresh = id("holdless-reissue");
    resolve(&mut g, ask, reissue(fresh), 300).unwrap();
    assert_eq!(intent(&g, reissued(fresh)).hold, None);
    assert_eq!(
        g.store
            .snapshot()
            .scan(&crate::kinds::OBLIGATION, &[])
            .len(),
        2
    );
    tick(&mut g, 400);
    assert_eq!(script.sends(), 2);
    assert!(
        g.store
            .snapshot()
            .scan(&core_line::TABLE_HOLD, &[])
            .is_empty()
    );
}

#[test]
fn p03_settle_unknown_recovers_ask_on_sender_epoch_stale_and_envelope_changed() {
    use UnknownSendSettlement::*;
    let arrived = ConfirmedArrived {
        attestation: owner(),
    };
    for (initial, choice) in [
        (VerifiedRetry, arrived),
        (reissue(id("reissue-after-handoff")), LeaveUnresolved),
    ] {
        let script = Script::new()
            .on_send(vec![SendOutcome::Unknown])
            .on_look_up(vec![LookUp::CannotTell, LookUp::CannotTell]);
        let (mut g, hold, ask) = unknown_send(&script, false);
        profile(&mut g, crate::open::MadeWith::OwnersKey);
        move_sender(&mut g, id("phone-settle"), 2, 250);
        let err = resolve(&mut g, ask, initial, 300).unwrap_err();
        assert_eq!(err.word, words::SENDER_EPOCH_STALE);
        fresh_choice(&mut g, hold, &script, ask, 1, choice);
    }

    for choice in [LeaveUnresolved, arrived] {
        let script = Script::new().on_look_up(vec![LookUp::CannotTell, LookUp::CannotTell]);
        let (mut g, hold, rk, ask) = bound_unknown(&script, false);
        commit_rows(
            &mut g,
            Batch::new().put(outgoing(&rk, b"third-party-edit")),
            250,
        );
        let err = resolve(&mut g, ask, reissue(id("fresh-bound")), 300).unwrap_err();
        assert_eq!(err.word, words::ENVELOPE_CHANGED);
        fresh_choice(&mut g, hold, &script, ask, 0, choice);
    }
}

#[test]
fn p03_paid_send_becoming_proposal_returns_line_hold_cleanly() {
    use crate::call::tests::{done, rooted::Caller};

    let check = |g: &Gate, script: &Script, call: CallId, hold| {
        mail::proposal(g, call);
        assert_eq!(
            g.store.snapshot().scan(&crate::kinds::PROPOSAL, &[]).len(),
            1
        );
        assert_eq!(hold_state(g, &hold), HoldState::GivenBack);
        balances(g, hold, script, (0, 0, 0));
    };
    let phone = id("sender-phone");
    let script = Script::new();
    let mut g = policy_gate(&script);
    profile(&mut g, crate::open::MadeWith::OwnersKey);
    move_sender(&mut g, phone, 2, 20);
    let hold = hold_for(&mut g, "paid-proposal");
    assert_eq!(hold_state(&g, &hold), HoldState::Held);
    balances(&g, hold, &script, (500, 0, 0));
    let receipt = queue(
        &mut g,
        "paid-proposal",
        request(b"paid proposal body"),
        Some(hold),
        100,
    );
    check(&g, &script, receipt.call, hold);

    let script = Script::new();
    let (mut g, line) = mail::paid(&script);
    mail::handoff(&mut g, phone);
    let paid = mail::payment(line, 500);
    let (out, receipt) = done(Caller::Owner.call(
        &mut g,
        "call-paid-proposal",
        mail::PAID_SEND,
        paid,
        times(1_300),
    ));
    assert_eq!(out, b"proposed");
    check(
        &g,
        &script,
        receipt.call,
        HeldFor::Act(receipt.call.0).hold_id(),
    );
}

#[test]
fn p03_proposal_hold_settles_paid_read_and_skips_metered_hold_without_desync() {
    use crate::call::tests::{done, refused, rooted::Caller};
    use crate::meter::{self, Stage};
    let phone = id("sender-phone-proposal");
    let direct = Script::new().on_send(vec![SendOutcome::Sent {
        answer: framed(b"paid-lookup"),
    }]);
    let mut g = policy_gate(&direct);
    mail::allow_search(&mut g);
    profile(&mut g, crate::open::MadeWith::OwnersKey);
    let hold = hold_for(&mut g, "direct-paid-proposal");
    let h = header("direct-paid-proposal", MAIL_SEND, Origin::Host);
    let act = OfItsAct {
        hold: Some(hold),
        ..OfItsAct::default()
    };
    let paid = mail::read(&mut g, &h, act, 0, &mail::search(b"query"), 90).unwrap();
    assert!(paid.paid && may_have_paid(&g.store.snapshot(), &h.call));
    move_sender(&mut g, phone, 2, 95);
    let facts = JournalFacts {
        paid_charge: Some(7),
        ..JournalFacts::default()
    };
    journal_act(
        &mut g,
        &h,
        &[request(b"direct outbound proposal")],
        Some(hold),
        &facts,
        100,
    );
    mail::proposal(&g, h.call);
    assert_eq!(
        g.store.snapshot().scan(&crate::kinds::PROPOSAL, &[]).len(),
        1
    );
    mail::spent(&g, hold, 7, &direct);

    let script = Script::new().on_send(vec![SendOutcome::Sent {
        answer: framed(b"search-ok"),
    }]);
    let (mut g, line) = mail::paid(&script);
    let mixed = |g: &mut Gate, ms| {
        Caller::Owner.call(
            g,
            "call-paid-read-proposal",
            mail::READ_AND_SEND,
            mail::payment(line, 500),
            times(ms),
        )
    };
    assert_eq!(refused(mixed(&mut g, 1_230)).0.word, crate::words::STALE);
    assert_eq!(script.sends(), 1);
    mail::handoff(&mut g, phone);
    let (_, receipt) = done(mixed(&mut g, 1_300));
    mail::proposal(&g, receipt.call);
    mail::spent(&g, HeldFor::Act(receipt.call.0).hold_id(), 13, &script);

    let t = times(1_400);
    let call = CallId::of(&[b"call-metered-proposal"]);
    let req = Caller::Owner.request(&g, call, mail::METERED_SEND, mail::payment(line, 200), t);
    let row = core_line::read_line(&g.store.snapshot(), &line).unwrap();
    assert_eq!((row.issuer, row.generation), (MachineId(g.machine), 1));
    let quote = meter::Quote {
        provider: "mail".into(),
        account: "shared".into(),
        ..meter::Quote::for_call(
            row,
            call,
            g.first_person().unwrap().0,
            id("metered-proposal-effect"),
            200,
        )
    };
    let admission = g.reserve_metered(&req, &quote, t).unwrap();
    let held = admission.lease.hold;
    assert!(meter::metered_hold(&g.store.snapshot(), &held));
    done(g.call_metered(req, &quote, &admission, t));
    mail::proposal(&g, call);
    assert_eq!(hold_state(&g, &held), HoldState::Held);
    let reading = g.read_metered(quote.effect, times(1_410)).unwrap().unwrap();
    assert_eq!(reading.stage, Stage::Held);
    assert_eq!(reading.hold.stage, core_line::HoldStage::Held);
    let end = meter::End::NotSent {
        evidence: id("metered-proposal-unsent"),
    };
    g.finish_metered(&admission.lease, &end, times(1_420))
        .unwrap();
    let finished = g.read_metered(quote.effect, times(1_430)).unwrap().unwrap();
    assert_eq!(finished.stage, Stage::Returned);
    assert_eq!(hold_state(&g, &held), HoldState::GivenBack);
    balances(&g, held, &script, (0, 13, 1));
}

#[test]
fn p03_idempotent_send_retries_on_unverified_not_there_while_non_idempotent_asks() {
    let idem_script = Script::new()
        .on_send(vec![
            SendOutcome::Unknown,
            SendOutcome::Sent {
                answer: framed(b"queued"),
            },
        ])
        .on_look_up(vec![LookUp::NotThere]);
    let mut g = gate(&idem_script);
    let idem_req = OutsideRequest {
        operation: Some(Name::new("mail.smtp.send_once")),
        look_up: Some(true),
        safe_to_repeat: Some(true),
        ..request(b"idempotent")
    };
    journal_act(
        &mut g,
        &header("idem-not-there", MAIL_SEND_IDEMPOTENT, Origin::Host),
        &[idem_req],
        None,
        &JournalFacts::default(),
        100,
    );
    tick(&mut g, 1_000);
    assert_eq!(
        (idem_script.sends(), idem_script.look_ups()),
        (1, 1),
        "looked up first; one send in one tick"
    );
    assert_eq!(
        intent(&g, key("idem-not-there", 0)).state,
        IntentState::IntentWritten,
        "unmetered idempotent send retries after unverified NotThere"
    );
    assert_eq!(asks(&g), 0, "idempotent retry opens no owner ask");

    tick(&mut g, 2_000);
    assert_eq!(idem_script.sends(), 2);
    assert_eq!(
        idem_script.sends_under(id("idem-not-there")),
        2,
        "retried cleanly under the same id"
    );
    assert_eq!(asks(&g), 0);
    let row = intent(&g, key("idem-not-there", 0));
    assert_eq!(
        row.outcome,
        Some(IntentOutcome::Sent {
            answer: status_only(),
        })
    );
    assert_eq!(row.tries, 2);

    for (call, negative) in [
        ("non-idem-not-there", LookUp::NotThere),
        (
            "non-idem-wrong-epoch",
            LookUp::VerifiedNotThere {
                operation: Name::new("mail.smtp.send"),
                sender_epoch: 2,
                late_arrival_excluded: true,
            },
        ),
        (
            "non-idem-late-not-excluded",
            LookUp::VerifiedNotThere {
                operation: Name::new("mail.smtp.send"),
                sender_epoch: 1,
                late_arrival_excluded: false,
            },
        ),
    ] {
        let non_idem_script = Script::new()
            .on_send(vec![SendOutcome::Unknown])
            .on_look_up(vec![negative]);
        let mut g = gate(&non_idem_script);
        queue(&mut g, call, verifiable_request(b"once"), None, 100);
        tick(&mut g, 1_000);
        tick(&mut g, 2_000);
        assert_eq!(non_idem_script.sends(), 1, "{call} must not retry");
        assert_eq!(non_idem_script.look_ups(), 1, "{call} looked up once");
        assert_eq!(asks(&g), 1, "{call} opens one owner ask");
        let row = intent(&g, key(call, 0));
        assert_eq!(row.state, IntentState::Unknown);
        assert!(row.ask.is_some());
    }
}

#[test]
fn p03_parked_unsent_intent_after_sender_handoff_frees_slot_and_hold_instead_of_stale_review() {
    let script = Script::new();
    let mut g = policy_gate(&script);
    profile(&mut g, crate::open::MadeWith::OwnersKey);
    let port = g.ports.outside.remove(&SMTP).unwrap();
    let unsent = WorkSend::queue(&mut g, "parked-unsent", 100);
    let k = unsent.key;
    assert_eq!(tick(&mut g, 200).not_here, vec![k]);
    let parked = intent(&g, k);
    assert!(parked.not_here_reported);
    assert_eq!(parked.not_here_since, Some(Moment(200)));
    assert_eq!(parked.tries, 0);
    assert!(core_run::read_work(&g.store.snapshot(), k.work()).is_none());

    set_parked_age(&mut g);
    move_sender(&mut g, id("phone"), 2, 230);
    g.ports.outside.insert(SMTP, port);
    let report = tick(&mut g, 260);
    assert!(
        !report
            .refused
            .iter()
            .any(|r| r.word == words::STALE_NOT_HERE_REVIEW)
    );
    assert_eq!(asks(&g), 0);
    unsent.released(&g, &script, &report, 0);
    unsent.retry(&mut g, &script, 1);
}

#[test]
fn p03_verified_not_there_retry_handoff_while_ready_or_claimed_gives_back_hold() {
    use core_run::{AfterUnknown, Asker};
    #[derive(Clone, Copy, Debug)]
    enum Evidence {
        Verified,
        Idempotent,
        OwnerRetry,
    }
    for (proof, claimed) in [
        (Evidence::Verified, false),
        (Evidence::Verified, true),
        (Evidence::Idempotent, false),
        (Evidence::Idempotent, true),
        (Evidence::OwnerRetry, false),
        (Evidence::OwnerRetry, true),
    ] {
        let script = Script::new().on_send(vec![SendOutcome::Unknown]);
        let verified = !matches!(proof, Evidence::Idempotent);
        let k = key("act", 0);
        let (mut g, hold, answer) = match proof {
            Evidence::OwnerRetry => {
                script.on_look_up(vec![LookUp::CannotTell, verified_miss()]);
                let (mut g, hold, ask) = unknown_send(&script, false);
                profile(&mut g, crate::open::MadeWith::OwnersKey);
                resolve(&mut g, ask, UnknownSendSettlement::VerifiedRetry, 300).unwrap();
                let basis = AfterUnknown::PersonAnswered {
                    ask: ask.ask.0,
                    owner: owner().0,
                };
                (g, hold, Some(basis))
            }
            _ => {
                let lookup = if verified {
                    verified_miss()
                } else {
                    LookUp::CannotTell
                };
                script.on_look_up(vec![lookup]);
                let mut g = policy_gate(&script);
                profile(&mut g, crate::open::MadeWith::OwnersKey);
                let hold = hold_for(&mut g, "act");
                let mut req = verifiable_request(b"retry");
                if !verified {
                    req.safe_to_repeat = Some(true)
                }
                queue(&mut g, "act", req, Some(hold), 100);
                tick(&mut g, 200);
                (g, hold, None)
            }
        };
        let before = intent(&g, k);
        assert_eq!(
            (before.state, before.tries),
            (IntentState::IntentWritten, 1)
        );
        assert_eq!(before.last_try_verified_not_there, verified);
        assert_eq!(script.sends(), 1);
        assert_eq!(hold_state(&g, &hold), HoldState::Held);

        let here = core_run::Here {
            machine: MachineId(g.machine),
            copy: g.copy,
            now: Moment(310),
        };
        let view = g.store.snapshot();
        let work = k.work();
        let (retry, batch) = match answer {
            Some(proof) => {
                core_run::next_try_after_unknown(&view, &here, work, proof, SEND_LEASE_MS)
            }
            None => core_run::next_try(&view, &here, work, Asker::Person(id("ada"))),
        }
        .unwrap();
        commit_rows(&mut g, batch, 310);
        let state = |g: &Gate| {
            core_run::read_try(&g.store.snapshot(), retry)
                .unwrap()
                .state()
        };
        assert_eq!(state(&g), TryState::Ready);
        if claimed {
            let worker = core_run::Holder::worker(
                here.machine,
                Id::of(rows::PURPOSE_SENDER, &[b"gate.effect"]),
                g.boot,
            );
            let view = g.store.snapshot();
            let paid = core_line::read_hold(&view, &hold);
            let batch = core_run::claim_under_grant(
                &view,
                &here,
                retry,
                worker,
                SEND_LEASE_MS,
                true,
                paid.as_ref(),
            )
            .unwrap();
            commit_rows(&mut g, batch, 315);
            assert_eq!(state(&g), TryState::Claimed);
        }

        move_sender(&mut g, id("phone"), 2, 320);
        let report = tick(&mut g, 350);
        assert!(
            report
                .refused
                .iter()
                .any(|r| r.word == words::SENDER_EPOCH_STALE),
            "{proof:?}, claimed={claimed}: {:?}",
            report.refused
        );
        let done = intent(&g, k);
        assert_eq!(done.state, IntentState::Closed);
        assert!(!done.last_try_verified_not_there);
        if verified {
            failed_before_send(&g, k, words::SENDER_EPOCH_STALE);
            assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
            balances(&g, hold, &script, (0, 0, 1));
        } else {
            assert_eq!(done.outcome, Some(IntentOutcome::NotConfirmed));
            assert_eq!(hold_state(&g, &hold), HoldState::Held);
            balances(&g, hold, &script, (500, 0, 1));
        }
    }
}

mod doors;
mod far_answer;
mod look_up_own;
mod made_from_a_row;
mod paid;
mod plain_read;

pub(super) mod streams;

fn linked() -> crate::AuthoritySnapshot {
    crate::AuthoritySnapshot {
        state: crate::HomeLinkState::Linked,
        home_term: 1,
        executor_epoch: 1,
        contact_generation: 1,
        account_epoch: 1,
        expires_at: None,
    }
}

#[test]
fn p04_correlated_duplex_deadline_releases_lane_without_retiring_sibling() {
    use crate::CallAnswer;
    use crate::call::{FromOuter, RunScope, run_nested};
    use crate::effect::duplex::DuplexEvent;
    use crate::judge::FirstProof;
    use core_pack_api::outside::duplex::{Fallback, Message, Outcome};
    use core_pack_api::outside::named::{Finished, Reported};
    use core_vault::log::log_place;
    use streams::{Bench, OUTER_DUPLEX, OnOpen};

    let mut b = Bench::socket(true, 120_000);
    b.set_vault(crate::tables::keys::AWAITED_SEND_WAIT_MS, Value::Int(5_000));
    let work_id = core_run::WorkId(id("p04-correlated-work"));
    let act = id("p04-correlated-act");
    let machine = MachineId(b.gate.machine);
    let here = core_run::Here {
        machine,
        copy: b.gate.copy,
        now: Moment(b.clock),
    };
    let worker = core_run::Holder::worker(machine, id("p04-worker"), b.gate.boot);
    let work = core_run::NewWork {
        work: work_id,
        kind: WorkKind::new(Name::new("p04lab.run")),
        place: log_place(),
        paid: false,
        named: [machine].into_iter().collect(),
        root: None,
        started_under: StartedUnder { act, grant: None },
        parent: None,
    };
    let (_, batch) = core_run::enqueue_and_start(
        &b.gate.store.snapshot(), &here, work, worker, 500_000, true, None,
    ).unwrap();
    commit_rows(&mut b.gate, batch, b.clock);
    b.gate.set_authority_snapshot(linked());
    b.gate.recheck_authority(Moment(b.clock));

    let owner = b.gate.first_person().unwrap();
    let lane = |b: &mut Bench, tag: &str, ordinal, until: Option<u64>| {
        let req = b.req(
            OUTER_DUPLEX,
            &(OnOpen::Echo(tag.into()), Fallback::None, until),
        );
        let origin = Origin::Nested {
            outer: CallId(id(tag)),
            chain: vec![Holder::person(owner)],
            ordinal,
            fills: None,
            in_fill: 0,
            audience: Vec::new(),
            bound: Vec::new(),
            read: Vec::new(),
            carried: None,
        };
        let call = req.call;
        let run = move |g: &mut Gate, t| {
            let proof = FirstProof {
                owner_grade: true,
                sign_in_alone: false,
            };
            let mut from_outer = FromOuter::default();
            from_outer.scope = Some(RunScope::Work {
                work: work_id.0,
                act,
            });
            run_nested(g, req.clone(), origin.clone(), proof, from_outer, t).0
        };
        let answer = run(&mut b.gate, times(b.clock));
        assert!(
            matches!(answer, CallAnswer::Held { .. }),
            "{tag}: {answer:?}"
        );
        (call, run)
    };
    b.clock += 10;
    let short = lane(&mut b, "short", 0, None);
    let long = lane(&mut b, "long", 1, Some(120_000));
    b.tick();
    let conns = b.port.connects.lock().unwrap().clone();
    assert_eq!(conns.len(), 2);
    assert_eq!(conns[0].generation, conns[1].generation);
    for (i, c) in conns.iter().enumerate() {
        c.lane
            .lock()
            .unwrap()
            .events
            .push_back(DuplexEvent::Open { reused: i != 0 });
    }
    b.tick();
    assert_eq!(b.gate.sessions.duplex.len(), 2);
    let find = |tag: &str| {
        let sent = [Message::Text(format!("open:{tag}"))];
        conns
            .iter()
            .find(|c| c.lane.lock().unwrap().sent == sent)
            .unwrap()
    };
    let first = find("short");
    let sibling = find("long");
    let expired = b.clock + 6_000;
    b.gate.recheck_authority(Moment(expired));
    assert!(first.permit.authority_valid());
    assert!(sibling.permit.valid() && !sibling.permit.cancellation().stopped());
    b.tick_at(expired);
    assert!(first.lane.lock().unwrap().aborted);
    assert!(!sibling.lane.lock().unwrap().aborted);
    assert!(b.port.closed_generations.lock().unwrap().is_empty());
    assert_eq!(b.gate.sessions.duplex.len(), 1);

    sibling
        .lane
        .lock()
        .unwrap()
        .events
        .push_back(DuplexEvent::Message(Message::Text("sibling-ok".into())));
    assert_eq!(
        b.drive::<Outcome>(short),
        Outcome::Cancelled {
            word: words::SEND_PAST_DEADLINE
        }
    );
    assert_eq!(
        b.drive::<Outcome>(long),
        Outcome::Terminal(Finished {
            answer: b"sibling-ok".to_vec(),
            reported: Reported::default()
        })
    );
    assert!(sibling.lane.lock().unwrap().finished);
}

#[test]
fn p04_paid_read_refused_before_send_removes_marker_and_allows_retry() {
    use crate::call::tests::{done, rooted::Caller};
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::{AuthorityInvalidation, AuthoritySnapshot, TakeoverMode};
    use core_setting::SettingPlace::{Machine, Vault};

    let answer = framed(b"paid-ok");
    let delivered = SendOutcome::Sent {
        answer: answer.clone(),
    };
    let script = Script::new().on_send(vec![
        delivered.clone(),
        delivered.clone(),
        delivered,
        SendOutcome::Unknown,
    ]);
    let (vault, _) = mail::installed(&script);
    let mut g = vault.gate;
    let me = g.machine;
    let set = |g: &mut Gate, key, place, value, ms| {
        let slot = SlotValue { key, place, value };
        done(Caller::Owner.call(g, &format!("set-{ms}"), SET, input_of(&slot), times(ms)));
    };
    let read = |g: &mut Gate, tag: &str, hold, ms| {
        let act = OfItsAct {
            hold: Some(hold),
            act_request: Some(id(tag)),
            ..Default::default()
        };
        let h = header(tag, MAIL_SEND, Origin::Host);
        mail::read(g, &h, act, 0, &mail::search(b""), ms).map(|r| r.answer)
    };
    let refused = |g: &mut Gate, tag: &str, hold, at, word, count| {
        assert_eq!(read(g, tag, hold, at).unwrap_err().word, word);
        assert_eq!(script.sends(), count);
        let call = CallId(id(tag));
        let view = g.store.snapshot();
        assert!(paid_read_of(&view, &call).is_none());
        assert!(!may_have_paid(&view, &call));
    };

    let a = hold_for(&mut g, "paid-a");
    set(
        &mut g,
        ACCOUNT_SENDERS,
        Vault,
        sender_map(id("other-machine"), 2),
        1_320,
    );
    refused(&mut g, "paid-a", a, 1_321, words::NOT_THE_ACCOUNT_SENDER, 0);
    set(&mut g, ACCOUNT_SENDERS, Vault, sender_map(me, 3), 1_322);
    assert_eq!(read(&mut g, "paid-a", a, 1_323).unwrap(), answer);
    assert_eq!(script.sends(), 1);

    let b = hold_for(&mut g, "paid-b");
    let mode = crate::tables::keys::TAKEOVER_MODE;
    set(
        &mut g,
        mode.clone(),
        Machine(me),
        TakeoverMode::StrictWitness.to_value(),
        1_330,
    );
    refused(
        &mut g,
        "paid-b",
        b,
        1_331,
        crate::switch::words::UNPROVED,
        1,
    );
    set(
        &mut g,
        mode,
        Machine(me),
        TakeoverMode::PeerOrOwner.to_value(),
        1_332,
    );
    assert_eq!(read(&mut g, "paid-b", b, 1_333).unwrap(), answer);
    assert_eq!(script.sends(), 2);

    let c = hold_for(&mut g, "paid-c");
    let snap = AuthoritySnapshot {
        account_epoch: 2,
        ..linked()
    };
    g.set_authority_snapshot(snap);
    g.invalidate_authority_snapshot(AuthorityInvalidation::Wake);
    refused(&mut g, "paid-c", c, 1_340, words::SENDER_EPOCH_STALE, 2);
    g.set_authority_snapshot(AuthoritySnapshot {
        contact_generation: 2,
        ..snap
    });
    assert_eq!(read(&mut g, "paid-c", c, 1_341).unwrap(), answer);
    assert_eq!(script.sends(), 3);

    // Once the read may have left, even a refused retry must retain its marker.
    let d = hold_for(&mut g, "paid-d");
    let call = CallId(id("paid-d"));
    for ms in [1_350, 1_351] {
        if ms == 1_351 {
            g.invalidate_authority_snapshot(AuthorityInvalidation::Wake);
        }
        assert_eq!(
            read(&mut g, "paid-d", d, ms).unwrap_err().word,
            words::READ_OUTCOME_UNKNOWN
        );
        let view = g.store.snapshot();
        assert!(paid_read_of(&view, &call).is_some());
        assert!(may_have_paid(&view, &call));
        assert_eq!(script.sends(), 4);
    }
}

#[test]
fn p04_healthy_named_and_beside_sends_survive_lease_ms_within_call_deadline() {
    use crate::{AuthorityInvalidation, AuthoritySnapshot};
    use core_pack_api::outside::named::{Finished, Outcome, Reported};
    use streams::{Bench, HTTP, response};

    let mut b = Bench::socket(false, 120_000);
    b.gate.set_authority_snapshot(linked());
    b.gate.recheck_authority(Moment(b.clock));
    let named = b.held(HTTP, &("primary", Some(200_000u64)));
    b.tick();
    let job = {
        let jobs = b.port.jobs.lock().unwrap();
        assert_eq!(jobs.len(), 1);
        jobs[0].clone()
    };

    let after_lease = 120_000;
    b.gate.recheck_authority(Moment(after_lease));
    assert!(job.permit().authority_valid() && !job.permit().cancellation().stopped());
    b.tick_at(after_lease);
    assert_eq!(b.gate.sessions.named.len(), 1);
    job.push(response(b"slow-named-answer"));
    assert_eq!(
        b.finish::<Outcome>(&named),
        Outcome::Finished(Finished {
            answer: b"slow-named-answer".to_vec(),
            reported: Reported::default()
        })
    );

    let cut = b.held(HTTP, &("primary", Some(250_000u64)));
    b.tick();
    let cut_job = b.port.jobs.lock().unwrap()[1].clone();
    b.gate
        .invalidate_authority_snapshot(AuthorityInvalidation::Wake);
    assert!(cut_job.permit().cancellation().stopped());
    assert!(!cut_job.permit().authority_valid());
    b.tick_at(b.clock + 20);
    b.gate.set_authority_snapshot(AuthoritySnapshot {
        contact_generation: 2,
        ..linked()
    });
    assert_eq!(b.finish::<Outcome>(&cut), Outcome::Unknown);

    let script = Script::worker();
    let mut g = policy_gate(&script);
    g.set_authority_snapshot(linked());
    g.recheck_authority(Moment(1_000));
    let send = |g: &mut Gate, tag: &str, at| {
        queue(g, tag, request(tag.as_bytes()), None, at);
        let k = key(tag, 0);
        script.hold_beside(k.sent_under());
        let report = tick(g, at + 10);
        assert_eq!(report.sends, 1, "{:?}", report.refused);
        assert!(report.waiting.contains(&k));
        let permit = script.permit(k.sent_under());
        (k, permit)
    };

    let (slow, permit) = send(&mut g, "slow-beside", 1_000);
    let past_try_lease = 1_010 + SEND_LEASE_MS + 10_000;
    g.recheck_authority(Moment(past_try_lease));
    assert!(permit.authority_valid() && !permit.cancellation().stopped());
    assert!(tick(&mut g, past_try_lease).waiting.contains(&slow));
    assert_eq!(intent(&g, slow).state, IntentState::IntentWritten);
    script.finish_beside(
        slow.sent_under(),
        SendOutcome::Sent {
            answer: framed(b"slow-beside-ok"),
        },
    );
    let completed = tick(&mut g, past_try_lease + 10);
    assert!(completed.refused.is_empty(), "{:?}", completed.refused);
    let done = intent(&g, slow);
    assert_eq!(done.state, IntentState::Closed);
    assert!(matches!(done.outcome, Some(IntentOutcome::Sent { .. })));

    let (cut, permit) = send(&mut g, "cut-beside", past_try_lease + 20);
    g.set_authority_snapshot(AuthoritySnapshot {
        home_term: 2,
        contact_generation: 2,
        ..linked()
    });
    assert!(permit.cancellation().stopped());
    assert!(!permit.authority_valid());
    tick(&mut g, past_try_lease + 40);
    assert_eq!(intent(&g, cut).state, IntentState::Unknown);
}
