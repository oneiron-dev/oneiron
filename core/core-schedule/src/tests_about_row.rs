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
