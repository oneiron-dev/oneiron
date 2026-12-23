//! Need G81, Schedule's half: a job armed for one row of its pack (`arm_about`).

use super::*;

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

// Loss guarded: a disarmed job fires again at the arming made during its run.
#[test]
fn a_disarm_in_flight_leaves_nothing_armed_when_the_run_ends() {
    let job = JobDecl::new(Name::new("calendar.pull"), When::PerArming).at_its_subject();
    let account = RowKey::new(Name::new("calendar.account"), b"one".to_vec());
    let key = due_key_about(&job.name, &account);
    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &account, m(100), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    b.apply(arm_about(&b.view(), &job, &account, m(900), &arming(100)));
    b.apply(forget_arming_in_flight(&b.view(), &key, m(100)));
    b.apply(finish(&b.view(), &key, m(110)));
    assert!(b.row(&key).is_none(), "the run's end leaves nothing armed");
}
