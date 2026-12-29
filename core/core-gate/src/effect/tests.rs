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

fn id(text: &str) -> Id {
    Id::of(P, &[text.as_bytes()])
}
fn place() -> Place {
    Place::whole_world(id("world"))
}
fn person(text: &str) -> Holder {
    Holder { kind: HolderKind::Person, id: id(text) }
}
fn owner() -> PersonId {
    PersonId(id("owner"))
}
fn times(at: u64) -> Times {
    Times { recording: Moment(at), authority: Moment(at) }
}

// ---------------------------------------------------------------------------------------------
// The scripted port
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Script {
    sends: Mutex<Vec<(Id, Vec<u8>)>>,
    send_answers: Mutex<VecDeque<SendOutcome>>,
    look_ups: Mutex<Vec<Id>>,
    /// The wire request each look-up was handed.
    look_up_requests: Mutex<Vec<Vec<u8>>>,
    look_up_answers: Mutex<VecDeque<LookUp>>,
    /// Answer every send with the header the broker placed, as a careless far side would.
    echo_header: bool,
    /// Dispatch the request but leave the try running when the host stops.
    in_flight: bool,
    /// Sends run beside the loop: `None` = `Beside::Open`, `Some(outcome)` = `Beside::Answered`.
    beside: Mutex<std::collections::BTreeMap<Id, Option<SendOutcome>>>,
}

impl Script {
    fn new() -> Arc<Script> {
        Arc::new(Script::default())
    }
    fn echoing() -> Arc<Script> {
        Arc::new(Script { echo_header: true, ..Script::default() })
    }
    fn on_send(self: &Arc<Self>, answers: Vec<SendOutcome>) -> Arc<Self> {
        self.send_answers.lock().expect("the script's lock").extend(answers);
        self.clone()
    }
    fn on_look_up(self: &Arc<Self>, answers: Vec<LookUp>) -> Arc<Self> {
        self.look_up_answers.lock().expect("the script's lock").extend(answers);
        self.clone()
    }
    fn sends_under(&self, act: Id) -> usize {
        self.sends.lock().expect("the script's lock").iter().filter(|(a, _)| *a == act).count()
    }
    fn sends(&self) -> usize {
        self.sends.lock().expect("the script's lock").len()
    }
    fn look_ups(&self) -> usize {
        self.look_ups.lock().expect("the script's lock").len()
    }
    fn hold_beside(&self, act: Id) {
        self.beside
            .lock()
            .expect("the script's lock")
            .insert(act, None);
    }
    fn finish_beside(&self, act: Id, outcome: SendOutcome) {
        self.beside
            .lock()
            .expect("the script's lock")
            .insert(act, Some(outcome));
    }
    fn last_wire(&self) -> WireRequest {
        let sends = self.sends.lock().expect("the script's lock");
        WireRequest::read(&sends.last().expect("a send was made").1).expect("the port is handed a wire request")
    }
}

struct ScriptedPort(Arc<Script>);

impl OutsidePort for ScriptedPort {
    fn send_beside(&self, act: Id, request: &[u8]) -> Option<SendOutcome> {
        let mut beside = self.0.beside.lock().expect("the script's lock");
        if let Some(slot) = beside.get_mut(&act) {
            if let Some(outcome) = slot.take() {
                beside.remove(&act);
                return Some(outcome);
            }
            drop(beside);
            self.0
                .sends
                .lock()
                .expect("the script's lock")
                .push((act, request.to_vec()));
            return None;
        }
        drop(beside);
        let answer = self.send(act, request);
        (!self.0.in_flight).then_some(answer)
    }
    fn beside(&self, act: Id) -> Beside {
        match self.0.beside.lock().expect("the script's lock").get(&act) {
            Some(None) => Beside::Open,
            Some(Some(_)) => Beside::Answered,
            None => Beside::No,
        }
    }
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.0.sends.lock().expect("the script's lock").push((act, request.to_vec()));
        if self.0.echo_header {
            let wire = WireRequest::read(request).expect("a wire request");
            let mut answer = b"accepted with ".to_vec();
            answer.extend(wire.header.map(|(_, v)| v).unwrap_or_default());
            return SendOutcome::Sent { answer: framed(&answer) };
        }
        self.0.send_answers.lock().expect("the script's lock").pop_front().unwrap_or(SendOutcome::Sent { answer: framed(b"queued as 42") })
    }
    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        self.0.look_ups.lock().expect("the script's lock").push(act);
        self.0.look_up_requests.lock().expect("the script's lock").push(request.to_vec());
        self.0.look_up_answers.lock().expect("the script's lock").pop_front().unwrap_or(LookUp::CannotTell)
    }
}

// ---------------------------------------------------------------------------------------------
// The Gate made by hand
// ---------------------------------------------------------------------------------------------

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
    let verb = |name: Name| {
        VerbDecl::write(
            name,
            Name::new("mail.message"),
            Name::new("mail.sent"),
            classes::OUTBOUND_SEND,
            core_pack_api::Undo::OneWay,
            &[effect.clone()],
        )
    };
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

fn gate_with(script: Option<&Arc<Script>>, joined: bool) -> Gate {
    let (store, handle) = Store::open_in_memory();
    let mut ports = Ports::default();
    if let Some(s) = script {
        ports.outside.insert(SMTP, Arc::new(ScriptedPort(s.clone())));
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

fn header(call: &str, verb: Name, origin: Origin) -> ActHeader {
    ActHeader { call: CallId(id(call)), verb, actor: person("ada"), for_whom: person("ada"), place: place(), under: Vec::new(), origin, proved: None }
}

fn frame(payload: &[u8]) -> Vec<u8> {
    RequestFrame { host: "smtp.example".into(), method: "POST".into(), path: "/send".into(), body: payload.to_vec(), ..RequestFrame::default() }
        .encode()
}

fn request(payload: &[u8]) -> OutsideRequest {
    OutsideRequest::new(SMTP, frame(payload))
}

/// The act's own commit with its intents (end "intent written"), as `call` makes it.
fn journal_act(g: &mut Gate, h: &ActHeader, requests: &[OutsideRequest], hold: Option<HoldId>, facts: &JournalFacts, at: u64) -> Receipt {
    let view = g.store.snapshot();
    let batch = journal_with(&view, h, requests, hold, facts, times(at)).expect("the intents journal");
    let plan = CommitPlan {
        header: h.clone(),
        end: ReceiptEnd::IntentWritten,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_call_at(g, plan, times(at), id("request digest")).expect("the act's commit lands").receipt
}

/// The Setting "keep what was sent" (card T21) switched on in the vault: an intent and the act's kept answer keep
/// the request and the far side's answer after the outcome (card T12, "How the answer comes back").
fn keep_what_was_sent(g: &mut Gate) {
    let on = core_setting::set(&g.store.snapshot(), &g.tables.keys, &crate::tables::keys::KEEP_WHAT_WAS_SENT, core_setting::SettingPlace::Vault, core_decls::setting::Value::Bool(true))
        .expect("the Setting is set");
    commit_rows(g, on, 50);
}

/// A commit of rows a test sets up (a line, a hold, a custody record, an ask, a crashed try).
fn commit_rows(g: &mut Gate, batch: Batch, at: u64) -> Receipt {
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
    let unit = Unit::new(UnitClass::Cash, Name::new("usd"));
    let spec = LineSpec { payer: id("payer"), unit: unit.clone(), place: place(), issuer: None };
    let here = ThisMachine { machine: MachineId(g.machine), machines: &g.folded.machine };
    let (line, batch) = core_line::open_line(&g.store.snapshot(), &here, &spec, id(&format!("{call} line"))).expect("a line opens");
    commit_rows(g, batch, 10);
    let here = ThisMachine { machine: MachineId(g.machine), machines: &g.folded.machine };
    let ask = HoldRequest { line, amount: 500, unit, held_for: HeldFor::Act(id(call)) };
    let HoldAnswer::Held { batch, hold } = core_line::hold(&g.store.snapshot(), &here, &ask, Cap::AtMost(10_000), None).expect("a hold") else {
        panic!("this machine is the issuer, so the hold is written here")
    };
    commit_rows(g, batch, 11);
    hold.hold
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

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn outcome_receipts(report: &EffectReport) -> Vec<&Receipt> {
    report.receipts.iter().filter(|r| r.end == ReceiptEnd::OutcomeRecorded).collect()
}

// ---------------------------------------------------------------------------------------------
// Bind and journal
// ---------------------------------------------------------------------------------------------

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
    let plan = CommitPlan { header: h, end: ReceiptEnd::IntentWritten, word: None, batch: again, arrived: Vec::new(), acts: Vec::new(), clear: Vec::new(), keep_answer: None };
    assert_eq!(commit::commit_at(&mut g, plan, times(101)).unwrap_err().word, crate::words::STALE);
    assert!(journal_with(&view, &header("empty", MAIL_SEND, Origin::Host), &[], None, &JournalFacts::default(), times(1)).is_err());
    assert_eq!(script.sends(), 0, "nothing leaves at the bind");
}

// ---------------------------------------------------------------------------------------------
// Send and record the outcome
// ---------------------------------------------------------------------------------------------

#[test]
fn ga_1_the_outcome_its_receipt_and_the_cleared_marker_are_one_commit() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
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
    let plan = CommitPlan { header: h, end: ReceiptEnd::IntentWritten, word: None, batch, arrived: Vec::new(), acts: Vec::new(), clear: Vec::new(), keep_answer: None };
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
    let plan = CommitPlan { header: h, end: ReceiptEnd::IntentWritten, word: None, batch, arrived: Vec::new(), acts: Vec::new(), clear: Vec::new(), keep_answer: None };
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
    let row = core_line::read_hold_row(&g.store.snapshot(), &hold).expect("the hold");
    assert_eq!(row.given_back, Some(core_line::NotHappened::SurelyNotSent));
    assert!(matches!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Failed { before_send: false, .. })));
    assert_eq!(script.sends(), 1);
}

// ---------------------------------------------------------------------------------------------
// Unknown: look it up; send again only what is idempotent; else ask once
// ---------------------------------------------------------------------------------------------

/// Old-fix property GA5: an uncertain send is retried only with proof that it was not delivered, declared idempotence, or one decision of the owner.
#[test]
fn ga_5_an_unknown_send_that_cannot_be_told_is_not_sent_again_and_the_owner_is_asked_once() {
    let script = Script::new().on_send(vec![SendOutcome::Unknown]).on_look_up(vec![LookUp::CannotTell]);
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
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
    use crate::{AuthorityInvalidation, AuthoritySnapshot, HomeLinkState};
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
    let snapshot = AuthoritySnapshot {
        state: HomeLinkState::Linked,
        home_term: 1,
        executor_epoch: 1,
        contact_generation: 1,
        account_epoch: 1,
        expires_at: None,
    };
    for cut in 0..5 {
        let port = Arc::new(Deferred::default());
        let mut g = policy_gate(&Script::new());
        g.set_authority_snapshot(snapshot);
        g.ports.outside.insert(SMTP, port.clone());
        journal_act(
            &mut g,
            &header("paused", MAIL_SEND, Origin::Host),
            &[request(b"create")],
            None,
            &JournalFacts::default(),
            100,
        );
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
                let next = setting(
                    &g,
                    person("owner"),
                    ACCOUNT_SENDERS,
                    sender_map(g.machine, 2),
                )
                .unwrap();
                commit_rows(&mut g, next, 201);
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
        if cut < 4 {
            assert_eq!(tick(&mut g, 202).look_ups, 1);
            assert_eq!(intent(&g, key("paused", 0)).state, IntentState::Unknown);
        }
        assert_eq!(*result.lock().unwrap(), [ReservationEnd::StartedUnknown]);
    }

    // The issuer succeeds, the request returns 401, and the forced renewal
    // loses authority just before replay. There must be no fourth write.
    struct Issuer(Arc<Script>);
    impl OutsidePort for Issuer {
        fn send(&self, act: Id, bytes: &[u8]) -> SendOutcome {
            let permit = SendPermit::current().unwrap();
            let outcome = permit
                .present(|| ScriptedPort(self.0.clone()).send(act, bytes))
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
    let placement = Placement::BearerRenewedByClient {
        issuer: Destination {
            host: "issuer.example".into(),
            subdomains: false,
        },
        path: "/token".into(),
        client: core_secret::renewal::RenewalClient::Public {
            id: "stand-in-client".into(),
        },
    };
    let record = core_secret::custody::put(
        &mut g.keystore,
        SecretValue::from_text(FAKE_KEY),
        PutAsk {
            place: place(),
            bindings: vec![binding("account")],
            placement,
            paid: false,
            by: PutBy::Owner(id("owner")),
            now: Moment(5),
        },
    )
    .unwrap()
    .record;
    let k = RowKey::by_id(TABLE_CUSTODY, record.id.0);
    commit_rows(
        &mut g,
        Batch::new().put(Draft::of(k, KIND_CUSTODY_RECORD, place(), &record)),
        6,
    );
    let mut request = request_with_secret(record.id, "account");
    request.safe_to_repeat = Some(true);
    journal_act(
        &mut g,
        &header("renew", MAIL_SEND, Origin::Host),
        &[request],
        None,
        &JournalFacts::default(),
        100,
    );
    let report = tick(&mut g, 200);
    assert_eq!(script.sends(), 3, "{:?}", report.refused);
    assert_eq!(intent(&g, key("renew", 0)).state, IntentState::Unknown);
}

#[test]
fn p04_durable_marker_before_first_byte_and_recovery_lookup() {
    use core_decls::secret::{RequestClass, RequestShape};
    use core_pack_api::PortCall;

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
    let buy = header("purchase", MAIL_SEND, Origin::Host);
    let pricing = (Name::new("mail.price"), Value::Int(7));
    let read = |g: &mut Gate, number, at| {
        Arc::make_mut(&mut g.tables)
            .requests
            .entry(MAIL)
            .or_default()
            .shapes
            .push(RequestShape {
                host: "smtp.example".into(),
                method: "POST".into(),
                path: "/search".into(),
                class: RequestClass::Pay,
            });
        let request = RequestFrame {
            host: "smtp.example".into(),
            method: "POST".into(),
            path: "/search".into(),
            ..Default::default()
        }
        .encode();
        let act = OfItsAct {
            hold: Some(hold),
            act_request: Some(id("stable")),
            pricing: Some(&pricing),
            ..Default::default()
        };
        let op = PortCall::new(SMTP, Name::new("mail.smtp.search"));
        read_outside_of_act(g, &buy, act, &op, number, &request, false, times(at)).map(|r| r.answer)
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Sent { answer: status_only() })); // card T12: no entry hears this outcome, so the answer's body left the intent with the outcome
    assert_eq!(hold_state(&g, &hold), HoldState::Spent);
    tick(&mut g, 2_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 1));
}

// ---------------------------------------------------------------------------------------------
// A crash after the intent (GA-9)
// ---------------------------------------------------------------------------------------------

/// Old-fix property GA7: the intent is journalled before the dispatch, and a missing outcome is never read as "not executed".
#[test]
fn ga_9_an_intent_found_after_a_crash_is_unknown_and_never_sent_by_itself() {
    let script = Script::new();
    let mut g = gate(&script);
    let hold = hold_for(&mut g, "act");
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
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
    journal_act(
        &mut g, &header("act", MAIL_SEND, Origin::Host), &[verifiable_request(b"hello")],
        None, &JournalFacts::default(), 100,
    );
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
    journal_act(
        &mut g, &header("act", MAIL_SEND, Origin::Host), &[verifiable_request(b"hello")],
        Some(hold), &JournalFacts::default(), 100,
    );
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[once], Some(hold), &JournalFacts::default(), 100);
    crash_after_start(&mut g, key("act", 0), 200);
    tick(&mut g, 1_000);
    assert_eq!((script.look_ups(), asks(&g)), (1, 0), "looked up once, and nobody is asked to send it again");
    assert_eq!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::NotConfirmed));
    assert_eq!(hold_state(&g, &hold), HoldState::Held, "LN-5: not confirmed is never zero and never given back");
    assert!(g.store.snapshot().markers(&crate::kinds::WORK_INTENT_OPEN).is_empty(), "nothing is owed");
    tick(&mut g, 2_000);
    assert_eq!(script.sends(), 0, "never sent again");
}

// ---------------------------------------------------------------------------------------------
// The copy, the fence, the port
// ---------------------------------------------------------------------------------------------

#[test]
fn ga_10_on_a_copy_that_has_not_joined_nothing_is_sent() {
    let script = Script::new();
    let mut g = gate_with(Some(&script), false);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
    let report = tick(&mut g, 1_000);
    assert_eq!(report.refused[0].word, crate::words::COPY_NOT_JOINED);
    assert!(report.receipts.is_empty(), "no try is made either");
    assert!(core_run::read_work(&g.store.snapshot(), key("act", 0).work()).is_none());
    assert_eq!((script.sends(), script.look_ups()), (0, 0));
}

