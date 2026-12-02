//! Need G81, Schedule's half: a job armed for one row of its pack (`arm_about`).

use super::*;

/// One due row per job and row: armed again, the same row with the new due time, earlier or later. The row is
/// stored with the key it is about and reads back; a due time in the past is due at once and fires once; a
/// disarm takes the row and its index entry away.
#[test]
fn a_job_armed_about_a_row_keeps_one_due_row_with_the_latest_due_time_and_the_rows_key() {
    let mut b = Bench::new();
    let job = JobDecl::new(Name::new("booking.checkout.expire"), When::PerArming).at_its_subject();
    let (one, other) = (RowKey::new(Name::new("booking.checkout"), b"one".to_vec()), RowKey::new(Name::new("booking.checkout"), b"other".to_vec()));
    b.apply(arm_about(&b.view(), &job, &one, m(900), &arming(100)));
    b.apply(arm_about(&b.view(), &job, &one, m(700), &arming(200)));
    b.apply(arm_about(&b.view(), &job, &other, m(50), &arming(200)));
    assert_eq!((b.rows(), b.index_entries()), (2, 2), "one due row for each row it is about");
    let key = due_key_about(&job.name, &one);
    let row = b.row(&key).expect("the due row reads back from its stored form");
    assert_eq!((row.about(), row.due_at(), row.armed_by(), row.location()), (Some(&one), m(700), None, core_rows::scope::Location::At(place())));

    // The one armed in the past is due at once, the other not before its time; each fires once.
    let due_now: Vec<_> = due(&b.view(), m(300), &here()).into_iter().map(|item| item.about).collect();
    assert_eq!(due_now, [Some(other.clone())]);
    assert_eq!(b.tick(300, &here()).len(), 1);
    assert_eq!(b.tick(699, &here()).len(), 0, "SC-8: nothing fires before its due time");
    b.apply(disarm(&b.view(), &key, m(699)));
    assert_eq!((b.rows(), b.index_entries(), b.tick(5_000, &here()).len()), (0, 0, 0), "disarmed, it never runs");
    // A job with a cadence of its own takes no due time from an arming.
    let fixed = JobDecl::new(Name::new("booking.sweep"), When::Every { period_ms: 60_000 });
    assert_eq!(arm_about(&b.view(), &fixed, &one, m(900), &arming(100)).unwrap_err().word, words::WRONG_TRIGGER);
}

/// A row armed again while its run is in flight stays for the new due time when the run ends; a disarm that
/// meets the run in flight forgets that arming, so the run's end leaves nothing armed.
#[test]
fn a_row_armed_again_in_flight_stays_for_its_new_time_unless_a_disarm_met_the_run() {
    let job = JobDecl::new(Name::new("calendar.pull"), When::PerArming).at_its_subject();
    let account = RowKey::new(Name::new("calendar.account"), b"one".to_vec());
    let key = due_key_about(&job.name, &account);
    for disarmed in [false, true] {
        let mut b = Bench::new();
        b.apply(arm_about(&b.view(), &job, &account, m(100), &arming(0)));
        b.apply(start(&b.view(), &key, m(100), &here()));
        b.apply(arm_about(&b.view(), &job, &account, m(900), &arming(100)));
        assert!(disarm(&b.view(), &key, m(100)).is_err(), "a row is not taken away under its run");
        if disarmed {
            b.apply(forget_arming_in_flight(&b.view(), &key, m(100)));
        }
        b.apply(finish(&b.view(), &key, m(110)));
        let left: Vec<Moment> = b.row(&key).iter().map(|row| row.due_at()).collect();
        assert_eq!(left, if disarmed { vec![] } else { vec![m(900)] }, "disarmed: {disarmed}");
    }
    // Nothing to forget: no row, and a row that is not started.
    let mut b = Bench::new();
    assert!(forget_arming_in_flight(&b.view(), &key, m(5)).unwrap().is_empty());
    b.apply(arm_about(&b.view(), &job, &account, m(100), &arming(0)));
    assert!(forget_arming_in_flight(&b.view(), &key, m(5)).unwrap().is_empty());
}

