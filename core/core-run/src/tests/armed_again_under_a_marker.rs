//! Need TAG-N7: a due row armed again while its firing is in flight (parked, held for a person) keeps ONE firing
//! per row and time. The firing in flight stays the work of the occurrence its start marker was written for, and
//! the later arming stands for the next time (design chapter 8, "The tables, one line each": "Schedule: Armed,
//! due, started. It has no state field: its state is read from its times").

use super::*;

/// The door a pack's test found shut for good: a turn's job waits for a person, the turn is written again and its
/// entry arms the job again. Run still finds the work of the started occurrence (it waits, then it is over), the
/// Schedule's answer keeps the row for the later arming, and that one fires as new work.
#[test]
fn a_firing_in_flight_stays_the_work_of_its_occurrence_when_its_row_is_armed_again() {
    let mut a = Bench::a();
    let job = JobDecl::new(Name::new("tag.pay"), When::PerArming).at_its_subject();
    let turn = RowKey::new(Name::new("tag.turn"), b"one".to_vec());
    let key = core_schedule::due_key_about(&job.name, &turn);
    let copy = a.copy.storage;
    let arming = |now: u64| Arming { now: Moment(now), place: place(), this_copy: copy, armed_by: None };
    a.apply(core_schedule::arm_about(&a.view(), &job, &turn, Moment(100), &arming(0)), 0);
    let first = due_now(&a, 100).remove(0);
    let claimed = claim_due_and_start(&a.view(), &a.here(100), &first, &job, &MachinePart::default(), due_start(ma()), true).unwrap();
    a.apply(Ok(claimed.batch), 100);
    // Held for a person: the try is parked on its ask.
    let ask = RowKey::new(Name::new("checkin.ask"), b"ask 1".to_vec());
    a.apply(park(&a.view(), &a.here(101), a.tr(claimed.try_id).reference(), WaitFor::Row(ask.clone())), 101);
    // The entry that hears the turn's edit arms the job again, for a later time.
    a.apply(core_schedule::arm_about(&a.view(), &job, &turn, Moment(900), &arming(150)), 150);

    let started = started_work(&a.view());
    assert_eq!(started.len(), 1);
    assert_eq!((started[0].occurrence, started[0].work), (Moment(100), claimed.work), "the marker keeps the occurrence it started");
    assert_eq!(answer_for_started(&a.view(), &started[0]).map_err(|r| r.word), Ok(ScheduleAnswer::Wait), "the held firing is found and waits");

    // The person's yes: the try wakes, the act runs, and its end answers the Schedule in the same commit.
    let holder = worker(ma(), "boot 1");
    a.apply(wake_held_by(&a.view(), &a.here(180), claimed.try_id, &WaitFor::Row(ask), LEASE, holder), 180);
    let (answer, batch) = close_and_answer(&a.view(), &a.here(181), a.tr(claimed.try_id).reference(), &holder, EndHow::Done, &key, None).unwrap();
    assert_eq!(answer, ScheduleAnswer::Finish);
    a.apply(Ok(batch), 181);
    assert!(started_work(&a.view()).is_empty(), "the held firing is answered");

    // The later arming stands for the next time: not before it, and as new work, try 1.
    assert!(due_now(&a, 899).is_empty(), "SC-8: nothing fires before its due time");
    let next = due_now(&a, 900).remove(0);
    assert_eq!(next.occurrence, Moment(900));
    assert_ne!(work_of_due(&next), claimed.work, "one firing per row and time");
    let second = claim_due_and_start(&a.view(), &a.here(900), &next, &job, &MachinePart::default(), due_start(ma()), true).unwrap();
    a.apply(Ok(second.batch), 900);
    assert_eq!(a.tr(second.try_id).number(), 1);
    assert_eq!(started_work(&a.view())[0].work, second.work);
}

