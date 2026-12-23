//! The line of a place, through the real Gate (a vault in a temporary folder, the entries `open`, `call` and `tick`
//! only): a verb that pays "from the line of its place" is held against the line Line finds, and a job declared paid
//! takes its hold on that line before its work is claimed (card T17, LN-4). With no line neither goes.
//!
//! The pack is this module's own, `linecase`: one verb, quoted by a Setting, that pays from the line of its place,
//! and one paid job of the same name under a power the pack asks for itself.

use crate::core_body::part_b::line::LineSeen;
use crate::g1::{at, call, call_framed, done};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, Ports, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_line::{HoldRow, LineId, LineSpec, Unit, UnitClass};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, Quote, Undo, VerbDecl, Version, FarAnswer, PortCall, PortDecl, PortOperation, Reach, RequestFrame};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;
use core_decls::secret::{RequestClass, RequestShape};
use crate::effect::{LookUp, OutsidePort, SendOutcome};

const PACK: Name = Name::new("linecase");
/// The verb, and the paid job of the same name whose firing calls it.
const SEND: Name = Name::new("linecase.send");
const SENT: Name = Name::new("linecase.sent");
const KEEP: Name = Name::new("linecase.keep");
const FORM: Name = Name::new("linecase.form");
const UNIT: Name = Name::new("linecase.credit");
/// The Setting that holds the amount of one send.
const PRICE: Name = Name::new("linecase.price");
const EXIT: Name = Name::new("linecase.exit");
const ASK: Name = Name::new("linecase.exit.ask");
/// The moment at which the body first makes a charged paid read and then refuses.
const PAID_REFUSING: u64 = 3_888;

/// The one moment of the test's clock at which the pack's body refuses, with this word.
const REFUSING: u64 = 3_777;
const BODY_REFUSED: Name = Name::new("linecase.body_refused");
/// The hook that skips every send, when the pack declares it.
const SKIPS: Name = Name::new("linecase.skips");
/// The moments of the test's clock at which that hook answers the door's two passes of one firing differently: it
/// lets the first pass since the vault was opened through (the tick's hold) and skips every later one (the run).
const SKIPS_THE_RUN: std::ops::Range<u64> = 3_500..3_600;

/// The pack, with the way its one verb says it is undone; `hooked`: with a hook before that verb which skips it.
fn declaration_of(undo: Undo, hooked: bool) -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(SENT, SENT, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.keys = vec![KeyDecl::new(PRICE, Value::Int(5), Value::Int(0), CompareRule::SmallerIsStricter)];
    let mut send = VerbDecl::write(SEND, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, undo, &[KEEP]);
    send.losses = vec![Loss::MoneyLeaving];
    send.money = Some(MoneyOut { quote: Quote::Setting { key: PRICE, unit: UNIT }, payer: PayerLine::OfPlace });
    send = send.calling(EXIT, ASK);
    d.verbs = vec![send];
    d.ports_offered = vec![PortDecl::new(EXIT, FORM, FORM).with(PortOperation::new(ASK, Reach::ReadOutside, FORM, FORM))];
    d.requests.shapes = vec![RequestShape { host: "api.linecase.example".into(), method: "POST".into(), path: "/search".into(), class: RequestClass::Pay }];
    d.jobs = vec![JobDecl::new(SEND, When::Every { period_ms: 3_600_000 }).under_power(powers::WORK).paid().may_be_taken_again()];
    d.grant_asked.powers.insert(powers::WORK);
    if hooked {
        let before = core_pack_api::HookAt::Before(core_pack_api::VerbSelector { verbs: vec![core_pack_api::VerbPattern::Exact(SEND)], keys: Vec::new() });
        d.hooks = vec![core_pack_api::HookDecl { name: SKIPS, at: before, actors: Vec::new(), priority: 0, outcomes: vec![core_pack_api::OutcomeKind::Skip] }];
    }
    d
}

