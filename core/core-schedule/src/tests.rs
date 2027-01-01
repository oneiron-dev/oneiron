use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Refusal, Register, RegisterBuilder, WORD_NO_SUCH_MOVE};
use core_rows::scope::{Moment as Ms, Place};
use core_rows::store::{Batch, Change, RowKey, Stamp, View, Want};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.schedule");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn here() -> ThisCopy {
    ThisCopy { id: id("copy a"), joined: true }
}

fn restored() -> ThisCopy {
    ThisCopy { id: id("copy b"), joined: false }
}
fn arming(now: u64) -> Arming {
    Arming { now: Ms(now), place: Place::whole_world(id("world")), this_copy: here().id, armed_by: None }
}
fn by(name: &str) -> Arming {
    let armer = ArmedBy { who: id(name), grant: None, by_arming_power: false };
    Arming { armed_by: Some(armer), ..arming(0) }
}
fn every(name: &'static str, period_ms: u64) -> JobDecl {
    JobDecl::new(Name::new(name), When::Every { period_ms })
}
fn deadline(name: &'static str) -> JobDecl {
    JobDecl::new(Name::new(name), When::Deadline)
}
fn table(jobs: Vec<JobDecl>) -> Register<JobDecl> {
    let mut b = RegisterBuilder::new("job");
    for job in jobs {
        b.declare(&Name::new("core"), job.name.clone(), job).expect("each test job is declared once");
    }
    b.close()
}
fn cadence(period_ms: u64) -> Value {
    Trigger::Every { period_ms, first: None }.to_value()
}
fn owes(batch: &Batch) -> usize {
    batch.wants.iter().filter(|w| matches!(w, Want::Owe { .. })).count()
}

struct Bench {
    store: Store,
    write: WriteHandle,
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench { store, write }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn apply_unchecked(&mut self, batch: Batch) {
        let stamp = Stamp { who: id("gate"), when: Ms(0), basis: id("act"), machine: here().id };
        self.write.apply(Change::from_batch(batch, &stamp)).expect("the batch lands");
    }

    fn apply(&mut self, batch: Result<Batch, Refusal>) {
        self.apply_unchecked(batch.expect("the move is allowed"));
        let faults = index_faults(&self.view());
        assert!(faults.is_empty(), "SC-1 broken: {faults:?}");
    }
    fn row(&self, key: &DueKey) -> DueRow {
        DueRow::from_row(&self.view().get(&key.row_key()).expect("armed")).expect("readable")
    }
    fn arm(&mut self, job: JobDecl, subject: Option<Id>, trigger: Option<Trigger>, at: Arming) -> DueKey {
        self.apply(arm(&self.view(), &job, subject, trigger, &InForce::new(), &at));
        DueKey::new(job.name, subject)
    }
    fn repeat(&mut self, period_ms: u64) -> DueKey {
        self.arm(every("core.compact", period_ms), None, None, arming(0))
    }
    fn deadline(&mut self, subject: &str, at: u64) -> DueKey {
        self.arm(deadline("checkin.rung"), Some(id(subject)), Some(Trigger::At(Ms(at))), arming(0))
    }
    fn start(&mut self, key: &DueKey, at: u64) {
        self.apply(start(&self.view(), key, Ms(at), &here()));
    }
    fn rows(&self) -> usize {
        self.view().scan(&TABLE_DUE, &[]).len()
    }
    fn index_entries(&self) -> usize {
        self.view().scan(&TABLE_DUE_INDEX, &[]).len()
    }

    fn tick(&mut self, now: u64) -> Vec<DueKey> {
        let mut ran = Vec::new();
        for item in due(&self.view(), Ms(now), &here()) {
            match item.verdict {
                Verdict::Start => {
                    self.start(&item.key, now);
                    self.apply(finish(&self.view(), &item.key, Ms(now)));
                    ran.push(item.key);
                }
                Verdict::Lapse => self.apply(lapse(&self.view(), &item.key, Ms(now))),
            }
        }
        ran
    }
}

#[test]
fn the_table_of_1_12_has_no_faults_and_names_every_invariant() {
    assert!(DUE_ROW_LIFE.faults(INVARIANTS).is_empty());
    let ids: Vec<_> = INVARIANTS.iter().map(|i| i.id).collect();
    assert_eq!(ids, ["SC-1", "SC-2", "SC-3", "SC-4", "SC-5", "SC-6", "SC-7", "SC-8", "SC-9"]);
}

