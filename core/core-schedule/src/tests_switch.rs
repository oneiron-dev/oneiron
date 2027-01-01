use super::*;

const SWITCH: Name = Name::new("coach.issues.on");
const EVERY: Name = Name::new("coach.issues.every");

#[test]
fn a_switched_job_is_armed_only_while_its_bool_key_is_true_and_turned_off_it_is_disarmed() {
    let mut b = Bench::new();
    let job = every("coach.issues", 100).switched_by(SWITCH);
    let on = InForce::from([(SWITCH, Value::Bool(true))]);
    let off = InForce::from([(SWITCH, Value::Bool(false))]);
    let jobs = table(vec![job.clone()]);
    for off in [off.clone(), InForce::new()] {
        assert_eq!(first_due_rows(std::slice::from_ref(&job), &off, &arming(0), true).unwrap().wants.len(), 0, "no first due row while off");
        assert_eq!(arm_jobs_in_force(&b.view(), &jobs, &off, &arming(0), true).unwrap().wants.len(), 0, "open arms nothing while off");
        assert_eq!(arm(&b.view(), &job, None, None, &off, &arming(0)).unwrap_err().word, words::SWITCHED_OFF);
        assert_eq!(follow_switches(&b.view(), &jobs, &off, &arming(0), true).0.wants.len(), 0);
    }
    b.apply(Ok(follow_switches(&b.view(), &jobs, &on, &arming(10), true).0));
    assert_eq!(b.rows(), 1, "switched on, the tick's pass arms it");
    assert_eq!(follow_switches(&b.view(), &jobs, &on, &arming(20), true).0.wants.len(), 0, "armed already: nothing");
    assert_eq!(b.tick(110).len(), 1, "on, it fires");

    let broken = JobDecl::new(Name::new("coach.audits"), When::Setting(EVERY)).switched_by(Name::new("coach.audits.on"));
    let both = table(vec![job.clone(), broken]);
    let mut mixed = off;
    mixed.insert(Name::new("coach.audits.on"), Value::Bool(true));
    mixed.insert(EVERY, Value::Bool(true));
    let (batch, refused) = follow_switches(&b.view(), &both, &mixed, &arming(150), true);
    assert_eq!(refused.len(), 1, "the broken job's arming is refused, alone");
    b.apply(Ok(batch));
    assert_eq!((b.rows(), b.index_entries()), (0, 0), "switched off, its row and index entry are gone");
    assert!(b.tick(1_000).is_empty(), "nothing fires while off");

    let once = job.on_the_home_machine().may_be_taken_again();
    let once_jobs = table(vec![once]);
    assert_eq!(follow_switches(&b.view(), &once_jobs, &on, &arming(1_100), false).0.wants.len(), 0);
}

#[test]
fn a_cadence_lapse_follows_a_changed_cadence_key_and_a_one_time_job_cannot_declare_it() {
    let mut b = Bench::new();
    let job = JobDecl::new(Name::new("coach.tune"), When::Setting(EVERY)).lapse_after(LapseAfter::Cadence);
    let in_force = InForce::from([(EVERY, cadence(7_000))]);
    let key = DueKey::new(job.name.clone(), None);
    b.apply(arm(&b.view(), &job, None, None, &in_force, &arming(0)));
    b.apply(arm_again_from_changed_key(&b.view(), &table(vec![job.clone()]), &EVERY, &cadence(1_000), Ms(10)));
    let first_due = b.row(&key).next_due().0;
    assert_eq!(due(&b.view(), Ms(first_due + 1_000), &here())[0].verdict, Verdict::Start);
    assert!(b.tick(first_due + 1_001).is_empty(), "later than the new cadence: it lapses");
    let once = JobDecl::new(Name::new("coach.once"), When::Deadline).lapse_after(LapseAfter::Cadence);
    assert_eq!(once.check().unwrap_err().word, words::BAD_DECLARATION);
}