/// Need TAG-N7: an arming made again under a start marker does not move `next_due`, by a body's arming and by a
/// changed cadence key alike: the firing in flight keeps its occurrence, a back-off fires that occurrence again,
/// and the latest arming gives the next due time when the firing ends. One firing per row and time.
#[test]
fn a_row_armed_again_under_its_start_marker_keeps_the_occurrence_in_flight_until_that_firing_ends() {
    let job = JobDecl::new(Name::new("calendar.pull"), When::PerArming).at_its_subject();
    let account = RowKey::new(Name::new("calendar.account"), b"one".to_vec());
    let key = due_key_about(&job.name, &account);
    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &account, m(100), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    b.apply(arm_about(&b.view(), &job, &account, m(900), &arming(150)));
    b.apply(arm_about(&b.view(), &job, &account, m(700), &arming(160)));
    assert_eq!((b.row(&key).unwrap().next_due(), b.index_entries()), (m(100), 1), "the firing in flight is the one of 100");
    // The firing fails: the back-off fires the SAME occurrence again, not the later arming's.
    b.apply(fail(&b.view(), &key, m(170)));
    let again = (171..10_000_000).step_by(1_000).find_map(|t| due(&b.view(), m(t), &here()).pop().map(|item| (t, item))).expect("the back-off fires it again");
    assert_eq!(again.1.occurrence, m(100));
    b.apply(start(&b.view(), &key, m(again.0), &here()));
    b.apply(finish(&b.view(), &key, m(again.0 + 1)));
    // That firing ended: the latest arming stands for the next time.
    let row = b.row(&key).unwrap();
    assert_eq!((row.started_at(), row.next_due(), row.due_at()), (None, m(700), m(700)));

    // The twin: a cadence key changed under the marker of a repeating job.
    let cadence_key = Name::new("core.compact.cadence");
    let every = JobDecl::new(Name::new("core.compact"), When::Setting(cadence_key.clone()));
    let (compact, jobs) = (DueKey::new(every.name.clone(), None), table(vec![every]));
    let mut b = Bench::new();
    b.apply(arm_jobs_in_force(&b.view(), &jobs, &BTreeMap::from([(cadence_key.clone(), cadence(100))]), &arming(0), true));
    let first = b.row(&compact).unwrap().next_due();
    b.apply(start(&b.view(), &compact, first, &here()));
    b.apply(arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &cadence(40), m(first.0 + 1)));
    let row = b.row(&compact).unwrap();
    assert_eq!((row.next_due(), row.trigger()), (first, &Trigger::Every { period_ms: 40, first: None }), "the new cadence is kept; the occurrence in flight stays");
    b.apply(finish(&b.view(), &compact, m(first.0 + 2)));
    let row = b.row(&compact).unwrap();
    assert_eq!((row.started_at(), row.next_due()), (None, m(first.0 + 40)), "then it counts on by the new cadence");
}

/// Need TAG-N7, the lapse: a one-time row armed again under its marker carries the later arming in its trigger.
/// When the firing in flight fails and its back-off brings it back later than the job's window, THAT occurrence
/// lapses; the later arming is not removed with it: the row stays, due at the arming's own time, and fires once.
#[test]
fn a_lapse_of_the_occurrence_in_flight_keeps_the_arming_made_again_under_its_marker() {
    let job = JobDecl::new(Name::new("calendar.pull"), When::PerArming).at_its_subject().lapse_after(LapseAfter::Fixed { ms: 50 });
    let account = RowKey::new(Name::new("calendar.account"), b"one".to_vec());
    let key = due_key_about(&job.name, &account);
    let later = m(1 << 40);
    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &account, m(100), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    b.apply(arm_about(&b.view(), &job, &account, later, &arming(110)));
    // The occurrence in flight stops at its budget with a cursor, runs again and is refused: a failure, and a notice.
    b.apply(stop_at_budget(&b.view(), &key, m(112), b"page 2".to_vec()));
    b.apply(start(&b.view(), &key, m(112), &here()));
    b.apply(refuse(&b.view(), &key, m(120)));
    let before = b.row(&key).unwrap();
    assert_eq!((before.failures(), before.cursor(), before.refusal_noticed), (1, Some(&b"page 2"[..]), true));
    let late = m(before.due_at().0 + 51);
    b.apply(lapse(&b.view(), &key, late));
    let row = b.row(&key).expect("the later arming stays");
    assert_eq!((row.started_at(), row.next_due(), row.due_at()), (None, later, later));
    // The later arming is another occurrence: it carries no failure, cursor or notice of the lapsed one, as after `finish`.
    assert_eq!((row.failures(), row.cursor(), row.refusal_noticed), (0, None, false));
    assert!(due(&b.view(), m(late.0 + 1), &here()).is_empty(), "nothing fires before the later time");
    b.apply(start(&b.view(), &key, later, &here()));
    b.apply(finish(&b.view(), &key, m(later.0 + 1)));
    assert!(b.row(&key).is_none(), "the later arming fired once; a one-time row then leaves");
}

