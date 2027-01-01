use super::due::CoreMove;
use super::*;
use crate::Gate;
use crate::laboratory::{at, declared, done, done_as, encode, grant_of, held, key_proof, plain_input, pack_of, table, writes};
use crate::core_body::part_b::checkin::AnswerArgs;
use crate::core_body::part_b::people::{InvitationArgs, Invited, EnrolKeyArgs};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_rows::scope::Moment;
use core_rows::store::Batch;
use crate::judge::pack_holder;
use crate::open::{Start, vault_place as place};
use crate::laboratory::{Rooting, open_in};
use tempfile::TempDir;
use crate::types::{CallId, CallReq, HeldId, ReceiptEnd, Times};
use core_checkin::{AskId, ProofKind, Reply};
use core_grant::Reach;
use core_pack_api::{ActInput, Answer, Declaration, Undo};
use core_people::acts::KeyClass;
use core_people::{PersonId, PersonKind, Presented};
use core_decls::schedule::{JobDecl, When};
use core_schedule::{DueItem, DueKey, DueRow};
use core_secret::KeyHandle;
use core_rows::store::{Draft, Expected, RowKey, View};
use serde::Serialize;

fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    plain_input(args).encode()
}

const TRIAL: Name = Name::new("trial");
/// The job, and the verb of the same name its firing calls.
const TRIAL_SWEEP: Name = Name::new("trial.sweep");
/// One row per firing, keyed by the firing's act.
const TRIAL_RAN: Name = Name::new("trial.ran");
fn trial_pack() -> Declaration {
    let mut d = declared(TRIAL, &[]);
    d.kinds.push(table(&TRIAL_RAN));
    let mut sweep = writes(&TRIAL, &TRIAL_SWEEP);
    sweep.access = core_pack_api::Access::Write {
        class: core_checkin::classes::REVERSIBLE_WORK,
        undo: Undo::OneWay,
    };
    d.verbs.push(sweep);
    d.jobs.push(JobDecl::new(TRIAL_SWEEP, When::Every { period_ms: 100 }));
    d
}

/// The row the trial pack's sweep is asked to read (read coverage), in the pack's own table.
fn trial_source() -> RowKey {
    RowKey::new(TRIAL_RAN, b"the source".to_vec())
}

fn ran(g: &Gate) -> usize {
    g.store.snapshot().scan(&TRIAL_RAN, b"").len()
}

fn reopen(dir: &TempDir, with_trial: bool) -> Gate {
    let open = |packs: &[_]| open_in(dir, Rooting::Unrooted, packs, &[], Default::default(), at(1_000));
    if !with_trial {
        return open(&[]);
    }
    let pack = pack_of(trial_pack(), |run| {
        assert_eq!(*run.verb, TRIAL_SWEEP);
        let key = RowKey::new(TRIAL_RAN, run.cx.act.to_stored().to_vec());
        let asked = run.view.get(&trial_source())
            .map(|row| core_pack_api::AskedToRead::whole(trial_source(), row.version()))
            .into_iter().collect();
        let batch = Batch::new().expect(key.clone(), Expected::Absent)
            .put(Draft::of(key, TRIAL_RAN, run.cx.place, &run.cx.at.0));
        Ok(Answer { output: b"swept".to_vec(), batch, asked, ..Answer::default() })
    });
    open(&[pack])
}

fn owner_req(call: &str, verb: Name, input: Vec<u8>) -> CallReq {
    CallReq { call: CallId::of(&[call.as_bytes()]), verb, input, presented: Presented::OneMachine, for_whom: None, place: place() }
}

fn key_req(g: &Gate, key: &KeyHandle, call: &str, verb: Name, input: Vec<u8>, t: Times) -> CallReq {
    let mut request = owner_req(call, verb, input);
    request.presented = key_proof(&g.keystore, key, g, request.call, t);
    request
}

fn tick_until_quiet(g: &mut Gate, from: u64) {
    for ms in from..from + 4 {
        let report = g.tick(at(ms), TickBudget::default());
        if report.drained == 0 && report.refused.is_empty() && report.receipts.iter().all(|r| r.verb == VERB_TICK) {
            return;
        }
    }
    panic!("not quiet within four ticks of {from}")
}

