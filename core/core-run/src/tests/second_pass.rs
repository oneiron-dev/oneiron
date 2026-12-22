//! Tests of the second pass, on the first pass's bench. Rows "as they stand after a crash" are
//! written by hand (`hand_made`), not by the moves, so that each recovery is shown from the rows
//! alone.

use super::*;
use crate::rows::{JournalEntry, RunRecord, journal_key, try_id_of};
use core_schedule::{DueKey, ThisCopy};
use core_setting::KeyTable;

fn here_copy(b: &Bench) -> ThisCopy {
    ThisCopy { id: b.copy.storage, joined: true }
}

/// The rows of one piece of work and its try 1, written by hand as a crash leaves them.
struct HandMade {
    work: WorkId,
    try_id: TryId,
}

#[allow(clippy::too_many_arguments)]
fn hand_made(
    b: &mut Bench,
    work: WorkId,
    kind: WorkKind,
    state: TryState,
    started: bool,
    boot: &str,
    lease_end: u64,
    now: u64,
) -> HandMade {
    let executor = Executor { machine: b.machine, fence: 1, lease_end: Moment(lease_end) };
    let try_id = try_id_of(work, 1, b.machine, 1);
    let holder = worker(b.machine, boot);
    let claim_lease = matches!(state, TryState::Claimed | TryState::Running).then_some(Moment(lease_end));
    let tr = TryRow {
        id: try_id,
        work,
        number: 1,
        fence: 1,
        machine: b.machine,
        made_on: b.copy.storage,
        state,
        holder: Some(holder),
        lease_end: claim_lease,
        journal_entries: u32::from(started),
        started,
        closed_as: None,
        cancelled: false,
        written_off_by: None,
        goes_on_from: None,
        record: RunRecord { act: id("act"), grant: Some(id("grant")), parent: None, hold: None },
        again: None,
        end_act: None,
        took: None,
        waited: None,
        next_not_before: None,
        answered_by_model: None,
        model_the_answer_named: None,
        handed_kit: None,
    };
    let row = WorkRow {
        work,
        kind,
        paid: false,
        named: BTreeSet::from([ma(), mb()]),
        root: None,
        started_under: StartedUnder { act: id("act"), grant: Some(id("grant")) },
        parent: None,
        executor: Some(executor),
        tries: 1,
        open_try: Some(try_id),
        latest: Some(tr.status()),
        outcome: None,
        handed_on: None,
        signed_end: None,
    };
    let mut batch = Batch::new()
        .put(crate::rows::work_draft(place(), &row).unwrap())
        .put(crate::rows::try_draft(place(), &tr).unwrap())
        .put(crate::rows::open_draft(place(), try_id).unwrap());
    if started {
        let entry = JournalEntry::Started { at: Moment(now), machine: b.machine, boot: id(boot) };
        batch = batch.put(crate::rows::in_form(journal_key(try_id, 0), KIND_JOURNAL, place(), &entry).unwrap());
    }
    b.try_apply(batch, now).expect("the hand-made rows land");
    HandMade { work, try_id }
}

fn scheduled(name: &str, may_be_taken_again: bool) -> WorkKind {
    WorkKind { name: Name::parse(name).unwrap(), may_be_taken_again, tried_again: TriedAgain::ByTheSchedule }
}

/// A job armed and its due row started by the Schedule's own moves; the work of that occurrence.
fn started_job(b: &mut Bench, job: &JobDecl, now: u64) -> (DueKey, WorkId) {
    arm_job(b, job, 0);
    let item = due_now(b, now).remove(0);
    b.apply(core_schedule::start(&b.view(), &item.key, Moment(now), &here_copy(b)), now);
    (item.key.clone(), work_of_occurrence(&item.key, item.occurrence))
}

/// The next moment at which the Schedule offers the row again, and its item.
fn due_again(b: &Bench, from: u64) -> (u64, core_schedule::DueItem) {
    (from..10_000_000).step_by(250).find_map(|t| due_now(b, t).pop().map(|i| (t, i))).expect("the row is due again")
}

// ---------------------------------------------------------------------------------------------
// 1. Fewer commits per try
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// 2. A next try after an unknown outcome
// ---------------------------------------------------------------------------------------------