/// The twin: a repeating job whose cadence key changes while its firing is in flight. The row is armed again from
/// the new value and its next due time moves; the firing in flight is still found by Run.
#[test]
fn a_firing_in_flight_is_found_when_a_changed_cadence_moves_the_rows_next_due_time() {
    let mut a = Bench::a();
    let cadence = Name::new("test.sweep.every");
    let job = JobDecl::new(Name::new("test.sweep"), When::Setting(cadence.clone()));
    let jobs = {
        let mut jobs = RegisterBuilder::new("job");
        jobs.declare(&Name::new("core"), job.name.clone(), job.clone()).expect("declared once");
        jobs.close()
    };
    let every = |ms: u64| core_schedule::Trigger::Every { period_ms: ms, first: None }.to_value();
    let in_force = BTreeMap::from([(cadence.clone(), every(1_000))]);
    let arming = Arming { now: Moment(0), place: place(), this_copy: a.copy.storage, armed_by: None };
    a.apply(core_schedule::arm(&a.view(), &job, None, None, &in_force, &arming), 0);
    let first = due_now(&a, 1_000).remove(0);
    let claimed = claim_due_and_start(&a.view(), &a.here(1_000), &first, &job, &MachinePart::default(), due_start(ma()), true).unwrap();
    a.apply(Ok(claimed.batch), 1_000);
    a.apply(core_schedule::arm_again_from_changed_key(&a.view(), &jobs, &cadence, &every(5_000), Moment(1_001)), 1_001);
    let started = started_work(&a.view());
    assert_eq!((started[0].occurrence, started[0].work), (first.occurrence, claimed.work));
    assert_eq!(answer_for_started(&a.view(), &started[0]).map_err(|r| r.word), Ok(ScheduleAnswer::Wait));
}

/// The held firing FAILS (a job that may be taken again) after its row was armed again: the Schedule backs off and
/// fires the same occurrence again as the next try of the same work, not before its time as the later arming's;
/// once that try is done, the later arming fires as new work.
#[test]
fn a_failed_firing_whose_row_was_armed_again_is_retried_as_itself_before_the_later_arming_fires() {
    let mut a = Bench::a();
    let job = JobDecl::new(Name::new("tag.pay"), When::PerArming).at_its_subject().may_be_taken_again();
    let turn = RowKey::new(Name::new("tag.turn"), b"one".to_vec());
    let key = core_schedule::due_key_about(&job.name, &turn);
    let copy = a.copy.storage;
    let arming = |now: u64| Arming { now: Moment(now), place: place(), this_copy: copy, armed_by: None };
    let later = 100_000_000;
    a.apply(core_schedule::arm_about(&a.view(), &job, &turn, Moment(100), &arming(0)), 0);
    let first = due_now(&a, 100).remove(0);
    let claimed = claim_due_and_start(&a.view(), &a.here(100), &first, &job, &MachinePart::default(), due_start(ma()), true).unwrap();
    a.apply(Ok(claimed.batch), 100);
    a.apply(core_schedule::arm_about(&a.view(), &job, &turn, Moment(later), &arming(110)), 110);
    let holder = worker(ma(), "boot 1");
    let failed = EndHow::Failed { cause: Name::new("test.timeout") };
    let (answer, batch) = close_and_answer(&a.view(), &a.here(120), a.tr(claimed.try_id).reference(), &holder, failed, &key, None).unwrap();
    assert_eq!(answer, ScheduleAnswer::Fail);
    a.apply(Ok(batch), 120);
    let again = (121..later).step_by(1_000).find_map(|t| due_now(&a, t).pop().map(|item| (t, item))).expect("the back-off fires it again, long before the later arming");
    assert_eq!((again.1.occurrence, work_of_due(&again.1)), (Moment(100), claimed.work), "the same occurrence, the same work");
    let second = claim_due_and_start(&a.view(), &a.here(again.0), &again.1, &job, &MachinePart::default(), due_start(ma()), true).unwrap();
    a.apply(Ok(second.batch), again.0);
    assert_eq!((second.work, a.tr(second.try_id).number()), (claimed.work, 2));
    let (answer, batch) = close_and_answer(&a.view(), &a.here(again.0 + 1), a.tr(second.try_id).reference(), &holder, EndHow::Done, &key, None).unwrap();
    assert_eq!(answer, ScheduleAnswer::Finish);
    a.apply(Ok(batch), again.0 + 1);
    assert!(due_now(&a, later - 1).is_empty(), "SC-8: the later arming does not fire before its time");
    let next = due_now(&a, later).remove(0);
    assert_eq!(next.occurrence, Moment(later));
    assert_ne!(work_of_due(&next), claimed.work);
}