#[test]
fn sc_2_a_repeating_job_that_missed_five_periods_runs_once_then_counts_on_from_now() {
    let mut b = Bench::new();
    let key = b.repeat(10);
    assert_eq!(b.tick(0).len(), 1, "a new interval is due at once");
    assert_eq!(b.row(&key).next_due(), Ms(10));

    assert_eq!(
        after_absence(&b.row(&key), Ms(55), Away::Down { for_ms: 54 }, &here(), &KnownZones::NONE).unwrap(),
        AfterAbsence::RunsOnceThenCountsOn { missed: 5, next_after_run: Ms(60) }
    );
    assert_eq!(b.tick(55).len(), 1);
    assert!(b.tick(55).is_empty(), "once, not once per missed occurrence");
    assert_eq!(b.row(&key).next_due(), Ms(60), "the first occurrence of its grid after now");
    assert!(b.tick(59).is_empty());
    assert_eq!(b.tick(60).len(), 1);
}

#[test]
fn sc_3_a_one_time_deadline_in_the_past_still_fires_late_in_due_order() {
    let mut b = Bench::new();
    let first = b.deadline("ask 1", 100);
    let second = b.deadline("ask 2", 50);
    let items = due(&b.view(), Ms(500), &here());
    let order: Vec<_> = items.iter().map(|i| (i.key.subject, i.occurrence, i.verdict)).collect();
    assert_eq!(order, [(second.subject, Ms(50), Verdict::Start), (first.subject, Ms(100), Verdict::Start)]);
    assert_eq!(
        after_absence(&b.row(&first), Ms(500), Away::Down { for_ms: 450 }, &here(), &KnownZones::NONE).unwrap(),
        AfterAbsence::FiresLate { late_by_ms: 400 }
    );
    assert_eq!(b.tick(500).len(), 2);
    assert_eq!(b.rows(), 0, "a one-time row is removed once it ran");

    b.arm(deadline("checkin.rung"), first.subject, Some(Trigger::At(Ms(100))), arming(600));
    assert_eq!(due(&b.view(), Ms(600), &here()).len(), 1);
}

#[test]
fn sc_3_an_occurrence_past_its_window_lapses_and_never_runs() {
    let mut b = Bench::new();
    let job = deadline("vault.delay_window").lapse_after(LapseAfter::Fixed { ms: 50 });
    let key = b.arm(job, Some(id("wait")), Some(Trigger::At(Ms(100))), arming(0));
    assert_eq!(due(&b.view(), Ms(140), &here())[0].verdict, Verdict::Start, "40 late is inside the window");
    assert_eq!(due(&b.view(), Ms(200), &here())[0].verdict, Verdict::Lapse);
    assert_eq!(start(&b.view(), &key, Ms(200), &here()).unwrap_err().word, words::PAST_ITS_WINDOW);
    assert_eq!(lapse(&b.view(), &key, Ms(140)).unwrap_err().word, words::WITHIN_ITS_WINDOW);
    let row = b.row(&key);
    assert_eq!(after_absence(&row, Ms(200), Away::Down { for_ms: 150 }, &here(), &KnownZones::NONE).unwrap(), AfterAbsence::Lapses { late_by_ms: 100 });
    assert!(b.tick(200).is_empty(), "a lapsed occurrence never runs");
    assert_eq!(b.rows(), 0, "a one-time row that lapsed is removed");

    let sweep = every("core.digest", 10).lapse_after(LapseAfter::Fixed { ms: 5 });
    let sweep_key = b.arm(sweep, None, None, arming(0));
    assert!(b.tick(30).is_empty());
    assert_eq!(b.row(&sweep_key).next_due(), Ms(40));
}

#[test]
fn sc_4_after_an_owners_restore_no_missed_repeat_runs_and_a_deadline_stands() {
    let mut b = Bench::new();
    let sweep_key = b.repeat(10);
    let rung = b.deadline("ask", 500);
    b.tick(0);

    let drop_index = b
        .view()
        .scan(&TABLE_DUE_INDEX, &[])
        .into_iter()
        .fold(Batch::new(), |batch, (k, _)| batch.delete(RowKey::new(TABLE_DUE_INDEX, k)));
    b.apply_unchecked(drop_index);
    assert!(!index_faults(&b.view()).is_empty());
    let row = b.row(&sweep_key);
    assert_eq!(after_absence(&row, Ms(1000), Away::Restored, &here(), &KnownZones::NONE).unwrap(), AfterAbsence::CountsOnFromNow { next_due: Ms(1010) });
    b.apply(rebase(&b.view(), Ms(1000)));
    assert_eq!(b.row(&sweep_key).next_due(), Ms(1010));
    let items = due(&b.view(), Ms(1000), &here());
    assert_eq!(items.len(), 1, "no missed repeat runs, not even once");
    assert_eq!(items[0].key, rung, "the deadline stands, and fires late");
}

