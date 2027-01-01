//! T17, LN-4. Both a direct verb and a paid job must reserve against the line of their place.

use crate::core_body::part_b::line::LineSeen;
use crate::g1::{at, call, done, install_pack, refused};
use crate::laboratory::{Pack, Rooting, Run, done_as, hook_decl, on_verb, open_in, pack_of, pack_with_hooks, table};
use crate::open::vault_place;
use std::sync::atomic::{AtomicBool, Ordering};
use crate::tick::TickBudget;
use crate::types::Ports;
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_line::{HoldRow, LineId, LineSpec, Unit, UnitClass};
use core_pack_api::{Answer, BodyForm, Declaration, EffectDecl, HookOutcome, MoneyOut, PayerLine, Quote, Undo, VerbDecl, Version, FarAnswer, PortCall, PortDecl, PortOperation, Reach, RequestFrame};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey, View};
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
const BODY_REFUSED: Name = Name::new("linecase.body_refused");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![table(&SENT)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.keys = vec![KeyDecl::new(PRICE, Value::Int(5), Value::Int(0), CompareRule::SmallerIsStricter)];
    let mut send = VerbDecl::write(SEND, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SEND }, &[KEEP]);
    send.losses = vec![Loss::MoneyLeaving];
    send.money = Some(MoneyOut { quote: Quote::Setting { key: PRICE, unit: UNIT }, payer: PayerLine::OfPlace });
    send = send.calling(EXIT, ASK);
    d.verbs = vec![send];
    d.ports_offered = vec![PortDecl::new(EXIT, FORM, FORM).with(PortOperation::new(ASK, Reach::ReadOutside, FORM, FORM))];
    d.requests.shapes = vec![RequestShape { host: "api.linecase.example".into(), method: "POST".into(), path: "/search".into(), class: RequestClass::Pay }];
    d.jobs = vec![JobDecl::new(SEND, When::Every { period_ms: 3_600_000 }).under_power(powers::WORK).paid().may_be_taken_again()];
    d.grant_asked.powers.insert(powers::WORK);
    d
}

fn send(run: Run) -> Result<Answer, Refusal> {
    let key = RowKey::new(SENT, run.cx.act.to_stored().to_vec());
    let row = Draft::of(key, SENT, run.cx.place, &run.cx.at.0);
    Ok(Answer { batch: Batch::new().put(row), ..Answer::default() })
}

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

fn open(dir: &tempfile::TempDir, pack: &Pack, ms: u64) -> Gate {
    let mut ports = Ports::default();
    ports.outside.insert(EXIT, Arc::new(Far));
    open_in(dir, Rooting::Rooted, std::slice::from_ref(pack), &[], ports, at(ms))
}

fn installed(dir: &tempfile::TempDir, pack: &Pack) -> Gate {
    let mut gate = open(dir, pack, 1_000);
    install_pack(&mut gate, &pack.0, 1_100);
    // The first firing is due at install, before the payer has a credit line.
    let report = gate.tick(at(1_110), TickBudget::default());
    assert!(matches!(report.refused.as_slice(), [r] if r.word == judge::words::NO_LINE_OF_PLACE), "{:?}", report.refused);
    assert!(holds(&gate).is_empty() && tries(&gate).is_empty());
    gate
}

fn open_line(gate: &mut Gate, payer: Id, place: Place, ms: u64) -> LineId {
    let spec = LineSpec { payer, unit: Unit::new(UnitClass::Credit, UNIT), place, issuer: Some(core_machine::MachineId(gate.machine)) };
    done_as(call(gate, "line", "line.open", &spec, vault_place(), at(ms)))
}

fn paid_job(dir: &tempfile::TempDir, pack: &Pack) -> (Gate, LineId) {
    let mut gate = installed(dir, pack);
    let line = open_line(&mut gate, judge::pack_holder(&PACK).id, vault_place(), 2_100);
    (gate, line)
}

fn counted(gate: &mut Gate, line: LineId, ms: u64) -> (u64, u64) {
    let seen: LineSeen = done_as(call(gate, "read", "line.read", &line, vault_place(), at(ms)));
    (seen.held, seen.spent)
}