#[test]
fn rn_4_neither_needs_an_owners_answer_which_writes_the_unconfirmed_try_off_and_asks_again() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"send"]);
    let t1 = a.running(new_work("send", effect()), 0);
    a.apply(lease_over(&a.view(), &a.here(LEASE), t1).map(|(_, b)| b), LEASE);
    assert_eq!(a.tr(t1).state(), TryState::Unconfirmed);
    let answered = AfterUnknown::PersonAnswered { ask: id("settled ask"), owner: id("owner") };
    let (t2, batch) = next_try_after_unknown(&a.view(), &a.here(LEASE + 1), work, answered, LEASE).unwrap();
    a.apply(Ok(batch), LEASE + 1);
    assert_eq!(a.tr(t1).state(), TryState::WrittenOff, "the Owner's answer is the write-off (RN-4)");
    assert_eq!((a.tr(t2).again(), a.tr(t2).goes_on_from()), (Some(answered), Some(t1)), "the ask's id is kept on the try");
    // A cancel that reached an unconfirmed try: no try follows it, whoever answers (RN-14).
    let send = WorkId::of(&[b"cancelled send"]);
    let t3 = a.running(new_work("cancelled send", effect()), 0);
    a.apply(lease_over(&a.view(), &a.here(LEASE), t3).map(|(_, b)| b), LEASE);
    a.apply(cancel(&a.view(), &a.here(LEASE + 1), send), LEASE + 1);
    assert_eq!(word(next_try_after_unknown(&a.view(), &a.here(LEASE + 2), send, answered, LEASE)), words::CANCELLED);
}

// ---------------------------------------------------------------------------------------------
// 3. The work of an occurrence; 4. Run's keys; 5. a paid firing
// ---------------------------------------------------------------------------------------------

/// Old-fix property RN25: Run size and scan thresholds can measure or prompt an ask but cannot reject otherwise valid work or truncate its results.
#[test]
fn runs_keys_are_valid_declarations_that_refuse_no_work_and_the_home_goes_first() {
    let table = KeyTable::build(keys().into_iter().map(|k| (NOTION, k))).expect("Run's keys are valid declarations");
    let lease = table.get(&KEY_LEASE_MS).expect("declared");
    assert!(lease.refuses_work.is_none() && lease.admits(core_decls::setting::PlaceKind::Machine));
    assert_eq!(lease_ms_of(&lease.default).unwrap(), LEASE_MS_DEFAULT as u64);
    assert_eq!(word(lease_ms_of(&core_decls::setting::Value::Int(0))), words::NOT_A_DURATION);
    assert_eq!(word(lease_ms_of(&core_decls::setting::Value::Text("soon".into()))), words::NOT_A_DURATION);
    let wait = table.get(&KEY_TAKE_OVER_WAIT_MS).expect("declared");
    assert_eq!(take_over_wait_ms_of(&wait.default).unwrap(), TAKE_OVER_WAIT_MS_DEFAULT as u64);
    assert_eq!((take_over_wait(Home::ThisMachine, 300), take_over_wait(Home::NotThisMachine, 300)), (0, 300));
}

#[test]
fn ln_4_a_paid_firing_is_claimed_only_with_a_hold_that_is_held_for_it() {
    let mut a = Bench::a();
    let job = job("test.paid_upkeep").paid();
    arm_job(&mut a, &job, 0);
    let item = due_now(&a, 1_000).remove(0);
    let unpaid = due_start(ma());
    let refused = claim_due_and_start(&a.view(), &a.here(1_000), &item, &job, &MachinePart::default(), unpaid, true);
    assert_eq!(word(refused), words::HOLD_NOT_HELD);
    // The rule on ids alone, before any try exists: a hold for the firing's act.
    let held = hold(HoldState::Held, id("firing"));
    let paid = PaidTry { try_id: TryId::of(&[b"not yet"]), work: work_of_due(&item), act: id("firing"), named: None };
    assert_eq!(hold_for(paid, Some(&held)).unwrap(), Some(held.hold));
    assert_eq!(word(hold_for(PaidTry { named: Some(HoldId::of(&[b"other"])), ..paid }, Some(&held))), words::HOLD_NOT_HELD);
    let start = DueStart { hold: Some(&held), ..unpaid };
    let claimed = claim_due_and_start(&a.view(), &a.here(1_000), &item, &job, &MachinePart::default(), start, true).unwrap();
    a.apply(Ok(claimed.batch), 1_000);
    assert_eq!(a.tr(claimed.try_id).record().hold, Some(held.hold), "bound to the try at its claim");
}