#[test]
fn sc_5_on_a_copy_that_has_not_joined_no_due_row_from_the_image_starts() {
    let mut b = Bench::new();
    let sweep_key = b.repeat(10);
    assert!(due(&b.view(), Ms(0), &restored()).is_empty());
    assert_eq!(start(&b.view(), &sweep_key, Ms(0), &restored()).unwrap_err().word, words::WAITS_FOR_JOIN);
    let row = b.row(&sweep_key);
    assert_eq!(after_absence(&row, Ms(0), Away::Restored, &restored(), &KnownZones::NONE).unwrap(), AfterAbsence::WaitsForJoin);

    let retry = deadline("replica.retry_exchange");
    let on_copy_b = Arming { this_copy: restored().id, ..arming(0) };
    let reason = Name::new("replica.exchange_failed");
    b.apply(arm_retry(&b.view(), &retry, Some(id("peer")), reason, &InForce::new(), &on_copy_b));
    let items = due(&b.view(), Ms(60_000), &restored());
    assert_eq!(items.iter().map(|i| i.key.job.clone()).collect::<Vec<_>>(), [retry.name.clone()]);

    let joined = ThisCopy { joined: true, ..restored() };
    assert_eq!(due(&b.view(), Ms(60_000), &joined).len(), 2);
}

#[test]
fn sc_6_the_schedule_starts_nothing_due_is_an_answer_that_writes_nothing() {
    let mut b = Bench::new();
    b.repeat(10);
    let view = b.view();
    let seq = view.seq();
    let first = due(&view, Ms(0), &here());
    assert_eq!(first, due(&view, Ms(0), &here()), "the same moment gives the same answer");
    let batch = start(&view, &first[0].key, Ms(0), &here()).unwrap();
    assert_eq!(b.view().seq(), seq, "nothing is written until the Gate applies a batch");
    assert_eq!(owes(&batch), 0, "a start owes no work: the claim is Run's");
    assert_eq!(first[0].work_key(), due(&view, Ms(0), &here())[0].work_key(), "one occurrence, one piece of work");
}

#[test]
fn sc_7_a_firing_whose_armer_lost_the_power_is_refused_noticed_once_and_the_row_stays() {
    let mut b = Bench::new();
    let job = JobDecl::new(Name::new("talk.post_later"), When::PerArming).armed_under(Name::new("talk.schedule"));
    let armer = ArmedBy { who: id("agent"), grant: Some(id("grant")), by_arming_power: false };
    let by_agent = Arming { armed_by: Some(armer), ..arming(0) };
    let trigger = Trigger::Every { period_ms: 1_000, first: Some(Ms(100)) };
    let key = b.arm(job, Some(id("post")), Some(trigger), by_agent);
    assert_eq!(due(&b.view(), Ms(100), &here())[0].armed_by, Some(armer), "the Gate looks this power up again");

    let refused = refuse(&b.view(), &key, Ms(100)).unwrap();
    assert_eq!(owes(&refused), 1, "the armer and the lead are told");
    b.apply(Ok(refused));
    let row = b.row(&key);
    assert_eq!(row.failures(), 1);
    assert!(row.due_at() > Ms(100), "one failure, so the next due time is later");
    let refused_again = refuse(&b.view(), &key, row.due_at()).unwrap();
    assert_eq!(owes(&refused_again), 0, "told once");
    b.apply(Ok(refused_again));
    assert_eq!(b.rows(), 1, "the row stays until someone disarms it");

    let at = b.row(&key).due_at();
    b.apply(start(&b.view(), &key, at, &here()));
    b.apply(refuse(&b.view(), &key, at));
    assert_eq!(b.row(&key).failures(), 3);
}

#[test]
fn sc_8_nothing_fires_before_its_due_time_and_a_clock_set_back_fires_nothing_again() {
    let mut b = Bench::new();
    let rung_key = b.deadline("ask", 100);
    assert!(due(&b.view(), Ms(99), &here()).is_empty());
    assert_eq!(start(&b.view(), &rung_key, Ms(99), &here()).unwrap_err().word, words::NOT_DUE);
    assert_eq!(b.tick(100).len(), 1);
    assert!(b.tick(50).is_empty(), "a one-time row that ran is gone");

    let sweep = JobDecl::new(Name::new("core.compact"), When::PerArming);
    let trigger = Trigger::Every { period_ms: 10, first: Some(Ms(100)) };
    let key = b.arm(sweep, None, Some(trigger), arming(0));
    b.start(&key, 100);

    b.apply(finish(&b.view(), &key, Ms(50)));
    assert_eq!(b.row(&key).next_due(), Ms(110));
    assert!(due(&b.view(), Ms(50), &here()).is_empty());
    assert!(due(&b.view(), Ms(109), &here()).is_empty());
}