fn admit(g: &mut Gate, who: &str, invite_at: u64, accept_at: u64) -> PersonId {
    let invite = crate::laboratory::invitation(who, PersonKind::Human, false, 10_000_000);
    let req = owner_req(&format!("invite {who}"), Name::new("people.invite"), frame(&invite));
    let invited: Invited = done_as(g.call(req, at(invite_at)));
    let accept = InvitationArgs { invitation: invited.invitation };
    let req = owner_req(&format!("{who} accepts"), Name::new("people.accept"), frame(&accept));
    done(g.call(req, at(accept_at)));
    invited.person
}

// Admit Bob before rooting, then enrol his device under the new owner key.
fn two_people(d: &TempDir) -> (Gate, KeyHandle) {
    let mut g = reopen(d, false);
    let bob = admit(&mut g, "Bob", 1_100, 1_200);
    g.root(Start::OwnersKey, at(1_300)).expect("start A: rooted by the owner's key, every person the rows hold admitted");
    let ann_key = g.signing_key.expect("the owner's key signs on this machine");
    let bob_key = g.keystore.generate();
    let bob_pub = g.keystore.public(&bob_key).expect("bob's key");
    let vault = g.folded.vault.vault();
    let message = core_people::acts::possession_message(vault, bob, bob_pub, KeyClass::Device);
    let possession = g.keystore.sign(&bob_key, core_people::acts::PURPOSE_KEY_POSSESSION, &message).expect("bob's key signs its possession");
    let enrol = EnrolKeyArgs { person: bob, key: bob_pub, class: KeyClass::Device, possession: Some(possession) };
    let t = at(1_400);
    // Card T10: a change of keys is a guarded act; the Owner's own is held for her one confirm.
    let (enrolment, _) = held(g.call(key_req(&g, &ann_key, "enrol bob's key", Name::new("people.enrol_key"), frame(&enrol), t), t));
    let confirmed = crate::walk::bench::confirm_held(&mut g, &enrolment, t, |g, a, t| {
        let req = key_req(g, &ann_key, "confirm bob's key", Name::new("checkin.answer"), frame(a), t);
        g.call(req, t)
    });
    assert!(confirmed.refused.is_empty(), "{:?}", confirmed.refused);
    let mut give = grant_of(Holder::person(bob), &[core_decls::grant::powers::WORK]);
    give.reach = Reach::At(place());
    let t = at(1_500);
    done(g.call(key_req(&g, &ann_key, "give bob", Name::new("grant.give"), frame(&give), t), t));
    let asks = crate::laboratory::work_policy(g.first_person().unwrap(), bob, core_checkin::Mode::AlwaysAsk);
    let t = at(1_510);
    let verb = Name::new("checkin.write_mode_row");
    done(g.call(key_req(&g, &ann_key, "bob always asks", verb, frame(&asks), t), t));
    (g, bob_key)
}

// Test runs are external. The owner records the verdict through the Gate (gate-j2-12).
fn install_trial(g: &mut Gate, t: u64) {
    let decl = trial_pack();
    done(g.call(owner_req(&format!("install {}", decl.name), core_pack::verbs::INSTALL, ActInput { args: decl.encode(), ..ActInput::default() }.encode()), at(t)));
    let verdict = crate::core_body::part_a::pack::VerdictArgs { pack: decl.name.clone(), hash: decl.content_hash(), passed: true };
    done(g.call(owner_req(&format!("the {}'s test run passed", decl.name), crate::core_body::part_a::pack::RECORD_VERDICT, frame(&verdict)), at(t)));
}

// Installation commits the first due row before the tick rebuilds its tables (T17).
const FIRST_OCCURRENCE: Moment = Moment(1_200);

/// The trial pack's own Grant for its verb, given by the Owner (start C: Grant's rows).
fn give_trial(g: &mut Gate, t: u64) {
    // Jobs without a subject require vault-wide reach.
    let give = grant_of(pack_holder(&TRIAL), &[TRIAL_SWEEP]);
    done(g.call(owner_req("give trial", Name::new("grant.give"), frame(&give)), at(t)));
}