fn holds(gate: &Gate) -> Vec<HoldRow> {
    gate.store.snapshot().scan(&core_line::TABLE_HOLD, b"").into_iter().filter_map(|(_, row)| core_line::hold_row_of(&row)).collect()
}

fn sent(gate: &Gate) -> usize {
    gate.store.snapshot().scan(&SENT, b"").len()
}

#[test]
fn a_verb_that_pays_from_the_line_of_its_place_is_held_against_that_line_and_refused_with_no_line() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &pack_of(declaration(), send));
    let ann = gate.folded.people.first_person().expect("the first person").0;
    let denied = call(&mut gate, "no line yet", SEND.as_str(), &(), home(), at(1_200));
    assert_eq!(refused(denied).word, judge::words::NO_LINE_OF_PLACE);
    assert!(holds(&gate).is_empty() && sent(&gate) == 0, "nothing is held and nothing is sent");
    let line = open_line(&mut gate, ann, home(), 1_300);
    let (_, receipt) = done(call(&mut gate, "with a line", SEND.as_str(), &(), home(), at(1_400)));
    let held: Vec<HoldRow> = holds(&gate).into_iter().filter(|h| h.held_for.id() == receipt.call.0).collect();
    assert_eq!(held.iter().map(|h| (h.line, h.amount)).collect::<Vec<_>>(), [(line, 5)], "one hold for the act, on the line of its place");
    assert_eq!(counted(&mut gate, line, 1_500), (0, 5), "held before the act, spent by its commit");
}

/// The tries of every piece of work in the vault.
fn tries(gate: &Gate) -> Vec<core_run::TryRow> {
    let view = gate.store.snapshot();
    view.scan(&core_run::TABLE_TRY, b"").into_iter().filter_map(|(key, _)| core_run::read_try(&view, core_run::TryId(Id::from_stored(&key)?))).collect()
}

/// A crash between the act commit and the end of its try must not duplicate the spend.
#[test]
fn after_a_landed_act_and_a_reopen_a_paid_jobs_occurrence_closes_with_one_spend() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let pack = pack_of(declaration(), send);
    let (mut gate, line) = paid_job(&dir, &pack);
    crate::tick::tick_until(&mut gate, at(3_000), super::due::CORE_JOBS, b"act");
    assert_eq!((sent(&gate), tries(&gate).len()), (1, 1), "the act landed and its try is still open");
    drop(gate);
    let mut gate = open(&dir, &pack, 4_000);
    let mut refused = Vec::new();
    for minute in 1..=45 {
        refused.extend(gate.tick(at(4_000 + minute * 60_000), TickBudget::default()).refused);
    }
    assert!(!refused.iter().any(|r| r.word == core_run::words::HOLD_NOT_HELD), "no firing is refused for its hold: {refused:?}");
    assert_eq!(sent(&gate), 1, "the act is not done twice");
    let attempts = tries(&gate);
    assert_eq!(attempts.len(), 2, "the occurrence fired again as a second try: {refused:?}");
    let done = Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done));
    assert!(attempts.iter().any(|t| (t.state(), t.closed_as()) == (core_run::TryState::Closed, done)), "the second try closes as done: {refused:?}");
    assert!(attempts.iter().all(|t| !matches!(t.state(), core_run::TryState::Running | core_run::TryState::Parked)), "and no try is left open");
    assert_eq!(holds(&gate).len(), 1, "no second hold");
    assert_eq!(counted(&mut gate, line, 3_000_000), (0, 5), "one spend");
}

#[test]
fn a_firing_refused_before_the_doors_hold_step_gives_back_the_hold_its_tick_took() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut d = declaration();
    let before = core_pack_api::HookAt::Before(on_verb(SEND));
    d.hooks = vec![hook_decl("linecase.skips", before, &[core_pack_api::OutcomeKind::Skip])];
    let ran = Arc::new(AtomicBool::new(false));
    let phase = ran.clone();
    let pack = pack_with_hooks(d, send, move |_, _, _, _| {
        if phase.swap(true, Ordering::SeqCst) {
            return Ok(vec![HookOutcome::Skip { reason: "skip the run".into() }]);
        }
        Ok(vec![])
    });
    let (mut gate, line) = paid_job(&dir, &pack);
    // Allow the tick to take its hold, then skip the actual run.
    ran.store(false, Ordering::SeqCst);
    let report = gate.tick(at(3_500), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == crate::call::words::SKIPPED_BY_HOOK), "the firing's run was refused by the hook: {:?}", report.refused);
    let held = holds(&gate);
    assert_eq!(held.len(), 1, "the tick took the firing's hold: {:?}", report.refused);
    assert_eq!(tries(&gate).iter().map(|t| (t.state(), t.record().hold)).collect::<Vec<_>>(), [(core_run::TryState::Closed, Some(held[0].hold))], "the work was claimed with it and its try is closed");
    assert_eq!((held[0].stage, held[0].given_back), (core_line::HoldStage::GivenBack, Some(core_line::NotHappened::RefusedBeforeSent)), "the hold was given back");
    assert_eq!((sent(&gate), counted(&mut gate, line, 3_700)), (0, (0, 0)), "nothing ran and nothing stays held on the payer's line");
}

