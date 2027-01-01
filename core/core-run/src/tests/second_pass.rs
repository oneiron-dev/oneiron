use super::*;
use core_schedule::DueKey;
use core_setting::KeyTable;

fn claimed_job(b: &mut Bench, job: &JobDecl) -> (DueKey, WorkId, TryId) {
    arm_job(b, job, 0);
    let item = due_now(b, 1_000).remove(0);
    let hit = claim_due(&b.view(), &b.here(1_000), &item, job, &MachinePart::default(), due_start(ma())).unwrap();
    b.apply(Ok(hit.batch), 1_000);
    assert_eq!(b.tr(hit.try_id).state(), TryState::Claimed);
    (item.key, hit.work, hit.try_id)
}

fn due_again(b: &Bench, from: u64) -> (u64, core_schedule::DueItem) {
    let next = due_now(b, u64::MAX).remove(0).due_at.0;
    assert!(next >= from, "a failed occurrence backs off before a new claim");
    (next, due_now(b, next).remove(0))
}

fn expect_refire(a: &mut Bench, job: &JobDecl, started: &StartedOccurrence, first: TryId, now: u64) {
    let answer = answer_for_started(&a.view(), started).unwrap();
    assert_eq!(answer, ScheduleAnswer::Fail);
    a.apply(schedule_answer_batch(&a.view(), &started.key, Moment(now), answer).map(Option::unwrap), now);
    let (t, item) = due_again(a, now + 1);
    assert_eq!(work_of_due(&item), started.work);
    let hit = claim_due(&a.view(), &a.here(t), &item, job, &MachinePart::default(), due_start(ma())).unwrap();
    a.apply(Ok(hit.batch), t);
    assert_eq!(hit.work, started.work);
    let tr = a.tr(hit.try_id);
    assert_eq!((tr.number(), tr.goes_on_from(), tr.state()), (2, Some(first), TryState::Claimed));
}

#[test]
fn closing_an_older_try_on_the_same_fence_leaves_the_started_occurrence_waiting() {
    let mut a = Bench::a();
    let (key, work, first) = claimed_job(&mut a, &job("test.retry"));
    let holder = worker(ma(), "boot 1");
    a.start(first, holder, 1_000);
    let older = a.tr(first);
    let at = older.reference();
    let failed = EndHow::Failed { cause: Name::new("test.flaky") };
    a.apply(end(&a.view(), &a.here(1_001), at, &holder, failed), 1_001);
    let next = a.land(next_try(&a.view(), &a.here(1_002), work, Asker::Person(id("starter"))), 1_002);
    assert_eq!(a.tr(next).fence(), older.fence());

    // A newer work row has arrived alongside the old running try.
    let previous = Draft::in_form(try_key(first), KIND_TRY, place(), &older).unwrap();
    a.apply(Ok(Batch::new().put(previous)), 1_003);
    let (view, here) = (a.view(), a.here(1_004));
    let started = started_occurrence(&view, &key).unwrap();
    assert_eq!(a.work(work).open_try(), Some(next));
    assert_eq!(answer_for_started(&view, &started).unwrap(), ScheduleAnswer::Wait);
    let close = close_and_answer(&view, &here, at, &holder, EndHow::Done, &key, None).unwrap();
    let end_only = end(&view, &here, at, &holder, EndHow::Done).unwrap();
    assert_eq!(close, (ScheduleAnswer::Wait, end_only));
}