fn held_on_disk(d: &TempDir) -> (Gate, AskId, DueKey, Moment) {
    let (mut g, bob_key) = two_people(d);
    g.keystore.save().expect("bob's key is saved");
    tick_until_quiet(&mut g, 1_600);
    let t = at(2_000);
    let args = encode(&crate::laboratory::stated_record("words", b"bob 3"));
    let input = ActInput { place: Some(place()), args, ..ActInput::default() }.encode();
    let request = key_req(&g, &bob_key, "bob writes", Name::new("memory.put_record"), input, t);
    let (held_id, _) = held(g.call(request, t));
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("held");
    let copy = super::due::this_copy(&g);
    let wait = core_schedule::due(&g.store.snapshot(), Moment(u64::MAX), &copy)
        .into_iter()
        .find(|i| i.key.job == core_checkin::JOB_RUNG_WAIT)
        .expect("the ask's first rung waits on a due row");
    (g, row.ask, wait.key, wait.due_at)
}

fn ask_now(g: &Gate, ask: AskId) -> (core_checkin::AskState, u32) {
    let (a, _) = core_checkin::read_ask(&g.store.snapshot(), ask).expect("the ask");
    (a.state, a.rung)
}

/// The claim landed, then the process died before Run's "started". At the first tick after the
/// open, Run's `after_restart` closes the claimed try as lapsed; declared "may be taken again"
/// (this table), the Schedule backs off and fires the same occurrence again, and the ask moves.
#[test]
fn a_crash_after_the_claim_of_a_rungs_wait_loses_nothing_when_the_core_job_may_be_taken_again() {
    let d = tempfile::tempdir().unwrap();
    let (mut g, ask, wait, due_at) = held_on_disk(&d);
    let before = ask_now(&g, ask);
    let report = tick_until(&mut g, at(due_at.0), CORE_JOBS, b"claim");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    drop(g);

    let mut g = reopen(&d, false);
    let mut t = due_at.0 + 1;
    for _ in 0..8 {
        crate::g1::quiet_tick(&mut g, t);
        let Some(row) = g.store.snapshot().get(&wait.row_key()) else { break };
        let row = DueRow::from_row(&row).expect("the wait's row");
        t = row.due_at().0.max(t + 1);
    }
    assert!(g.store.snapshot().get(&wait.row_key()).is_none(), "the occurrence ran and its one-time row is gone");
    assert_ne!(ask_now(&g, ask), before, "the rung's wait acted on the ask: {:?}", ask_now(&g, ask));
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&wait, due_at)).expect("the wait's work");
    assert_eq!((work.tries(), work.outcome()), (2, Some(&core_run::WorkOutcome::Done)), "the lapsed claim, then the next try");
}

const TRIAL_EVERY: Name = Name::new("gate.trial_every");

fn trial_every_decl() -> JobDecl {
    JobDecl::new(TRIAL_EVERY, When::Every { period_ms: 100 })
}

/// One row per firing of an occurrence: (occurrence, how many times its move ran).
fn trial_every_move(g: &mut Gate, item: &DueItem, _t: Times) -> Result<CoreMove, Refusal> {
    let key = RowKey::new(TRIAL_RAN, item.occurrence.0.to_be_bytes().to_vec());
    let n = g.store.snapshot().get(&key).map_or(0, |r| r.read::<u64>().expect("run count"));
    Ok(CoreMove::batch(Batch::new().put(Draft::of(key, TRIAL_RAN, item.place, &(n + 1)))))
}

const EVERY_TAKEN_AGAIN: &[CoreJob] =
    &[CoreJob { job: TRIAL_EVERY, what: "a repeating core job", declare: Some(trial_every_decl), taken_again: true, run: trial_every_move }];
const EVERY_NOT_TAKEN_AGAIN: &[CoreJob] =
    &[CoreJob { job: TRIAL_EVERY, what: "a repeating core job", declare: Some(trial_every_decl), taken_again: false, run: trial_every_move }];