#[test]
fn a_port_not_filled_here_is_reported_once_and_the_intent_is_left_as_it_is() {
    let mut g = gate_with(None, true);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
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

// ---------------------------------------------------------------------------------------------
// Secrets
// ---------------------------------------------------------------------------------------------

fn binding(account: &str) -> Binding {
    Binding { account: id(account), destination: Destination { host: "smtp.example".into(), subdomains: false }, purpose: MAIL_SEND }
}

/// A value put into custody, its record written as a row (the core's `secret.put` would).
fn kept_secret(g: &mut Gate) -> core_secret::SecretId {
    let ask = PutAsk { place: place(), bindings: vec![binding("account")], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(5) };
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request_with_secret(secret, "account")], None, &JournalFacts::default(), 100);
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request_with_secret(secret, "another account")], Some(hold), &JournalFacts::default(), 100);
    let report = tick(&mut g, 1_000);
    assert_eq!(report.refused[0].word, core_secret::words::BINDING_NOT_ON_RECORD);
    assert!(matches!(intent(&g, key("act", 0)).outcome, Some(IntentOutcome::Failed { before_send: true, .. })));
    assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
    assert!(core_run::read_work(&g.store.snapshot(), key("act", 0).work()).is_none(), "no try was made for it");
    assert_eq!(script.sends(), 0);
}

// ---------------------------------------------------------------------------------------------
// The bound answer; two requests of one act
// ---------------------------------------------------------------------------------------------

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
    journal_act(g, &header(call, MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), at);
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
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], None, &JournalFacts::default(), 100);
    g.ports.clock = Some(Arc::new(AdvancingClock(Mutex::new(1_000))));
    let report = tick(&mut g, 1_000);
    assert_eq!(script.sends(), 0, "nothing is sent under a fence that no longer stands");
    assert_eq!(report.fenced, vec![key("act", 0)]);
    assert!(report.refused.iter().any(|r| r.word == core_run::words::LEASE_OVER), "{:?}", report.refused);
}