/// The pack's body: one row per act.
struct Body(Undo, bool, std::sync::atomic::AtomicUsize);

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration_of(self.0.clone(), self.1).pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, _: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if cx.at.0 == PAID_REFUSING {
            let request = RequestFrame { host: "api.linecase.example".into(), method: "POST".into(), path: "/search".into(), body: b"grey herons".to_vec(), ..Default::default() };
            let _ = core.call_port(&PortCall::new(EXIT, ASK), &request.encode(), None).answered();
            return Err(Refusal::new(BODY_REFUSED, "the body refuses after its paid read"));
        }
        if cx.at.0 == REFUSING {
            return Err(Refusal::new(BODY_REFUSED, "the body refuses every act of this one moment of the test's clock"));
        }
        let key = RowKey::new(SENT, cx.act.to_stored().to_vec());
        Ok(Answer { batch: Batch::new().put(Draft::of(key, SENT, cx.place, &cx.at.0)), ..Answer::default() })
    }
    fn hook(&self, hook: &Name, cx: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook == &SKIPS {
            if SKIPS_THE_RUN.contains(&cx.at.0) && self.2.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                return Ok(Vec::new());
            }
            return Ok(vec![HookOutcome::Skip { reason: "the hook of this test skips every send".to_string() }]);
        }
        Ok(Vec::new())
    }
}

/// The far side: it answers every paid read at once, charged.
struct Far;

impl OutsidePort for Far {
    fn send(&self, _: Id, _request: &[u8]) -> SendOutcome {
        SendOutcome::Sent { answer: FarAnswer { status: 200, body: b"hits".to_vec(), ..Default::default() }.encode() }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

/// A world of the vault for content.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.line_of_place"), &[b"home world"]))
}

/// A rooted vault in `dir` (start A, the Owner's key), the pack installed by the Owner and nothing else.
fn candidate(dir: &tempfile::TempDir) -> Gate {
    candidate_of(dir, Undo::ByVerb { verb: SEND }, false)
}

/// The vault's folder opened: the first time it makes the vault, and after a stop of the machine it is the same vault.
fn opened(dir: &tempfile::TempDir, undo: Undo, hooked: bool, t: Times) -> Gate {
    let mut ports = Ports::default();
    ports.outside.insert(EXIT, Arc::new(Far));
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![declaration_of(undo.clone(), hooked)],
        bodies: vec![Arc::new(Body(undo, hooked, Default::default()))],
        ports,
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"))
}

fn candidate_of(dir: &tempfile::TempDir, undo: Undo, hooked: bool) -> Gate {
    let mut gate = opened(dir, undo.clone(), hooked, at(1_000));
    done(call_framed(&mut gate, "install", &Name::new("pack.install"), ActInput { args: declaration_of(undo, hooked).encode(), ..ActInput::default() }, vault_place(), at(1_100)));
    gate
}

fn open_line(gate: &mut Gate, name: &str, payer: Id, place: Place, t: Times) -> LineId {
    let spec = LineSpec { payer, unit: Unit::new(UnitClass::Credit, UNIT), place, issuer: Some(core_machine::MachineId(gate.machine)) };
    postcard::from_bytes(&done(call(gate, name, "line.open", &spec, vault_place(), t)).0).expect("the line's id")
}

fn counted(gate: &mut Gate, name: &str, line: LineId, t: Times) -> (u64, u64) {
    let seen: LineSeen = postcard::from_bytes(&done(call(gate, name, "line.read", &line, vault_place(), t)).0).expect("the line as seen");
    (seen.held, seen.spent)
}

fn holds(gate: &Gate) -> Vec<HoldRow> {
    gate.store.snapshot().scan(&core_line::TABLE_HOLD, b"").into_iter().filter_map(|(_, row)| core_line::hold_row_of(&row)).collect()
}

fn sent(gate: &Gate) -> usize {
    gate.store.snapshot().scan(&SENT, b"").len()
}

/// The door of a verb that declares `PayerLine::OfPlace`: with no line at or above its place the act is refused with
/// the Gate's word and nothing is held; with a line of the quote's unit at its place the act's hold is on that line,
/// for that act, and the act's commit spends it.
#[test]
fn a_verb_that_pays_from_the_line_of_its_place_is_held_against_that_line_and_refused_with_no_line() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = candidate(&dir);
    let report = gate.tick(at(1_110), TickBudget::default());
    let ann = gate.folded.people.first_person().expect("the first person").0;
    match call(&mut gate, "no line yet", SEND.as_str(), &(), home(), at(1_200)) {
        CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, judge::words::NO_LINE_OF_PLACE, "{refusal} (the tick: {:?})", report.refused),
        other => panic!("the act was not refused: {other:?}"),
    }
    assert!(holds(&gate).is_empty() && sent(&gate) == 0, "nothing is held and nothing is sent");
    let line = open_line(&mut gate, "line", ann, home(), at(1_300));
    let (_, receipt) = done(call(&mut gate, "with a line", SEND.as_str(), &(), home(), at(1_400)));
    let held: Vec<HoldRow> = holds(&gate).into_iter().filter(|h| h.held_for.id() == receipt.call.0).collect();
    assert_eq!(held.iter().map(|h| (h.line, h.amount)).collect::<Vec<_>>(), [(line, 5)], "one hold for the act, on the line of its place");
    assert_eq!(counted(&mut gate, "read", line, at(1_500)), (0, 5), "held before the act, spent by its commit");
}