fn every_runs(g: &Gate) -> Vec<(u64, u64)> {
    g.store
        .snapshot()
        .scan(&TRIAL_RAN, b"")
        .into_iter()
        .map(|(k, r)| (u64::from_be_bytes(k[..8].try_into().expect("8 bytes")), r.read::<u64>().expect("a count")))
        .collect()
}

/// Start C on a folder; the first tick's rebuild arms the repeating job and fires it at 1,100.
fn every_on_disk(d: &TempDir, jobs: &[CoreJob]) -> Gate {
    let mut g = reopen(d, true);
    let report = tick_with(&mut g, at(1_100), TickBudget::default(), jobs);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(every_runs(&g), vec![(1_100, 1)], "armed at the first tick and fired");
    g
}

fn ticks(g: &mut Gate, jobs: &[CoreJob], from: u64, to: u64, step: u64) {
    for t in (from..=to).step_by(step as usize) {
        let report = tick_with(g, at(t), TickBudget::default(), jobs);
        assert!(report.refused.is_empty(), "at {t}: {:?}", report.refused);
    }
}

/// The same crash with the job not taken again: the try of the earlier process is unconfirmed
/// (RN-4, RN-9), Run answers `Wait` for ever, the due row stays started, and the job never fires
/// again. No verb of this build writes a try off, so nothing ends it (TRIAL[gate-j2-17]).
#[test]
fn a_crash_after_the_start_of_a_repeating_job_not_taken_again_stops_the_job_for_good() {
    let d = tempfile::tempdir().unwrap();
    let mut g = every_on_disk(&d, EVERY_NOT_TAKEN_AGAIN);
    tick_until(&mut g, at(1_200), EVERY_NOT_TAKEN_AGAIN, b"start");
    drop(g);
    let mut g = reopen(&d, true);
    ticks(&mut g, EVERY_NOT_TAKEN_AGAIN, 1_201, 1_700, 50);
    assert_eq!(every_runs(&g), vec![(1_100, 1)], "nothing ran after the crash");
    let row = g.store.snapshot().get(&DueKey::new(TRIAL_EVERY, None).row_key()).and_then(|r| DueRow::from_row(&r)).expect("the row");
    assert!(row.started_at().is_some(), "the occurrence of 1,200 is never answered");
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&DueKey::new(TRIAL_EVERY, None), Moment(1_200))).expect("the work");
    let latest = work.latest().expect("a try").id;
    assert_eq!(core_run::read_try(&g.store.snapshot(), latest).expect("the try").state(), core_run::TryState::Unconfirmed);
}

/// The act landed, then the process died before Run's end. Taken again, the occurrence fires again;
/// the move's commit carries the act's call key, so the second firing finds the act applied and
/// ends done without running the move twice.
#[test]
fn a_crash_after_the_act_of_a_job_taken_again_does_not_run_its_move_twice() {
    let d = tempfile::tempdir().unwrap();
    let mut g = every_on_disk(&d, EVERY_TAKEN_AGAIN);
    tick_until(&mut g, at(1_200), EVERY_TAKEN_AGAIN, b"act");
    assert_eq!(every_runs(&g), vec![(1_100, 1), (1_200, 1)], "the move landed before the crash");
    drop(g);
    let mut g = reopen(&d, true);
    ticks(&mut g, EVERY_TAKEN_AGAIN, 1_201, 1_600, 1);
    let runs = every_runs(&g);
    assert_eq!(runs[1], (1_200, 1), "the occurrence of 1,200 ran its move once: {runs:?}");
    assert!(runs.len() >= 4, "and the job counts on: {runs:?}");
}

/// Start C on a folder, the trial pack compiled into the build (not installed).
fn start_c_on_disk(d: &TempDir) -> Gate {
    let mut g = reopen(d, true);
    tick_until_quiet(&mut g, 1_100);
    g
}

fn core_write(g: &mut Gate, batch: Batch, t: u64) {
    let mut commit = CoreCommit::new(g, VERB_TICK, b"the test's rows").batch(batch);
    commit.place = place();
    land(g, commit, at(t)).expect("the test's rows land");
}