#[test]
fn sc_9_a_failure_or_a_start_cut_short_makes_the_next_due_time_later() {
    let mut b = Bench::new();
    let key = b.repeat(600_000);
    b.start(&key, 0);
    b.apply(fail(&b.view(), &key, Ms(5)));
    assert_eq!(b.row(&key).due_at(), Ms(60_005), "one minute after the failure");
    assert!(due(&b.view(), Ms(60_004), &here()).is_empty());

    b.start(&key, 60_005);
    assert_eq!(started(&b.view()), [(key.clone(), Ms(60_005))]);
    b.apply(fail(&b.view(), &key, Ms(70_000)));
    let row = b.row(&key);
    assert_eq!((row.failures(), row.due_at()), (2, Ms(190_000)), "doubled, and after now");
    assert_eq!(row.next_due(), Ms(0), "a retry never moves the occurrence it serves");

    let looping = every("core.loop", 10).with_backoff(Backoff { first_ms: 0, cap_ms: None });
    assert_eq!(looping.check().unwrap_err().word, words::BAD_DECLARATION);
}

#[test]
fn a_job_armed_again_by_a_changed_key_keeps_one_due_row_not_two() {
    let mut b = Bench::new();
    let cadence_key = Name::new("core.compact.cadence");
    let job = JobDecl::new(Name::new("core.compact"), When::Setting(cadence_key.clone()));
    let key = DueKey::new(job.name.clone(), None);
    let jobs = table(vec![job]);
    let in_force = BTreeMap::from([(cadence_key.clone(), cadence(100))]);
    b.apply(arm_jobs_in_force(&b.view(), &jobs, &in_force, &arming(0), true));
    assert_eq!((b.rows(), b.index_entries()), (1, 1));
    b.apply(arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &cadence(40), Ms(10)));
    assert_eq!((b.rows(), b.index_entries()), (1, 1), "one due row, not two");
    assert_eq!(b.row(&key).trigger(), &Trigger::Every { period_ms: 40, first: None });
    assert!(arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &cadence(40), Ms(11)).unwrap().is_empty());
    let not_a_cadence = Value::Text("hourly".to_string());
    let err = arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &not_a_cadence, Ms(12)).unwrap_err();
    assert_eq!(err.word, words::NOT_A_CADENCE, "a value that is not a cadence refuses the change");

    let in_force = BTreeMap::from([(cadence_key, cadence(40))]);
    assert!(arm_jobs_in_force(&b.view(), &jobs, &in_force, &arming(20), true).unwrap().is_empty());
}

#[test]
fn a_lapse_window_that_is_a_setting_is_copied_into_the_row_and_armed_again_by_its_key() {
    let mut b = Bench::new();
    let window_key = Name::new("vault.delay_window.lapse");
    let job = deadline("vault.delay_window").lapse_after(LapseAfter::Setting(window_key.clone()));
    let key = DueKey::new(job.name.clone(), Some(id("wait")));
    let jobs = table(vec![job.clone()]);
    let given = Some(Trigger::At(Ms(100)));
    let err = arm(&b.view(), &job, key.subject, given.clone(), &InForce::new(), &arming(0)).unwrap_err();
    assert_eq!(err.word, words::NO_VALUE_IN_FORCE);
    let in_force = BTreeMap::from([(window_key.clone(), Value::Int(50))]);
    b.apply(arm(&b.view(), &job, key.subject, given, &in_force, &arming(0)));
    assert_eq!(due(&b.view(), Ms(200), &here())[0].verdict, Verdict::Lapse, "firing reads the copy, not the Setting");
    b.apply(arm_again_from_changed_key(&b.view(), &jobs, &window_key, &Value::Int(500), Ms(1)));
    assert_eq!(due(&b.view(), Ms(200), &here())[0].verdict, Verdict::Start);
    assert_eq!(b.row(&key).trigger(), &Trigger::At(Ms(100)), "the trigger's copy is kept");
}

#[test]
fn a_cadence_changed_while_the_vault_was_down_runs_once_whichever_comes_first() {

    let cadence_key = Name::new("core.compact.cadence");
    let job = JobDecl::new(Name::new("core.compact"), When::Setting(cadence_key.clone()));
    let key = DueKey::new(job.name.clone(), None);
    let jobs = table(vec![job]);
    for (tick_first, next) in [(true, 140), (false, 120)] {
        let mut b = Bench::new();
        let initial = InForce::from([(cadence_key.clone(), cadence(10))]);
        b.apply(arm_jobs_in_force(&b.view(), &jobs, &initial, &arming(0), true));
        assert_eq!(b.tick(0).len(), 1);
        let mut runs = if tick_first { b.tick(100).len() } else { 0 };
        b.apply(arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &cadence(40), Ms(100)));
        runs += b.tick(100).len();
        assert_eq!(runs, 1);
        assert!(b.tick(100).is_empty());
        assert_eq!(b.row(&key).next_due(), Ms(next));
    }
}