// ---------------------------------------------------------------------------------------------
// 6. The end, signed
// ---------------------------------------------------------------------------------------------

#[test]
fn rn_6_an_end_is_carried_by_the_signature_of_the_machine_that_ran_it() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let holder = worker(ma(), "boot 1");
    let t1 = a.running(new_work("w", retaken()), 0);
    carry(&a, &mut b, work, 0);
    let none = MachinePart::default();
    let claim = EndClaim::of(&a.tr(t1), EndHow::Done);
    assert_eq!(EndClaim::from_signed_bytes(&claim.signed_bytes()), Some(claim.clone()));
    let by_b = EndVerdict { act: id("forged"), signer: mb(), claim: claim.clone() };
    let at = a.tr(t1).reference();
    assert_eq!(word(end_signed(&a.view(), &a.here(1), at, &holder, &by_b, &none)), words::END_NOT_SIGNED);
    let failed = EndVerdict { act: id("end"), signer: ma(), claim: EndClaim { how: EndHow::Failed { cause: Name::new("x") }, ..claim.clone() } };
    assert!(end_signed(&a.view(), &a.here(1), at, &holder, &failed, &none).is_ok(), "a signed failure is an end too");
    let outside = machines_with_home(mb());
    let stranger = EndVerdict { act: id("end"), signer: MachineId::of(&[b"machine c"]), claim: EndClaim { machine: MachineId::of(&[b"machine c"]), ..claim.clone() } };
    assert_eq!(word(check_signed_end(&a.work(work), &stranger, &outside)), words::END_NOT_SIGNED);
    let verdict = EndVerdict { act: id("end"), signer: ma(), claim };
    a.apply(end_signed(&a.view(), &a.here(1), at, &holder, &verdict, &none), 1);
    assert_eq!(a.tr(t1).end_act(), Some(id("end")));
    let arriving = a.work(work);
    assert_eq!(arriving.signed_end(), Some(SignedEnd { try_id: t1, act: id("end") }));
    assert!(check_signed_end(&arriving, &verdict, &none).is_ok());
    // Between two machines: B takes the end only with the verdict its Gate made of that act.
    let local = b.work(work);
    assert_eq!(word(arriving_end_carried(Some(&local), &arriving, None, &none)), words::END_NOT_SIGNED);
    let other_act = EndVerdict { act: id("another act"), ..verdict.clone() };
    assert_eq!(word(arriving_end_carried(Some(&local), &arriving, Some(&other_act), &none)), words::END_NOT_SIGNED);
    assert!(arriving_end_carried(Some(&local), &arriving, Some(&verdict), &none).is_ok());
    carry(&a, &mut b, work, 2);
    assert!(arriving_end_carried(Some(&b.work(work)), &arriving, None, &none).is_ok(), "an end known already needs nothing more");
    // An end written unsigned does not pass a machine that does not know it.
    let mut c = Bench::a();
    let t2 = c.running(new_work("u", retaken()), 0);
    c.apply(end(&c.view(), &c.here(1), c.tr(t2).reference(), &holder, EndHow::Done), 1);
    let unsigned = EndVerdict { act: id("end"), signer: ma(), claim: EndClaim::of(&c.tr(t2), EndHow::Done) };
    assert_eq!(word(arriving_end_carried(None, &c.work(WorkId::of(&[b"u"])), Some(&unsigned), &none)), words::END_NOT_SIGNED);
}

// ---------------------------------------------------------------------------------------------
// 7. The two crash cases, from hand-made rows
// ---------------------------------------------------------------------------------------------