// Reach the crash boundary through Run's real transitions, committing each one separately.
fn start_work(g: &mut Gate, t: u64, work: core_run::WorkId, act: Id, hold: Option<&core_line::HoldSummary>) -> core_run::TryRef {
    let here = super::due::run_here(g, Moment(t));
    let holder = super::due::worker(g);
    let kind = Name::new(if hold.is_some() { "gate.trial_paid_work" } else { "gate.trial_work" });
    let new = core_run::NewWork {
        work,
        kind: core_run::WorkKind::new(kind),
        place: place(),
        paid: hold.is_some(),
        named: [core_machine::MachineId(g.machine)].into_iter().collect(),
        root: None,
        started_under: core_run::StartedUnder { act, grant: None },
        parent: None,
    };
    let (id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 1_000_000).expect("enqueued");
    core_write(g, batch, t);
    let batch = core_run::claim_under_grant(&g.store.snapshot(), &here, id, holder, 1_000_000, true, hold).expect("claimed");
    core_write(g, batch, t);
    let at_try = core_run::read_try(&g.store.snapshot(), id).expect("the try").reference();
    let started = core_run::start(&g.store.snapshot(), &here, at_try, &holder, true, hold).expect("started");
    let core_run::Started::Running(batch) = started else { panic!("expected a running try") };
    core_write(g, batch, t);
    at_try
}

fn latest_try(g: &Gate, work: core_run::WorkId) -> core_run::TryRow {
    let view = g.store.snapshot();
    let latest = core_run::read_work(&view, work).expect("the work").latest().expect("a try").id;
    core_run::read_try(&view, latest).expect("the try")
}