/// The tries of every piece of work in the vault.
fn tries(gate: &Gate) -> Vec<core_run::TryRow> {
    let view = gate.store.snapshot();
    view.scan(&core_run::TABLE_TRY, b"").into_iter().filter_map(|(key, _)| core_run::read_try(&view, core_run::TryId(Id::from_stored(&key)?))).collect()
}

/// The repeat of a landed act spends nothing and closes its try. The machine stops after the firing's act landed and
/// before the try's end was written; the vault is opened again; when the lease of the crashed try has run out and
/// the Schedule fires the occurrence again, the firing takes no second hold, is claimed with the act's spent hold,
/// gets the act's first answer and closes: one row sent, one spend, and no tick refuses it for its hold.
#[test]
fn after_a_landed_act_and_a_reopen_a_paid_jobs_occurrence_closes_with_one_spend() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = candidate(&dir);
    gate.tick(at(1_110), TickBudget::default());
    let line = open_line(&mut gate, "line", judge::pack_holder(&PACK).id, vault_place(), at(2_100));
    crate::tick::tick_until(&mut gate, at(3_000), super::due::CORE_JOBS, b"act");
    assert_eq!((sent(&gate), tries(&gate).len()), (1, 1), "the act landed and its try is still open");
    drop(gate);
    let mut gate = opened(&dir, Undo::ByVerb { verb: SEND }, false, at(4_000));
    let mut refused = Vec::new();
    for minute in 1..=45 {
        refused.extend(gate.tick(at(4_000 + minute * 60_000), TickBudget::default()).refused);
    }
    assert!(!refused.iter().any(|r| r.word == core_run::words::HOLD_NOT_HELD), "no firing is refused for its hold: {refused:?}");
    assert_eq!(sent(&gate), 1, "the act is not done twice");
    assert_eq!(tries(&gate).len(), 2, "the occurrence fired again as a second try: {refused:?}");
    let done = Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done));
    assert!(tries(&gate).iter().any(|t| (t.state(), t.closed_as()) == (core_run::TryState::Closed, done)), "the second try closes as done: {refused:?}");
    assert!(tries(&gate).iter().all(|t| !matches!(t.state(), core_run::TryState::Running | core_run::TryState::Parked)), "and no try is left open");
    assert_eq!(holds(&gate).len(), 1, "no second hold");
    assert_eq!(counted(&mut gate, "read", line, at(3_000_000)), (0, 5), "one spend");
}

/// A firing whose own run is refused before the door's hold step gives back the hold its tick took. The tick takes
/// the hold (the hook lets the hold's pass through), the work is claimed, and the firing's own run is then refused by
/// the hook: the door never reached its hold step, so it had no hold of its own to give back. The firing's closing
/// commit gives the tick's hold back: the try ends failed and nothing stays held on the payer's line.
#[test]
fn a_firing_refused_before_the_doors_hold_step_gives_back_the_hold_its_tick_took() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = candidate_of(&dir, Undo::ByVerb { verb: SEND }, true);
    gate.tick(at(1_110), TickBudget::default());
    let line = open_line(&mut gate, "line", judge::pack_holder(&PACK).id, vault_place(), at(2_100));
    let report = gate.tick(at(SKIPS_THE_RUN.start), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == crate::call::words::SKIPPED_BY_HOOK), "the firing's run was refused by the hook: {:?}", report.refused);
    let held = holds(&gate);
    assert_eq!(held.len(), 1, "the tick took the firing's hold: {:?}", report.refused);
    assert_eq!(tries(&gate).iter().map(|t| (t.state(), t.record().hold)).collect::<Vec<_>>(), [(core_run::TryState::Closed, Some(held[0].hold))], "the work was claimed with it and its try is closed");
    assert_eq!((held[0].stage, held[0].given_back), (core_line::HoldStage::GivenBack, Some(core_line::NotHappened::RefusedBeforeSent)), "the hold was given back");
    assert_eq!((sent(&gate), counted(&mut gate, "read", line, at(3_700))), (0, (0, 0)), "nothing ran and nothing stays held on the payer's line");
}

