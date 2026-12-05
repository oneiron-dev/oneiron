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

/// Old-fix property RN19: the Run commits an admission with its declared bindings in one write and publishes neither before any required approval.
/// Old-fix property RN1: the Run claims the selected eligible try by id and allows at most one live try per work item and one holder per try locally.
#[test]
fn rn_1_rn_2_claim_and_start_is_one_batch_that_lands_once_with_started_before_the_effect() {
    let mut a = Bench::a();
    let t1 = a.enqueue(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    // A Grant gone at the claim: refused, nothing written, the try stays ready (RN-10).
    let gone = claim_and_start(&a.view(), &a.here(1), t1, holder, LEASE, false, None);
    assert_eq!(word(gone), words::GRANT_GONE);
    assert_eq!(a.tr(t1).state(), TryState::Ready);
    // Two from one view: one lands (RN-2's one claim, RN-1's one "started").
    let view = a.view();
    let one = claim_and_start(&view, &a.here(1), t1, holder, LEASE, true, None).unwrap();
    let other = Holder::worker(ma(), id("worker 2"), id("boot 1"));
    let two = claim_and_start(&view, &a.here(1), t1, other, LEASE, true, None).unwrap();
    let before = a.store.feed_since(0).len();
    a.try_apply(one, 1).unwrap();
    assert_eq!(a.try_apply(two, 1).unwrap_err().word, core_rows::store::words::STALE);
    let tr = a.tr(t1);
    assert_eq!((tr.state(), tr.holder(), tr.started()), (TryState::Running, Some(holder), true));
    assert!(ready(&a.view()).is_empty(), "the ready entry left in the same commit");
    assert!(crate::record::journal_says_started(&a.view(), t1), "\"started\" is in the commit, so before the effect");
    assert!(a.store.feed_since(0).len() > before, "one commit wrote it all");
    // The try started once: neither a start nor another claim_and_start goes again.
    assert_eq!(word(start(&a.view(), &a.here(2), tr.reference(), &holder, true, None)), core_base::register::WORD_NO_SUCH_MOVE);
    assert_eq!(word(claim_and_start(&a.view(), &a.here(2), t1, holder, LEASE, true, None)), core_base::register::WORD_NO_SUCH_MOVE);
    assert!(fence_check(&a.view(), &a.here(2), tr.reference()).is_ok(), "RN-13 before the effect, unchanged");
}

/// Old-fix property RN19: the Run commits an admission with its declared bindings in one write and publishes neither before any required approval.
#[test]
fn enqueue_and_start_makes_a_send_two_commits() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    let mut paid = new_work("send", effect());
    paid.paid = true;
    // LN-4: paid work starts only with a hold that is held, for its act.
    let refused = enqueue_and_start(&a.view(), &a.here(0), paid.clone(), holder, LEASE, true, None);
    assert_eq!(word(refused), words::HOLD_NOT_HELD);
    let held = hold(HoldState::Held, id("act"));
    let (t1, batch) = enqueue_and_start(&a.view(), &a.here(0), paid.clone(), holder, LEASE, true, Some(&held)).unwrap();
    a.apply(Ok(batch), 0);
    let tr = a.tr(t1);
    assert_eq!((tr.state(), tr.number(), tr.fence(), tr.record().hold), (TryState::Running, 1, 1, Some(held.hold)));
    assert!(ready(&a.view()).is_empty(), "no ready entry is ever written");
    assert_eq!(word(enqueue_and_start(&a.view(), &a.here(1), paid, holder, LEASE, true, Some(&held))), words::WORK_EXISTS);
    // The second commit: the outcome.
    a.apply(end(&a.view(), &a.here(2), tr.reference(), &holder, EndHow::Done), 2);
    assert_eq!(a.work(WorkId::of(&[b"send"])).outcome(), Some(&WorkOutcome::Done));
}