/// The door behind it (Run's `wake_held_by`): a try parked by an earlier process and woken from
/// the feed is this process's worker's from the wake on, so the same tick's recovery of an earlier
/// boot's tries (`after_restart`, the step after the wake) leaves it running, and its worker ends
/// it. Woken with the worker that parked it, that tick marked it unconfirmed (its kind is not
/// taken again), and the work never ended.
#[test]
fn a_try_parked_before_a_reopen_and_woken_from_the_feed_is_this_processs_and_the_same_tick_leaves_it() {
    let d = tempfile::tempdir().unwrap();
    let mut g = start_c_on_disk(&d);
    // A try of this machine parked on a row, through Run's own moves.
    let here = super::due::run_here(&g, Moment(1_200));
    let holder = super::due::worker(&g);
    let signal = RowKey::new(TRIAL_RAN, b"the signal".to_vec());
    let work = core_run::WorkId(Id::of(PURPOSE_TICK, &[b"a test's work"]));
    let act = Id::of(PURPOSE_TICK, &[b"a test's act"]);
    let at_try = start_work(&mut g, 1_200, work, act, None);
    let batch = core_run::park(&g.store.snapshot(), &here, at_try, core_run::WaitFor::Row(signal.clone())).expect("parked");
    core_write(&mut g, batch, 1_200);
    tick_until_quiet(&mut g, 1_210);
    drop(g);

    let mut g = reopen(&d, true);
    core_write(&mut g, Batch::new().put(Draft::of(signal, TRIAL_RAN, place(), &1u64)), 1_300);
    let report = g.tick(at(1_310), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let woken = core_run::read_try(&g.store.snapshot(), at_try.try_id).expect("the try");
    let worker = super::due::worker(&g);
    assert_ne!(worker, holder, "another process, another worker");
    assert_eq!((woken.state(), woken.holder()), (core_run::TryState::Running, Some(worker)), "woken for this process's worker, and left by its tick");
    let here = super::due::run_here(&g, Moment(1_320));
    let batch = core_run::end(&g.store.snapshot(), &here, woken.reference(), &worker, core_run::EndHow::Done).expect("its worker ends it");
    core_write(&mut g, batch, 1_320);
    let row = core_run::read_work(&g.store.snapshot(), work).expect("the work");
    assert_eq!((row.tries(), row.outcome()), (1, Some(&core_run::WorkOutcome::Done)), "the same try, ended once");
}

/// One firing of `decl` about `subject`, due at `t`, armed by hand under `who`'s Grant.
// Leave the pack’s automatic firing pending alongside the one armed by a person.
fn held_firing_under_a_grant(d: &TempDir) -> (Gate, core_grant::GrantId, DueKey, core_run::WorkId, HeldId, AnswerArgs) {
    let mut g = start_c_on_disk(d);
    give_trial(&mut g, 1_150);
    let who = admit(&mut g, "the armer", 1_160, 1_170);
    let holder = Holder::person(who);
    let mut give = grant_of(holder, &[core_decls::grant::powers::WORK]);
    give.reach = Reach::At(place());
    done(g.call(owner_req("give the armer", Name::new("grant.give"), frame(&give)), at(1_180)));
    let grant = core_grant::grants_of_holder(&g.folded.grant, &holder)[0];
    install_trial(&mut g, 1_200);
    g.tick(at(1_210), TickBudget::default());
    let decl = trial_pack().jobs.remove(0);
    let subject = Id::of(PURPOSE_TICK, &[b"armed under a grant"]);
    let key = DueKey::new(decl.name.clone(), Some(subject));
    let arming = core_schedule::Arming {
        now: Moment(1_220),
        place: place(),
        this_copy: g.copy.storage,
        armed_by: Some(core_schedule::ArmedBy { who: who.0, grant: Some(grant.0), by_arming_power: false }),
    };
    let batch = core_schedule::arm(&g.store.snapshot(), &decl, key.subject, None, &core_schedule::InForce::new(), &arming).unwrap();
    core_write(&mut g, batch, 1_220);
    let report = g.tick(at(1_230), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let work = core_run::work_of_occurrence(&key, Moment(1_220));
    let (held_id, row) = report
        .receipts
        .iter()
        .filter(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Held)
        .filter_map(|r| crate::call::read_held(&g.store.snapshot(), &crate::judge::held_of(r.call)))
        .map(|(row, _)| (row.id, row))
        .find(|(_, row)| matches!(row.origin, crate::call::FrozenOrigin::Job { work: w, .. } if w == work.0))
        .expect("the firing's act is held");
    let parked = latest_try(&g, work);
    assert_eq!((parked.state(), parked.record().grant), (core_run::TryState::Parked, Some(grant.0)), "parked, and its record names the armer's Grant");
    let go = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    (g, grant, key, work, held_id, go)
}

// Settled asks run before grant rechecks. Resume must still check the armer’s grant.
#[test]
fn a_go_does_not_resume_a_parked_firing_whose_armers_grant_was_taken_back_before_the_tick() {
    let d = tempfile::tempdir().unwrap();
    let (mut g, grant, key, work, held_id, go) = held_firing_under_a_grant(&d);
    done(g.call(owner_req("the owner approves", Name::new("checkin.answer"), frame(&go)), at(1_240)));
    done(g.call(owner_req("the owner takes the grant back", Name::new("grant.take_back"), frame(&core_grant::fold::TakeBack { grant })), at(1_250)));
    let report = g.tick(at(1_260), TickBudget::default());
    assert_eq!(ran(&g), 0, "the held act did not land");
    assert!(crate::call::read_held(&g.store.snapshot(), &held_id).is_none(), "the held act is dropped");
    let dropped = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Dropped).expect("dropped with a receipt");
    assert_eq!(dropped.word, Some(core_run::words::GRANT_GONE));
    let tr = latest_try(&g, work);
    assert_eq!((tr.state(), tr.closed_as()), (core_run::TryState::Closed, Some(&core_run::ClosedAs::Revoked)));
    assert!(core_schedule::started(&g.store.snapshot()).iter().all(|(k, _)| *k != key), "its due row is answered in the tick that revoked it");
    for t in [1_270, 1_280] {
        g.tick(at(t), TickBudget::default());
    }
    assert_eq!((ran(&g), ask_now(&g, go.ask).0), (0, core_checkin::AskState::Withdrawn), "the go that was not bound is withdrawn with the act");
    assert!(g.store.markers(&core_checkin::WORK_SETTLED).iter().all(|m| m.key.as_slice() != go.ask.0.to_stored().as_slice()), "and its settled marker is cleared");
}

// GA17. An inner decision must not resume the job after revocation.
#[test]
fn a_job_that_waits_on_a_held_inner_act_does_not_run_again_once_its_armers_grant_was_taken_back() {
    let d = tempfile::tempdir().unwrap();
    let (mut g, grant, _, work, held_id, _) = held_firing_under_a_grant(&d);
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("the firing's act");
    let inner = HeldId(Id::of(PURPOSE_TICK, &[b"a held inner act"]));
    let waiting = crate::call::WaitingAct {
        call: row.call,
        verb: row.verb.clone(),
        input: row.input.clone(),
        place: row.place,
        at: row.place,
        actor: row.actor.clone(),
        for_whom: row.for_whom,
        origin: row.origin.clone(),
        request: row.request,
        inner,
        inner_dropped: None,
        handed: None,
        random: None,
    };
    let call_key = RowKey::by_id(crate::kinds::TABLE_CALL, row.call.0);
    assert!(g.store.snapshot().get(&call_key).is_some(), "the key of the firing's call");
    let batch = Batch::new()
        .put(Draft::of(crate::call::waiting_key(&inner), crate::kinds::KIND_WAITING, row.place, &waiting))
        .owe(crate::kinds::WORK_INNER_DECIDED, inner.0.to_stored().to_vec());
    let c = CoreCommit::new(&g, VERB_TICK, b"the firing waits on an inner act").batch(batch);
    land(&mut g, c, at(1_240)).expect("the waiting row and its owed continuation land");
    // A row the view served the try while it ran, as the step's commit records it.
    let tr = latest_try(&g, work);
    let one_served = core_run::Served { key: call_key.clone(), version: g.store.snapshot().get(&call_key).expect("a row").version(), place: row.place, part: None };
    let served = core_run::record_served(&g.store.snapshot(), &super::due::run_here(&g, Moment(1_245)), tr.reference(), &[one_served]).expect("served");
    core_write(&mut g, served, 1_245);
    assert_eq!(core_run::served(&g.store.snapshot(), tr.id()).len(), 1, "the try was served a row");
    done(g.call(owner_req("the owner takes the grant back", Name::new("grant.take_back"), frame(&core_grant::fold::TakeBack { grant })), at(1_250)));
    let report = g.tick(at(1_260), TickBudget::default());
    assert_eq!(ran(&g), 0, "the body did not run again: {:?}", report.refused);
    assert_eq!(latest_try(&g, work).closed_as(), Some(&core_run::ClosedAs::Revoked), "the try ended as revoked");
    assert!(core_run::served(&g.store.snapshot(), tr.id()).is_empty(), "what the try was served is dropped after the revoke");
    assert!(crate::call::read_waiting(&g.store.snapshot(), &inner).is_none(), "the waiting row is dropped");
    assert!(g.store.snapshot().get(&call_key).is_none(), "with the key of its call");
    assert!(g.store.markers(&crate::kinds::WORK_INNER_DECIDED).is_empty(), "and the marker that owed its continuation");
    assert_eq!(latest_try(&g, work).state(), core_run::TryState::Closed, "the firing's try is over");
    for t in [1_270, 1_280] {
        g.tick(at(t), TickBudget::default());
    }
    assert_eq!(ran(&g), 0, "the act never landed");
}

/// Line's late settlement, the door of `settle::settle_holds`: a hold still held whose try ended
/// done (the effect is confirmed, and no commit of an outcome settled the hold) is settled at the
/// tick, for the whole hold when no cost was reported (LN-3), and once.
#[test]
fn a_hold_still_held_whose_try_ended_done_is_settled_whole_at_the_tick_and_only_once() {
    let d = tempfile::tempdir().unwrap();
    let mut g = start_c_on_disk(&d);
    let me = core_machine::MachineId(g.machine);
    let act = Id::of(PURPOSE_TICK, &[b"a paid act"]);
    // A line this machine issues, and the act's one hold on it.
    let unit = core_line::Unit::new(core_line::UnitClass::Cash, Name::new("usd"));
    let spec = core_line::LineSpec { payer: Id::of(PURPOSE_TICK, &[b"a payer"]), unit: unit.clone(), place: place(), issuer: None };
    let (line, batch) = {
        let here = core_line::ThisMachine { machine: me, machines: &g.folded.machine };
        core_line::open_line(&g.store.snapshot(), &here, &spec, Id::of(PURPOSE_TICK, &[b"a line"])).expect("a line opens")
    };
    core_write(&mut g, batch, 1_200);
    let request = core_line::HoldRequest { line, amount: 500, unit, held_for: core_line::HeldFor::Act(act) };
    let answer = {
        let here = core_line::ThisMachine { machine: me, machines: &g.folded.machine };
        core_line::hold(&g.store.snapshot(), &here, &request, core_line::Cap::AtMost(10_000), None).expect("a hold")
    };
    let core_line::HoldAnswer::Held { batch, hold } = answer else { panic!("this machine is the issuer, so the hold is written here") };
    core_write(&mut g, batch, 1_201);
    // Paid work of this machine whose try carries the hold and ends done, through Run's own moves.
    let here = super::due::run_here(&g, Moment(1_210));
    let holder = super::due::worker(&g);
    let work = core_run::WorkId(Id::of(PURPOSE_TICK, &[b"a paid work"]));
    let at_try = start_work(&mut g, 1_210, work, act, Some(&hold));
    let batch = core_run::end(&g.store.snapshot(), &here, at_try, &holder, core_run::EndHow::Done).expect("ended");
    core_write(&mut g, batch, 1_210);
    let ended = core_run::read_try(&g.store.snapshot(), at_try.try_id).expect("the try");
    assert_eq!((ended.closed_as(), ended.record().hold), (Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done)), Some(hold.hold)));
    let hold_row = |g: &Gate| core_line::read_hold_row(&g.store.snapshot(), &hold.hold).expect("the hold");
    assert_eq!(hold_row(&g).stage, core_line::HoldStage::Held, "nothing settled it yet");

    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let settled = hold_row(&g);
    assert_eq!((settled.stage, settled.charged), (core_line::HoldStage::Spent, 500), "settled at the tick, the whole hold");
    let report = g.tick(at(1_310), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(hold_row(&g), settled, "settled once");
}