#[test]
fn of_two_claim_and_start_batches_from_one_view_exactly_one_lands() {
    let mut a = Bench::a();
    let t1 = a.enqueue(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    let view = a.view();
    let one = claim_and_start(&view, &a.here(1), t1, holder, LEASE, true, None).unwrap();
    let two = claim_and_start(&view, &a.here(1), t1, Holder::worker(ma(), id("worker 2"), id("boot 1")), LEASE, true, None).unwrap();
    a.try_apply(one, 1).unwrap();
    assert_eq!(a.try_apply(two, 1).unwrap_err().word, core_rows::store::words::STALE);
    let tr = a.tr(t1);
    assert_eq!((tr.state(), tr.holder(), tr.started()), (TryState::Running, Some(holder), true));
}

#[test]
fn rn_4_neither_needs_an_owners_answer_which_writes_the_unconfirmed_try_off_and_asks_again() {
    let mut a = Bench::a();
    let (work, t1) = a.unconfirmed("send", effect());
    let answered = AfterUnknown::PersonAnswered { ask: id("settled ask"), owner: id("owner") };
    let t2 = a.land(next_try_after_unknown(&a.view(), &a.here(LEASE + 1), work, answered, LEASE), LEASE + 1);
    assert_eq!(a.tr(t1).state(), TryState::WrittenOff, "the Owner's answer is the write-off (RN-4)");
    assert_eq!((a.tr(t2).again(), a.tr(t2).goes_on_from()), (Some(answered), Some(t1)), "the ask's id is kept on the try");
    // A cancel that reached an unconfirmed try: no try follows it, whoever answers (RN-14).
    let (send, _) = a.unconfirmed("cancelled send", effect());
    a.apply(cancel(&a.view(), &a.here(LEASE + 1), send), LEASE + 1);
    assert_eq!(word(next_try_after_unknown(&a.view(), &a.here(LEASE + 2), send, answered, LEASE)), words::CANCELLED);
}

#[test]
fn next_try_after_unknown_refuses_a_try_that_is_still_running() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"sweep"]);
    a.running(new_work("sweep", retaken()), 0);
    assert_eq!(
        word(next_try_after_unknown(&a.view(), &a.here(1), work, AfterUnknown::MayBeTakenAgain, LEASE)),
        words::OPEN_TRY
    );
}