/// SC-7 before the hold: a paid job whose pack's Grant was taken back takes no hold at the tick and claims no work;
/// its Schedule's row is refused as the Grant's loss (CHOICE C35: the row is written in a commit of its own), and
/// the report does not name a missing hold.
#[test]
fn a_paid_job_whose_packs_grant_was_taken_back_takes_no_hold_and_its_row_is_refused_as_the_grants_loss() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = candidate(&dir);
    gate.tick(at(1_110), TickBudget::default());
    let line = open_line(&mut gate, "line", judge::pack_holder(&PACK).id, vault_place(), at(2_100));
    let pack = judge::pack_holder(&PACK);
    let grant = gate.folded.grant.standing_of(&pack).first().expect("the pack's own Grant").id;
    done(call(&mut gate, "take back", "grant.take_back", &core_grant::fold::TakeBack { grant }, vault_place(), at(2_200)));
    let due = |gate: &Gate| gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"");
    let before = due(&gate);
    let report = gate.tick(at(3_000), TickBudget::default());
    assert!(!report.refused.iter().any(|r| r.word == core_run::words::HOLD_NOT_HELD), "the report names no missing hold: {:?}", report.refused);
    assert!(report.refused.iter().any(|r| r.word == core_grant::words::MISSING_POWER), "it says the pack lost the power: {:?}", report.refused);
    assert!(holds(&gate).is_empty() && sent(&gate) == 0 && tries(&gate).is_empty(), "no hold, no run, no work claimed");
    assert!(before.len() == 1 && due(&gate).len() == 1 && due(&gate) != before, "the job's row stays and was written by the refusal: {:?}", report.refused);
    assert!(core_schedule::started(&gate.store.snapshot()).is_empty(), "and it was not started");
    assert_eq!(counted(&mut gate, "read", line, at(3_100)), (0, 0), "nothing is held on the payer's line");
}

/// A hold that was given back binds nothing, at the tick (CHOICE C75): the first try of a paid occurrence takes its
/// hold at the price in force, its act is refused in the body and the door gives the hold back; the price Setting
/// is changed; the occurrence's next try takes the act's hold again at the new price, and its act lands and spends it.
#[test]
fn a_paid_occurrence_whose_price_changed_between_two_tries_runs_at_the_new_price() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = candidate(&dir);
    gate.tick(at(1_110), TickBudget::default());
    let line = open_line(&mut gate, "line", judge::pack_holder(&PACK).id, vault_place(), at(2_100));
    let report = gate.tick(at(REFUSING), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == BODY_REFUSED), "the first firing's act was refused in the body: {:?}", report.refused);
    assert_eq!(holds(&gate).iter().map(|h| (h.amount, h.stage)).collect::<Vec<_>>(), [(5, core_line::HoldStage::GivenBack)], "the first try's hold, at the first price, was given back");
    let cheaper = crate::core_body::part_a::setting::SlotValue { key: PRICE, place: core_setting::SettingPlace::Vault, value: Value::Int(3) };
    done(call(&mut gate, "a new price", "setting.set", &cheaper, vault_place(), at(REFUSING + 1)));
    let mut refused = Vec::new();
    for minute in 1..=120 {
        if sent(&gate) == 1 {
            break;
        }
        refused = gate.tick(at(REFUSING + 1 + minute * 60_000), TickBudget::default()).refused;
    }
    assert_eq!(sent(&gate), 1, "the second try's act landed: {refused:?}");
    assert_eq!(holds(&gate).iter().map(|h| (h.line, h.amount, h.take)).collect::<Vec<_>>(), [(line, 3, 1)], "the act's hold, taken again at the new price");
    assert_eq!(counted(&mut gate, "read", line, at(REFUSING + 9_000_000)), (0, 3), "one spend at the new price, nothing left held");
}

// Loss: the tick hands the hold back as surely not sent, releasing charged money for the next firing to spend again.
#[test]
fn a_paid_firing_that_may_have_paid_for_a_read_holds_its_hold_when_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = candidate(&dir);
    gate.tick(at(1_110), TickBudget::default());
    let line = open_line(&mut gate, "line", judge::pack_holder(&PACK).id, vault_place(), at(2_100));
    let report = gate.tick(at(PAID_REFUSING), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == BODY_REFUSED), "the act was refused after its paid read: {:?}", report.refused);
    let held = holds(&gate);
    assert_eq!(held.len(), 1, "the tick took the firing's hold: {:?}", report.refused);
    assert_eq!((held[0].stage, held[0].given_back), (core_line::HoldStage::Held, None), "a read that may have been paid keeps its hold");
    assert_eq!(counted(&mut gate, "read", line, at(PAID_REFUSING + 100)), (5, 0), "the charged hold still stands on the payer's line");
}