/// The other close of a firing's try: the act was held for an ask, so its body runs at the resume,
/// while the try is parked. What the view serves it then is recorded for that same try, and the
/// close that follows the resume (`due::end_held_firing`) writes the row of read coverage.
#[test]
fn a_held_firing_that_reads_its_source_at_the_resume_leaves_its_row_of_read_coverage_too() {
    let d = tempfile::tempdir().unwrap();
    let mut g = start_c_on_disk(&d);
    give_trial(&mut g, 1_150);
    core_write(&mut g, Batch::new().put(Draft::of(trial_source(), TRIAL_RAN, place(), &7u64)), 1_170);
    let version = g.store.snapshot().get(&trial_source()).expect("the source").version();
    install_trial(&mut g, 1_200);
    let report = g.tick(at(1_300), TickBudget::default());
    let held_receipt = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Held).expect("the firing's act is held");
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &crate::judge::held_of(held_receipt.call)).expect("the held act");
    assert!(core_run::read_coverage_of(&g.store.snapshot(), &trial_source()).is_empty(), "the body has not run: nothing is known yet");
    let answer = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    done(g.call(owner_req("the owner approves the sweep", Name::new("checkin.answer"), frame(&answer)), at(1_310)));
    let report = g.tick(at(1_320), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let tr = latest_try(&g, core_run::work_of_occurrence(&DueKey::new(TRIAL_SWEEP, None), FIRST_OCCURRENCE));
    assert_eq!(tr.closed_as(), Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done)));
    let view = g.store.snapshot();
    let read = core_run::ReadCoverage { source: trial_source(), version, unit: core_run::ReadUnit::BytesOfOneRow, asked: None, read: None };
    assert_eq!(core_run::read_coverage_of(&view, &trial_source()), [(tr.id(), read)], "asked whole and read whole, by the try that was parked");
    assert!(core_run::served(&view, tr.id()).is_empty(), "what the try was served is dropped after its close");
}
