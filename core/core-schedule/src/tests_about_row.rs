use super::*;

fn in_flight() -> (Bench, JobDecl, RowKey, DueKey) {
    let job = JobDecl::new(Name::new("calendar.pull"), When::PerArming)
        .at_its_subject()
        .lapse_after(LapseAfter::Fixed { ms: 50 });
    let account = RowKey::new(Name::new("calendar.account"), b"one".to_vec());
    let key = due_key_about(&job.name, &account);
    let mut b = Bench::new();
    b.apply(arm_about(&b.view(), &job, &account, Ms(100), &arming(0)));
    b.start(&key, 100);
    (b, job, account, key)
}

#[test]
fn a_lapse_of_the_occurrence_in_flight_keeps_the_arming_made_again_under_its_marker() {
    let (mut b, job, account, key) = in_flight();
    let later = Ms(1 << 40);
    b.apply(arm_about(&b.view(), &job, &account, later, &arming(110)));

    b.apply(stop_at_budget(&b.view(), &key, Ms(112), b"page 2".to_vec()));
    b.start(&key, 112);
    let refusal = refuse(&b.view(), &key, Ms(120)).unwrap();
    assert_eq!(owes(&refusal), 1);
    b.apply(Ok(refusal));
    let before = b.row(&key);
    assert_eq!((before.failures(), before.cursor()), (1, Some(&b"page 2"[..])));
    assert_eq!(owes(&refuse(&b.view(), &key, before.due_at()).unwrap()), 0);
    let late = Ms(before.due_at().0 + 51);
    b.apply(lapse(&b.view(), &key, late));
    let row = b.row(&key);
    assert_eq!((row.started_at(), row.next_due(), row.due_at()), (None, later, later));

    assert_eq!((row.failures(), row.cursor()), (0, None));
    assert_eq!(owes(&refuse(&b.view(), &key, later).unwrap()), 1);
    assert!(due(&b.view(), Ms(late.0 + 1), &here()).is_empty(), "nothing fires before the later time");
    b.apply(start(&b.view(), &key, later, &here()));
    b.apply(finish(&b.view(), &key, Ms(later.0 + 1)));
    assert_eq!(b.rows(), 0);
}

#[test]
fn the_firings_own_arming_of_its_moment_fires_once_more_and_no_more() {
    let (mut b, job, echo, key) = in_flight();
    b.apply(arm_about_by_its_own_firing(&b.view(), &job, &echo, Ms(100), &arming(101)));
    assert!(arm_about(&b.view(), &job, &echo, Ms(100), &arming(102)).unwrap().is_empty(), "another act's same moment: the same arming");
    b.apply(finish(&b.view(), &key, Ms(110)));
    let again = b.row(&key).next_due();
    assert!(again > Ms(100) && again <= Ms(111), "due at once: {again:?}");
    b.apply(start(&b.view(), &key, again, &here()));
    assert!(arm_about_by_its_own_firing(&b.view(), &job, &echo, Ms(100), &arming(112)).unwrap().is_empty(), "the old moment fired already");
    b.apply(finish(&b.view(), &key, Ms(113)));
    assert_eq!(b.rows(), 0);
}

#[test]
fn a_disarm_in_flight_leaves_nothing_armed_when_the_run_ends() {
    let (mut b, job, account, key) = in_flight();
    b.apply(arm_about(&b.view(), &job, &account, Ms(900), &arming(100)));
    b.apply(forget_arming_in_flight(&b.view(), &key, Ms(100)));
    b.apply(finish(&b.view(), &key, Ms(110)));
    assert_eq!(b.rows(), 0);
}

#[test]
fn a_job_that_runs_its_armers_program_pins_armer_and_program_and_refuses_bad_declarations() {
    for invalid in [
        JobDecl::new(Name::new("timers.bad"), When::PerArming),
        every("timers.bad", 100).at_its_subject(),
    ] {
        assert_eq!(invalid.runs_armers_program().check().unwrap_err().word, words::BAD_DECLARATION);
    }
    let job = JobDecl::new(Name::new("timers.fire_watch"), When::PerArming)
        .at_its_subject()
        .runs_armers_program();
    job.check().expect("per-arming at subject is valid");
    let occ = RowKey::new(Name::new("timers.occurrence"), b"occ-1".to_vec());
    let prog = RowKey::new(Name::new("memory.record"), b"prog-1".to_vec());
    let other_prog = RowKey::new(Name::new("memory.record"), b"prog-2".to_vec());
    let mut b = Bench::new();
    let plain_err = arm_about(&b.view(), &job, &occ, Ms(100), &arming(0)).unwrap_err();
    assert_eq!(plain_err.word, words::NOT_ARMABLE);
    let resident = by("resident");
    let schedule = |b: &Bench, program, armer, at| {
        arm_about_program(&b.view(), &job, &occ, program, Ms(at), &armer)
    };
    b.apply(schedule(&b, &prog, resident, 100));
    let row = b.row(&due_key_about(&job.name, &occ));
    assert_eq!((row.armed_by(), row.program()), (resident.armed_by, Some(&prog)));
    for (program, armer) in [(&other_prog, resident), (&prog, by("other"))] {
        assert_eq!(schedule(&b, program, armer, 200).unwrap_err().word, words::NOT_ARMABLE);
    }
}