/// Need CHID-N3, the door of the dedupe: an arming of the same job, row and moment made by another act while the
/// firing of that moment is in flight is the occurrence in flight itself. The run's end leaves nothing armed and
/// nothing fires again: one firing for one due moment, however often that moment is armed meanwhile.
#[test]
fn another_acts_arming_of_the_moment_in_flight_is_that_occurrence_and_never_a_second_firing() {
    let job = JobDecl::new(Name::new("merge_queue.hold_ends"), When::PerArming).at_its_subject();
    let hold = RowKey::new(Name::new("merge_queue.hold"), b"one".to_vec());
    let key = due_key_about(&job.name, &hold);
    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &hold, m(100), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    assert!(arm_about(&b.view(), &job, &hold, m(100), &arming(105)).unwrap().is_empty(), "the same moment, armed by another act: nothing to write");
    b.apply(arm_about(&b.view(), &job, &hold, m(100), &arming(106)));
    b.apply(finish(&b.view(), &key, m(110)));
    assert!(b.row(&key).is_none(), "the one-time row leaves with its one firing");
    assert_eq!(b.tick(5_000, &here()).len(), 0, "never a second firing");
}

/// Need CHID-N3, the promise: the firing's own arming of the moment it serves is ONE new occurrence, due at once,
/// that another act's arming of that moment does not take away; the firing of that occurrence arming the old moment
/// again (an "ensure armed" habit) is no third firing.
#[test]
fn the_firings_own_arming_of_its_moment_fires_once_more_and_no_more() {
    let job = JobDecl::new(Name::new("echoes.again"), When::PerArming).at_its_subject();
    let echo = RowKey::new(Name::new("echoes.echo"), b"one".to_vec());
    let key = due_key_about(&job.name, &echo);
    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &echo, m(100), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    b.apply(arm_about_by_its_own_firing(&b.view(), &job, &echo, m(100), &arming(101)));
    assert!(arm_about(&b.view(), &job, &echo, m(100), &arming(102)).unwrap().is_empty(), "another act's same moment: the same arming");
    b.apply(finish(&b.view(), &key, m(110)));
    let again = b.row(&key).expect("a new occurrence after the one that ran").next_due();
    assert!(again > m(100) && again <= m(111), "due at once: {again:?}");
    b.apply(start(&b.view(), &key, again, &here()));
    assert!(arm_about_by_its_own_firing(&b.view(), &job, &echo, m(100), &arming(112)).unwrap().is_empty(), "the old moment fired already");
    b.apply(finish(&b.view(), &key, m(113)));
    assert!(b.row(&key).is_none(), "two firings, then the one-time row leaves");
}

/// c-run-5's second reading, MED 9: a disarm that meets the run in flight forgets the arming made meanwhile; an
/// arming of that same later moment made AFTER the disarm stands, and the run's end leaves the row due then. And the
/// order of its LOW line: another act's arming of the moment in flight, after an arming of a later moment, replaces
/// it (an arming again replaces, `ArmMove`): the run's end leaves nothing armed.
#[test]
fn an_arming_made_after_a_disarm_in_flight_stands_and_one_of_the_moment_in_flight_replaces_a_later_one() {
    let job = JobDecl::new(Name::new("reminders.send"), When::PerArming).at_its_subject();
    let reminder = RowKey::new(Name::new("reminders.reminder"), b"one".to_vec());
    let key = due_key_about(&job.name, &reminder);
    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &reminder, m(100), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    b.apply(arm_about(&b.view(), &job, &reminder, m(900), &arming(101)));
    b.apply(forget_arming_in_flight(&b.view(), &key, m(102)));
    b.apply(arm_about(&b.view(), &job, &reminder, m(900), &arming(103)));
    b.apply(finish(&b.view(), &key, m(110)));
    assert_eq!(b.row(&key).map(|row| row.due_at()), Some(m(900)), "armed again after the disarm: due at 900");

    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &reminder, m(100), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    b.apply(arm_about(&b.view(), &job, &reminder, m(900), &arming(101)));
    b.apply(arm_about(&b.view(), &job, &reminder, m(100), &arming(102)));
    b.apply(finish(&b.view(), &key, m(110)));
    assert!(b.row(&key).is_none(), "the arming of the moment in flight replaced the later one: nothing left armed");
}