fn open_disk_home(dir: &tempfile::TempDir, script: Option<&Arc<Script>>, at: u64) -> Gate {
    let mut ports = Ports::default();
    if let Some(s) = script {
        ports.outside.insert(SMTP, Arc::new(ScriptedPort(s.clone())));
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
    use crate::core_body::part_b::machine;
    use crate::open::{OpenArgs, Start, StoreAt};

    let mut peer = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(2))
        .start(Start::Joining)
        .first_person("Owner")
        .open()
        .unwrap();
    let mut call = |verb, args: Vec<u8>, at| {
        let call = CallId::of(&[&args]);
        let req = crate::CallReq {
            call,
            verb,
            presented: home.present_signing_key(call, times(at)).unwrap(),
            input: core_pack_api::ActInput {
                args,
                ..Default::default()
            }
            .encode(),
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        let crate::CallAnswer::Done { output, .. } = home.call(req, times(at)) else {
            panic!("pairing call failed");
        };
        output
    };
    let link = machine::ShowLinkArgs {
        reach: core_grant::Reach::Vault,
        answer: None,
        temporary: None,
    };
    let offer = call(machine::SHOW_LINK, postcard::to_allocvec(&link).unwrap(), 3);
    let answer = peer
        .answer_pairing(&postcard::from_bytes(&offer).unwrap(), times(4))
        .unwrap();
    call(machine::REDEEM, postcard::to_allocvec(&answer).unwrap(), 5);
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

fn reopen_started_mail(
    dir: &tempfile::TempDir,
    verb: Name,
    paired: bool,
    script: &Arc<Script>,
) -> (Gate, core_run::TryId) {
    let before = Arc::new(Script {
        in_flight: true,
        ..Script::default()
    });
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
    let done = intent(&g, k);
    assert_eq!(done.tries, 2);
    assert_eq!(done.state, IntentState::Closed);
    assert!(matches!(done.outcome, Some(IntentOutcome::Sent { .. })));
    assert!(done.ask.is_none() && done.again_by.is_none());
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
    let dir = tempfile::tempdir().expect("tempdir");
    let g = open_disk_home(&dir, None, 1);
    drop(g);

    let script = Script::new()
        .on_send(vec![
            SendOutcome::Unknown,
            SendOutcome::Sent {
                answer: framed(b"queued"),
            },
        ])
        .on_look_up(vec![LookUp::CannotTell]);
    let mut g = open_disk_home(&dir, Some(&script), 100);
    assert!(g.reconnected(), "reopened sole home is Ready");
    assert_eq!(g.reconnect_state().phase, crate::ReconnectPhase::Ready);

    let act = "p02_reopened_idem";
    journal_act(
        &mut g,
        &header(act, MAIL_SEND_IDEMPOTENT, Origin::Host),
        &[request(b"hello")],
        None,
        &JournalFacts::default(),
        150,
    );
    let first = tick(&mut g, 1_000);
    assert_eq!((script.sends(), script.look_ups()), (1, 1));
    assert_eq!(
        intent(&g, key(act, 0)).state,
        IntentState::IntentWritten,
        "current-boot idempotent send is not held back by wait_for_proof"
    );
    assert_eq!(asks(&g), 0);
    assert!(first.waiting.is_empty());

    let second = tick(&mut g, 2_000);
    assert_eq!(script.sends_under(id(act)), 2);
    let done = intent(&g, key(act, 0));
    assert_eq!(done.state, IntentState::Closed);
    assert_eq!(done.tries, 2);
    assert!(matches!(done.outcome, Some(IntentOutcome::Sent { .. })));
    assert_eq!(asks(&g), 0);
    assert!(second.waiting.is_empty());

    // A sole Home can also retry a send that was still running when it stopped.
    let old_act = "p02_pre_restart_idem";
    journal_act(
        &mut g,
        &header(old_act, MAIL_SEND_IDEMPOTENT, Origin::Host),
        &[request(b"before crash")],
        None,
        &JournalFacts::default(),
        2_100,
    );
    let old_here = core_run::Here {
        machine: MachineId(g.machine),
        copy: g.copy,
        now: Moment(2_200),
    };
    let old_holder = core_run::Holder::worker(MachineId(g.machine), id("sender"), g.boot);
    let new_work = core_run::NewWork {
        work: key(old_act, 0).work(),
        kind: WorkKind::new(KIND_SEND_WORK),
        place: place(),
        paid: false,
        named: [MachineId(g.machine)].into_iter().collect(),
        root: None,
        started_under: StartedUnder {
            act: id(old_act),
            grant: None,
        },
        parent: None,
    };
    let (_, batch) = core_run::enqueue_and_start(
        &g.store.snapshot(),
        &old_here,
        new_work,
        old_holder,
        SEND_LEASE_MS,
        true,
        None,
    )
    .expect("old boot started try");
    let mut old_row = intent(&g, key(old_act, 0));
    old_row.tries = 1;
    let put = super::step::put_intent(&g, &old_row).expect("put old intent");
    commit_rows(&mut g, batch.and(put), 2_200);

    // Also stage an idempotent act whose try closed as SEND_OUTCOME_UNKNOWN before restart.
    let closed_act = "p02_closed_before_restart";
    let pre_script = Script::new()
        .on_send(vec![SendOutcome::Unknown])
        .on_look_up(vec![LookUp::CannotTell]);
    g.ports
        .outside
        .insert(SMTP, Arc::new(ScriptedPort(pre_script.clone())));
    journal_act(
        &mut g,
        &header(closed_act, MAIL_SEND_IDEMPOTENT, Origin::Host),
        &[request(b"closed before restart")],
        None,
        &JournalFacts::default(),
        2_300,
    );
    tick(&mut g, 2_400);
    assert_eq!(pre_script.look_ups(), 1, "the closed try was already looked up");
    assert_eq!(intent(&g, key(closed_act, 0)).state, IntentState::IntentWritten);
    drop(g);

    let after_script = Script::new().on_look_up(vec![LookUp::CannotTell]);
    let mut g = open_disk_home(&dir, Some(&after_script), 3_000);
    assert!(g.reconnected());
    assert!(crate::open::sole_local_copy(&g));
    let seq_before_ticks = g.seq();
    let r1 = tick(&mut g, 3_100);
    assert!(g.seq() > seq_before_ticks);
    assert!(r1.refused.is_empty(), "{:?}", r1.refused);
    assert!(r1.waiting.is_empty());
    assert_eq!(after_script.sends(), 2);
    assert_eq!(after_script.look_ups(), 1, "only the interrupted try needs a lookup");
    assert_eq!(asks(&g), 0);
    for k in [key(old_act, 0), key(closed_act, 0)] {
        assert_eq!(after_script.sends_under(k.call.0), 1);
        let row = intent(&g, k);
        assert_eq!(row.state, IntentState::Closed);
        assert_eq!(row.tries, 2);
        assert!(row.ask.is_none() && row.again_by.is_none());
        assert!(matches!(row.outcome, Some(IntentOutcome::Sent { .. })));
    }
    assert_eq!(outcome_receipts(&r1).len(), 2);

    let seq_stable = g.seq();
    for at in [3_200, 3_300, 3_400] {
        let later = tick(&mut g, at);
        assert!(later.receipts.is_empty(), "no oscillation commits across ticks");
        assert_eq!(g.seq(), seq_stable);
    }
    assert_eq!(
        (after_script.sends(), after_script.look_ups(), asks(&g)),
        (2, 1, 0)
    );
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
        journal_act(
            &mut g,
            &header(label, MAIL_SEND, Origin::Host),
            &[verifiable_request(b"not there body")],
            None,
            &JournalFacts::default(),
            100,
        );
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
        let done = intent(&g, key(label, 0));
        assert_eq!(done.state, IntentState::Closed);
        assert_eq!(done.tries, 2);
        assert!(matches!(done.outcome, Some(IntentOutcome::Sent { .. })));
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

fn profile(g: &mut Gate, me: Id, made_with: crate::open::MadeWith) {
    let local = crate::open::LocalRow {
        storage: g.copy.storage,
        made_with,
        account: None,
        machine: Some(me),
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
    core_pack_api::ActInput {
        args: postcard::to_allocvec(args).unwrap(),
        ..Default::default()
    }
    .encode()
}

// Exercise the registered Setting and Check-in bodies with the lab's Grant fold.
fn run_body(g: &Gate, who: Holder, verb: Name, input: &[u8], at: u64) -> Result<Batch, Refusal> {
    let run = crate::core_body::all()
        .into_iter()
        .find(|v| v.decl.name == verb)
        .unwrap()
        .run;
    let view = g.store.snapshot();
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
        folded: &g.folded,
        tables: &g.tables,
        machine: g.machine,
        copy: g.copy,
        times: times(at),
        signer: None,
        large_bytes_of: &|key| view.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&view, key, field),
        live_held_of: &|row| core_pack::catalogue::live_held(&view, row),
        called_by: None,
        parent_fields: &[],
        grant_basis: core_decls::grant::GrantBasis::None,
        heard_rows: None,
        person_labels_of: &|person| crate::types::person_labels_of(&view, person),
    };
    run(&cx, &view, input, &facts).map(|answer| answer.batch)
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
    profile(&mut second, device, crate::open::MadeWith::Joining);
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
    let race = CommitPlan {
        header: phone.clone(),
        end: ReceiptEnd::IntentWritten,
        word: None,
        batch: competing,
        arrived: vec![],
        acts: vec![],
        clear: vec![],
        keep_answer: None,
    };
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
    journal_act(
        &mut g,
        &header("act", MAIL_SEND, Origin::Host),
        &[verifiable_request(b"send")],
        Some(hold),
        &JournalFacts::default(),
        100,
    );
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

fn answer_send(g: &Gate, asked: AskRef, decision: UnknownSendSettlement) -> Result<Batch, Refusal> {
    use crate::core_body::part_b::checkin::*;
    let answer = AnswerArgs {
        ask: asked.ask,
        reply: Reply::ApproveOnce,
        proof: ProofKind::ConfirmByHand,
        effect: asked.effect,
    };
    let input = input_of(&AnswerWithUnknownSendArgs {
        answer,
        grant_target: None,
        decision,
    });
    run_body(g, person("owner"), ANSWER, &input, 300)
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
    let bad = answer_send(&g, asked, attest(PersonId(id("stranger")))).unwrap_err();
    assert_eq!(bad.word, words::ARRIVAL_ATTESTATION_UNAUTHORIZED);
    balances(&g, hold, &script, (500, 0, 1));
    let decision = attest(owner());
    let answer = answer_send(&g, asked, decision).unwrap();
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
    assert!(answer_send(&g, asked, decision).unwrap().is_empty());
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
        let refused = answer_send(&g, ask, choice).unwrap_err();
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
    let answer = answer_send(&g, ask, choice).unwrap();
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
    journal_act(
        &mut g,
        &header("parked", MAIL_SEND, Origin::Host),
        &[request(b"parked")],
        Some(hold),
        &JournalFacts::default(),
        100,
    );
    tick(&mut g, 200);
    balances(&g, hold, &script, (500, 0, 0));
    let change = setting(
        &g,
        person("owner"),
        EFFECT_NOT_HERE_MAX_AGE_MS,
        Value::Int(50),
    )
    .unwrap();
    commit_rows(&mut g, change, 220);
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
    let answer = answer_send(&g, review, UnknownSendSettlement::VerifiedRetry).unwrap();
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

fn sender_map(machine: Id, epoch: i64) -> Value {
    let descriptor = Value::Map(
        [
            ("machine".into(), Value::Text(machine.to_hex())),
            ("epoch".into(), Value::Int(epoch)),
        ]
        .into(),
    );
    Value::Map([(id("ada").to_hex(), descriptor)].into())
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
    profile(&mut g, me, crate::open::MadeWith::OwnersKey);
    let journal_one = |g: &mut Gate, call, at| {
        journal_act(
            g,
            &header(call, MAIL_SEND, Origin::Host),
            &[request(b"hello")],
            None,
            &JournalFacts::default(),
            at,
        )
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


// ---------------------------------------------------------------------------------------------
// Move-in P03 fix-hold acceptance tests
// ---------------------------------------------------------------------------------------------

fn open_p03_pack_gate(
    decl: Declaration,
    body: Arc<dyn core_pack_api::CompiledBody + Send + Sync>,
    script: &Arc<Script>,
) -> Gate {
    use crate::open::{OpenArgs, Start, StoreAt};
    let mut ports = Ports::default();
    ports
        .outside
        .insert(SMTP, Arc::new(ScriptedPort(script.clone())));
    let mut g = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![decl.clone()],
        bodies: vec![body],
        ports,
        start: Start::OwnersKey,
        first_person: "Ann".into(),
        times: times(1_000),
    })
    .expect("in-memory vault opens");
    let vplace = crate::open::vault_place();
    let (_, batch) =
        core_pack::install(&g.store.snapshot(), &decl, vplace).expect("pack installs");
    let actor = Holder::machine(g.machine);
    let setup = |g: &mut Gate, batch: Batch, at: u64| {
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"p03-pack-setup", &at.to_le_bytes()]),
                verb: Name::new("test.p03_setup"),
                actor,
                for_whom: actor,
                place: vplace,
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_at(g, plan, times(at)).expect("setup commits");
    };
    setup(&mut g, batch, 1_100);
    let verdict = core_pack::Verdict {
        hash: decl.content_hash(),
        passed: true,
    };
    let batch = core_pack::record_verdict(&g.store.snapshot(), &decl.name, verdict, vplace)
        .expect("verdict lands");
    setup(&mut g, batch, 1_101);
    crate::open::rebuild_tables(&mut g, times(1_102)).expect("tables rebuild");
    g
}

fn call_as_owner(
    g: &mut Gate,
    call_name: &str,
    verb: Name,
    input: Vec<u8>,
    at: u64,
) -> crate::types::CallAnswer {
    let call = CallId::of(&[call_name.as_bytes()]);
    let req = crate::types::CallReq {
        call,
        verb,
        input,
        presented: g
            .present_signing_key(call, times(at))
            .expect("owner key signs"),
        for_whom: None,
        place: crate::open::vault_place(),
    };
    g.call(req, times(at))
}

#[test]
fn p03_two_nested_unbound_sends_in_one_outer_act_get_distinct_slots_and_replay_dedups() {
    use crate::call::FrozenOrigin;
    use crate::core_body::part_b::grant as grant_verbs;
    use crate::types::{CallAnswer, CarriedBy};
    use core_pack_api::{
        ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall,
        Pin, PortCall, PortOperation, Reach, Undo,
    };
    use std::collections::BTreeMap;

    const SEND_TWO: Name = Name::new("mail.send_two");
    const SMTP_SEND: Name = Name::new("mail.smtp.send");
    const SENT: Name = Name::new("mail.message_sent");

    let mut decl = Declaration::new(MAIL, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.effects = vec![EffectDecl {
        name: SENT,
        guarded: false,
    }];
    let mk_verb = |name: Name| {
        VerbDecl::write(
            name,
            Name::new("mail.message"),
            Name::new("mail.sent"),
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[SENT],
        )
    };
    decl.verbs = vec![mk_verb(MAIL_SEND).calling(SMTP, SMTP_SEND), mk_verb(SEND_TWO)];
    let mut op = PortOperation::new(
        SMTP_SEND,
        Reach::EffectOutside,
        Name::new("mail.message"),
        Name::new("mail.sent"),
    );
    op.look_up = true;
    decl.ports_offered =
        vec![PortDecl::new(SMTP, Name::new("mail.message"), Name::new("mail.sent")).with(op)];
    decl.requests.shapes = vec![core_decls::secret::RequestShape {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/send".into(),
        class: core_decls::secret::RequestClass::Send,
    }];

    struct TwoSendBody(Pin);
    impl CompiledBody for TwoSendBody {
        fn pin(&self) -> Pin {
            self.0.clone()
        }
        fn call(
            &self,
            name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if *name == SEND_TWO {
                for msg in ["first-msg", "second-msg"] {
                    match core.call_verb(&MAIL_SEND, &input_of(&msg.to_string())) {
                        InnerCall::Done(_) => {}
                        other => {
                            return Err(Refusal::new(
                                Name::new("test.unexpected_nested"),
                                format!("nested call failed: {other:?}"),
                            ));
                        }
                    }
                }
                return Ok(Answer {
                    output: b"sent-two".to_vec(),
                    ..Answer::default()
                });
            }
            let act_in: ActInput = postcard::from_bytes(input)
                .map_err(|_| Refusal::new(Name::new("mail.bad_input"), "bad frame"))?;
            let text: String = postcard::from_bytes(&act_in.args)
                .map_err(|_| Refusal::new(Name::new("mail.bad_input"), "bad text"))?;
            let req = RequestFrame {
                host: "smtp.example".into(),
                method: "POST".into(),
                path: "/send".into(),
                body: text.into_bytes(),
                ..RequestFrame::default()
            };
            let _ = core
                .call_port(&PortCall::new(SMTP, SMTP_SEND), &req.encode(), None)
                .journalled()?;
            Ok(Answer {
                output: b"queued".to_vec(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let script = Script::new();
    let mut g = open_p03_pack_gate(decl.clone(), Arc::new(TwoSendBody(decl.pin())), &script);
    let give = core_grant::fold::Give {
        holder: crate::judge::pack_holder(&MAIL),
        role: None,
        powers: [MAIL_SEND].into_iter().collect(),
        reach: core_grant::Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    assert!(matches!(
        call_as_owner(&mut g, "grant-mail", grant_verbs::GIVE, input_of(&give), 1_200),
        CallAnswer::Done { .. }
    ));

    // 1. One outer act makes TWO unbound `core.call_verb(&MAIL_SEND, ..)` calls: both reserve
    //    distinct obligation slots without OBLIGATION_CONFLICT and both send.
    let first_call = call_as_owner(&mut g, "outer-two", SEND_TWO, input_of(&()), 1_300);
    assert!(
        matches!(first_call, CallAnswer::Done { ref output, .. } if output == b"sent-two"),
        "expected Done, got {first_call:?}"
    );
    let view = g.store.snapshot();
    assert_eq!(view.scan(&crate::kinds::OBLIGATION, &[]).len(), 2);
    assert_eq!(view.scan(&crate::kinds::TABLE_INTENT, &[]).len(), 2);
    let report = g.tick(times(1_400), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(script.sends(), 2);

    // 2. Replaying the exact same outer act returns the kept answer and creates no new slots or sends.
    let replay = call_as_owner(&mut g, "outer-two", SEND_TWO, input_of(&()), 1_500);
    assert!(
        matches!(replay, CallAnswer::Done { ref output, .. } if output == b"sent-two"),
        "expected kept Done, got {replay:?}"
    );
    assert_eq!(g.store.snapshot().scan(&crate::kinds::OBLIGATION, &[]).len(), 2);
    assert_eq!(script.sends(), 2);

    // 3. Replaying the same outer CallId + ordinal 0 or 1 under another inner call id hits the same
    //    obligation slots (refused with OBLIGATION_CONFLICT).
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
        pin: decl.pin(),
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

#[test]
fn p03_sender_handoff_lets_in_flight_and_unknown_sends_finish_and_unstrands_unsent_slot() {
    let script = Script::new().on_look_up(vec![
        LookUp::Sent {
            answer: framed(b"late arrival"),
        },
        LookUp::CannotTell,
    ]);
    let mut g = policy_gate(&script);
    let me = g.machine;
    let phone = id("phone-epoch-2");
    profile(&mut g, me, crate::open::MadeWith::OwnersKey);

    // 1. Already-left Beside::Open send in epoch 1 (with hold).
    let hold_inflight = hold_for(&mut g, "inflight");
    journal_act(
        &mut g,
        &header("inflight", MAIL_SEND, Origin::Host),
        &[request(b"in flight")],
        Some(hold_inflight),
        &JournalFacts::default(),
        100,
    );
    let inflight_key = key("inflight", 0);
    script.hold_beside(inflight_key.sent_under());
    let r1 = tick(&mut g, 110);
    assert!(r1.waiting.contains(&inflight_key));
    assert_eq!(script.sends_under(inflight_key.sent_under()), 1);
    assert_eq!(hold_state(&g, &hold_inflight), HoldState::Held);

    // 2. Two already-left IntentState::Unknown sends in epoch 1 (one collects late success, one opens ask).
    let hold_late = hold_for(&mut g, "unknown-late");
    journal_act(
        &mut g,
        &header("unknown-late", MAIL_SEND, Origin::Host),
        &[verifiable_request(b"late")],
        Some(hold_late),
        &JournalFacts::default(),
        120,
    );
    let mut row_late = intent(&g, key("unknown-late", 0));
    row_late.state = IntentState::Unknown;
    row_late.tries = 1;
    commit_rows(&mut g, Batch::new().put(intent_draft(&row_late)), 121);

    let hold_ask = hold_for(&mut g, "unknown-ask");
    journal_act(
        &mut g,
        &header("unknown-ask", MAIL_SEND, Origin::Host),
        &[verifiable_request(b"ask")],
        Some(hold_ask),
        &JournalFacts::default(),
        122,
    );
    let mut row_ask = intent(&g, key("unknown-ask", 0));
    row_ask.state = IntentState::Unknown;
    row_ask.tries = 1;
    commit_rows(&mut g, Batch::new().put(intent_draft(&row_ask)), 123);

    // 3. Unsent intent (tries == 0) in epoch 1 with a Line hold and a shared Origin::Work slot.
    let work_origin = Origin::Work {
        pack: MAIL,
        work: id("shared-handoff-work"),
    };
    let hold_unsent = hold_for(&mut g, "unsent");
    journal_act(
        &mut g,
        &header("unsent", MAIL_SEND, work_origin.clone()),
        &[request(b"not yet sent")],
        Some(hold_unsent),
        &JournalFacts::default(),
        130,
    );
    let unsent_key = key("unsent", 0);
    let unsent_slot = intent(&g, unsent_key).reservation.unwrap().obligation.id;
    assert_eq!(hold_state(&g, &hold_unsent), HoldState::Held);

    // Bump gate.effect.account_senders to epoch 2 (another machine).
    let bump2 = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(phone, 2)).unwrap();
    commit_rows(&mut g, bump2, 150);

    // Tick after epoch 2 handoff:
    // - inflight stays waiting (Beside::Open) with no error;
    // - unknown-late collects LookUp::Sent and settles hold_late;
    // - unknown-ask opens an Owner ask (keeps hold_ask held);
    // - unsent reports SENDER_EPOCH_STALE, sends nothing, closes before_send=true, gives back hold_unsent,
    //   and deletes its unsent OBLIGATION slot.
    let r2 = tick(&mut g, 200);
    assert!(
        r2.refused
            .iter()
            .any(|r| r.word == words::SENDER_EPOCH_STALE),
        "expected SENDER_EPOCH_STALE in {:?}",
        r2.refused
    );
    assert!(r2.waiting.contains(&inflight_key));
    assert_eq!(intent(&g, key("unknown-late", 0)).state, IntentState::Closed);
    assert!(matches!(
        intent(&g, key("unknown-late", 0)).outcome,
        Some(IntentOutcome::Sent { .. })
    ));
    assert_eq!(hold_state(&g, &hold_late), HoldState::Spent);

    let ask_after = intent(&g, key("unknown-ask", 0));
    assert_eq!(ask_after.state, IntentState::Unknown);
    assert!(ask_after.ask.is_some());
    assert_eq!(hold_state(&g, &hold_ask), HoldState::Held);

    let unsent_after = intent(&g, unsent_key);
    assert_eq!(unsent_after.state, IntentState::Closed);
    assert!(matches!(
        unsent_after.outcome,
        Some(IntentOutcome::Failed {
            word,
            before_send: true,
            ..
        }) if word == words::SENDER_EPOCH_STALE
    ));
    assert_eq!(script.sends_under(unsent_key.sent_under()), 0);
    assert_eq!(hold_state(&g, &hold_unsent), HoldState::GivenBack);
    let unsent_line = core_line::read_hold(&g.store.snapshot(), &hold_unsent)
        .unwrap()
        .line;
    let unsent_count = core_line::read_line_count(&g.store.snapshot(), &unsent_line).unwrap();
    assert_eq!((unsent_count.held, unsent_count.spent), (0, 0));
    assert!(
        g.store
            .snapshot()
            .get(&RowKey::by_id(crate::kinds::OBLIGATION, unsent_slot))
            .is_none(),
        "unsent obligation slot must be deleted"
    );

    // Now the already-left Beside::Open send completes after epoch 2 and settles its hold.
    script.finish_beside(
        inflight_key.sent_under(),
        SendOutcome::Sent {
            answer: framed(b"finished after handoff"),
        },
    );
    let r3 = tick(&mut g, 250);
    assert!(r3.refused.is_empty(), "{:?}", r3.refused);
    assert_eq!(intent(&g, inflight_key).state, IntentState::Closed);
    assert!(matches!(
        intent(&g, inflight_key).outcome,
        Some(IntentOutcome::Sent { .. })
    ));
    assert_eq!(script.sends_under(inflight_key.sent_under()), 1);
    assert_eq!(hold_state(&g, &hold_inflight), HoldState::Spent);

    // New sender (epoch 3) can now reserve the freed obligation slot without OBLIGATION_CONFLICT and send.
    let bump3 = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(me, 3)).unwrap();
    commit_rows(&mut g, bump3, 280);
    let hold_retry = hold_for(&mut g, "retried");
    journal_act(
        &mut g,
        &header("retried", MAIL_SEND, work_origin),
        &[request(b"not yet sent")],
        Some(hold_retry),
        &JournalFacts::default(),
        290,
    );
    assert_eq!(
        intent(&g, key("retried", 0))
            .reservation
            .unwrap()
            .obligation
            .id,
        unsent_slot
    );
    let r4 = tick(&mut g, 300);
    assert!(r4.refused.is_empty(), "{:?}", r4.refused);
    assert_eq!(script.sends_under(key("retried", 0).sent_under()), 1);
    assert_eq!(hold_state(&g, &hold_retry), HoldState::Spent);
}

#[test]
fn p03_risky_reissue_of_bound_send_succeeds_after_original_marked_outgoing_row() {
    let outgoing_table = Name::new("mail.outgoing");
    let put_outgoing = |g: &mut Gate, tag: &str, body: &[u8], at: u64| -> (RowKey, Id) {
        let rk = RowKey::by_id(outgoing_table.clone(), id(tag));
        let draft = Draft::of(rk.clone(), outgoing_table.clone(), place(), &body.to_vec());
        commit_rows(g, Batch::new().put(draft), at);
        let rev = g.store.snapshot().get(&rk).unwrap().version();
        (rk, rev)
    };
    let bound_unknown = |script: &Arc<Script>, call_name: &str, out_tag: &str| {
        let mut g = policy_gate(script);
        let (rk, rev0) = put_outgoing(&mut g, out_tag, b"draft", 50);
        let hold = hold_for(&mut g, call_name);
        let mut send = verifiable_request(b"bound mail");
        send.bound = Some(core_pack_api::BoundEnvelope {
            row: rk.clone(),
            revision: rev0,
            recipients: Vec::new(),
            account: id("mailbox"),
            attachments: Vec::new(),
        });
        let h = header(call_name, MAIL_SEND, Origin::Host);
        let view = g.store.snapshot();
        // Original commit journals the intent AND marks the outgoing row `"sending"` in the same commit.
        let sending_draft = Draft::of(
            rk.clone(),
            outgoing_table.clone(),
            place(),
            &b"sending".to_vec(),
        );
        let batch = journal_with(
            &view,
            &h,
            &[send],
            Some(hold),
            &JournalFacts::default(),
            times(100),
        )
        .unwrap()
        .put(sending_draft);
        let plan = CommitPlan {
            header: h.clone(),
            end: ReceiptEnd::IntentWritten,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_call_at(&mut g, plan, times(100), id("bound req")).unwrap();
        assert_ne!(g.store.snapshot().get(&rk).unwrap().version(), rev0);
        crash_after_start(&mut g, key(call_name, 0), 150);
        tick(&mut g, 200);
        let ask = intent(&g, key(call_name, 0)).ask.expect("ask opened");
        (g, hold, rk, ask)
    };

    // 1. Happy path: original act marked outgoing row "sending"; risky reissue preserves bound_call
    //    and dispatches cleanly without ENVELOPE_CHANGED.
    let script = Script::new();
    let (mut g, hold, _rk, ask) = bound_unknown(&script, "orig-bound", "out-1");
    let fresh = id("reissue-bound-1");
    let choice = UnknownSendSettlement::RiskyReissue {
        acknowledged: true,
        new_obligation: fresh,
    };
    let ans = answer_send(&g, ask, choice).unwrap();
    commit_rows(&mut g, ans, 300);
    route_settled(&mut g, ask.ask, times(301)).unwrap().unwrap();
    let reissued_call = CallId::of(&[b"risky reissue", &fresh.to_stored()]);
    let reissued_key = IntentKey {
        call: reissued_call,
        number: 0,
    };
    assert_eq!(
        intent(&g, reissued_key).bound_call,
        Some(CallId(id("orig-bound")))
    );
    let r = tick(&mut g, 400);
    assert!(r.refused.is_empty(), "{:?}", r.refused);
    assert_eq!(script.sends_under(reissued_key.sent_under()), 1);
    assert!(matches!(
        intent(&g, reissued_key).outcome,
        Some(IntentOutcome::Sent { .. })
    ));
    balances(&g, hold, &script, (500, 500, 1));

    // 2. Third-party edit BEFORE reissue still blocks reissue with ENVELOPE_CHANGED (original.reissued stays None).
    let script2 = Script::new();
    let (mut g2, _hold2, rk2, ask2) = bound_unknown(&script2, "orig-bound-2", "out-2");
    let tamper = Draft::of(rk2.clone(), outgoing_table.clone(), place(), &b"tampered".to_vec());
    commit_rows(&mut g2, Batch::new().put(tamper), 250);
    let fresh2 = id("reissue-bound-2");
    let ans2 = answer_send(
        &g2,
        ask2,
        UnknownSendSettlement::RiskyReissue {
            acknowledged: true,
            new_obligation: fresh2,
        },
    )
    .unwrap();
    commit_rows(&mut g2, ans2, 300);
    let err2 = route_settled(&mut g2, ask2.ask, times(301))
        .unwrap()
        .unwrap_err();
    assert_eq!(err2.word, words::ENVELOPE_CHANGED);
    assert!(intent(&g2, key("orig-bound-2", 0)).reissued.is_none());
    assert_eq!(script2.sends(), 0);

    // 3. Third-party edit AFTER reissue, BEFORE dispatch still fails at dispatch with ENVELOPE_CHANGED.
    let script3 = Script::new();
    let (mut g3, hold3, rk3, ask3) = bound_unknown(&script3, "orig-bound-3", "out-3");
    let fresh3 = id("reissue-bound-3");
    let ans3 = answer_send(
        &g3,
        ask3,
        UnknownSendSettlement::RiskyReissue {
            acknowledged: true,
            new_obligation: fresh3,
        },
    )
    .unwrap();
    commit_rows(&mut g3, ans3, 300);
    route_settled(&mut g3, ask3.ask, times(301)).unwrap().unwrap();
    let reissued_call3 = CallId::of(&[b"risky reissue", &fresh3.to_stored()]);
    let reissued_key3 = IntentKey {
        call: reissued_call3,
        number: 0,
    };
    let tamper3 = Draft::of(rk3, outgoing_table, place(), &b"tampered-later".to_vec());
    commit_rows(&mut g3, Batch::new().put(tamper3), 350);
    let r3 = tick(&mut g3, 400);
    assert!(
        r3.refused
            .iter()
            .any(|r| r.word == words::ENVELOPE_CHANGED),
        "{:?}",
        r3.refused
    );
    assert_eq!(script3.sends(), 0);
    assert!(matches!(
        intent(&g3, reissued_key3).outcome,
        Some(IntentOutcome::Failed {
            word,
            before_send: true,
            ..
        }) if word == words::ENVELOPE_CHANGED
    ));
    balances(&g3, hold3, &script3, (500, 0, 0));
}

#[test]
fn p03_refused_unknown_send_decision_recovers_for_new_choice_and_holdless_reissue_works() {
    // (a) checkin.answer rejects unacknowledged and reused new_obligation without settling the ask,
    //     so the Owner can immediately submit a valid choice on the SAME open ask.
    let script = Script::new().on_send(vec![SendOutcome::Unknown]);
    let (mut g, hold, ask) = unknown_send(&script, false);
    let k = key("act", 0);
    let old_slot = intent(&g, k).reservation.unwrap().obligation.id;
    for bad in [
        UnknownSendSettlement::RiskyReissue {
            acknowledged: false,
            new_obligation: id("fresh-unused"),
        },
        UnknownSendSettlement::RiskyReissue {
            acknowledged: true,
            new_obligation: old_slot,
        },
    ] {
        let refused = answer_send(&g, ask, bad).unwrap_err();
        assert_eq!(refused.word, words::REISSUE_REQUIRES_NEW_OBLIGATION);
        assert_eq!(
            core_checkin::read_ask(&g.store.snapshot(), ask.ask)
                .unwrap()
                .0
                .state,
            AskState::Open
        );
    }
    let valid_choice = UnknownSendSettlement::ConfirmedArrived {
        attestation: owner(),
    };
    let ok_batch = answer_send(&g, ask, valid_choice).unwrap();
    commit_rows(&mut g, ok_batch, 300);
    route_settled(&mut g, ask.ask, times(301)).unwrap().unwrap();
    balances(&g, hold, &script, (0, 500, 1));

    // (b) Runtime SEND_OUTCOME_UNKNOWN refusal on plain ApproveOnce (VerifiedRetry) clears row.ask
    //     and WORK_SETTLED (keeping row.state == Unknown and Line hold intact), so the next tick
    //     opens a fresh ask and the Owner can settle via ConfirmedArrived, RiskyReissue, or LeaveUnresolved.
    for (idx, follow_up) in [
        UnknownSendSettlement::ConfirmedArrived {
            attestation: owner(),
        },
        UnknownSendSettlement::RiskyReissue {
            acknowledged: true,
            new_obligation: id("recovered-reissue"),
        },
        UnknownSendSettlement::LeaveUnresolved,
    ]
    .into_iter()
    .enumerate()
    {
        let script = Script::new()
            .on_send(vec![SendOutcome::Unknown])
            .on_look_up(vec![
                LookUp::CannotTell,
                LookUp::NotThere,
                LookUp::CannotTell,
            ]);
        let (mut g, hold, ask1) = unknown_send(&script, false);
        answer_ask(&mut g, ask1.ask, Reply::ApproveOnce, 300);
        let err = route_settled(&mut g, ask1.ask, times(301))
            .unwrap()
            .unwrap_err();
        assert_eq!(err.word, words::SEND_OUTCOME_UNKNOWN);
        let row = intent(&g, k);
        assert_eq!(row.state, IntentState::Unknown);
        assert!(row.ask.is_none());
        assert!(
            g.store
                .snapshot()
                .markers(&core_checkin::WORK_SETTLED)
                .into_iter()
                .all(|m| m.key != ask1.ask.0.to_stored())
        );
        balances(&g, hold, &script, (500, 0, 1));

        tick(&mut g, 350);
        let ask2 = intent(&g, k).ask.expect("fresh ask opened on next tick");
        assert_ne!(ask2.ask, ask1.ask);
        let reply = match follow_up {
            UnknownSendSettlement::LeaveUnresolved => Reply::Deny,
            _ => Reply::ApproveOnce,
        };
        let args = crate::core_body::part_b::checkin::AnswerWithUnknownSendArgs {
            answer: crate::core_body::part_b::checkin::AnswerArgs {
                ask: ask2.ask,
                reply,
                proof: ProofKind::ConfirmByHand,
                effect: ask2.effect,
            },
            grant_target: None,
            decision: follow_up,
        };
        let ans = run_body(
            &g,
            person("owner"),
            crate::core_body::part_b::checkin::ANSWER,
            &input_of(&args),
            360,
        )
        .unwrap();
        commit_rows(&mut g, ans, 360);
        route_settled(&mut g, ask2.ask, times(361))
            .unwrap()
            .unwrap();
        match idx {
            0 => {
                assert!(matches!(
                    intent(&g, k).outcome,
                    Some(IntentOutcome::Sent { .. })
                ));
                balances(&g, hold, &script, (0, 500, 1));
            }
            1 => {
                assert_eq!(intent(&g, k).reissued, Some(id("recovered-reissue")));
                balances(&g, hold, &script, (1000, 0, 1));
                tick(&mut g, 400);
                balances(&g, hold, &script, (500, 500, 2));
            }
            2 => {
                assert_eq!(intent(&g, k).outcome, Some(IntentOutcome::NotConfirmed));
                balances(&g, hold, &script, (500, 0, 1));
            }
            _ => unreachable!(),
        }
    }

    // (c) A send with hold: None succeeds on acknowledged RiskyReissue with a fresh obligation.
    let script_no_hold = Script::new().on_send(vec![SendOutcome::Unknown]);
    let mut g_no_hold = policy_gate(&script_no_hold);
    journal_act(
        &mut g_no_hold,
        &header("holdless", MAIL_SEND, Origin::Host),
        &[verifiable_request(b"no-hold")],
        None,
        &JournalFacts::default(),
        100,
    );
    tick(&mut g_no_hold, 200);
    let hk = key("holdless", 0);
    let h_ask = intent(&g_no_hold, hk).ask.expect("ask opened");
    let fresh_holdless = id("holdless-reissue");
    let ans = answer_send(
        &g_no_hold,
        h_ask,
        UnknownSendSettlement::RiskyReissue {
            acknowledged: true,
            new_obligation: fresh_holdless,
        },
    )
    .unwrap();
    commit_rows(&mut g_no_hold, ans, 300);
    route_settled(&mut g_no_hold, h_ask.ask, times(301))
        .unwrap()
        .unwrap();
    let reissued_call = CallId::of(&[b"risky reissue", &fresh_holdless.to_stored()]);
    let reissued_row = intent(
        &g_no_hold,
        IntentKey {
            call: reissued_call,
            number: 0,
        },
    );
    assert_eq!(reissued_row.hold, None);
    assert_eq!(
        g_no_hold
            .store
            .snapshot()
            .scan(&crate::kinds::OBLIGATION, &[])
            .len(),
        2
    );
    tick(&mut g_no_hold, 400);
    assert_eq!(script_no_hold.sends(), 2);
    assert!(
        g_no_hold
            .store
            .snapshot()
            .scan(&core_line::TABLE_HOLD, &[])
            .is_empty()
    );
}

#[test]
fn p03_paid_send_becoming_proposal_returns_line_hold_cleanly() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::types::CallAnswer;
    use core_pack_api::{
        ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, MoneyOut,
        PayerLine, Pin, PortCall, PortOperation, Quote, Reach, Undo,
    };

    // (a) Direct journal path on a non-sender machine with a reserved Line hold returns the hold
    //     atomically in the proposal commit while keeping the PROPOSAL row intact.
    let script = Script::new();
    let mut g = policy_gate(&script);
    let me = g.machine;
    let phone = id("sender-phone");
    profile(&mut g, me, crate::open::MadeWith::OwnersKey);
    let bump = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(phone, 2)).unwrap();
    commit_rows(&mut g, bump, 20);
    let hold = hold_for(&mut g, "paid-proposal");
    let line = core_line::read_hold(&g.store.snapshot(), &hold)
        .unwrap()
        .line;
    assert_eq!(hold_state(&g, &hold), HoldState::Held);
    assert_eq!(
        core_line::read_line_count(&g.store.snapshot(), &line)
            .unwrap()
            .held,
        500
    );
    journal_act(
        &mut g,
        &header("paid-proposal", MAIL_SEND, Origin::Host),
        &[request(b"paid proposal body")],
        Some(hold),
        &JournalFacts::default(),
        100,
    );
    let view = g.store.snapshot();
    assert_eq!(view.scan(&crate::kinds::PROPOSAL, &[]).len(), 1);
    assert!(view.scan(&crate::kinds::TABLE_INTENT, &[]).is_empty());
    assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
    let count = core_line::read_line_count(&view, &line).unwrap();
    assert_eq!((count.held, count.spent), (0, 0));
    assert_eq!(script.sends(), 0);

    // (b) Full Gate::call path for a paid outbound verb becoming a PROPOSAL on a non-sender machine.
    const PAID_SEND: Name = Name::new("mail.paid_send");
    const SMTP_SEND: Name = Name::new("mail.smtp.send");
    const SENT: Name = Name::new("mail.message_sent");
    const USD: Name = Name::new("usd");

    let mut decl = Declaration::new(MAIL, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.effects = vec![EffectDecl {
        name: SENT,
        guarded: false,
    }];
    let mut paid = VerbDecl::write(
        PAID_SEND,
        Name::new("mail.message"),
        Name::new("mail.sent"),
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[SENT],
    )
    .calling(SMTP, SMTP_SEND);
    paid.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    paid.money = Some(MoneyOut {
        quote: Quote::Input { unit: USD },
        payer: PayerLine::Input,
    });
    decl.verbs = vec![paid];
    let op = PortOperation::new(
        SMTP_SEND,
        Reach::EffectOutside,
        Name::new("mail.message"),
        Name::new("mail.sent"),
    );
    decl.ports_offered =
        vec![PortDecl::new(SMTP, Name::new("mail.message"), Name::new("mail.sent")).with(op)];
    decl.requests.shapes = vec![core_decls::secret::RequestShape {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/send".into(),
        class: core_decls::secret::RequestClass::Send,
    }];

    struct PaidBody(Pin);
    impl CompiledBody for PaidBody {
        fn pin(&self) -> Pin {
            self.0.clone()
        }
        fn call(
            &self,
            _name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let req = RequestFrame {
                host: "smtp.example".into(),
                method: "POST".into(),
                path: "/send".into(),
                body: b"paid via call".to_vec(),
                ..RequestFrame::default()
            };
            let _ = core
                .call_port(&PortCall::new(SMTP, SMTP_SEND), &req.encode(), None)
                .journalled()?;
            Ok(Answer {
                output: b"proposed".to_vec(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let call_script = Script::new();
    let mut cg = open_p03_pack_gate(decl.clone(), Arc::new(PaidBody(decl.pin())), &call_script);
    let ann = cg.first_person().expect("first person");
    let vplace = crate::open::vault_place();
    let here = ThisMachine {
        machine: MachineId(cg.machine),
        machines: &cg.folded.machine,
    };
    let (call_line, line_batch) = core_line::open_line(
        &cg.store.snapshot(),
        &here,
        &LineSpec {
            payer: ann.0,
            unit: Unit::new(UnitClass::Cash, USD),
            place: vplace,
            issuer: None,
        },
        id("call-paid-line"),
    )
    .expect("line opens");
    let actor = Holder::machine(cg.machine);
    commit::commit_at(
        &mut cg,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"open-paid-line"]),
                verb: Name::new("test.open_line"),
                actor,
                for_whom: actor,
                place: vplace,
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: line_batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        },
        times(1_200),
    )
    .expect("line commits");

    // Reassign Ann's account sender to another machine so cg is a non-sender machine.
    let desc = Value::Map(
        [
            ("machine".into(), Value::Text(phone.to_hex())),
            ("epoch".into(), Value::Int(2)),
        ]
        .into(),
    );
    let senders_val = Value::Map([(ann.0.to_hex(), desc)].into());
    let set_args = SlotValue {
        key: ACCOUNT_SENDERS,
        place: core_setting::SettingPlace::Vault,
        value: senders_val,
    };
    assert!(matches!(
        call_as_owner(&mut cg, "set-sender", SET, input_of(&set_args), 1_250),
        CallAnswer::Done { .. }
    ));

    let paid_input = ActInput {
        payer: Some(call_line.0),
        amount: Some(500),
        args: postcard::to_allocvec(&()).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let ans = call_as_owner(&mut cg, "call-paid-proposal", PAID_SEND, paid_input, 1_300);
    assert!(
        matches!(ans, CallAnswer::Done { .. }),
        "expected Done proposal commit, got {ans:?}"
    );
    let snap = cg.store.snapshot();
    assert_eq!(snap.scan(&crate::kinds::PROPOSAL, &[]).len(), 1);
    assert!(snap.scan(&crate::kinds::TABLE_INTENT, &[]).is_empty());
    let call_hold = HeldFor::Act(CallId::of(&[b"call-paid-proposal"]).0).hold_id();
    assert_eq!(
        core_line::read_hold(&snap, &call_hold).unwrap().state,
        HoldState::GivenBack
    );
    let call_count = core_line::read_line_count(&snap, &call_line).unwrap();
    assert_eq!((call_count.held, call_count.spent), (0, 0));
    assert_eq!(call_script.sends(), 0);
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
        journal_act(
            &mut g,
            &header(call, MAIL_SEND, Origin::Host),
            &[verifiable_request(b"once")],
            None,
            &JournalFacts::default(),
            100,
        );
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
    let me = g.machine;
    let phone = id("phone-parked-epoch-2");
    profile(&mut g, me, crate::open::MadeWith::OwnersKey);

    let port = g.ports.outside.remove(&SMTP).expect("smtp port installed");
    let work_origin = Origin::Work {
        pack: MAIL,
        work: id("parked-handoff-work"),
    };
    let hold = hold_for(&mut g, "parked-unsent");
    journal_act(
        &mut g,
        &header("parked-unsent", MAIL_SEND, work_origin.clone()),
        &[request(b"parked unsent body")],
        Some(hold),
        &JournalFacts::default(),
        100,
    );
    let k = key("parked-unsent", 0);
    let slot_id = intent(&g, k).reservation.unwrap().obligation.id;

    // Park the unsent intent via `not_here` (tries == 0, work == None).
    let r1 = tick(&mut g, 200);
    assert_eq!(r1.not_here, vec![k]);
    let parked = intent(&g, k);
    assert!(parked.not_here_reported);
    assert_eq!(parked.not_here_since, Some(Moment(200)));
    assert_eq!(parked.tries, 0);
    assert!(core_run::read_work(&g.store.snapshot(), k.work()).is_none());

    // Configure a short max parked age and hand sender authority off to epoch 2.
    let age_set = setting(
        &g,
        person("owner"),
        EFFECT_NOT_HERE_MAX_AGE_MS,
        Value::Int(50),
    )
    .unwrap();
    commit_rows(&mut g, age_set, 220);
    let bump2 = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(phone, 2)).unwrap();
    commit_rows(&mut g, bump2, 230);

    // Restore port and advance time past `max_parked_age` (age = 60 > 50).
    g.ports.outside.insert(SMTP, port);
    let r2 = tick(&mut g, 260);
    assert!(
        r2.refused
            .iter()
            .any(|r| r.word == words::SENDER_EPOCH_STALE),
        "expected SENDER_EPOCH_STALE, got {:?}",
        r2.refused
    );
    assert!(
        !r2.refused
            .iter()
            .any(|r| r.word == words::STALE_NOT_HERE_REVIEW),
        "stale_review must not run after sender handoff: {:?}",
        r2.refused
    );
    assert_eq!(asks(&g), 0);

    let closed = intent(&g, k);
    assert_eq!(closed.state, IntentState::Closed);
    assert!(!closed.not_here_reported);
    assert_eq!(closed.not_here_since, None);
    assert!(matches!(
        closed.outcome,
        Some(IntentOutcome::Failed {
            word,
            before_send: true,
            ..
        }) if word == words::SENDER_EPOCH_STALE
    ));
    assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
    balances(&g, hold, &script, (0, 0, 0));
    assert!(
        g.store
            .snapshot()
            .get(&RowKey::by_id(crate::kinds::OBLIGATION, slot_id))
            .is_none(),
        "unsent OBLIGATION slot must be freed for the new sender"
    );

    // New sender (epoch 3) can cleanly reserve the same obligation slot and dispatch.
    let bump3 = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(me, 3)).unwrap();
    commit_rows(&mut g, bump3, 280);
    let hold2 = hold_for(&mut g, "parked-new-sender");
    journal_act(
        &mut g,
        &header("parked-new-sender", MAIL_SEND, work_origin),
        &[request(b"parked unsent body")],
        Some(hold2),
        &JournalFacts::default(),
        290,
    );
    assert_eq!(
        intent(&g, key("parked-new-sender", 0))
            .reservation
            .unwrap()
            .obligation
            .id,
        slot_id
    );
    let r3 = tick(&mut g, 300);
    assert!(r3.refused.is_empty(), "{:?}", r3.refused);
    assert_eq!(hold_state(&g, &hold2), HoldState::Spent);
    balances(&g, hold2, &script, (0, 500, 1));
}

#[test]
fn p03_verified_not_there_retry_handoff_while_ready_or_claimed_gives_back_hold() {
    let phone = id("phone-retry-epoch-2");

    // 1. Both TryState::Ready and TryState::Claimed on try 2, comparing verified-absent retry
    //    (`VerifiedNotThere` / `SEND_NOT_THERE`) vs unverified idempotent retry (`CannotTell`).
    for (verified, claim_try2) in [(true, false), (true, true), (false, false), (false, true)] {
        let script = if verified {
            Script::new()
                .on_send(vec![SendOutcome::Unknown])
                .on_look_up(vec![verified_miss()])
        } else {
            Script::new()
                .on_send(vec![SendOutcome::Unknown])
                .on_look_up(vec![LookUp::CannotTell])
        };
        let mut g = policy_gate(&script);
        let me = g.machine;
        profile(&mut g, me, crate::open::MadeWith::OwnersKey);
        let hold = hold_for(&mut g, "act");
        let req = if verified {
            verifiable_request(b"verified-retry")
        } else {
            OutsideRequest {
                safe_to_repeat: Some(true),
                ..verifiable_request(b"unverified-idempotent-retry")
            }
        };
        journal_act(
            &mut g,
            &header("act", MAIL_SEND, Origin::Host),
            &[req],
            Some(hold),
            &JournalFacts::default(),
            100,
        );
        let k = key("act", 0);

        // Try 1 runs, ends Unknown, look_up returns to IntentWritten (stops because sent_now).
        tick(&mut g, 200);
        let mid = intent(&g, k);
        assert_eq!(mid.state, IntentState::IntentWritten);
        assert_eq!(mid.tries, 1);
        assert_eq!(mid.last_try_verified_not_there, verified);
        assert_eq!(script.sends(), 1);
        assert_eq!(hold_state(&g, &hold), HoldState::Held);

        // Queue try 2 as Ready (and optionally Claimed by this gate's worker) before handoff.
        let here = core_run::Here {
            machine: MachineId(g.machine),
            copy: g.copy,
            now: Moment(210),
        };
        let (try2, next_batch) = core_run::next_try(
            &g.store.snapshot(),
            &here,
            k.work(),
            core_run::Asker::Person(id("ada")),
        )
        .expect("next_try creates Ready try 2");
        commit_rows(&mut g, next_batch, 210);
        assert_eq!(
            core_run::read_try(&g.store.snapshot(), try2)
                .unwrap()
                .state(),
            TryState::Ready
        );
        if claim_try2 {
            let worker = core_run::Holder::worker(
                MachineId(g.machine),
                Id::of(rows::PURPOSE_SENDER, &[b"gate.effect"]),
                g.boot,
            );
            let hold_row = core_line::read_hold(&g.store.snapshot(), &hold);
            let claim_batch = core_run::claim_under_grant(
                &g.store.snapshot(),
                &here,
                try2,
                worker,
                SEND_LEASE_MS,
                true,
                hold_row.as_ref(),
            )
            .expect("claim try 2");
            commit_rows(&mut g, claim_batch, 215);
            assert_eq!(
                core_run::read_try(&g.store.snapshot(), try2)
                    .unwrap()
                    .state(),
                TryState::Claimed
            );
        }

        // Hand off sender authority to epoch 2 before try 2 starts.
        let bump2 = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(phone, 2)).unwrap();
        commit_rows(&mut g, bump2, 220);

        let r = tick(&mut g, 250);
        assert!(
            r.refused.iter().any(|r| r.word == words::SENDER_EPOCH_STALE),
            "verified={verified} claim={claim_try2}: expected SENDER_EPOCH_STALE, got {:?}",
            r.refused
        );
        let done = intent(&g, k);
        assert_eq!(done.state, IntentState::Closed);
        assert!(!done.last_try_verified_not_there);
        if verified {
            assert!(
                matches!(
                    &done.outcome,
                    Some(IntentOutcome::Failed {
                        word,
                        before_send: true,
                        ..
                    }) if *word == words::SENDER_EPOCH_STALE
                ),
                "verified={verified} claim={claim_try2}: got {:?}",
                done.outcome
            );
            assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
            balances(&g, hold, &script, (0, 0, 1));
        } else {
            assert_eq!(done.outcome, Some(IntentOutcome::NotConfirmed));
            assert_eq!(hold_state(&g, &hold), HoldState::Held);
            balances(&g, hold, &script, (500, 0, 1));
        }
    }

    // 2. Also prove `settle_unknown(VerifiedRetry)` sets `last_try_verified_not_there = true`, so
    //    a sender handoff while try 2 is Ready returns the Line hold cleanly.
    let script = Script::new()
        .on_send(vec![SendOutcome::Unknown])
        .on_look_up(vec![LookUp::CannotTell, verified_miss()]);
    let (mut g, hold, ask1) = unknown_send(&script, false);
    let me = g.machine;
    profile(&mut g, me, crate::open::MadeWith::OwnersKey);
    let k = key("act", 0);
    let ans = answer_send(&g, ask1, UnknownSendSettlement::VerifiedRetry).unwrap();
    commit_rows(&mut g, ans, 300);
    route_settled(&mut g, ask1.ask, times(301))
        .unwrap()
        .unwrap();
    let after_settle = intent(&g, k);
    assert_eq!(after_settle.state, IntentState::IntentWritten);
    assert!(after_settle.last_try_verified_not_there);

    let here = core_run::Here {
        machine: MachineId(g.machine),
        copy: g.copy,
        now: Moment(310),
    };
    let (try2, next_batch) = core_run::next_try_after_unknown(
        &g.store.snapshot(),
        &here,
        k.work(),
        core_run::AfterUnknown::PersonAnswered {
            ask: ask1.ask.0,
            owner: owner().0,
        },
        SEND_LEASE_MS,
    )
    .expect("next_try_after_unknown creates Ready try 2");
    commit_rows(&mut g, next_batch, 310);
    assert_eq!(
        core_run::read_try(&g.store.snapshot(), try2)
            .unwrap()
            .state(),
        TryState::Ready
    );
    let bump2 = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(phone, 2)).unwrap();
    commit_rows(&mut g, bump2, 320);
    let r = tick(&mut g, 350);
    assert!(r.refused.iter().any(|r| r.word == words::SENDER_EPOCH_STALE));
    assert_eq!(hold_state(&g, &hold), HoldState::GivenBack);
    balances(&g, hold, &script, (0, 0, 1));
}

#[test]
fn p03_settle_unknown_recovers_ask_on_sender_epoch_stale_and_envelope_changed() {
    use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, AnswerWithUnknownSendArgs};

    let answer_with = |g: &Gate, ask: AskRef, decision: UnknownSendSettlement, at: u64| {
        let reply = match decision {
            UnknownSendSettlement::LeaveUnresolved => Reply::Deny,
            _ => Reply::ApproveOnce,
        };
        let args = AnswerWithUnknownSendArgs {
            answer: AnswerArgs {
                ask: ask.ask,
                reply,
                proof: ProofKind::ConfirmByHand,
                effect: ask.effect,
            },
            grant_target: None,
            decision,
        };
        run_body(g, person("owner"), ANSWER, &input_of(&args), at).unwrap()
    };

    // (a) Sender epoch handoff refuses VerifiedRetry and RiskyReissue with SENDER_EPOCH_STALE
    //     AND recovers row.ask + WORK_SETTLED so the Owner can settle on the next ask via
    //     ConfirmedArrived or LeaveUnresolved.
    let phone = id("phone-settle-epoch-2");
    for (initial, follow_up, expect_sent) in [
        (
            UnknownSendSettlement::VerifiedRetry,
            UnknownSendSettlement::ConfirmedArrived {
                attestation: owner(),
            },
            true,
        ),
        (
            UnknownSendSettlement::RiskyReissue {
                acknowledged: true,
                new_obligation: id("reissue-after-handoff"),
            },
            UnknownSendSettlement::LeaveUnresolved,
            false,
        ),
    ] {
        let script = Script::new()
            .on_send(vec![SendOutcome::Unknown])
            .on_look_up(vec![LookUp::CannotTell, LookUp::CannotTell]);
        let (mut g, hold, ask1) = unknown_send(&script, false);
        let me = g.machine;
        profile(&mut g, me, crate::open::MadeWith::OwnersKey);
        let k = key("act", 0);

        let bump2 = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(phone, 2)).unwrap();
        commit_rows(&mut g, bump2, 250);

        let ans1 = answer_send(&g, ask1, initial).unwrap();
        commit_rows(&mut g, ans1, 300);
        let err = route_settled(&mut g, ask1.ask, times(301))
            .unwrap()
            .unwrap_err();
        assert_eq!(err.word, words::SENDER_EPOCH_STALE);

        let recovered = intent(&g, k);
        assert_eq!(recovered.state, IntentState::Unknown);
        assert!(recovered.ask.is_none());
        assert_eq!(recovered.ask_round, 1);
        assert!(
            g.store
                .snapshot()
                .markers(&core_checkin::WORK_SETTLED)
                .into_iter()
                .all(|m| m.key != ask1.ask.0.to_stored()),
            "WORK_SETTLED must be cleared on SENDER_EPOCH_STALE recovery"
        );
        balances(&g, hold, &script, (500, 0, 1));

        tick(&mut g, 350);
        let ask2 = intent(&g, k).ask.expect("fresh ask opened on next tick");
        assert_ne!(ask2.ask, ask1.ask);
        let ans2 = answer_with(&g, ask2, follow_up, 360);
        commit_rows(&mut g, ans2, 360);
        route_settled(&mut g, ask2.ask, times(361))
            .unwrap()
            .unwrap();
        if expect_sent {
            assert!(matches!(
                intent(&g, k).outcome,
                Some(IntentOutcome::Sent { .. })
            ));
            balances(&g, hold, &script, (0, 500, 1));
        } else {
            assert_eq!(intent(&g, k).outcome, Some(IntentOutcome::NotConfirmed));
            balances(&g, hold, &script, (500, 0, 1));
        }
    }

    // (b) Third-party edit to a bound outgoing row refuses RiskyReissue with ENVELOPE_CHANGED
    //     AND recovers row.ask + WORK_SETTLED so the Owner can open a fresh ask and settle via
    //     LeaveUnresolved or ConfirmedArrived.
    let outgoing_table = Name::new("mail.outgoing");
    for (idx, follow_up) in [
        UnknownSendSettlement::LeaveUnresolved,
        UnknownSendSettlement::ConfirmedArrived {
            attestation: owner(),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let script = Script::new().on_look_up(vec![LookUp::CannotTell, LookUp::CannotTell]);
        let mut g = policy_gate(&script);
        let call_name = if idx == 0 {
            "bound-recover-leave"
        } else {
            "bound-recover-arrived"
        };
        let rk = RowKey::by_id(outgoing_table.clone(), id(call_name));
        commit_rows(
            &mut g,
            Batch::new().put(Draft::of(
                rk.clone(),
                outgoing_table.clone(),
                place(),
                &b"draft".to_vec(),
            )),
            50,
        );
        let rev0 = g.store.snapshot().get(&rk).unwrap().version();
        let hold = hold_for(&mut g, call_name);
        let mut send = verifiable_request(b"bound body");
        send.bound = Some(core_pack_api::BoundEnvelope {
            row: rk.clone(),
            revision: rev0,
            recipients: Vec::new(),
            account: id("mailbox"),
            attachments: Vec::new(),
        });
        journal_act(
            &mut g,
            &header(call_name, MAIL_SEND, Origin::Host),
            &[send],
            Some(hold),
            &JournalFacts::default(),
            100,
        );
        let k = key(call_name, 0);
        crash_after_start(&mut g, k, 150);
        tick(&mut g, 200);
        let ask1 = intent(&g, k).ask.expect("initial ask opened");

        // Third-party edit tampers with the bound outgoing row before reissue.
        commit_rows(
            &mut g,
            Batch::new().put(Draft::of(
                rk,
                outgoing_table.clone(),
                place(),
                &b"third-party-edit".to_vec(),
            )),
            250,
        );
        let ans1 = answer_send(
            &g,
            ask1,
            UnknownSendSettlement::RiskyReissue {
                acknowledged: true,
                new_obligation: id(&format!("fresh-bound-{idx}")),
            },
        )
        .unwrap();
        commit_rows(&mut g, ans1, 300);
        let err = route_settled(&mut g, ask1.ask, times(301))
            .unwrap()
            .unwrap_err();
        assert_eq!(err.word, words::ENVELOPE_CHANGED);

        let recovered = intent(&g, k);
        assert_eq!(recovered.state, IntentState::Unknown);
        assert!(recovered.ask.is_none());
        assert!(recovered.reissued.is_none());
        assert_eq!(recovered.ask_round, 1);
        assert!(
            g.store
                .snapshot()
                .markers(&core_checkin::WORK_SETTLED)
                .into_iter()
                .all(|m| m.key != ask1.ask.0.to_stored()),
            "WORK_SETTLED must be cleared on ENVELOPE_CHANGED recovery"
        );
        balances(&g, hold, &script, (500, 0, 0));

        tick(&mut g, 350);
        let ask2 = intent(&g, k).ask.expect("fresh ask opened on next tick");
        assert_ne!(ask2.ask, ask1.ask);
        let ans2 = answer_with(&g, ask2, follow_up, 360);
        commit_rows(&mut g, ans2, 360);
        route_settled(&mut g, ask2.ask, times(361))
            .unwrap()
            .unwrap();
        if idx == 0 {
            assert_eq!(intent(&g, k).outcome, Some(IntentOutcome::NotConfirmed));
            balances(&g, hold, &script, (500, 0, 0));
        } else {
            assert!(matches!(
                intent(&g, k).outcome,
                Some(IntentOutcome::Sent { .. })
            ));
            balances(&g, hold, &script, (0, 500, 0));
        }
    }
}

#[test]
fn p03_proposal_hold_settles_paid_read_and_skips_metered_hold_without_desync() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::meter::{
        End as MeterEnd, Mode as MeterMode, Quote as MeterQuote, Stage as MeterStage,
    };
    use crate::types::{CallAnswer, CallReq};
    use core_decls::secret::{RequestClass, RequestShape};
    use core_line::IssuerRequest;
    use core_pack_api::{
        ActContext, ActInput, Answer, CompiledBody, CoreCalls, Cost, FarAnswer, HookOutcome,
        HookPoint, MoneyOut, PayerLine, Pin, PortCall, PortOperation, Quote, Reach, Undo,
    };

    let phone = id("sender-phone-proposal");

    // (a1) Direct journal_with path: act made a paid read outside (may_have_paid == true,
    //      paid_charge == Some(7)), then its outbound send becomes a PROPOSAL on a non-sender
    //      machine -> hold is settled at 7 (never given back/refunded).
    let direct_script = Script::new().on_send(vec![SendOutcome::Sent {
        answer: FarAnswer {
            status: 200,
            body: b"paid-lookup".to_vec(),
            ..Default::default()
        }
        .encode(),
    }]);
    let mut g = policy_gate(&direct_script);
    let mut tables = (*g.tables).clone();
    tables.requests.entry(MAIL).or_default().shapes.push(RequestShape {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/search".into(),
        class: RequestClass::Pay,
    });
    g.tables = Arc::new(tables);
    let me = g.machine;
    profile(&mut g, me, crate::open::MadeWith::OwnersKey);
    let direct_hold = hold_for(&mut g, "direct-paid-proposal");
    let direct_line = core_line::read_hold(&g.store.snapshot(), &direct_hold)
        .unwrap()
        .line;
    let direct_header = header("direct-paid-proposal", MAIL_SEND, Origin::Host);
    let search_req = RequestFrame {
        host: "smtp.example".into(),
        method: "POST".into(),
        path: "/search".into(),
        body: b"query".to_vec(),
        ..RequestFrame::default()
    }
    .encode();
    let paid_read = read_outside_of_act(
        &mut g,
        &direct_header,
        OfItsAct {
            hold: Some(direct_hold),
            ..OfItsAct::default()
        },
        &PortCall::new(SMTP, Name::new("mail.smtp.search")),
        0,
        &search_req,
        false,
        times(90),
    )
    .expect("paid read succeeds");
    assert!(paid_read.paid);
    assert!(may_have_paid(&g.store.snapshot(), &direct_header.call));
    // Hand sender authority off to epoch 2 after the paid read committed.
    let bump = setting(&g, person("owner"), ACCOUNT_SENDERS, sender_map(phone, 2)).unwrap();
    commit_rows(&mut g, bump, 95);
    journal_act(
        &mut g,
        &direct_header,
        &[request(b"direct outbound proposal")],
        Some(direct_hold),
        &JournalFacts {
            paid_charge: Some(7),
            ..JournalFacts::default()
        },
        100,
    );
    let direct_snap = g.store.snapshot();
    assert_eq!(direct_snap.scan(&crate::kinds::PROPOSAL, &[]).len(), 1);
    assert!(direct_snap.scan(&crate::kinds::TABLE_INTENT, &[]).is_empty());
    let settled_hold = core_line::read_hold_row(&direct_snap, &direct_hold).unwrap();
    assert_eq!(settled_hold.stage, core_line::HoldStage::Spent);
    assert_eq!(settled_hold.charged, 7);
    assert_eq!(settled_hold.reported, Some(7));
    let direct_count = core_line::read_line_count(&direct_snap, &direct_line).unwrap();
    assert_eq!((direct_count.held, direct_count.spent), (0, 7));
    assert_eq!(direct_script.sends(), 1);

    // (a2) & (b) Full Gate::call + Gate::call_metered paths on a non-sender machine.
    const PAID_READ_AND_SEND: Name = Name::new("mail.paid_read_and_send");
    const METERED_SEND: Name = Name::new("mail.metered_send");
    const SMTP_SEARCH: Name = Name::new("mail.smtp.search");
    const SMTP_SEND: Name = Name::new("mail.smtp.send");
    const SENT: Name = Name::new("mail.message_sent");
    const USD: Name = Name::new("usd");

    let mut decl = Declaration::new(MAIL, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.effects = vec![EffectDecl {
        name: SENT,
        guarded: false,
    }];
    let mut mixed = VerbDecl::write(
        PAID_READ_AND_SEND,
        Name::new("mail.message"),
        Name::new("mail.sent"),
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[SENT],
    )
    .calling(SMTP, SMTP_SEARCH)
    .calling(SMTP, SMTP_SEND);
    mixed.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    mixed.money = Some(MoneyOut {
        quote: Quote::Input { unit: USD },
        payer: PayerLine::Input,
    });
    let mut metered = VerbDecl::write(
        METERED_SEND,
        Name::new("mail.message"),
        Name::new("mail.sent"),
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[SENT],
    )
    .calling(SMTP, SMTP_SEND);
    metered.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    metered.money = Some(MoneyOut {
        quote: Quote::Input { unit: USD },
        payer: PayerLine::Input,
    });
    decl.verbs = vec![mixed, metered];
    let op_search = PortOperation::new(
        SMTP_SEARCH,
        Reach::ReadOutside,
        Name::new("mail.message"),
        Name::new("mail.sent"),
    );
    let op_send = PortOperation::new(
        SMTP_SEND,
        Reach::EffectOutside,
        Name::new("mail.message"),
        Name::new("mail.sent"),
    );
    decl.ports_offered = vec![
        PortDecl::new(SMTP, Name::new("mail.message"), Name::new("mail.sent"))
            .with(op_search)
            .with(op_send),
    ];
    decl.requests.shapes = vec![
        RequestShape {
            host: "smtp.example".into(),
            method: "POST".into(),
            path: "/search".into(),
            class: RequestClass::Pay,
        },
        RequestShape {
            host: "smtp.example".into(),
            method: "POST".into(),
            path: "/send".into(),
            class: RequestClass::Send,
        },
    ];

    struct ProposalBody {
        pin: Pin,
        stale_once: std::sync::atomic::AtomicBool,
    }
    impl CompiledBody for ProposalBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }
        fn call(
            &self,
            name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let mut cost = None;
            let mut batch = Batch::new();
            if *name == PAID_READ_AND_SEND {
                let search = RequestFrame {
                    host: "smtp.example".into(),
                    method: "POST".into(),
                    path: "/search".into(),
                    body: b"lookup".to_vec(),
                    ..RequestFrame::default()
                };
                let bytes = core
                    .call_port(&PortCall::new(SMTP, SMTP_SEARCH), &search.encode(), None)
                    .answered()?;
                assert_eq!(FarAnswer::read(&bytes).unwrap().status, 200);
                cost = Some(Cost::actual(USD, 13));
                if self
                    .stale_once
                    .swap(false, std::sync::atomic::Ordering::SeqCst)
                {
                    let never = RowKey::by_id(Name::new("mail.absent"), id("never"));
                    batch = batch.expect(never, Expected::Present);
                }
            }
            let req = RequestFrame {
                host: "smtp.example".into(),
                method: "POST".into(),
                path: "/send".into(),
                body: b"proposal send".to_vec(),
                ..RequestFrame::default()
            };
            let _ = core
                .call_port(&PortCall::new(SMTP, SMTP_SEND), &req.encode(), None)
                .journalled()?;
            Ok(Answer {
                output: b"proposed".to_vec(),
                batch,
                cost,
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let call_script = Script::new().on_send(vec![SendOutcome::Sent {
        answer: FarAnswer {
            status: 200,
            body: b"search-ok".to_vec(),
            ..Default::default()
        }
        .encode(),
    }]);
    let mut cg = open_p03_pack_gate(
        decl.clone(),
        Arc::new(ProposalBody {
            pin: decl.pin(),
            stale_once: std::sync::atomic::AtomicBool::new(true),
        }),
        &call_script,
    );
    let ann = cg.first_person().expect("first person");
    let vplace = crate::open::vault_place();
    let here = ThisMachine {
        machine: MachineId(cg.machine),
        machines: &cg.folded.machine,
    };
    let (call_line, line_batch) = core_line::open_line(
        &cg.store.snapshot(),
        &here,
        &LineSpec {
            payer: ann.0,
            unit: Unit::new(UnitClass::Cash, USD),
            place: vplace,
            issuer: None,
        },
        id("call-proposal-mixed-line"),
    )
    .expect("line opens");
    let actor = Holder::machine(cg.machine);
    commit::commit_at(
        &mut cg,
        CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"open-mixed-line"]),
                verb: Name::new("test.open_line"),
                actor,
                for_whom: actor,
                place: vplace,
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: line_batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        },
        times(1_200),
    )
    .expect("line commits");

    // (a2) Full Gate::call with a paid read (cost = 13): first attempt runs the paid read while
    //      cg is epoch-1 sender and hits a stale commit conflict (hold stays Held with PaidRead).
    let mixed_input = ActInput {
        payer: Some(call_line.0),
        amount: Some(500),
        args: postcard::to_allocvec(&()).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let first_attempt = call_as_owner(
        &mut cg,
        "call-paid-read-proposal",
        PAID_READ_AND_SEND,
        mixed_input.clone(),
        1_230,
    );
    assert!(
        matches!(
            first_attempt,
            CallAnswer::Refused { ref refusal, .. } if refusal.word == crate::words::STALE
        ),
        "expected stale refusal on first attempt after paid read, got {first_attempt:?}"
    );
    assert_eq!(call_script.sends(), 1);

    // Reassign Ann's account sender to another machine so cg is now a non-sender machine.
    let desc = Value::Map(
        [
            ("machine".into(), Value::Text(phone.to_hex())),
            ("epoch".into(), Value::Int(2)),
        ]
        .into(),
    );
    let senders_val = Value::Map([(ann.0.to_hex(), desc)].into());
    let set_args = SlotValue {
        key: ACCOUNT_SENDERS,
        place: core_setting::SettingPlace::Vault,
        value: senders_val,
    };
    assert!(matches!(
        call_as_owner(&mut cg, "set-sender-mixed", SET, input_of(&set_args), 1_250),
        CallAnswer::Done { .. }
    ));

    // Replaying the act reuses the cached paid-read answer and turns the outbound send into a
    // PROPOSAL on the non-sender machine, settling the hold at 13 instead of refunding it.
    let mixed_ans = call_as_owner(
        &mut cg,
        "call-paid-read-proposal",
        PAID_READ_AND_SEND,
        mixed_input,
        1_300,
    );
    assert!(
        matches!(mixed_ans, CallAnswer::Done { .. }),
        "expected Done proposal commit, got {mixed_ans:?}"
    );
    let snap = cg.store.snapshot();
    let mixed_call = CallId::of(&[b"call-paid-read-proposal"]);
    assert!(
        snap.get(&RowKey::by_id(crate::kinds::PROPOSAL, mixed_call.0))
            .is_some()
    );
    assert!(snap.scan(&crate::kinds::TABLE_INTENT, &[]).is_empty());
    let mixed_hold = HeldFor::Act(mixed_call.0).hold_id();
    let mixed_hold_row = core_line::read_hold_row(&snap, &mixed_hold).unwrap();
    assert_eq!(mixed_hold_row.stage, core_line::HoldStage::Spent);
    assert_eq!(mixed_hold_row.charged, 13);
    assert_eq!(mixed_hold_row.reported, Some(13));
    let count_after_mixed = core_line::read_line_count(&snap, &call_line).unwrap();
    assert_eq!((count_after_mixed.held, count_after_mixed.spent), (0, 13));
    assert_eq!(call_script.sends(), 1);

    // (b) Metered hold (`reserve_metered` + `call_metered`) becoming a PROPOSAL must NOT run
    //     raw `core_line::give_back`, keeping Line hold and `Meter` strictly synchronized.
    let metered_call = CallId::of(&[b"call-metered-proposal"]);
    let metered_input = ActInput {
        payer: Some(call_line.0),
        amount: Some(200),
        args: postcard::to_allocvec(&()).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let metered_req = CallReq {
        call: metered_call,
        verb: METERED_SEND,
        input: metered_input,
        place: vplace,
        presented: cg
            .present_signing_key(metered_call, times(1_400))
            .expect("owner key signs"),
        for_whom: None,
    };
    let metered_quote = MeterQuote {
        request: IssuerRequest {
            issuer: MachineId(cg.machine),
            generation: 1,
            hold: HoldRequest {
                line: call_line,
                amount: 200,
                unit: Unit::new(UnitClass::Cash, USD),
                held_for: HeldFor::Act(metered_call.0),
            },
        },
        effect: id("metered-proposal-effect"),
        client: MachineId(cg.machine),
        person: ann.0,
        provider: "mail".into(),
        account: "shared".into(),
        parents: Vec::new(),
        mode: MeterMode::Measured,
        quantum_ms: 1_000,
        units: 1,
        restrictions: Vec::new(),
    };
    let admission = cg
        .reserve_metered(&metered_req, &metered_quote, times(1_400))
        .expect("metered reservation succeeds");
    assert!(crate::meter::metered_hold(
        &cg.store.snapshot(),
        &admission.lease.hold
    ));
    let metered_ans = cg.call_metered(metered_req, &metered_quote, &admission, times(1_400));
    assert!(
        matches!(metered_ans, CallAnswer::Done { .. }),
        "expected Done proposal commit for metered call, got {metered_ans:?}"
    );

    let snap2 = cg.store.snapshot();
    assert!(
        snap2
            .get(&RowKey::by_id(crate::kinds::PROPOSAL, metered_call.0))
            .is_some()
    );
    assert!(snap2.scan(&crate::kinds::TABLE_INTENT, &[]).is_empty());
    assert_eq!(
        core_line::read_hold(&snap2, &admission.lease.hold)
            .unwrap()
            .state,
        HoldState::Held,
        "metered hold must stay Held rather than being desynchronized by raw give_back"
    );
    let reading = cg
        .read_metered(metered_quote.effect, times(1_410))
        .expect("Meter and Line stay synchronized with no conflict")
        .expect("Meter row exists");
    assert_eq!(reading.stage, MeterStage::Held);
    assert_eq!(reading.hold.stage, core_line::HoldStage::Held);

    // Host can now cleanly finish the meter as NotSent with no conflict, releasing the Line hold.
    cg.finish_metered(
        &admission.lease,
        &MeterEnd::NotSent {
            evidence: id("metered-proposal-unsent"),
        },
        times(1_420),
    )
    .expect("finish_metered closes synchronized metered hold cleanly");
    let finished = cg
        .read_metered(metered_quote.effect, times(1_430))
        .expect("read after finish")
        .expect("Meter row remains readable");
    assert_eq!(finished.stage, MeterStage::Returned);
    assert_eq!(
        core_line::read_hold(&cg.store.snapshot(), &admission.lease.hold)
            .unwrap()
            .state,
        HoldState::GivenBack
    );
    let final_count = core_line::read_line_count(&cg.store.snapshot(), &call_line).unwrap();
    assert_eq!((final_count.held, final_count.spent), (0, 13));
    assert_eq!(call_script.sends(), 1);
}

// Card T12 and the pack contract's answer form: what the far side's status says of an effect.
mod doors;
mod far_answer;
mod look_up_own;
mod made_from_a_row;
mod paid;
mod plain_read;

mod p04_hold_lab {
    use super::*;
    use crate::effect::duplex::{DuplexConnection, DuplexEvent};
    use crate::host::named::{
        Event as NamedEvent, Facts, Issued, Issuer, IssuerFacts, Job, Verified,
    };
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::tick::TickBudget;
    use crate::{CallAnswer, CallReq, ReadState};
    use core_line::{IssuerRequest, LineId};
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::decls::secret::{RequestClass, RequestShape};
    use core_pack_api::decls::setting::{SettingPlace, SlotValue};
    use core_pack_api::outside::duplex::{
        self, CleanEvent, Fallback, Frame as DuplexFrame, Message, Session, StepInput, StepOutput,
        StepStatus, Terminal,
    };
    use core_pack_api::outside::named::{
        Finished, Frame as NamedFrame, Piece, Quote, Reader, Reported,
    };
    use core_pack_api::outside::socket::SocketTerms;
    use core_pack_api::{
        ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall,
        Pin, PortAnswer, PortCall, PortOperation, Reach, Undo,
    };
    use core_rows::store::{KindDecl, Shape};
    use core_setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    pub(super) const PACK: Name = Name::new("p04lab");
    const BUDGET: Name = Name::new("budget");
    const LIMITS: Name = Name::new("budget.limits");
    const READ_LIMITS: Name = Name::new("budget.limits.read");
    pub(super) const OUTER_ONE: Name = Name::new("p04lab.outer_one");
    pub(super) const DUPLEX_ONE: Name = Name::new("p04lab.duplex_one");
    pub(super) const NAMED_ONE: Name = Name::new("p04lab.named_one");
    const WIRE_PORT: Name = Name::new("p04lab.wire");
    const WIRE_SEND: Name = Name::new("p04lab.wire.send");
    const SERVERS: Name = Name::new("p04lab.servers");
    const CODEC: Name = Name::new("p04lab.codec");
    const FORM: Name = Name::new("p04lab.form");
    const UNIT: Name = Name::new("p04lab.credits");
    const ENTRY_NAME: &str = "primary";
    const SUFFIX_PATH: &str = "/exchange";

    pub(super) fn at(ms: u64) -> Times {
        Times {
            authority: Moment(ms),
            recording: Moment(ms),
        }
    }

    pub(super) fn log_place() -> Place {
        core_vault::log::log_place()
    }

    pub(super) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
        postcard::to_allocvec(value).expect("test value encodes")
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub(super) struct DuplexReqArgs {
        pub tag: String,
        pub until: Option<u64>,
    }

    pub(super) struct ConnRecord {
        pub generation: u64,
        pub permit: SendPermit,
        pub events: Arc<Mutex<VecDeque<DuplexEvent>>>,
        pub sent: Arc<Mutex<Vec<Message>>>,
        pub aborted: Arc<AtomicBool>,
        pub finished: Arc<AtomicBool>,
    }

    struct ManualConn {
        events: Arc<Mutex<VecDeque<DuplexEvent>>>,
        sent: Arc<Mutex<Vec<Message>>>,
        aborted: Arc<AtomicBool>,
        finished: Arc<AtomicBool>,
    }

    impl DuplexConnection for ManualConn {
        fn poll(&mut self) -> Vec<DuplexEvent> {
            self.events.lock().unwrap().drain(..).collect()
        }
        fn send(&mut self, message: Message) -> Result<(), Refusal> {
            self.sent.lock().unwrap().push(message);
            Ok(())
        }
        fn finish(&mut self) {
            self.finished.store(true, Ordering::Release);
        }
        fn abort(&mut self) {
            self.aborted.store(true, Ordering::Release);
        }
    }

    pub(super) struct NamedRecord {
        pub permit: SendPermit,
        pub events: Arc<Mutex<VecDeque<NamedEvent>>>,
    }

    struct ManualJob(Arc<Mutex<VecDeque<NamedEvent>>>);

    impl Job for ManualJob {
        fn drain(&mut self) -> Vec<NamedEvent> {
            self.0.lock().unwrap().drain(..).collect()
        }
    }

    pub(super) struct LabPort {
        line: Arc<OnceLock<LineId>>,
        pub connects: Mutex<Vec<ConnRecord>>,
        pub closed_generations: Mutex<Vec<u64>>,
        pub named_jobs: Mutex<Vec<NamedRecord>>,
    }

    impl OutsidePort for LabPort {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Unknown
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
        fn start_named(&self, _: &Endpoint, _: Id, _: &[u8]) -> Result<Box<dyn Job>, Refusal> {
            let permit = SendPermit::current().expect("start_named must carry SendPermit");
            let events = Arc::new(Mutex::new(VecDeque::new()));
            self.named_jobs.lock().unwrap().push(NamedRecord {
                permit,
                events: Arc::clone(&events),
            });
            Ok(Box::new(ManualJob(events)))
        }
        fn connect(
            &self,
            _: &Endpoint,
            generation: u64,
            _: Id,
            _: usize,
            _: &[u8],
        ) -> Result<Box<dyn DuplexConnection>, Refusal> {
            let permit = SendPermit::current().expect("connect must carry SendPermit");
            let events = Arc::new(Mutex::new(VecDeque::new()));
            let sent = Arc::new(Mutex::new(Vec::new()));
            let aborted = Arc::new(AtomicBool::new(false));
            let finished = Arc::new(AtomicBool::new(false));
            self.connects.lock().unwrap().push(ConnRecord {
                generation,
                permit,
                events: Arc::clone(&events),
                sent: Arc::clone(&sent),
                aborted: Arc::clone(&aborted),
                finished: Arc::clone(&finished),
            });
            Ok(Box::new(ManualConn {
                events,
                sent,
                aborted,
                finished,
            }))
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
        ) -> Result<crate::meter::Quote, Refusal> {
            let named = DuplexFrame::read(bytes)
                .map(|f| f.named)
                .or_else(|_| NamedFrame::read(bytes))?;
            let line = *self.line.get().expect("credit line set");
            let row = core_line::read_line(&read.snapshot, &line).expect("line row exists");
            let key = IntentKey { call, number: 0 };
            Ok(crate::meter::Quote {
                request: IssuerRequest {
                    issuer: row.issuer,
                    generation: row.generation,
                    hold: HoldRequest {
                        line,
                        amount: 5,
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
                mode: crate::meter::Mode::Measured,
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
            _: &Verified,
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
        fn head(&mut self, status: u16, _: &[(String, String)]) -> Result<Vec<Piece>, Refusal> {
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

    fn budget_decl() -> Declaration {
        let mut d = Declaration::new(BUDGET, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(LIMITS, LIMITS, Shape::Table)];
        d.verbs = vec![VerbDecl::read(READ_LIMITS, FORM, FORM)];
        d.grant_asked.powers.insert(READ_LIMITS);
        d
    }

    fn lab_decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        let effect = Name::new("p04lab.work");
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
            write(OUTER_ONE),
            write(DUPLEX_ONE).calling(WIRE_PORT, WIRE_SEND),
            write(NAMED_ONE).calling(WIRE_PORT, WIRE_SEND),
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
                ..RequestFrame::default()
            },
            quote: Quote {
                model: "p04-v1".into(),
                context_tokens: 1,
                max_output_tokens: 1,
            },
        })
    }

    struct LabBody(Name);

    impl CompiledBody for LabBody {
        fn pin(&self) -> Pin {
            if self.0 == BUDGET {
                budget_decl().pin()
            } else {
                lab_decl().pin()
            }
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if *name == READ_LIMITS {
                return Ok(Answer::default());
            }
            if *name == OUTER_ONE {
                return match core.call_verb(&DUPLEX_ONE, input) {
                    InnerCall::Held(held) => Ok(Answer {
                        waits_on: Some(held),
                        ..Answer::default()
                    }),
                    InnerCall::Done(output) => Ok(Answer {
                        output,
                        ..Answer::default()
                    }),
                    other => Err(Refusal::new(
                        Name::new("p04lab.outer_failed"),
                        format!("unexpected inner duplex call: {other:?}"),
                    )),
                };
            }
            if *name == NAMED_ONE {
                if let Some(outcome) = core.named_outcome() {
                    return Ok(Answer {
                        output: encode(&outcome),
                        ..Answer::default()
                    });
                }
                let frame: ActInput = postcard::from_bytes(input).expect("act input");
                let until: Option<u64> = postcard::from_bytes(&frame.args).expect("named until");
                let bytes = build_named_frame(cx)?.encode();
                let mut call = PortCall::new(WIRE_PORT, WIRE_SEND);
                call.until = until.map(Moment);
                return match core.call_port(&call, &bytes, None) {
                    PortAnswer::Held(held) => Ok(Answer {
                        waits_on: Some(held),
                        ..Answer::default()
                    }),
                    PortAnswer::Refused(r) => Err(r),
                    other => panic!("unexpected port answer: {other:?}"),
                };
            }
            if *name == DUPLEX_ONE {
                if let Some(outcome) = core.duplex_outcome() {
                    return Ok(Answer {
                        output: encode(&outcome),
                        ..Answer::default()
                    });
                }
                let frame: ActInput = postcard::from_bytes(input).expect("act input");
                let args: DuplexReqArgs = postcard::from_bytes(&frame.args).expect("duplex args");
                let named = build_named_frame(cx)?;
                let session = Session {
                    codec: CODEC,
                    predecessor: None,
                    fallback: Fallback::None,
                    max_steps: 8,
                    max_message_bytes: 4096,
                    state: args.tag.into_bytes(),
                };
                let bytes = DuplexFrame::new(named, session)?.encode()?;
                let mut call = PortCall::new(WIRE_PORT, WIRE_SEND);
                call.until = args.until.map(Moment);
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
        fn named_reader(&self, _: &NamedFrame) -> Option<Box<dyn Reader>> {
            Some(Box::new(SimpleReader(Vec::new())))
        }
        fn session_step(&self, input: StepInput<'_>) -> Result<StepOutput, Refusal> {
            match input.event {
                CleanEvent::Opened { .. } => {
                    let tag = String::from_utf8_lossy(input.state).into_owned();
                    Ok(StepOutput {
                        send: vec![Message::Text(format!("open:{tag}"))],
                        progress: Vec::new(),
                        state: input.state.to_vec(),
                        status: StepStatus::Continue,
                    })
                }
                CleanEvent::Message(Message::Text(reply)) => Ok(StepOutput {
                    send: Vec::new(),
                    progress: Vec::new(),
                    state: input.state.to_vec(),
                    status: StepStatus::Terminal(Terminal {
                        finished: Finished {
                            answer: reply.into_bytes(),
                            reported: Reported::default(),
                        },
                        cursor: None,
                    }),
                }),
                other => Err(Refusal::new(
                    duplex::words::STEP,
                    format!("unexpected duplex event {other:?}"),
                )),
            }
        }
    }

    pub(super) struct Bench {
        pub gate: Gate,
        pub port: Arc<LabPort>,
        pub clock: u64,
        seq: u64,
    }

    impl Bench {
        pub(super) fn new(stream_lanes: bool) -> Self {
            let line = Arc::new(OnceLock::new());
            let port = Arc::new(LabPort {
                line: Arc::clone(&line),
                connects: Mutex::new(Vec::new()),
                closed_generations: Mutex::new(Vec::new()),
                named_jobs: Mutex::new(Vec::new()),
            });
            let mut ports = Ports::default();
            ports.outside.insert(WIRE_PORT, port.clone());
            ports.named_issuer = Some(Arc::new(AllowIssuer));
            let decl = lab_decl();
            let budget = budget_decl();
            let gate = Gate::open(OpenArgs {
                store: StoreAt::InMemory,
                keystore: Keystore::in_memory(),
                compiled: vec![decl.clone(), budget.clone()],
                bodies: vec![Arc::new(LabBody(PACK)), Arc::new(LabBody(BUDGET))],
                ports,
                start: Start::NoRootYet,
                first_person: "Owner".into(),
                times: at(1_000),
            })
            .expect("lab gate opens");
            let mut bench = Self {
                gate,
                port,
                clock: 1_010,
                seq: 0,
            };
            bench.apply(Name::new("pack.install"), decl.encode());
            bench.tick_at(bench.clock + 10);
            bench.apply(Name::new("pack.install"), budget.encode());
            bench.tick_at(bench.clock + 10);
            let payer = bench.gate.first_person().unwrap().0;
            let spec = LineSpec {
                payer,
                unit: Unit::new(UnitClass::Credit, UNIT),
                place: log_place(),
                issuer: Some(MachineId(bench.gate.machine())),
            };
            let opened: LineId =
                postcard::from_bytes(&bench.apply(Name::new("line.open"), encode(&spec)))
                    .expect("line opens");
            line.set(opened).expect("line set once");
            let terms = SocketTerms {
                rotate_ms: 120_000,
                lifetime_ms: 240_000,
                max_active: 2,
                stream_lanes,
            };
            let entry = BTreeMap::from([
                (
                    "url".to_string(),
                    Value::Text("https://p04lab.example:9443/api".to_string()),
                ),
                ("transport".to_string(), Value::Text("sse".to_string())),
                ("socket".to_string(), terms.value()),
            ]);
            bench.set_vault(
                SERVERS,
                Value::Map(BTreeMap::from([(
                    ENTRY_NAME.to_string(),
                    Value::Map(entry),
                )])),
            );
            bench
        }

        pub(super) fn set_vault(&mut self, key: Name, value: Value) {
            let slot = SlotValue {
                key,
                place: SettingPlace::Vault,
                value,
            };
            self.apply(Name::new("setting.set"), encode(&slot));
        }

        pub(super) fn req(&mut self, verb: Name, args: Vec<u8>) -> CallReq {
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
                place: log_place(),
            }
        }

        pub(super) fn apply(&mut self, verb: Name, args: Vec<u8>) -> Vec<u8> {
            self.clock += 10;
            let req = self.req(verb, args);
            match self.gate.call(req, at(self.clock)) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("expected Done, got {other:?}"),
            }
        }

        pub(super) fn tick_at(&mut self, ms: u64) {
            self.clock = ms;
            let _ = self.gate.tick(at(ms), TickBudget::default());
        }

        pub(super) fn drive_done(&mut self, req: &CallReq, origin: Origin) -> Vec<u8> {
            for _ in 0..16 {
                self.tick_at(self.clock + 10);
                let ans = crate::call::run_step(
                    &mut self.gate,
                    req.clone(),
                    origin.clone(),
                    at(self.clock),
                )
                .0;
                if let CallAnswer::Done { output, .. } = ans {
                    return output;
                }
            }
            panic!("awaited call did not finish");
        }

        pub(super) fn drive_nested_done(
            &mut self,
            req: &CallReq,
            origin: Origin,
            of_first: crate::judge::FirstProof,
            scope: Option<crate::call::RunScope>,
        ) -> Vec<u8> {
            for _ in 0..16 {
                self.tick_at(self.clock + 10);
                let mut from_outer = crate::call::FromOuter::default();
                from_outer.scope = scope;
                let (ans, _, _) = crate::call::run_nested(
                    &mut self.gate,
                    req.clone(),
                    origin.clone(),
                    of_first,
                    from_outer,
                    at(self.clock),
                );
                if let CallAnswer::Done { output, .. } = ans {
                    return output;
                }
            }
            panic!("awaited nested call did not finish");
        }
    }
}

#[test]
fn p04_correlated_duplex_deadline_releases_lane_without_retiring_sibling() {
    use crate::call::{FromOuter, RunScope};
    use crate::effect::duplex::DuplexEvent;
    use crate::judge::FirstProof;
    use crate::{AuthoritySnapshot, CallAnswer, HomeLinkState};
    use core_pack_api::outside::duplex::{Message, Outcome as DuplexOutcome};
    use core_pack_api::outside::named::{Finished, Reported};
    use p04_hold_lab::{Bench, DuplexReqArgs, OUTER_ONE, at, encode, log_place};
    use std::sync::atomic::Ordering;

    let mut b = Bench::new(true);
    b.set_vault(crate::tables::keys::AWAITED_SEND_WAIT_MS, Value::Int(5_000));

    // Create one live RunScope::Work shared by both concurrent duplex calls.
    let work_id = core_run::WorkId(id("p04-correlated-work"));
    let here = core_run::Here {
        machine: MachineId(b.gate.machine),
        copy: b.gate.copy,
        now: Moment(b.clock),
    };
    let worker = core_run::Holder::worker(MachineId(b.gate.machine), id("p04-worker"), b.gate.boot);
    let new_work = core_run::NewWork {
        work: work_id,
        kind: WorkKind::new(Name::new("p04lab.run")),
        place: log_place(),
        paid: false,
        named: [MachineId(b.gate.machine)].into_iter().collect(),
        root: None,
        started_under: StartedUnder {
            act: id("p04-correlated-act"),
            grant: None,
        },
        parent: None,
    };
    let (try_id, batch) =
        core_run::enqueue(&b.gate.store.snapshot(), &here, new_work, 500_000).expect("enqueue");
    commit_rows(&mut b.gate, batch, b.clock);
    let batch = core_run::claim(
        &b.gate.store.snapshot(),
        &here,
        try_id,
        worker,
        500_000,
        None,
    )
    .expect("claim");
    commit_rows(&mut b.gate, batch, b.clock);
    let tr = core_run::read_try(&b.gate.store.snapshot(), try_id).expect("try");
    let Started::Running(batch) = core_run::start(
        &b.gate.store.snapshot(),
        &here,
        tr.reference(),
        &worker,
        true,
        None,
    )
    .expect("start") else {
        panic!("work try must start running");
    };
    commit_rows(&mut b.gate, batch, b.clock);

    let snapshot = AuthoritySnapshot {
        state: HomeLinkState::Linked,
        home_term: 1,
        executor_epoch: 1,
        contact_generation: 1,
        account_epoch: 1,
        expires_at: None,
    };
    b.gate.set_authority_snapshot(snapshot);
    b.gate.recheck_authority(Moment(b.clock));

    let owner = b.gate.first_person().unwrap();
    let scope = Some(RunScope::Work {
        work: work_id.0,
        act: id("p04-correlated-act"),
    });
    let of_first = FirstProof {
        owner_grade: true,
        sign_in_alone: false,
    };
    let origin1 = Origin::Nested {
        outer: CallId(id("p04-root-1")),
        chain: vec![Holder::person(owner)],
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: None,
        ordinal: 0,
    };
    let origin2 = Origin::Nested {
        outer: CallId(id("p04-root-2")),
        chain: vec![Holder::person(owner)],
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: None,
        ordinal: 1,
    };
    let req1 = b.req(
        OUTER_ONE,
        encode(&DuplexReqArgs {
            tag: "short".into(),
            until: None,
        }),
    );
    let req2 = b.req(
        OUTER_ONE,
        encode(&DuplexReqArgs {
            tag: "long".into(),
            until: Some(120_000),
        }),
    );

    b.clock += 10;
    let from_outer = || {
        let mut outer = FromOuter::default();
        outer.scope = scope;
        outer
    };
    let ans1 = crate::call::run_nested(
        &mut b.gate,
        req1.clone(),
        origin1.clone(),
        of_first,
        from_outer(),
        at(b.clock),
    )
    .0;
    assert!(matches!(ans1, CallAnswer::Held { .. }), "call1: {ans1:?}");
    let ans2 = crate::call::run_nested(
        &mut b.gate,
        req2.clone(),
        origin2.clone(),
        of_first,
        from_outer(),
        at(b.clock),
    )
    .0;
    assert!(matches!(ans2, CallAnswer::Held { .. }), "call2: {ans2:?}");
    b.tick_at(b.clock + 10);

    {
        let conns = b.port.connects.lock().unwrap();
        assert_eq!(conns.len(), 2, "both concurrent duplex calls must launch");
        assert_eq!(
            conns[0].generation, conns[1].generation,
            "correlated socket must multiplex both concurrent calls on one generation"
        );
        conns[0]
            .events
            .lock()
            .unwrap()
            .push_back(DuplexEvent::Open { reused: false });
        conns[1]
            .events
            .lock()
            .unwrap()
            .push_back(DuplexEvent::Open { reused: true });
    }
    b.tick_at(b.clock + 10);
    assert_eq!(b.gate.sessions.duplex.len(), 2);

    // Match the two launched lanes by their opened tag (intent tick order is hash-ordered).
    let (p1, p2, e2, a1, a2, f2) = {
        let conns = b.port.connects.lock().unwrap();
        let find = |tag: &str| {
            conns
                .iter()
                .find(|c| *c.sent.lock().unwrap() == vec![Message::Text(format!("open:{tag}"))])
                .unwrap_or_else(|| panic!("missing opened lane for {tag}"))
        };
        let short_lane = find("short");
        let long_lane = find("long");
        (
            short_lane.permit.clone(),
            long_lane.permit.clone(),
            Arc::clone(&long_lane.events),
            Arc::clone(&short_lane.aborted),
            Arc::clone(&long_lane.aborted),
            Arc::clone(&long_lane.finished),
        )
    };

    // Advance past Call 1's 5 s deadline while well within Call 2's 120 s deadline.
    let after_call1 = b.clock + 6_000;
    b.gate.recheck_authority(Moment(after_call1));
    assert!(
        p1.authority_valid(),
        "per-call deadline must not revoke shared authority"
    );
    assert!(
        p2.valid() && !p2.cancellation().stopped(),
        "sibling permit must remain live"
    );
    b.tick_at(after_call1);

    assert!(
        a1.load(Ordering::Acquire),
        "expired Call 1 must abort its lane"
    );
    assert!(
        !a2.load(Ordering::Acquire),
        "healthy sibling Call 2 must not be aborted"
    );
    assert!(
        b.port.closed_generations.lock().unwrap().is_empty(),
        "expired Call 1 must ReleaseLane, not RetireSocket"
    );
    assert_eq!(
        b.gate.sessions.duplex.len(),
        1,
        "sibling Call 2 must remain active on the same correlated socket"
    );

    // Deliver Call 2's response on the same socket and verify both outcomes.
    e2.lock()
        .unwrap()
        .push_back(DuplexEvent::Message(Message::Text("sibling-ok".into())));
    let out1_bytes = b.drive_nested_done(&req1, origin1, of_first, scope);
    let out2_bytes = b.drive_nested_done(&req2, origin2, of_first, scope);
    let out1: DuplexOutcome = postcard::from_bytes(&out1_bytes).expect("out1");
    let out2: DuplexOutcome = postcard::from_bytes(&out2_bytes).expect("out2");
    assert_eq!(
        out1,
        DuplexOutcome::Cancelled {
            word: words::SEND_PAST_DEADLINE
        }
    );
    assert_eq!(
        out2,
        DuplexOutcome::Terminal(Finished {
            answer: b"sibling-ok".to_vec(),
            reported: Reported::default(),
        })
    );
    assert!(
        f2.load(Ordering::Acquire),
        "healthy sibling Call 2 must finish cleanly on the shared socket"
    );
}

#[test]
fn p04_paid_read_refused_before_send_removes_marker_and_allows_retry() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::{
        AuthorityInvalidation, AuthoritySnapshot, CallAnswer, CallReq, HomeLinkState, TakeoverMode,
    };
    use core_decls::secret::{RequestClass, RequestShape};
    use core_pack_api::{ActInput, PortCall};
    use core_setting::SettingPlace;

    let ok_answer = framed(b"paid-ok");
    let script = Script::new().on_send(vec![
        SendOutcome::Sent {
            answer: ok_answer.clone(),
        },
        SendOutcome::Sent {
            answer: ok_answer.clone(),
        },
        SendOutcome::Sent {
            answer: ok_answer.clone(),
        },
        SendOutcome::Unknown,
    ]);
    let mut ports = Ports::default();
    ports
        .outside
        .insert(SMTP, Arc::new(ScriptedPort(script.clone())));
    let mut g = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), times(10))
        .compiled(vec![mail_decl(true)])
        .ports(ports)
        .start(Start::OwnersKey)
        .first_person("Owner")
        .open()
        .expect("in-memory home opens");
    Arc::make_mut(&mut g.tables)
        .requests
        .entry(MAIL)
        .or_default()
        .shapes
        .push(RequestShape {
            host: "smtp.example".into(),
            method: "POST".into(),
            path: "/search".into(),
            class: RequestClass::Pay,
        });

    let owner_set = |g: &mut Gate, key: Name, place: SettingPlace, value: Value, at_ms: u64| {
        let slot = SlotValue { key, place, value };
        let args = postcard::to_allocvec(&slot).unwrap();
        let call = CallId::of(&[&args, &at_ms.to_le_bytes()]);
        let t = times(at_ms);
        let presented = g.present_signing_key(call, t).unwrap();
        let ans = g.call(
            CallReq {
                call,
                presented,
                verb: SET,
                input: ActInput {
                    args,
                    ..ActInput::default()
                }
                .encode(),
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            t,
        );
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
    };

    let run_paid = |g: &mut Gate, tag: &str, hold: HoldId, at_ms: u64| {
        let buy = header(tag, MAIL_SEND, Origin::Host);
        let req = RequestFrame {
            host: "smtp.example".into(),
            method: "POST".into(),
            path: "/search".into(),
            ..Default::default()
        }
        .encode();
        let act = OfItsAct {
            hold: Some(hold),
            act_request: Some(id(tag)),
            ..Default::default()
        };
        let op = PortCall::new(SMTP, Name::new("mail.smtp.search"));
        read_outside_of_act(g, &buy, act, &op, 0, &req, false, times(at_ms)).map(|r| r.answer)
    };

    let me = g.machine;

    // (a) Account sender set to another machine (`not_sender`).
    let hold_a = hold_for(&mut g, "paid-a");
    owner_set(
        &mut g,
        ACCOUNT_SENDERS,
        SettingPlace::Vault,
        sender_map(id("other-machine"), 2),
        20,
    );
    let err_a = run_paid(&mut g, "paid-a", hold_a, 21).unwrap_err();
    assert_eq!(err_a.word, words::NOT_THE_ACCOUNT_SENDER);
    assert_eq!(script.sends(), 0);
    assert!(paid_read_of(&g.store.snapshot(), &CallId(id("paid-a"))).is_none());
    assert!(!may_have_paid(&g.store.snapshot(), &CallId(id("paid-a"))));
    owner_set(
        &mut g,
        ACCOUNT_SENDERS,
        SettingPlace::Vault,
        sender_map(me, 3),
        22,
    );
    assert_eq!(run_paid(&mut g, "paid-a", hold_a, 23).unwrap(), ok_answer);
    assert_eq!(script.sends(), 1);

    // (b) StrictWitness with no current lease (`gate.send_permit` refusal).
    let hold_b = hold_for(&mut g, "paid-b");
    owner_set(
        &mut g,
        crate::tables::keys::TAKEOVER_MODE,
        SettingPlace::Machine(me),
        TakeoverMode::StrictWitness.to_value(),
        30,
    );
    let err_b = run_paid(&mut g, "paid-b", hold_b, 31).unwrap_err();
    assert_eq!(err_b.word, crate::switch::words::UNPROVED);
    assert_eq!(script.sends(), 1);
    assert!(paid_read_of(&g.store.snapshot(), &CallId(id("paid-b"))).is_none());
    assert!(!may_have_paid(&g.store.snapshot(), &CallId(id("paid-b"))));
    owner_set(
        &mut g,
        crate::tables::keys::TAKEOVER_MODE,
        SettingPlace::Machine(me),
        TakeoverMode::PeerOrOwner.to_value(),
        32,
    );
    assert_eq!(run_paid(&mut g, "paid-b", hold_b, 33).unwrap(), ok_answer);
    assert_eq!(script.sends(), 2);

    // (c) Invalidated authority (`send_permit` / `permit.dispatch` refusal).
    let hold_c = hold_for(&mut g, "paid-c");
    let snap = AuthoritySnapshot {
        state: HomeLinkState::Linked,
        home_term: 1,
        executor_epoch: 1,
        contact_generation: 1,
        account_epoch: 2,
        expires_at: None,
    };
    g.set_authority_snapshot(snap);
    g.invalidate_authority_snapshot(AuthorityInvalidation::Wake);
    let err_c = run_paid(&mut g, "paid-c", hold_c, 40).unwrap_err();
    assert_eq!(err_c.word, words::SENDER_EPOCH_STALE);
    assert_eq!(script.sends(), 2);
    assert!(paid_read_of(&g.store.snapshot(), &CallId(id("paid-c"))).is_none());
    assert!(!may_have_paid(&g.store.snapshot(), &CallId(id("paid-c"))));
    g.set_authority_snapshot(AuthoritySnapshot {
        contact_generation: 2,
        ..snap
    });
    assert_eq!(run_paid(&mut g, "paid-c", hold_c, 41).unwrap(), ok_answer);
    assert_eq!(script.sends(), 3);

    // Recovery preservation: when a prior send actually may have left (`Unknown`),
    // a subsequent refusal during recovery MUST NOT delete the `PaidRead` marker row.
    let hold_d = hold_for(&mut g, "paid-d");
    let err_d1 = run_paid(&mut g, "paid-d", hold_d, 50).unwrap_err();
    assert_eq!(err_d1.word, words::READ_OUTCOME_UNKNOWN);
    assert_eq!(script.sends(), 4);
    assert!(may_have_paid(&g.store.snapshot(), &CallId(id("paid-d"))));
    g.invalidate_authority_snapshot(AuthorityInvalidation::Wake);
    let err_d2 = run_paid(&mut g, "paid-d", hold_d, 51).unwrap_err();
    assert_eq!(err_d2.word, words::READ_OUTCOME_UNKNOWN);
    assert!(
        paid_read_of(&g.store.snapshot(), &CallId(id("paid-d"))).is_some(),
        "recovery refusal must never delete an existing PaidRead marker"
    );
    assert!(may_have_paid(&g.store.snapshot(), &CallId(id("paid-d"))));
}

#[test]
fn p04_healthy_named_and_beside_sends_survive_lease_ms_within_call_deadline() {
    use crate::host::named::{End as NamedEnd, Event as NamedEvent};
    use crate::{AuthorityInvalidation, AuthoritySnapshot, CallAnswer, HomeLinkState};
    use core_pack_api::outside::named::{Finished, Outcome as NamedOutcome, Reported};
    use p04_hold_lab::{Bench, NAMED_ONE, at, encode};

    // (a) Healthy named send whose caller deadline (`row.until`) exceeds `policy.lease_ms`.
    let mut b = Bench::new(false);
    let snap = AuthoritySnapshot {
        state: HomeLinkState::Linked,
        home_term: 1,
        executor_epoch: 1,
        contact_generation: 1,
        account_epoch: 1,
        expires_at: None,
    };
    b.gate.set_authority_snapshot(snap);
    b.gate.recheck_authority(Moment(b.clock));

    let named_req = b.req(NAMED_ONE, encode(&Some(200_000u64)));
    b.clock += 10;
    assert!(matches!(
        b.gate.call(named_req.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    b.tick_at(b.clock + 10);
    let (named_permit, named_events) = {
        let jobs = b.port.named_jobs.lock().unwrap();
        assert_eq!(jobs.len(), 1);
        (jobs[0].permit.clone(), Arc::clone(&jobs[0].events))
    };

    // Advance well past default 60 s `policy.lease_ms` while still inside 200 s `row.until`.
    let after_lease = 120_000u64;
    b.gate.recheck_authority(Moment(after_lease));
    assert!(
        named_permit.authority_valid() && !named_permit.cancellation().stopped(),
        "healthy named send must not be cancelled when policy.lease_ms elapses inside row.until"
    );
    b.tick_at(after_lease);
    assert_eq!(b.gate.sessions.named.len(), 1);

    {
        let mut q = named_events.lock().unwrap();
        q.push_back(NamedEvent::Head {
            status: 200,
            headers: Vec::new(),
        });
        q.push_back(NamedEvent::Chunk(b"slow-named-answer".to_vec()));
        q.push_back(NamedEvent::End(NamedEnd::Answered));
    }
    let out = b.drive_done(&named_req, Origin::Host);
    let outcome: NamedOutcome = postcard::from_bytes(&out).expect("named outcome");
    assert_eq!(
        outcome,
        NamedOutcome::Finished(Finished {
            answer: b"slow-named-answer".to_vec(),
            reported: Reported::default(),
        })
    );

    // Real authority revocation STILL cuts an in-flight named send immediately.
    let cut_req = b.req(NAMED_ONE, encode(&Some(250_000u64)));
    b.clock = after_lease + 30;
    assert!(matches!(
        b.gate.call(cut_req.clone(), at(b.clock)),
        CallAnswer::Held { .. }
    ));
    b.tick_at(b.clock + 10);
    let cut_permit = b.port.named_jobs.lock().unwrap()[1].permit.clone();
    b.gate
        .invalidate_authority_snapshot(AuthorityInvalidation::Wake);
    assert!(cut_permit.cancellation().stopped());
    assert!(!cut_permit.authority_valid());
    b.tick_at(b.clock + 20);
    b.gate.set_authority_snapshot(AuthoritySnapshot {
        contact_generation: 2,
        ..snap
    });
    let cut_out = b.drive_done(&cut_req, Origin::Host);
    let cut_outcome: NamedOutcome = postcard::from_bytes(&cut_out).expect("cut named outcome");
    assert_eq!(cut_outcome, NamedOutcome::Unknown);

    // (b) Healthy Beside send whose `tr.lease_end()` elapses while waiting for its answer.
    #[derive(Default)]
    struct CapturingBeside {
        slots: Mutex<std::collections::BTreeMap<Id, (SendPermit, Option<SendOutcome>)>>,
    }
    impl OutsidePort for CapturingBeside {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Unknown
        }
        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
        fn send_beside(&self, act: Id, _: &[u8]) -> Option<SendOutcome> {
            let mut slots = self.slots.lock().unwrap();
            if let Some((_, answer)) = slots.get_mut(&act) {
                return answer.take();
            }
            let permit = SendPermit::current().expect("send_beside must carry SendPermit");
            slots.insert(act, (permit, None));
            None
        }
        fn beside(&self, act: Id) -> Beside {
            match self.slots.lock().unwrap().get(&act) {
                None => Beside::No,
                Some((_, None)) => Beside::Open,
                Some((_, Some(_))) => Beside::Answered,
            }
        }
    }

    let beside_port = Arc::new(CapturingBeside::default());
    let mut g = policy_gate(&Script::new());
    g.set_authority_snapshot(snap);
    g.recheck_authority(Moment(1_000));
    g.ports.outside.insert(SMTP, beside_port.clone());

    let slow_key = key("slow-beside", 0);
    journal_act(
        &mut g,
        &header("slow-beside", MAIL_SEND, Origin::Host),
        &[request(b"slow-beside")],
        None,
        &JournalFacts::default(),
        1_000,
    );
    let r1 = tick(&mut g, 1_010);
    assert_eq!(r1.sends, 1, "{:?}", r1.refused);
    assert!(r1.waiting.contains(&slow_key));
    let slow_permit = beside_port
        .slots
        .lock()
        .unwrap()
        .get(&slow_key.sent_under())
        .unwrap()
        .0
        .clone();

    // Advance past `tr.lease_end()` (and `policy.lease_ms`) with unchanged authority.
    let past_tr_lease = 1_010 + SEND_LEASE_MS + 10_000;
    g.recheck_authority(Moment(past_tr_lease));
    assert!(
        slow_permit.authority_valid() && !slow_permit.cancellation().stopped(),
        "Beside send must survive tr.lease_end() while authority stands"
    );
    let r2 = tick(&mut g, past_tr_lease);
    assert!(
        r2.waiting.contains(&slow_key),
        "live Beside send must remain waiting past tr.lease_end(): {:?}",
        r2.refused
    );
    assert_eq!(intent(&g, slow_key).state, IntentState::IntentWritten);

    // Far side finally answers: must complete cleanly instead of being cut as Unknown.
    beside_port
        .slots
        .lock()
        .unwrap()
        .get_mut(&slow_key.sent_under())
        .unwrap()
        .1 = Some(SendOutcome::Sent {
        answer: framed(b"slow-beside-ok"),
    });
    let r3 = tick(&mut g, past_tr_lease + 10);
    assert!(r3.refused.is_empty(), "{:?}", r3.refused);
    let done = intent(&g, slow_key);
    assert_eq!(done.state, IntentState::Closed);
    assert!(matches!(done.outcome, Some(IntentOutcome::Sent { .. })));

    // Actual authority revocation (term rotation) STILL cuts an in-flight Beside send immediately.
    let cut_key = key("cut-beside", 0);
    journal_act(
        &mut g,
        &header("cut-beside", MAIL_SEND, Origin::Host),
        &[request(b"cut-beside")],
        None,
        &JournalFacts::default(),
        past_tr_lease + 20,
    );
    let r4 = tick(&mut g, past_tr_lease + 30);
    assert!(r4.waiting.contains(&cut_key));
    let cut_beside_permit = beside_port
        .slots
        .lock()
        .unwrap()
        .get(&cut_key.sent_under())
        .unwrap()
        .0
        .clone();
    g.set_authority_snapshot(AuthoritySnapshot {
        home_term: 2,
        contact_generation: 2,
        ..snap
    });
    assert!(cut_beside_permit.cancellation().stopped());
    assert!(!cut_beside_permit.authority_valid());
    let _ = tick(&mut g, past_tr_lease + 40);
    assert_eq!(intent(&g, cut_key).state, IntentState::Unknown);
}