#[test]
fn a_retry_is_a_one_time_due_row_with_its_reason_and_count_of_tries() {
    let mut b = Bench::new();
    let job = deadline("replica.retry_exchange");
    let peer = Some(id("peer"));
    let key = DueKey::new(job.name.clone(), peer);
    let reason = Name::new("replica.exchange_failed");
    b.apply(arm_retry(&b.view(), &job, peer, reason.clone(), &InForce::new(), &arming(0)));
    let row = b.row(&key);
    assert_eq!(row.trigger(), &Trigger::At(Ms(60_000)));
    assert_eq!(row.retry(), Some(&Retry { reason: reason.clone(), tries: 1 }));

    b.apply(arm_retry(&b.view(), &job, peer, reason.clone(), &InForce::new(), &arming(10)));
    assert_eq!(b.rows(), 1);
    let row = b.row(&key);
    assert_eq!((row.retry().unwrap().tries, row.due_at()), (2, Ms(120_010)));

    b.start(&key, 120_010);
    assert_eq!(arm_retry(&b.view(), &job, peer, reason.clone(), &InForce::new(), &arming(120_011)).unwrap_err().word, words::RUNNING);
    b.apply(fail(&b.view(), &key, Ms(120_011)));
    let row = b.row(&key);
    assert_eq!((row.retry().unwrap().tries, row.due_at()), (3, Ms(360_011)));

    assert_eq!(b.tick(360_011).len(), 1);
    assert_eq!(b.rows(), 0);
    let not_a_deadline = every("replica.exchange", 10);
    assert_eq!(arm_retry(&b.view(), &not_a_deadline, peer, reason, &InForce::new(), &arming(0)).unwrap_err().word, words::WRONG_TRIGGER);
}

#[test]
fn a_move_that_is_not_a_row_of_the_table_is_refused() {
    let mut b = Bench::new();
    let job = every("core.compact", 10);
    let key = DueKey::new(job.name.clone(), None);
    assert_eq!(disarm(&b.view(), &key, Ms(0)).unwrap_err().word, words::NOT_ARMED);
    let err = arm(&b.view(), &job, None, Some(Trigger::At(Ms(5))), &InForce::new(), &arming(0)).unwrap_err();
    assert_eq!(err.word, words::WRONG_TRIGGER, "an interval job names no trigger of its own");
    b.apply(arm(&b.view(), &job, None, None, &InForce::new(), &arming(0)));
    assert_eq!(finish(&b.view(), &key, Ms(0)).unwrap_err().word, WORD_NO_SUCH_MOVE, "nothing started");
    b.start(&key, 0);
    assert_eq!(disarm(&b.view(), &key, Ms(1)).unwrap_err().word, WORD_NO_SUCH_MOVE, "a run is in flight");
    assert_eq!(start(&b.view(), &key, Ms(1), &here()).unwrap_err().word, WORD_NO_SUCH_MOVE, "started already");
}

#[test]
fn a_row_armed_by_one_armer_is_not_armed_again_by_another() {
    let mut b = Bench::new();
    let job = deadline("talk.post_later").armed_under(Name::new("talk.schedule"));
    let first = by("agent 1");
    let second = by("agent 2");
    b.apply(arm(&b.view(), &job, None, Some(Trigger::At(Ms(9))), &InForce::new(), &first));
    let err = arm(&b.view(), &job, None, Some(Trigger::At(Ms(7))), &InForce::new(), &second).unwrap_err();
    assert_eq!(err.word, words::ARMED_BY_ANOTHER);
}

#[test]
fn a_job_wanted_once_in_the_vault_is_armed_on_the_home_machine_only_and_may_be_taken_again() {
    let once = every("core.digest", 10).on_the_home_machine();
    assert_eq!(once.check().unwrap_err().word, words::BAD_DECLARATION, "CHOICE C12");

    assert_eq!(every("core.digest", 10).at_its_subject().check().unwrap_err().word, words::BAD_DECLARATION);
    let jobs = table(vec![once.may_be_taken_again(), every("core.compact", 10), deadline("checkin.rung")]);
    let mut b = Bench::new();
    b.apply(arm_jobs_in_force(&b.view(), &jobs, &InForce::new(), &arming(0), false));
    let armed: Vec<_> = due(&b.view(), Ms(0), &here()).into_iter().map(|i| i.key.job).collect();
    assert_eq!(armed, [Name::new("core.compact")], "a deadline waits for its verb; a home job for the home machine");
    b.apply(arm_jobs_in_force(&b.view(), &jobs, &InForce::new(), &arming(0), true));
    assert_eq!(b.rows(), 2);
}