#[test]
fn a_firing_is_claimed_and_started_in_one_commit_and_closed_with_its_answer_in_another() {
    let mut a = Bench::a();
    let job = job("test.upkeep");
    arm_job(&mut a, &job, 0);
    let item = due_now(&a, 1_000).remove(0);
    let start = due_start(ma());
    let refused = claim_due_and_start(&a.view(), &a.here(1_000), &item, &job, &MachinePart::default(), start, false);
    assert_eq!(word(refused), words::GRANT_GONE, "the Gate then refuses the due row (C35)");
    let claimed = claim_due_and_start(&a.view(), &a.here(1_000), &item, &job, &MachinePart::default(), start, true).unwrap();
    a.apply(Ok(claimed.batch), 1_000);
    assert_eq!(a.tr(claimed.try_id).state(), TryState::Running);
    let started = started_work(&a.view());
    assert_eq!(started.len(), 1);
    assert_eq!((started[0].work, started[0].occurrence), (claimed.work, item.occurrence));
    assert_eq!(answer_for_started(&a.view(), &started[0]).unwrap(), ScheduleAnswer::Wait);
    let at = a.tr(claimed.try_id).reference();
    let wrong = EndVerdict { act: id("end"), signer: mb(), claim: EndClaim::of(&a.tr(claimed.try_id), EndHow::Done) };
    let none = MachinePart::default();
    let refused = close_and_answer(&a.view(), &a.here(1_001), at, &start.holder, EndHow::Done, &item.key, Some((&wrong, &none)));
    assert_eq!(word(refused), words::END_NOT_SIGNED);
    let verdict = EndVerdict { signer: ma(), claim: EndClaim { machine: ma(), ..wrong.claim.clone() }, ..wrong };
    let signed = Some((&verdict, &none));
    let (answer, batch) = close_and_answer(&a.view(), &a.here(1_001), at, &start.holder, EndHow::Done, &item.key, signed).unwrap();
    assert_eq!(answer, ScheduleAnswer::Finish);
    a.apply(Ok(batch), 1_001);
    assert!(started_work(&a.view()).is_empty(), "the next due time landed with the end");
    assert_eq!(a.work(claimed.work).outcome(), Some(&WorkOutcome::Done));
    assert_eq!(a.work(claimed.work).signed_end().map(|s| s.act), Some(id("end")), "RN-6 in the same commit");
    assert_eq!(due_now(&a, 2_000).len(), 1, "the repeating job counts on (SC-2)");
}

// ---------------------------------------------------------------------------------------------
// 2. A next try after an unknown outcome
// ---------------------------------------------------------------------------------------------

#[test]
fn rn_5_after_an_unknown_outcome_work_that_may_be_taken_again_gets_its_next_try_without_a_person() {
    let mut a = Bench::a();
    let holder = worker(ma(), "boot 1");
    // The holder says the outcome is unknown: for this kind, RN-9's end, closed as lapsed, next try ready.
    let t1 = a.running(new_work("sweep", retaken()), 0);
    let (next, batch) = outcome_unknown(&a.view(), &a.here(1), a.tr(t1).reference(), &holder).unwrap();
    a.apply(Ok(batch), 1);
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Lapsed));
    assert_eq!(next.map(|t| a.tr(t).state()), Some(TryState::Ready));
    // Rows that stand unconfirmed for such a kind: the move closes it as lapsed and makes the next try.
    let made = hand_made(&mut a, WorkId::of(&[b"old sweep"]), retaken(), TryState::Unconfirmed, true, "boot 0", 50, 2);
    let (t2, batch) = next_try_after_unknown(&a.view(), &a.here(60), made.work, AfterUnknown::MayBeTakenAgain, LEASE).unwrap();
    a.apply(Ok(batch), 60);
    assert_eq!(a.tr(made.try_id).closed_as(), Some(&ClosedAs::Lapsed));
    let tr = a.tr(t2);
    assert_eq!((tr.state(), tr.goes_on_from(), tr.again()), (TryState::Ready, Some(made.try_id), Some(AfterUnknown::MayBeTakenAgain)));
    assert_eq!(tr.fence(), 2, "the executor's own lease had run out: taken again under the next fence");
    // A kind that is not so declared needs a person (RN-5).
    let send = hand_made(&mut a, WorkId::of(&[b"send"]), effect(), TryState::Unconfirmed, true, "boot 0", 500, 61);
    assert_eq!(word(next_try_after_unknown(&a.view(), &a.here(62), send.work, AfterUnknown::MayBeTakenAgain, LEASE)), words::NEEDS_A_PERSON);
}

#[test]
fn rn_1_an_idempotent_effect_is_sent_again_by_a_new_try_under_the_same_acts_id() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"send"]);
    let holder = worker(ma(), "boot 1");
    let t1 = a.running(new_work("send", effect()), 0);
    // The port said "unknown": the try is unconfirmed, never failed (RN-4), and blocks a plain next try.
    let (next, batch) = outcome_unknown(&a.view(), &a.here(1), a.tr(t1).reference(), &holder).unwrap();
    a.apply(Ok(batch), 1);
    assert_eq!((next, a.tr(t1).state()), (None, TryState::Unconfirmed));
    assert_eq!(word(next_try(&a.view(), &a.here(2), work, Asker::Core)), words::UNCONFIRMED);
    let other = AfterUnknown::Idempotent { act: id("another act") };
    assert_eq!(word(next_try_after_unknown(&a.view(), &a.here(2), work, other, LEASE)), words::NOT_THE_SAME_ACT);
    let again = AfterUnknown::Idempotent { act: id("act") };
    let (t2, batch) = next_try_after_unknown(&a.view(), &a.here(2), work, again, LEASE).unwrap();
    a.apply(Ok(batch), 2);
    let unknown = EndHow::Failed { cause: words::OUTCOME_UNKNOWN };
    assert_eq!(a.tr(t1).closed_as(), Some(&ClosedAs::Ended(unknown)), "closed by the check that could not tell");
    assert_eq!(a.work(work).outcome(), None, "the work's outcome is still open: the next send will say it");
    let tr = a.tr(t2);
    assert_ne!(t2, t1, "a new try");
    assert_eq!((tr.number(), tr.goes_on_from(), tr.record().act), (2, Some(t1), id("act")), "under the same act's id");
    // Its own "started", so that a crash during the second send is told apart (RN-9).
    a.apply(claim_and_start(&a.view(), &a.here(3), t2, holder, LEASE, true, None), 3);
    assert!(crate::record::journal_says_started(&a.view(), t1) && crate::record::journal_says_started(&a.view(), t2));
}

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

