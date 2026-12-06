//! Needs COACH-JOB-SWITCH and COACH-LAPSE-CADENCE, Schedule's half: a job gated by a Bool key of its pack's, and a
//! job that lapses after one of its own cadences.

use super::*;
use core_decls::setting::Value;

const SWITCH: Name = Name::new("coach.issues.on");
const EVERY: Name = Name::new("coach.issues.every");

fn switched(period_ms: u64) -> JobDecl {
    every("coach.issues", period_ms).switched_by(SWITCH)
}

fn with_switch(on: Option<bool>) -> InForce {
    let mut in_force = none();
    if let Some(on) = on {
        in_force.insert(SWITCH, Value::Bool(on));
    }
    in_force
}

/// Off (or never read) means not armed and nothing fires: no first due row, no arming at `open`, an explicit arming
/// refused with the switch's word. On, it is armed by the tick's pass; switched off again, the pass disarms its row
/// and the next due time passes with nothing run.
#[test]
fn a_switched_job_is_armed_only_while_its_bool_key_is_true_and_turned_off_it_is_disarmed() {
    let mut b = Bench::new();
    let job = switched(100);
    let jobs = table(vec![job.clone()]);
    for off in [with_switch(Some(false)), with_switch(None)] {
        assert_eq!(first_due_rows(std::slice::from_ref(&job), &off, &arming(0), true).unwrap().wants.len(), 0, "no first due row while off");
        assert_eq!(arm_jobs_in_force(&b.view(), &jobs, &off, &arming(0), true).unwrap().wants.len(), 0, "open arms nothing while off");
        assert_eq!(arm(&b.view(), &job, None, None, &off, &arming(0)).unwrap_err().word, words::SWITCHED_OFF);
        assert_eq!(follow_switches(&b.view(), &jobs, &off, &arming(0), true).0.wants.len(), 0);
    }
    b.apply(Ok(follow_switches(&b.view(), &jobs, &with_switch(Some(true)), &arming(10), true).0));
    assert_eq!(b.rows(), 1, "switched on, the tick's pass arms it");
    assert_eq!(follow_switches(&b.view(), &jobs, &with_switch(Some(true)), &arming(20), true).0.wants.len(), 0, "armed already: nothing");
    assert_eq!(b.tick(110, &here()).len(), 1, "on, it fires");
    // A second switched job whose arming is refused (its cadence key holds no cadence) does not hold the disarm back.
    let broken = JobDecl::new(Name::new("coach.audits"), When::Setting(EVERY)).switched_by(Name::new("coach.audits.on"));
    let both = table(vec![job.clone(), broken]);
    let mut mixed = with_switch(Some(false));
    mixed.insert(Name::new("coach.audits.on"), Value::Bool(true));
    mixed.insert(EVERY, Value::Bool(true));
    let (batch, refused) = follow_switches(&b.view(), &both, &mixed, &arming(150), true);
    assert_eq!(refused.len(), 1, "the broken job's arming is refused, alone");
    b.apply(Ok(batch));
    assert_eq!((b.rows(), b.index_entries()), (0, 0), "switched off, its row and index entry are gone");
    assert!(b.tick(1_000, &here()).is_empty(), "nothing fires while off");
    // A job wanted once in the vault is armed by the pass only on the home machine.
    let once = switched(100).on_the_home_machine().may_be_taken_again();
    let once_jobs = table(vec![once]);
    assert_eq!(follow_switches(&b.view(), &once_jobs, &with_switch(Some(true)), &arming(1_100), false).0.wants.len(), 0);
}

/// A job that lapses after one cadence copies the period of the trigger it is armed with: the key's cadence, not a
/// fixed day. An occurrence later than one cadence lapses and never runs; a one-time arming has no cadence and is
/// refused.
#[test]
fn a_job_that_lapses_after_one_cadence_takes_the_window_from_its_armed_trigger() {
    let mut b = Bench::new();
    let job = JobDecl::new(Name::new("coach.tune"), When::Setting(EVERY)).lapse_after(LapseAfter::Cadence);
    let mut in_force = none();
    in_force.insert(EVERY, cadence(7_000));
    let key = DueKey::new(job.name.clone(), None);
    b.apply(arm(&b.view(), &job, None, None, &in_force, &arming(0)));
    assert_eq!(b.row(&key).unwrap().lapse_after_ms, Some(7_000), "one cadence of the key in force");
    let first_due = b.row(&key).unwrap().next_due.0;
    // Later than one cadence after its due time: it lapses, and nothing runs.
    assert!(b.tick(first_due + 7_001, &here()).is_empty());
    let deadline = JobDecl::new(Name::new("coach.once"), When::PerArming).lapse_after(LapseAfter::Cadence);
    let refused = arm(&b.view(), &deadline, None, Some(Trigger::At(m(50))), &none(), &arming(0)).unwrap_err();
    assert_eq!(refused.word, words::NOT_A_CADENCE);
}

/// Need COACH-LAPSE-CADENCE when the cadence key changes: the window follows the new cadence (moved from 7 s to 1 s, a
/// firing more than 1 s late lapses), and a job that fires once at a moment cannot declare a cadence lapse.
#[test]
fn a_cadence_lapse_follows_a_changed_cadence_key_and_a_one_time_job_cannot_declare_it() {
    let mut b = Bench::new();
    let job = JobDecl::new(Name::new("coach.tune"), When::Setting(EVERY)).lapse_after(LapseAfter::Cadence);
    let mut in_force = none();
    in_force.insert(EVERY, cadence(7_000));
    let key = DueKey::new(job.name.clone(), None);
    b.apply(arm(&b.view(), &job, None, None, &in_force, &arming(0)));
    b.apply(arm_again_from_changed_key(&b.view(), &table(vec![job.clone()]), &EVERY, &cadence(1_000), m(10)));
    assert_eq!(b.row(&key).unwrap().lapse_after_ms, Some(1_000), "one cadence of the new key");
    let first_due = b.row(&key).unwrap().next_due.0;
    assert!(b.tick(first_due + 1_001, &here()).is_empty(), "later than the new cadence: it lapses");
    let once = JobDecl::new(Name::new("coach.once"), When::Deadline).lapse_after(LapseAfter::Cadence);
    assert_eq!(once.check().unwrap_err().word, words::BAD_DECLARATION);
}

/// Need COACH-JOB-SWITCH for a job a body arms for a row: that arming is handed no values in force, so it does not
/// read the switch (before, it read it as off and refused every such arming); the Gate reads it at each firing.
#[test]
fn a_body_arms_its_switched_job_for_a_row_and_the_switch_is_left_to_the_firing() {
    let b = Bench::new();
    let job = JobDecl::new(Name::new("coach.follow"), When::PerArming).at_its_subject().switched_by(SWITCH);
    let about = core_rows::store::RowKey::new(Name::new("coach.row"), b"one".to_vec());
    assert!(arm_about(&b.view(), &job, &about, m(50), &arming(0)).is_ok());
}