#[test]
fn sc_9_a_scheduled_claim_that_lapsed_before_its_start_fires_again_as_the_same_works_next_try() {
    let mut a = Bench::a();
    // A job that may not be taken again (a Check-in rung's wait): due row started, its try claimed, no "started".
    let job = job("test.rung_wait");
    let (key, work) = started_job(&mut a, &job, 1_000);
    let made = hand_made(&mut a, work, scheduled("test.rung_wait", false), TryState::Claimed, false, "boot 1", 1_100, 1_000);
    let (next, batch) = recover_after_restart(&a.view(), &a.here(1_001), id("boot 2")).remove(0).1.unwrap();
    a.apply(Ok(batch), 1_001);
    assert_eq!(next, None, "scheduled work: the Schedule fires the next try");
    let started = started_occurrence(&a.view(), &key).expect("the due row is still started");
    assert_eq!(answer_for_schedule(&a.view(), work).unwrap(), ScheduleAnswer::Finish, "today: the wait is lost");
    let answer = answer_for_started(&a.view(), &started).unwrap();
    assert_eq!(answer, ScheduleAnswer::Fail, "by the tables: a start cut short backs off (SC-9)");
    a.apply(schedule_answer_batch(&a.view(), &key, Moment(1_001), answer).map(|b| b.unwrap()), 1_001);
    let (t, item) = due_again(&a, 1_002);
    assert_eq!(work_of_due(&item), work, "the same occurrence, the same work");
    let claimed = claim_due(&a.view(), &a.here(t), &item, &job, &MachinePart::default(), due_start(ma())).unwrap();
    a.apply(Ok(claimed.batch), t);
    let tr = a.tr(claimed.try_id);
    assert_eq!((tr.number(), tr.goes_on_from(), tr.state()), (2, Some(made.try_id), TryState::Claimed));
}

#[test]
fn rn_9_a_repeating_job_whose_try_stands_unconfirmed_fires_again_once_declared_may_be_taken_again() {
    let mut a = Bench::a();
    let job = job("test.upkeep");
    let (key, work) = started_job(&mut a, &job, 1_000);
    let made = hand_made(&mut a, work, scheduled("test.upkeep", false), TryState::Unconfirmed, true, "boot 1", 1_100, 1_000);
    let started = started_occurrence(&a.view(), &key).unwrap();
    assert_eq!(answer_for_started(&a.view(), &started).unwrap(), ScheduleAnswer::Wait, "today it waits for an Owner, for ever");
    let declared = scheduled("test.upkeep", true);
    let (next, batch) = take_again_unconfirmed(&a.view(), &a.here(2_000), made.try_id, &declared, LEASE).unwrap();
    a.apply(Ok(batch), 2_000);
    assert_eq!(next, None, "the Schedule's back-off fires it");
    let answer = answer_for_started(&a.view(), &started).unwrap();
    assert_eq!(answer, ScheduleAnswer::Fail);
    a.apply(schedule_answer_batch(&a.view(), &key, Moment(2_000), answer).map(|b| b.unwrap()), 2_000);
    let job = job.may_be_taken_again();
    let (t, item) = due_again(&a, 2_001);
    let claimed = claim_due(&a.view(), &a.here(t), &item, &job, &MachinePart::default(), due_start(ma())).unwrap();
    a.apply(Ok(claimed.batch), t);
    assert_eq!((claimed.work, a.tr(claimed.try_id).goes_on_from()), (work, Some(made.try_id)));
}

// ---------------------------------------------------------------------------------------------
// 8. What the run was served
// ---------------------------------------------------------------------------------------------

#[test]
fn what_a_try_was_served_is_dropped_only_once_no_send_and_no_replay_needs_it() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let t1 = a.running(new_work("w", effect()), 0);
    let row = |k: &[u8]| Served { key: RowKey::new(Name::new("memory.row"), k.to_vec()), version: id("v"), place: place(), part: None };
    a.apply(record_served(&a.view(), &a.here(1), a.tr(t1).reference(), &[row(b"a"), row(b"b")]), 1);
    let free = ServedNeed { sends_unfrozen: 0, replay_until: None };
    assert_eq!(word(drop_served(&a.view(), &a.here(2), t1, free)), words::STILL_NEEDED, "an open try may still send");
    a.apply(end(&a.view(), &a.here(3), a.tr(t1).reference(), &holder, EndHow::Done), 3);
    let unfrozen = ServedNeed { sends_unfrozen: 1, ..free };
    assert_eq!(word(drop_served(&a.view(), &a.here(4), t1, unfrozen)), words::STILL_NEEDED);
    let replayed = ServedNeed { replay_until: Some(Moment(100)), ..free };
    assert_eq!(word(drop_served(&a.view(), &a.here(4), t1, replayed)), words::STILL_NEEDED);
    assert_eq!(word(drop_served(&a.view(), &Here { machine: mb(), ..a.here(4) }, t1, free)), words::NOT_THE_EXECUTOR);
    a.apply(drop_served(&a.view(), &a.here(100), t1, replayed), 100);
    assert!(served(&a.view(), t1).is_empty());
}