/// Old-fix property RN11: a Run derives the same enqueue key on every machine for the same declared work identity, regardless of who submits it.
#[test]
fn work_of_occurrence_is_the_rule_of_work_of_due_and_started_work_names_it() {
    let mut a = Bench::a();
    let job = job("test.upkeep");
    arm_job(&mut a, &job, 0);
    let item = due_now(&a, 1_000).remove(0);
    assert_eq!(work_of_due(&item), work_of_occurrence(&item.key, item.occurrence));
    assert!(started_occurrence(&a.view(), &item.key).is_none(), "not started yet");
    let claimed = claim_due(&a.view(), &a.here(1_000), &item, &job, &MachinePart::default(), due_start(ma())).unwrap();
    a.apply(Ok(claimed.batch), 1_000);
    let expected =
        StartedOccurrence { key: item.key.clone(), started_at: Moment(1_000), occurrence: item.occurrence, work: claimed.work };
    assert_eq!(started_work(&a.view()), vec![expected.clone()]);
    assert_eq!(started_occurrence(&a.view(), &item.key), Some(expected));
}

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

/// Old-fix property RN17: a Run resumes from a verified, locally bound durable checkpoint and never executes a step whose outcome it already recorded.
#[test]
fn rn_1_a_claim_that_lapsed_before_its_start_goes_back_to_ready() {
    let mut a = Bench::a();
    // Work that may not be taken again, claimed by boot 1, no "started": the rows a crash leaves.
    let made = hand_made(&mut a, WorkId::of(&[b"send"]), effect(), TryState::Claimed, false, "boot 1", 10_000, 0);
    // Today's after_restart closes it with no next try (run-2).
    let old = after_restart(&a.view(), &a.here(5), id("boot 2"));
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].1.as_ref().map(|(next, _)| *next).unwrap(), None);
    // By the table: reclaimed, and the work is ready again.
    let answers = recover_after_restart(&a.view(), &a.here(5), id("boot 2"));
    let (next, batch) = answers.into_iter().next().expect("one try").1.unwrap();
    a.apply(Ok(batch), 5);
    assert_eq!(a.tr(made.try_id).closed_as(), Some(&ClosedAs::Lapsed));
    let next = next.expect("the next try");
    assert_eq!((a.tr(next).state(), a.tr(next).goes_on_from()), (TryState::Ready, Some(made.try_id)));
    // A claim whose journal holds "started" is never reclaimed so (RN-9), nor one whose holder still runs.
    let began = hand_made(&mut a, WorkId::of(&[b"began"]), effect(), TryState::Claimed, true, "boot 1", 10_000, 0);
    assert_eq!(word(reclaim_unstarted(&a.view(), &a.here(6), began.try_id, id("boot 2"))), words::HAS_STARTED);
    let live = hand_made(&mut a, WorkId::of(&[b"live"]), effect(), TryState::Claimed, false, "boot 2", 10_000, 0);
    assert_eq!(word(reclaim_unstarted(&a.view(), &a.here(6), live.try_id, id("boot 2"))), words::LEASE_LIVE);
}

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
fn rn_9_an_unconfirmed_try_of_work_declared_may_be_taken_again_gets_its_next_try_without_a_person() {
    let mut a = Bench::a();
    // A started try with no end, unconfirmed because the row's copy of its kind says "may not".
    let old_kind = WorkKind::new(Name::new("test.sweep")).tried_again_on(Name::new("test.flaky"));
    let made = hand_made(&mut a, WorkId::of(&[b"sweep"]), old_kind.clone(), TryState::Unconfirmed, true, "boot 1", 50, 0);
    assert_eq!(word(take_again_unconfirmed(&a.view(), &a.here(100), made.try_id, &old_kind, LEASE)), words::NEEDS_A_PERSON);
    assert_eq!(word(take_again_unconfirmed(&a.view(), &a.here(100), made.try_id, &effect().may_be_taken_again(), LEASE)), words::ANOTHER_KIND);
    let (next, batch) = take_again_unconfirmed(&a.view(), &a.here(100), made.try_id, &retaken(), LEASE).unwrap();
    a.apply(Ok(batch), 100);
    assert_eq!(a.tr(made.try_id).closed_as(), Some(&ClosedAs::Lapsed));
    let next = next.expect("the next try, by the core");
    assert_eq!((a.tr(next).state(), a.tr(next).fence()), (TryState::Ready, 2), "under the next fence: the lease had run out");
    assert!(a.work(made.work).kind().may_be_taken_again, "the row now carries the declaration in force");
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