/// SC-7, C35. The grant loss must update the schedule row without claiming work.
#[test]
fn a_paid_job_whose_packs_grant_was_taken_back_takes_no_hold_and_its_row_is_refused_as_the_grants_loss() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, line) = paid_job(&dir, &pack_of(declaration(), send));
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
    assert_eq!(counted(&mut gate, line, 3_100), (0, 0), "nothing is held on the payer's line");
}

/// C75. A returned hold cannot bind the price of a later try.
#[test]
fn a_paid_occurrence_whose_price_changed_between_two_tries_runs_at_the_new_price() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let retry = AtomicBool::new(false);
    let pack = pack_of(declaration(), move |run| {
        if retry.swap(true, Ordering::SeqCst) {
            send(run)
        } else {
            Err(Refusal::new(BODY_REFUSED, "the first try refuses"))
        }
    });
    let (mut gate, line) = paid_job(&dir, &pack);
    let firing = 3_777;
    let report = gate.tick(at(firing), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == BODY_REFUSED), "the first firing's act was refused in the body: {:?}", report.refused);
    assert_eq!(holds(&gate).iter().map(|h| (h.amount, h.stage)).collect::<Vec<_>>(), [(5, core_line::HoldStage::GivenBack)], "the first try's hold, at the first price, was given back");
    let cheaper = crate::core_body::part_a::setting::SlotValue { key: PRICE, place: core_setting::SettingPlace::Vault, value: Value::Int(3) };
    done(call(&mut gate, "a new price", "setting.set", &cheaper, vault_place(), at(firing + 1)));
    let mut refused = Vec::new();
    for minute in 1..=120 {
        if sent(&gate) == 1 {
            break;
        }
        refused = gate.tick(at(firing + 1 + minute * 60_000), TickBudget::default()).refused;
    }
    assert_eq!(sent(&gate), 1, "the second try's act landed: {refused:?}");
    assert_eq!(holds(&gate).iter().map(|h| (h.line, h.amount, h.take)).collect::<Vec<_>>(), [(line, 3, 1)], "the act's hold, taken again at the new price");
    assert_eq!(counted(&mut gate, line, firing + 9_000_000), (0, 3), "one spend at the new price, nothing left held");
}

#[test]
fn a_paid_firing_that_may_have_paid_for_a_read_holds_its_hold_when_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let pack = pack_of(declaration(), |run| {
        let request = RequestFrame {
            host: "api.linecase.example".into(), method: "POST".into(),
            path: "/search".into(), body: b"grey herons".to_vec(), ..Default::default()
        };
        let read = run.core.call_port(&PortCall::new(EXIT, ASK), &request.encode(), None).answered()?;
        assert_eq!(FarAnswer::read(&read).unwrap().body, b"hits");
        Err(Refusal::new(BODY_REFUSED, "the body refuses after its paid read"))
    });
    let (mut gate, line) = paid_job(&dir, &pack);
    let report = gate.tick(at(3_888), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == BODY_REFUSED), "the act was refused after its paid read: {:?}", report.refused);
    let held = holds(&gate);
    assert_eq!(held.len(), 1, "the tick took the firing's hold: {:?}", report.refused);
    assert_eq!((held[0].stage, held[0].given_back), (core_line::HoldStage::Held, None), "a read that may have been paid keeps its hold");
    assert_eq!(counted(&mut gate, line, 3_988), (5, 0), "the charged hold still stands on the payer's line");
}