#[test]
fn an_idempotent_resend_under_another_act_is_refused() {
    let mut a = Bench::a();
    let work = WorkId::of(&[b"send"]);
    let holder = worker(ma(), "boot 1");
    let t1 = a.running(new_work("send", effect()), 0);
    a.apply(outcome_unknown(&a.view(), &a.here(1), a.tr(t1).reference(), &holder).map(|(_, b)| b), 1);
    assert_eq!(a.tr(t1).state(), TryState::Unconfirmed);
    assert_eq!(
        word(next_try_after_unknown(&a.view(), &a.here(2), work, AfterUnknown::Idempotent { act: id("another act") }, LEASE)),
        words::NOT_THE_SAME_ACT
    );
    assert!(next_try_after_unknown(&a.view(), &a.here(2), work, AfterUnknown::Idempotent { act: id("act") }, LEASE).is_ok());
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

fn running_on_a() -> (Bench, Bench, EndVerdict) {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let first = a.running(new_work("w", retaken()), 0);
    let claim = EndClaim::of(&a.tr(first), EndHow::Done);
    carry(&a, &mut b, claim.work, 0);
    (a, b, EndVerdict { act: id("end"), signer: ma(), claim })
}

#[test]
fn rn_6_an_end_is_carried_by_the_signature_of_the_machine_that_ran_it() {
    let (mut a, mut b, verdict) = running_on_a();
    let (t1, work) = (verdict.claim.try_id, verdict.claim.work);
    let none = MachinePart::default();
    let holder = worker(ma(), "boot 1");
    let at = a.tr(t1).reference();
    let finish = |v: &EndVerdict| end_signed(&a.view(), &a.here(1), at, &holder, v, &none);
    let by_b = EndVerdict { signer: mb(), ..verdict.clone() };
    assert_eq!(word(finish(&by_b)), words::END_NOT_SIGNED);
    let mut failed = verdict.clone();
    failed.claim.how = EndHow::Failed { cause: Name::new("x") };
    assert!(finish(&failed).is_ok(), "a signed failure is an end too");
    a.apply(finish(&verdict), 1);
    assert_eq!(a.tr(t1).end_act(), Some(id("end")));
    let arriving = a.work(work);
    assert_eq!(arriving.signed_end(), Some(SignedEnd { try_id: t1, act: id("end") }));
    let mut machines = machines_with_home(mb());
    check_signed_end(&arriving, &verdict, &machines).unwrap();
    machines.remove(&ma());
    assert_eq!(word(check_signed_end(&arriving, &verdict, &machines)), words::END_NOT_SIGNED);
    let local = b.work(work);
    let receive = |proof: Option<&EndVerdict>| arriving_end_carried(Some(&local), &arriving, proof, &none);
    assert_eq!(word(receive(None)), words::END_NOT_SIGNED);
    let other = EndVerdict { act: id("another act"), ..verdict.clone() };
    assert_eq!(word(receive(Some(&other))), words::END_NOT_SIGNED);
    receive(Some(&verdict)).unwrap();
    carry(&a, &mut b, work, 2);
    arriving_end_carried(Some(&b.work(work)), &arriving, None, &none).expect("an end known already");
    let mut c = Bench::a();
    let t2 = c.running(new_work("u", retaken()), 0);
    c.apply(end(&c.view(), &c.here(1), c.tr(t2).reference(), &holder, EndHow::Done), 1);
    let unsigned = EndVerdict { claim: EndClaim::of(&c.tr(t2), EndHow::Done), ..verdict };
    let row = c.work(unsigned.claim.work);
    assert_eq!(word(arriving_end_carried(None, &row, Some(&unsigned), &none)), words::END_NOT_SIGNED);
}

#[test]
fn an_arriving_end_is_carried_only_by_the_runners_signed_end_of_that_try() {
    let (mut a, b, verdict) = running_on_a();
    let at = a.tr(verdict.claim.try_id).reference();
    let holder = worker(ma(), "boot 1");
    let none = MachinePart::default();
    a.apply(end_signed(&a.view(), &a.here(1), at, &holder, &verdict, &none), 1);
    let arriving = a.work(verdict.claim.work);
    let local = b.work(verdict.claim.work);
    let reject = |change: fn(&mut EndVerdict)| {
        let mut other = verdict.clone();
        change(&mut other);
        let received = arriving_end_carried(Some(&local), &arriving, Some(&other), &none);
        assert_eq!(word(received), words::END_NOT_SIGNED);
    };
    reject(|v| v.signer = mb());
    reject(|v| v.claim.try_id = TryId::of(&[b"earlier try"]));
    reject(|v| v.claim.fence += 1);
    reject(|v| v.claim.work = WorkId::of(&[b"other work"]));
    reject(|v| v.claim.how = EndHow::Failed { cause: Name::new("x") });
}

#[test]
fn sc_9_a_scheduled_claim_that_lapsed_before_its_start_fires_again_as_the_same_works_next_try() {
    let mut a = Bench::a();
    // A job that may not be taken again (a Check-in rung's wait): due row started, its try claimed, no "started".
    let job = job("test.rung_wait");
    let (key, work, first) = claimed_job(&mut a, &job);
    let next = a.land(recover_after_restart(&a.view(), &a.here(1_001), id("boot 2")).remove(0).1, 1_001);
    assert_eq!(next, None, "scheduled work: the Schedule fires the next try");
    let started = started_occurrence(&a.view(), &key).expect("the due row is still started");
    assert_eq!(answer_for_schedule(&a.view(), work).unwrap(), ScheduleAnswer::Finish, "today: the wait is lost");
    expect_refire(&mut a, &job, &started, first, 1_001);
}

#[test]
fn rn_9_a_repeating_job_whose_try_stands_unconfirmed_fires_again_once_declared_may_be_taken_again() {
    let mut a = Bench::a();
    let job = job("test.upkeep");
    let (key, work, first) = claimed_job(&mut a, &job);
    a.start(first, worker(ma(), "boot 1"), 1_000);
    assert_eq!(a.land(lease_over(&a.view(), &a.here(1_100), first), 1_100), None);
    assert_eq!(a.tr(first).state(), TryState::Unconfirmed);
    let started = started_occurrence(&a.view(), &key).unwrap();
    assert_eq!(answer_for_started(&a.view(), &started).unwrap(), ScheduleAnswer::Wait, "today it waits for an Owner, for ever");
    let declared = a.work(work).kind().clone().may_be_taken_again();
    let next = a.land(take_again_unconfirmed(&a.view(), &a.here(2_000), first, &declared, LEASE), 2_000);
    assert_eq!(next, None, "the Schedule's back-off fires it");
    expect_refire(&mut a, &job.may_be_taken_again(), &started, first, 2_000);
}

#[test]
fn an_unconfirmed_try_of_a_kind_that_may_not_be_taken_again_gets_no_next_try() {
    let mut a = Bench::a();
    let old_kind = WorkKind::new(Name::new("test.sweep")).tried_again_on(Name::new("test.flaky"));
    let (_, first) = a.unconfirmed("sweep", old_kind.clone());
    let view = a.view();
    let retry = |kind| take_again_unconfirmed(&view, &a.here(LEASE + 50), first, kind, LEASE);
    assert_eq!(word(retry(&old_kind)), words::NEEDS_A_PERSON);
    let next = a.land(retry(&retaken()), LEASE + 50);
    assert_eq!(a.tr(next.unwrap()).goes_on_from(), Some(first));
}

#[test]
fn a_started_job_that_may_not_be_taken_again_is_not_fired_again() {
    let mut a = Bench::a();
    let job = job("test.upkeep");
    let (key, work, first) = claimed_job(&mut a, &job);
    a.start(first, worker(ma(), "boot 1"), 1_001);
    a.apply(revoke(&a.view(), &a.here(1_002), first), 1_002);
    assert_eq!(answer_for_schedule(&a.view(), work).unwrap(), ScheduleAnswer::Refuse);
    a.apply(schedule_answer_batch(&a.view(), &key, Moment(1_002), ScheduleAnswer::Refuse).map(|b| b.unwrap()), 1_002);
    let (t, again) = due_again(&a, 1_003);
    assert_eq!(work_of_due(&again), work);
    assert_eq!(
        word(claim_due(&a.view(), &a.here(t), &again, &job, &MachinePart::default(), due_start(ma()))),
        words::NEEDS_A_PERSON
    );
}

#[test]
fn what_a_try_was_served_is_dropped_only_once_no_send_and_no_replay_needs_it() {
    let (mut a, at, holder) = running_effect();
    let t1 = at.try_id;
    let row = |k: &[u8]| Served { key: RowKey::new(Name::new("memory.row"), k.to_vec()), version: id("v"), place: place(), part: None };
    a.apply(record_served(&a.view(), &a.here(1), at, &[row(b"a"), row(b"b")]), 1);
    let free = ServedNeed { sends_unfrozen: 0, replay_until: None };
    assert_eq!(word(drop_served(&a.view(), &a.here(2), t1, free)), words::STILL_NEEDED, "an open try may still send");
    a.apply(end(&a.view(), &a.here(3), at, &holder, EndHow::Done), 3);
    let unfrozen = ServedNeed { sends_unfrozen: 1, ..free };
    assert_eq!(word(drop_served(&a.view(), &a.here(4), t1, unfrozen)), words::STILL_NEEDED);
    let replayed = ServedNeed { replay_until: Some(Moment(100)), ..free };
    assert_eq!(word(drop_served(&a.view(), &a.here(4), t1, replayed)), words::STILL_NEEDED);
    assert_eq!(word(drop_served(&a.view(), &Here { machine: mb(), ..a.here(4) }, t1, free)), words::NOT_THE_EXECUTOR);
    a.apply(drop_served(&a.view(), &a.here(100), t1, replayed), 100);
    assert!(served(&a.view(), t1).is_empty());
}