#[test]
fn a_stopped_vault_is_woken_only_for_a_job_that_wakes_it() {
    let mut b = Bench::new();
    let wake = deadline("checkin.rung").waking_a_stopped_vault();
    let copy = restored();
    let quiet = b.repeat(100);
    let image = b.arm(wake.clone(), Some(id("image")), Some(Trigger::At(Ms(2))), arming(0));
    assert_eq!(next_wake(&b.view(), &here()), Some(Ms(2)));
    assert_eq!(next_wake(&b.view(), &copy), None);

    let local = Arming { this_copy: copy.id, ..arming(0) };
    let own = b.arm(wake, Some(id("local")), Some(Trigger::At(Ms(3))), local);
    assert!(due(&b.view(), Ms(2), &copy).is_empty());
    assert_eq!(next_wake(&b.view(), &copy), Some(Ms(3)));
    let keys = |copy: &ThisCopy| due(&b.view(), Ms(3), copy).into_iter().map(|i| i.key).collect::<Vec<_>>();
    assert_eq!(keys(&copy), [own.clone()]);
    let joined = ThisCopy { joined: true, ..copy };
    assert_eq!(keys(&joined), [quiet, image.clone(), own]);
    assert_eq!(next_wake(&b.view(), &joined), Some(Ms(2)));
    b.apply(start(&b.view(), &image, Ms(2), &joined));
    assert_eq!(next_wake(&b.view(), &joined), Some(Ms(3)));
    b.apply(finish(&b.view(), &image, Ms(2)));
    assert_eq!(next_wake(&b.view(), &joined), Some(Ms(3)));
}

#[test]
fn a_cadence_reads_back_from_its_setting_value_and_a_bad_one_is_refused() {
    for trigger in [Trigger::Every { period_ms: 10, first: Some(Ms(5)) }, Trigger::Every { period_ms: 3, first: None }, Trigger::At(Ms(7))] {
        assert_eq!(Trigger::from_value(&trigger.to_value()).unwrap(), trigger);
    }
    let map = |pairs: &[(&str, i64)]| Value::Map(pairs.iter().map(|(k, v)| (k.to_string(), Value::Int(*v))).collect());
    assert_eq!(Trigger::from_value(&map(&[("every_ms", 0)])).unwrap_err().word, words::NEVER_FIRES);

    assert_eq!(Trigger::from_value(&Value::Int(5)).unwrap(), Trigger::Every { period_ms: 5, first: None });
    for bad in [
        Value::Int(0),
        Value::Int(-1),
        map(&[("every_ms", -1)]),
        map(&[("every_ms", 1), ("at_ms", 2)]),
        map(&[("hourly", 1)]),
        map(&[]),
    ] {
        assert_eq!(Trigger::from_value(&bad).unwrap_err().word, words::NOT_A_CADENCE, "{bad:?}");
    }
}

#[test]
fn the_due_row_stays_on_one_machine() {
    let kinds = kinds();
    assert_eq!(kinds.len(), 2);
    for kind in &kinds {
        assert!(!kind.travels(), "{:?}", kind.name);
        assert!(kind.name.is_under(&NOTION) && kind.table.is_under(&NOTION));
    }
    assert_eq!(kinds[0].over_live, core_rows::store::OverLive::Live);
    assert_eq!(kinds[1].over_live, core_rows::store::OverLive::NotImaged);
}

#[test]
fn the_words_are_declared_once_under_the_notion() {
    let words = words();
    assert!(words.iter().all(|w| w.is_under(&NOTION)));
    assert_eq!(words.iter().collect::<BTreeSet<_>>().len(), words.len());
    assert!(WORK_NOTICE_FIRING_REFUSED.is_under(&NOTION));
}

#[test]
fn the_catch_up_rule_and_the_back_off_as_lifted() {
    let once = Trigger::At(Ms(50));
    assert_eq!(once.next_after(Ms(50), Ms(1_000), None), None);
    for (tries, wait) in [(1, 60_000), (2, 120_000), (7, RETRY_CAP_MS), (u32::MAX, RETRY_CAP_MS)] {
        assert_eq!(retry_after(tries, RETRY_FIRST_MS, RETRY_CAP_MS), wait);
    }
}

proptest::proptest! {
    #[test]
    fn after_downtime_the_next_interval_lands_on_the_first_future_grid_point(
        first in 0u64..1_000_000, period_ms in 1u64..86_400_000, elapsed in 0u64..1_000_000_000,
    ) {
        let interval = Trigger::Every { period_ms, first: None };
        let now = first + elapsed;
        proptest::prop_assert_eq!(interval.first_due(Ms(first), None), Some(Ms(first)));
        let on_time = interval.next_after(Ms(first), Ms(first), None);
        proptest::prop_assert_eq!(on_time, Some(Ms(first + period_ms)));
        let next = interval.next_after(Ms(first), Ms(now), None).unwrap().0;
        proptest::prop_assert!(now < next && next <= now + period_ms);
        proptest::prop_assert_eq!((next - first) % period_ms, 0);
    }
}

#[test]
fn t5_a_due_row_keeps_its_jobs_location_the_vault_or_its_subject_through_every_move() {

    use core_rows::scope::Location;
    let mut b = Bench::new();
    let upkeep = every("pack.upkeep", 100);
    let per_subject = deadline("pack.remind").at_its_subject();
    let subject_place = Place::whole_world(id("subject's world"));
    let key = b.arm(upkeep, None, None, arming(0));
    let at_subject = Arming { place: subject_place, ..arming(0) };
    let remind = b.arm(per_subject, Some(id("ask")), Some(Trigger::At(Ms(0))), at_subject);
    let items = due(&b.view(), Ms(0), &here());
    let location = |job: &str| items.iter().find(|i| i.key.job.as_str() == job).map(|i| i.location);
    assert_eq!(location("pack.upkeep"), Some(Location::Vault));
    assert_eq!(location("pack.remind"), Some(Location::At(subject_place)));

    b.start(&key, 0);
    b.apply(stop_at_budget(&b.view(), &key, Ms(1), b"page 2".to_vec()));
    assert_eq!(b.row(&key).location(), Location::Vault);
    b.start(&key, 1);
    b.apply(fail(&b.view(), &key, Ms(2)));
    assert_eq!(b.row(&key).location(), Location::Vault);
    b.apply(ask_for_run_now(&b.view(), &key, Ms(3)));
    b.start(&key, 3);
    b.apply(finish(&b.view(), &key, Ms(4)));
    assert_eq!(b.row(&key).location(), Location::Vault);
    b.apply(rebase(&b.view(), Ms(500)));
    assert_eq!(b.row(&key).location(), Location::Vault);
    b.start(&remind, 0);
    b.apply(fail(&b.view(), &remind, Ms(1)));
    assert_eq!(b.row(&remind).location(), Location::At(subject_place));
}

#[test]
fn a_due_row_is_stored_by_name_and_read_by_its_one_reader() {

    let mut b = Bench::new();
    let job = every("core.compact", 100).under_power(Name::new("core.compact.run"));
    let by_agent = Arming { armed_by: Some(ArmedBy { who: id("agent"), grant: Some(id("grant")), by_arming_power: false }), ..arming(0) };
    let key = b.arm(job, Some(id("subject")), None, by_agent);
    b.start(&key, 0);
    b.apply(stop_at_budget(&b.view(), &key, Ms(1), b"page 2".to_vec()));
    let stored = b.view().get(&key.row_key()).expect("armed");
    assert_eq!(stored.body[0], core_rows::form::FORM_V1);
    assert!(stored.body.windows(b"next_due".len()).any(|w| w == b"next_due"), "fields by name");
    assert!(!stored.body.windows(b"paid".len()).any(|w| w == b"paid"), "a field at its default is not written");
    let read = DueRow::from_row(&stored).expect("the one reader");

    let before = concat!(
        "018da36a6f62ac636f72652e636f6d70616374a5706f776572b0636f72652e636f6d706163742e72756ea6637572736f",
        "72c406706167652032a76261636b6f666682a66361705f6d73c0a866697273745f6d73cdea60a77375626a656374c421",
        "01c79894c9dca865af539350a0a306ababe6f682b8edbb5293d11e532e48b41705a77472696767657281a54576657279",
        "82a56669727374c0a9706572696f645f6d7364a861726d65645f627982a377686fc4210176b4d190f9e6a1fef7748d84",
        "f83e1865cda84e917ba940d22bf97e93639dd663a56772616e74c42101c803d5625b566473c96668938c9f2a14cbf71f",
        "ed382f59b1adadc046f018eb12a861726d65645f6f6ec42101b469b2b942c94bbb14b866398fe067224a76e4cb424cb1",
        "eeb6876c4a0501116fa86661696c7572657300a86e6578745f64756500a9726573756d655f617401af7265667573616c",
        "5f6e6f7469636564c2b377616b65735f73746f707065645f7661756c74c2",
    );
    assert_eq!(stored.body.iter().map(|b| format!("{b:02x}")).collect::<String>(), before, "the same bytes as before");
    assert_eq!((read.cursor(), read.armed_by(), read.power()), (Some(&b"page 2"[..]), by_agent.armed_by, Some(&Name::new("core.compact.run"))));

    let other = core_rows::store::Row { body: vec![core_rows::form::FORM_V1, 0xc0], ..stored };
    assert_eq!(DueRow::from_row(&other), None);
}

#[path = "tests_about_row.rs"]
mod about_row;

#[path = "tests_switch.rs"]
mod switch;

mod wall_time {

    use super::*;

    fn tokyo() -> ZoneOffsets {
        ZoneOffsets::fixed(9 * 3_600)
    }

    const SUNDAY_0900_JST: u64 = 1_794_700_800_000;
    use core_decls::schedule::DAY_MS as DAY;

    pub(super) fn at_nine(days: Vec<Weekday>) -> Trigger {
        Trigger::Civil { hour: 9, minute: 0, zone: "Asia/Tokyo".to_owned(), days }
    }

    #[test]
    fn an_overdue_wall_time_whose_zone_is_named_with_no_offsets_is_refused_unchanged_and_never_deleted() {
        let mut b = Bench::new();
        let known = KnownZones(BTreeMap::from([("Asia/Tokyo".to_owned(), tokyo())]));
        let no_rules = KnownZones(BTreeMap::from([("Asia/Tokyo".to_owned(), ZoneOffsets { offsets: Vec::new() })]));
        let job = JobDecl::new(Name::new("core.morning"), When::PerArming).lapse_after(LapseAfter::Fixed { ms: 1_000 });
        let key = DueKey::new(job.name.clone(), None);
        let word = |batch: Result<Batch, Refusal>| batch.map(|_| ()).map_err(|r| r.word);
        let at = arming(SUNDAY_0900_JST);
        assert_eq!(word(arm_with_zones(&b.view(), &job, None, Some(at_nine(Vec::new())), &InForce::new(), &at, &no_rules)), Err(words::NEVER_FIRES));
        b.apply(arm_with_zones(&b.view(), &job, None, Some(at_nine(Vec::new())), &InForce::new(), &at, &known));
        b.start(&key, SUNDAY_0900_JST);
        let started = b.row(&key);
        let overdue = Ms(SUNDAY_0900_JST + 10);
        assert_eq!(word(finish_with_zones(&b.view(), &key, overdue, &no_rules)), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(b.row(&key), started, "finish keeps the row as it was");
        b.apply(finish_with_zones(&b.view(), &key, overdue, &known));
        let armed = b.row(&key);
        let late = Ms(SUNDAY_0900_JST + DAY + 5_000);
        assert_eq!(word(lapse_with_zones(&b.view(), &key, late, &no_rules)), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(word(rebase_with_zones(&b.view(), late, &no_rules)), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(after_absence(&armed, late, Away::Restored, &here(), &no_rules).map_err(|r| r.word), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(b.row(&key), armed, "lapse and rebase keep the row as it was");
        assert_eq!(b.rows(), 1, "never deleted");
    }

    #[test]
    fn a_wall_time_that_can_never_fire_is_refused() {
        let civil = |hour, days| Trigger::Civil { hour, minute: 0, zone: "Asia/Tokyo".to_owned(), days };
        assert!(civil(24, Vec::new()).refusal(true).is_some());
        assert!(civil(9, Vec::new()).refusal(false).is_some(), "a zone the look-up does not know");
        assert!(civil(9, vec![Weekday::Monday, Weekday::Monday]).refusal(true).is_some());
        assert!(civil(9, Vec::new()).refusal(true).is_none());

        assert_eq!(Trigger::from_value(&civil(9, vec![Weekday::Friday]).to_value()), Ok(civil(9, vec![Weekday::Friday])));
        let mut b = Bench::new();
        let own_timer = JobDecl::new(Name::new("agent.timer"), When::PerArming);
        let refused = arm(&b.view(), &own_timer, None, Some(civil(9, Vec::new())), &InForce::new(), &arming(0)).unwrap_err();
        assert_eq!(refused.word, words::NEVER_FIRES);

        let key = Name::new("core.digest.cadence");
        let digest = JobDecl::new(Name::new("core.digest"), When::Setting(key.clone()));
        b.apply(arm(&b.view(), &digest, None, None, &BTreeMap::from([(key.clone(), cadence(100))]), &arming(0)));
        let changed = arm_again_from_changed_key(&b.view(), &table(vec![digest]), &key, &civil(9, Vec::new()).to_value(), Ms(1));
        assert_eq!(changed.unwrap_err().word, words::NEVER_FIRES);
    }
}

#[test]
fn arm_jobs_in_force_best_effort_arms_siblings_and_collects_unknown_zone_refusal() {
    let mut b = Bench::new();
    let switch = Name::new("clock.on");
    let cadence = Name::new("clock.cadence");
    let civil = JobDecl::new(Name::new("clock.auto"), When::Setting(cadence.clone())).switched_by(switch.clone());
    let sibling = every("clock.sibling", 60_000);
    let jobs = table(vec![civil.clone(), sibling.clone()]);
    let values = InForce::from([(switch, Value::Bool(true)), (cadence, wall_time::at_nine(vec![]).to_value())]);
    let at = arming(1_000);
    let strict = arm_jobs_in_force_with_zones(&b.view(), &jobs, &values, &at, true, &NO_ZONE);
    let strict_error = strict.unwrap_err();
    assert_eq!(strict_error.word, words::NEVER_FIRES);
    let (batch, refused) =
        arm_jobs_in_force_best_effort_with_zones(&b.view(), &jobs, &values, &at, true, &NO_ZONE);
    assert_eq!(refused.as_slice(), [strict_error]);
    b.apply(Ok(batch));
    assert_eq!(b.rows(), 1);
    assert!(b.view().get(&DueKey::new(civil.name, None).row_key()).is_none());
    assert_eq!(b.row(&DueKey::new(sibling.name, None)).next_due(), Ms(1_000));
}
