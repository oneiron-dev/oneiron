//! Tests of the Schedule, named after the invariants of step 3 1.12 they show.

use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Refusal, Register, RegisterBuilder, WORD_NO_SUCH_MOVE};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, RowKey, Stamp, View, Want};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.schedule");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn m(t: u64) -> Moment {
    Moment(t)
}
fn place() -> Place {
    Place::whole_world(id("world"))
}
fn copy_a() -> Id {
    id("copy a")
}
/// This copy, joined: the machine that armed every row unless a test says otherwise.
fn here() -> ThisCopy {
    ThisCopy { id: copy_a(), joined: true }
}
/// A copy restored from an image of copy a, not yet joined.
fn restored() -> ThisCopy {
    ThisCopy { id: id("copy b"), joined: false }
}
fn arming(now: u64) -> Arming {
    Arming { now: m(now), place: place(), this_copy: copy_a(), armed_by: None }
}
fn none() -> InForce {
    BTreeMap::new()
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
fn cadence(period_ms: u64) -> core_decls::setting::Value {
    Trigger::Every { period_ms, first: None }.to_value()
}
fn owes(batch: &Batch) -> usize {
    batch.wants.iter().filter(|w| matches!(w, Want::Owe { .. })).count()
}

/// One store, and the Gate's part of applying batches, as a test needs it.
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
        let stamp = Stamp { who: id("gate"), when: m(0), basis: id("act"), machine: copy_a() };
        self.write.apply(Change::from_batch(batch, &stamp)).expect("the batch lands");
    }
    /// Applies a move's batch and checks SC-1 after it.
    fn apply(&mut self, batch: Result<Batch, Refusal>) {
        self.apply_unchecked(batch.expect("the move is allowed"));
        let faults = index_faults(&self.view());
        assert!(faults.is_empty(), "SC-1 broken: {faults:?}");
    }
    fn row(&self, key: &DueKey) -> Option<DueRow> {
        self.view().get(&key.row_key()).and_then(|r| DueRow::from_row(&r))
    }
    fn rows(&self) -> usize {
        self.view().scan(&TABLE_DUE, &[]).len()
    }
    fn index_entries(&self) -> usize {
        self.view().scan(&TABLE_DUE_INDEX, &[]).len()
    }
    /// One pass of `tick` as the Gate makes it, every firing ending done. Gives the keys that ran.
    fn tick(&mut self, now: u64, copy: &ThisCopy) -> Vec<DueKey> {
        let mut ran = Vec::new();
        for item in due(&self.view(), m(now), copy) {
            match item.verdict {
                Verdict::Start => {
                    self.apply(start(&self.view(), &item.key, m(now), copy));
                    self.apply(finish(&self.view(), &item.key, m(now)));
                    ran.push(item.key);
                }
                Verdict::Lapse => self.apply(lapse(&self.view(), &item.key, m(now))),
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

/// SC3 (brief 15): a due row and its place in the due index are written in the one batch of the move that changes its trigger state.
#[test]
fn sc_1_a_row_and_its_place_in_the_due_index_change_together() {
    let mut b = Bench::new();
    let job = every("core.compact", 100);
    let key = DueKey::new(job.name.clone(), None);
    let batch = arm(&b.view(), &job, None, None, &none(), &arming(0)).unwrap();
    let tables: BTreeSet<_> = batch
        .wants
        .iter()
        .filter_map(|w| if let Want::Put(d) = w { Some(d.key.table.clone()) } else { None })
        .collect();
    assert_eq!(tables, BTreeSet::from([TABLE_DUE, TABLE_DUE_INDEX]), "one batch writes both");
    // Every move below is checked by `apply` against the index.
    b.apply(Ok(batch));
    b.apply(start(&b.view(), &key, m(0), &here()));
    b.apply(stop_at_budget(&b.view(), &key, m(3), b"page 2".to_vec()));
    b.apply(start(&b.view(), &key, m(3), &here()));
    b.apply(fail(&b.view(), &key, m(4)));
    b.apply(ask_for_run_now(&b.view(), &key, m(5)));
    b.apply(start(&b.view(), &key, m(5), &here()));
    b.apply(finish(&b.view(), &key, m(6)));
    assert_eq!((b.rows(), b.index_entries()), (1, 1));
    b.apply(disarm(&b.view(), &key, m(7)));
    assert_eq!((b.rows(), b.index_entries()), (0, 0));
}

#[test]
fn sc_2_a_repeating_job_that_missed_five_periods_runs_once_then_counts_on_from_now() {
    let mut b = Bench::new();
    let job = every("core.compact", 10);
    let key = DueKey::new(job.name.clone(), None);
    b.apply(arm(&b.view(), &job, None, None, &none(), &arming(0)));
    assert_eq!(b.tick(0, &here()).len(), 1, "a new interval is due at once");
    assert_eq!(b.row(&key).unwrap().next_due(), m(10));
    // The vault was down from 1 to 55: the occurrences 10, 20, 30, 40 and 50 were missed.
    let row = b.row(&key).unwrap();
    assert_eq!(
        after_absence(&row, m(55), Away::Down { for_ms: 54 }, &here(), &KnownZones::NONE).expect("no wall time here"),
        AfterAbsence::RunsOnceThenCountsOn { missed: 5, next_after_run: m(60) }
    );
    assert_eq!(b.tick(55, &here()).len(), 1);
    assert!(b.tick(55, &here()).is_empty(), "once, not once per missed occurrence");
    assert_eq!(b.row(&key).unwrap().next_due(), m(60), "the first occurrence of its grid after now");
    assert!(b.tick(59, &here()).is_empty());
    assert_eq!(b.tick(60, &here()).len(), 1);
}

/// SC13 (brief 15): an occurrence keeps the deadline of its recorded trigger however late it is processed.
#[test]
fn sc_3_a_one_time_deadline_in_the_past_still_fires_late_in_due_order() {
    let mut b = Bench::new();
    let job = deadline("checkin.rung");
    let (first, second) = (Some(id("ask 1")), Some(id("ask 2")));
    b.apply(arm(&b.view(), &job, first, Some(Trigger::At(m(100))), &none(), &arming(0)));
    b.apply(arm(&b.view(), &job, second, Some(Trigger::At(m(50))), &none(), &arming(0)));
    let items = due(&b.view(), m(500), &here());
    let order: Vec<_> = items.iter().map(|i| (i.key.subject, i.occurrence, i.verdict)).collect();
    assert_eq!(order, [(second, m(50), Verdict::Start), (first, m(100), Verdict::Start)]);
    let row = b.row(&DueKey::new(job.name.clone(), first)).unwrap();
    assert_eq!(
        after_absence(&row, m(500), Away::Down { for_ms: 450 }, &here(), &KnownZones::NONE).expect("no wall time here"),
        AfterAbsence::FiresLate { late_by_ms: 400 }
    );
    assert_eq!(b.tick(500, &here()).len(), 2);
    assert_eq!(b.rows(), 0, "a one-time row is removed once it ran");
    // A deadline that is already past when it is armed is due at once.
    b.apply(arm(&b.view(), &job, first, Some(Trigger::At(m(100))), &none(), &arming(600)));
    assert_eq!(due(&b.view(), m(600), &here()).len(), 1);
}

#[test]
fn sc_3_an_occurrence_past_its_window_lapses_and_never_runs() {
    let mut b = Bench::new();
    let job = deadline("vault.delay_window").lapse_after(LapseAfter::Fixed { ms: 50 });
    let key = DueKey::new(job.name.clone(), Some(id("wait")));
    b.apply(arm(&b.view(), &job, key.subject, Some(Trigger::At(m(100))), &none(), &arming(0)));
    assert_eq!(due(&b.view(), m(140), &here())[0].verdict, Verdict::Start, "40 late is inside the window");
    assert_eq!(due(&b.view(), m(200), &here())[0].verdict, Verdict::Lapse);
    assert_eq!(start(&b.view(), &key, m(200), &here()).unwrap_err().word, words::PAST_ITS_WINDOW);
    assert_eq!(lapse(&b.view(), &key, m(140)).unwrap_err().word, words::WITHIN_ITS_WINDOW);
    let row = b.row(&key).unwrap();
    assert_eq!(after_absence(&row, m(200), Away::Down { for_ms: 150 }, &here(), &KnownZones::NONE).expect("no wall time here"), AfterAbsence::Lapses { late_by_ms: 100 });
    assert!(b.tick(200, &here()).is_empty(), "a lapsed occurrence never runs");
    assert_eq!(b.rows(), 0, "a one-time row that lapsed is removed");

    // A repeating job keeps its row for the next occurrence after now.
    let sweep = every("core.digest", 10).lapse_after(LapseAfter::Fixed { ms: 5 });
    let sweep_key = DueKey::new(sweep.name.clone(), None);
    b.apply(arm(&b.view(), &sweep, None, None, &none(), &arming(0)));
    assert!(b.tick(30, &here()).is_empty());
    assert_eq!(b.row(&sweep_key).unwrap().next_due(), m(40));
}

/// SC4 (brief 15): after a restore the next wake is the earliest committed due time: no missed repeat run, the deadline stands.
#[test]
fn sc_4_after_an_owners_restore_no_missed_repeat_runs_and_a_deadline_stands() {
    let mut b = Bench::new();
    let sweep = every("core.compact", 10);
    let sweep_key = DueKey::new(sweep.name.clone(), None);
    let rung = deadline("checkin.rung");
    b.apply(arm(&b.view(), &sweep, None, None, &none(), &arming(0)));
    b.apply(arm(&b.view(), &rung, Some(id("ask")), Some(Trigger::At(m(500))), &none(), &arming(0)));
    b.tick(0, &here());
    // The image lands without its due index (`not_imaged`).
    let drop_index = b
        .view()
        .scan(&TABLE_DUE_INDEX, &[])
        .into_iter()
        .fold(Batch::new(), |batch, (k, _)| batch.delete(RowKey::new(TABLE_DUE_INDEX, k)));
    b.apply_unchecked(drop_index);
    assert!(!index_faults(&b.view()).is_empty());
    let row = b.row(&sweep_key).unwrap();
    assert_eq!(after_absence(&row, m(1000), Away::Restored, &here(), &KnownZones::NONE).expect("no wall time here"), AfterAbsence::CountsOnFromNow { next_due: m(1010) });
    b.apply(rebase(&b.view(), m(1000)));
    assert_eq!(b.row(&sweep_key).unwrap().next_due(), m(1010));
    let items = due(&b.view(), m(1000), &here());
    assert_eq!(items.len(), 1, "no missed repeat runs, not even once");
    assert_eq!(items[0].key.job, rung.name, "the deadline stands, and fires late");
}

/// SC10 (brief 15): a due row starts only on the machine that armed it; a copy that has not joined starts none from the image.
#[test]
fn sc_5_on_a_copy_that_has_not_joined_no_due_row_from_the_image_starts() {
    let mut b = Bench::new();
    let sweep = every("core.compact", 10);
    let sweep_key = DueKey::new(sweep.name.clone(), None);
    b.apply(arm(&b.view(), &sweep, None, None, &none(), &arming(0)));
    assert!(due(&b.view(), m(0), &restored()).is_empty());
    assert_eq!(start(&b.view(), &sweep_key, m(0), &restored()).unwrap_err().word, words::WAITS_FOR_JOIN);
    let row = b.row(&sweep_key).unwrap();
    assert_eq!(after_absence(&row, m(0), Away::Restored, &restored(), &KnownZones::NONE).expect("no wall time here"), AfterAbsence::WaitsForJoin);
    // The join's own work, armed on the copy after it landed, runs.
    let retry = deadline("replica.retry_exchange");
    let on_copy_b = Arming { this_copy: restored().id, ..arming(0) };
    let reason = Name::new("replica.exchange_failed");
    b.apply(arm_retry(&b.view(), &retry, Some(id("peer")), reason, &none(), &on_copy_b));
    let items = due(&b.view(), m(60_000), &restored());
    assert_eq!(items.iter().map(|i| i.key.job.clone()).collect::<Vec<_>>(), [retry.name.clone()]);
    // Once it has joined, the image's rows are due as well.
    let joined = ThisCopy { joined: true, ..restored() };
    assert_eq!(due(&b.view(), m(60_000), &joined).len(), 2);
}

/// SC6 (brief 15): an armed deadline stays in `due` from its due time on, with no hook or traffic, until it is started or lapses.
#[test]
fn sc_6_the_schedule_starts_nothing_due_is_an_answer_that_writes_nothing() {
    let mut b = Bench::new();
    let job = every("core.compact", 10);
    b.apply(arm(&b.view(), &job, None, None, &none(), &arming(0)));
    let view = b.view();
    let seq = view.seq();
    let first = due(&view, m(0), &here());
    assert_eq!(first, due(&view, m(0), &here()), "the same moment gives the same answer");
    let batch = start(&view, &first[0].key, m(0), &here()).unwrap();
    assert_eq!(b.view().seq(), seq, "nothing is written until the Gate applies a batch");
    assert_eq!(owes(&batch), 0, "a start owes no work: the claim is Run's");
    assert_eq!(first[0].work_key(), due(&view, m(0), &here())[0].work_key(), "one occurrence, one piece of work");
}

/// SC2 (brief 15): a firing carries the recorded armer to the tick; one whose armer lost the power is refused and the row stays.
#[test]
fn sc_7_a_firing_whose_armer_lost_the_power_is_refused_noticed_once_and_the_row_stays() {
    let mut b = Bench::new();
    let job = JobDecl::new(Name::new("talk.post_later"), When::PerArming).armed_under(Name::new("talk.schedule"));
    let armer = ArmedBy { who: id("agent"), grant: Some(id("grant")), by_arming_power: false };
    let by_agent = Arming { armed_by: Some(armer), ..arming(0) };
    let key = DueKey::new(job.name.clone(), Some(id("post")));
    let trigger = Trigger::Every { period_ms: 1_000, first: Some(m(100)) };
    b.apply(arm(&b.view(), &job, key.subject, Some(trigger), &none(), &by_agent));
    assert_eq!(due(&b.view(), m(100), &here())[0].armed_by, Some(armer), "the Gate looks this power up again");
    // The Gate found the power gone.
    let refused = refuse(&b.view(), &key, m(100)).unwrap();
    assert_eq!(owes(&refused), 1, "the armer and the lead are told");
    b.apply(Ok(refused));
    let row = b.row(&key).unwrap();
    assert_eq!(row.failures(), 1);
    assert!(row.due_at() > m(100), "one failure, so the next due time is later");
    let refused_again = refuse(&b.view(), &key, row.due_at()).unwrap();
    assert_eq!(owes(&refused_again), 0, "told once");
    b.apply(Ok(refused_again));
    assert_eq!(b.rows(), 1, "the row stays until someone disarms it");
    // The refusal may also come after the start marker, from `call` (TRIAL[schedule-2]).
    let at = b.row(&key).unwrap().due_at();
    b.apply(start(&b.view(), &key, at, &here()));
    b.apply(refuse(&b.view(), &key, at));
    assert_eq!(b.row(&key).unwrap().failures(), 3);
}

/// SC9 (brief 15): nothing is due before its due time, a retry's included, and a clock set back starts nothing again.
#[test]
fn sc_8_nothing_fires_before_its_due_time_and_a_clock_set_back_fires_nothing_again() {
    let mut b = Bench::new();
    let rung = deadline("checkin.rung");
    let rung_key = DueKey::new(rung.name.clone(), Some(id("ask")));
    b.apply(arm(&b.view(), &rung, rung_key.subject, Some(Trigger::At(m(100))), &none(), &arming(0)));
    assert!(due(&b.view(), m(99), &here()).is_empty());
    assert_eq!(start(&b.view(), &rung_key, m(99), &here()).unwrap_err().word, words::NOT_DUE);
    assert_eq!(b.tick(100, &here()).len(), 1);
    assert!(b.tick(50, &here()).is_empty(), "a one-time row that ran is gone");

    let sweep = JobDecl::new(Name::new("core.compact"), When::PerArming);
    let key = DueKey::new(sweep.name.clone(), None);
    let trigger = Trigger::Every { period_ms: 10, first: Some(m(100)) };
    b.apply(arm(&b.view(), &sweep, None, Some(trigger), &none(), &arming(0)));
    b.apply(start(&b.view(), &key, m(100), &here()));
    // The clock was set back to 50 while it ran: it counts on from its start, not from 50.
    b.apply(finish(&b.view(), &key, m(50)));
    assert_eq!(b.row(&key).unwrap().next_due(), m(110));
    assert!(due(&b.view(), m(50), &here()).is_empty());
    assert!(due(&b.view(), m(109), &here()).is_empty());
}

/// SC12 (brief 15): a failed firing stays pending at its own later due time, counted by the back-off from when the failure is seen.
#[test]
fn sc_9_a_failure_or_a_start_cut_short_makes_the_next_due_time_later() {
    let mut b = Bench::new();
    let job = every("core.compact", 600_000);
    let key = DueKey::new(job.name.clone(), None);
    b.apply(arm(&b.view(), &job, None, None, &none(), &arming(0)));
    b.apply(start(&b.view(), &key, m(0), &here()));
    b.apply(fail(&b.view(), &key, m(5)));
    assert_eq!(b.row(&key).unwrap().due_at(), m(60_005), "one minute after the failure");
    assert!(due(&b.view(), m(60_004), &here()).is_empty());
    // A start cut short: the marker is found with no end; Run says the try closed without a result.
    b.apply(start(&b.view(), &key, m(60_005), &here()));
    assert_eq!(started(&b.view()), [(key.clone(), m(60_005))]);
    b.apply(fail(&b.view(), &key, m(70_000)));
    let row = b.row(&key).unwrap();
    assert_eq!((row.failures(), row.due_at()), (2, m(190_000)), "doubled, and after now");
    assert_eq!(row.next_due(), m(0), "a retry never moves the occurrence it serves");
    // A back-off of zero would fire in a loop: it is refused.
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
    b.apply(arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &cadence(40), m(10)));
    assert_eq!((b.rows(), b.index_entries()), (1, 1), "one due row, not two");
    assert_eq!(b.row(&key).unwrap().trigger(), &Trigger::Every { period_ms: 40, first: None });
    assert!(arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &cadence(40), m(11)).unwrap().is_empty());
    let not_a_cadence = core_decls::setting::Value::Text("hourly".to_string());
    let err = arm_again_from_changed_key(&b.view(), &jobs, &cadence_key, &not_a_cadence, m(12)).unwrap_err();
    assert_eq!(err.word, words::NOT_A_CADENCE, "a value that is not a cadence refuses the change");
    // `open` arms from the value in force again: nothing changes.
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
    let given = Some(Trigger::At(m(100)));
    let err = arm(&b.view(), &job, key.subject, given.clone(), &none(), &arming(0)).unwrap_err();
    assert_eq!(err.word, words::NO_VALUE_IN_FORCE);
    let in_force = BTreeMap::from([(window_key.clone(), core_decls::setting::Value::Int(50))]);
    b.apply(arm(&b.view(), &job, key.subject, given, &in_force, &arming(0)));
    assert_eq!(due(&b.view(), m(200), &here())[0].verdict, Verdict::Lapse, "firing reads the copy, not the Setting");
    b.apply(arm_again_from_changed_key(&b.view(), &jobs, &window_key, &core_decls::setting::Value::Int(500), m(1)));
    assert_eq!(due(&b.view(), m(200), &here())[0].verdict, Verdict::Start);
    assert_eq!(b.row(&key).unwrap().trigger(), &Trigger::At(m(100)), "the trigger's copy is kept");
}

#[test]
fn a_cadence_changed_while_the_vault_was_down_runs_once_whichever_comes_first() {
    // Every 10, ran at 0; down until 100; meanwhile the cadence became every 40 on another machine.
    let cadence_key = Name::new("core.compact.cadence");
    let job = JobDecl::new(Name::new("core.compact"), When::Setting(cadence_key.clone()));
    let key = DueKey::new(job.name.clone(), None);
    let jobs = table(vec![job]);
    let setup = || {
        let mut b = Bench::new();
        let in_force = BTreeMap::from([(cadence_key.clone(), cadence(10))]);
        b.apply(arm_jobs_in_force(&b.view(), &jobs, &in_force, &arming(0), true));
        assert_eq!(b.tick(0, &here()).len(), 1);
        b
    };
    // The tick comes first, then the change arrives.
    let mut first_tick = setup();
    let mut runs = first_tick.tick(100, &here()).len();
    first_tick.apply(arm_again_from_changed_key(&first_tick.view(), &jobs, &cadence_key, &cadence(40), m(100)));
    runs += first_tick.tick(100, &here()).len();
    assert_eq!(runs, 1);
    assert_eq!(first_tick.row(&key).unwrap().next_due(), m(140));
    // The change arrives first, then the tick.
    let mut first_change = setup();
    first_change.apply(arm_again_from_changed_key(&first_change.view(), &jobs, &cadence_key, &cadence(40), m(100)));
    let runs = first_change.tick(100, &here()).len() + first_change.tick(100, &here()).len();
    assert_eq!(runs, 1);
    assert_eq!(first_change.row(&key).unwrap().next_due(), m(120));
}

/// SC12 (brief 15): a retry stays pending as one row at its own later due time, each failure later by the back-off from when it is seen.
#[test]
fn a_retry_is_a_one_time_due_row_with_its_reason_and_count_of_tries() {
    let mut b = Bench::new();
    let job = deadline("replica.retry_exchange");
    let peer = Some(id("peer"));
    let key = DueKey::new(job.name.clone(), peer);
    let reason = Name::new("replica.exchange_failed");
    b.apply(arm_retry(&b.view(), &job, peer, reason.clone(), &none(), &arming(0)));
    let row = b.row(&key).unwrap();
    assert_eq!(row.trigger(), &Trigger::At(m(60_000)));
    assert_eq!(row.retry(), Some(&Retry { reason: reason.clone(), tries: 1 }));
    // Asked again before it ran: still one row, one more try, a longer wait.
    b.apply(arm_retry(&b.view(), &job, peer, reason.clone(), &none(), &arming(10)));
    assert_eq!(b.rows(), 1);
    let row = b.row(&key).unwrap();
    assert_eq!((row.retry().unwrap().tries, row.due_at()), (2, m(120_010)));
    // It fires and the exchange fails again: one more try, later by the back-off.
    b.apply(start(&b.view(), &key, m(120_010), &here()));
    assert_eq!(arm_retry(&b.view(), &job, peer, reason.clone(), &none(), &arming(120_011)).unwrap_err().word, words::RUNNING);
    b.apply(fail(&b.view(), &key, m(120_011)));
    let row = b.row(&key).unwrap();
    assert_eq!((row.retry().unwrap().tries, row.due_at()), (3, m(360_011)));
    // It fires and the exchange works: the row is gone.
    assert_eq!(b.tick(360_011, &here()).len(), 1);
    assert_eq!(b.rows(), 0);
    let not_a_deadline = every("replica.exchange", 10);
    assert_eq!(arm_retry(&b.view(), &not_a_deadline, peer, reason, &none(), &arming(0)).unwrap_err().word, words::WRONG_TRIGGER);
}

#[test]
fn a_run_stopped_at_its_budget_is_due_again_at_once_with_its_cursor() {
    let mut b = Bench::new();
    let job = every("memory.erase_sweep", 1_000);
    let key = DueKey::new(job.name.clone(), None);
    b.apply(arm(&b.view(), &job, None, None, &none(), &arming(0)));
    b.apply(start(&b.view(), &key, m(0), &here()));
    b.apply(stop_at_budget(&b.view(), &key, m(5), b"page 2".to_vec()));
    let items = due(&b.view(), m(5), &here());
    assert_eq!(items[0].cursor.as_deref(), Some(&b"page 2"[..]));
    assert_eq!(items[0].occurrence, m(0), "the same occurrence goes on");
}

#[test]
fn a_move_that_is_not_a_row_of_the_table_is_refused() {
    let mut b = Bench::new();
    let job = every("core.compact", 10);
    let key = DueKey::new(job.name.clone(), None);
    assert_eq!(disarm(&b.view(), &key, m(0)).unwrap_err().word, words::NOT_ARMED);
    let err = arm(&b.view(), &job, None, Some(Trigger::At(m(5))), &none(), &arming(0)).unwrap_err();
    assert_eq!(err.word, words::WRONG_TRIGGER, "an interval job names no trigger of its own");
    b.apply(arm(&b.view(), &job, None, None, &none(), &arming(0)));
    assert_eq!(finish(&b.view(), &key, m(0)).unwrap_err().word, WORD_NO_SUCH_MOVE, "nothing started");
    b.apply(start(&b.view(), &key, m(0), &here()));
    assert_eq!(disarm(&b.view(), &key, m(1)).unwrap_err().word, WORD_NO_SUCH_MOVE, "a run is in flight");
    assert_eq!(start(&b.view(), &key, m(1), &here()).unwrap_err().word, WORD_NO_SUCH_MOVE, "started already");
}

#[test]
fn a_row_armed_by_one_armer_is_not_armed_again_by_another() {
    let mut b = Bench::new();
    let job = deadline("talk.post_later").armed_under(Name::new("talk.schedule"));
    let first = Arming { armed_by: Some(ArmedBy { who: id("agent 1"), grant: None, by_arming_power: false }), ..arming(0) };
    let second = Arming { armed_by: Some(ArmedBy { who: id("agent 2"), grant: None, by_arming_power: false }), ..arming(0) };
    b.apply(arm(&b.view(), &job, None, Some(Trigger::At(m(9))), &none(), &first));
    let err = arm(&b.view(), &job, None, Some(Trigger::At(m(7))), &none(), &second).unwrap_err();
    assert_eq!(err.word, words::ARMED_BY_ANOTHER);
}

/// SC13 (brief 15): the deadline after downtime is derived from the recorded trigger, not from how long the vault was down.
#[test]
fn the_answer_after_downtime_does_not_depend_on_how_long_the_vault_was_down() {
    let mut b = Bench::new();
    let job = every("core.compact", 10);
    let key = DueKey::new(job.name.clone(), None);
    b.apply(arm(&b.view(), &job, None, None, &none(), &arming(0)));
    b.tick(0, &here());
    let row = b.row(&key).unwrap();
    let short = after_absence(&row, m(55), Away::Down { for_ms: 1 }, &here(), &KnownZones::NONE).expect("no wall time here");
    let long = after_absence(&row, m(55), Away::Down { for_ms: 30 * 86_400_000 }, &here(), &KnownZones::NONE).expect("no wall time here");
    assert_eq!(short, long);
    assert_eq!(after_absence(&row, m(5), Away::Down { for_ms: 5 }, &here(), &KnownZones::NONE).expect("no wall time here"), AfterAbsence::NotDue { due_at: m(10) });
}

#[test]
fn a_job_wanted_once_in_the_vault_is_armed_on_the_home_machine_only_and_may_be_taken_again() {
    let once = every("core.digest", 10).on_the_home_machine();
    assert_eq!(once.check().unwrap_err().word, words::BAD_DECLARATION, "CHOICE C12");
    // The core arms a job that repeats by itself about nothing: declared at its subject, it is refused.
    assert_eq!(every("core.digest", 10).at_its_subject().check().unwrap_err().word, words::BAD_DECLARATION);
    let jobs = table(vec![once.may_be_taken_again(), every("core.compact", 10), deadline("checkin.rung")]);
    let mut b = Bench::new();
    b.apply(arm_jobs_in_force(&b.view(), &jobs, &none(), &arming(0), false));
    let armed: Vec<_> = due(&b.view(), m(0), &here()).into_iter().map(|i| i.key.job).collect();
    assert_eq!(armed, [Name::new("core.compact")], "a deadline waits for its verb; a home job for the home machine");
    b.apply(arm_jobs_in_force(&b.view(), &jobs, &none(), &arming(0), true));
    assert_eq!(b.rows(), 2);
}

/// SC4 (brief 15): the published next wake of a stopped vault is the earliest due row of a job that wakes it.
#[test]
fn a_stopped_vault_is_woken_only_for_a_job_that_wakes_it() {
    let mut b = Bench::new();
    let rung = deadline("checkin.rung").waking_a_stopped_vault();
    b.apply(arm(&b.view(), &every("core.compact", 100), None, None, &none(), &arming(0)));
    b.apply(arm(&b.view(), &rung, Some(id("ask")), Some(Trigger::At(m(500))), &none(), &arming(0)));
    assert_eq!(next_wake(&b.view(), &here()), Some(m(500)));
    assert_eq!(next_wake(&b.view(), &restored()), None, "an image's rows wake nothing before the join");
}

#[test]
fn a_cadence_reads_back_from_its_setting_value_and_a_bad_one_is_refused() {
    use core_decls::setting::Value;
    for trigger in [Trigger::Every { period_ms: 10, first: Some(m(5)) }, Trigger::Every { period_ms: 3, first: None }, Trigger::At(m(7))] {
        assert_eq!(Trigger::from_value(&trigger.to_value()).unwrap(), trigger);
    }
    let map = |pairs: &[(&str, i64)]| Value::Map(pairs.iter().map(|(k, v)| (k.to_string(), Value::Int(*v))).collect());
    assert_eq!(Trigger::from_value(&map(&[("every_ms", 0)])).unwrap_err().word, words::NEVER_FIRES);
    // Need DREAMER-PERIOD-KEY: an Int is a period in milliseconds; zero and a negative one are no cadence.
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

/// SC10 (brief 15): neither the due row nor its index entry travels, so a row fires only on the machine that armed it.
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
    let every = Trigger::Every { period_ms: 3_600, first: None };
    assert_eq!(every.first_due(m(1_000), None), Some(m(1_000)));
    assert_eq!(every.next_after(m(1_000), m(1_000), None), Some(m(4_600)));
    assert_eq!(every.next_after(m(1_000), m(1_000 + 5 * 3_600 + 10), None), Some(m(1_000 + 6 * 3_600)));
    assert_eq!(Trigger::At(m(50)).next_after(m(50), m(1_000), None), None);
    assert_eq!(retry_after(1, RETRY_FIRST_MS, RETRY_CAP_MS), 60_000);
    assert_eq!(retry_after(2, RETRY_FIRST_MS, RETRY_CAP_MS), 120_000);
    assert_eq!(retry_after(7, RETRY_FIRST_MS, RETRY_CAP_MS), RETRY_CAP_MS);
    assert_eq!(retry_after(u32::MAX, RETRY_FIRST_MS, RETRY_CAP_MS), RETRY_CAP_MS);
}

#[test]
fn t5_a_due_row_keeps_its_jobs_location_the_vault_or_its_subject_through_every_move() {
    // The row of a vault-level job is kept at the Gate's place of the vault's own rows and names the vault's level,
    // no world; a job declared at its subject names the place its arming gives. Where the Gate judges a firing from
    // it is the Gate's, tested there.
    use core_rows::scope::Location;
    let mut b = Bench::new();
    let upkeep = every("pack.upkeep", 100);
    let per_subject = deadline("pack.remind").at_its_subject();
    let subject_place = Place::whole_world(id("subject's world"));
    b.apply(arm(&b.view(), &upkeep, None, None, &none(), &arming(0)));
    let at_subject = Arming { place: subject_place, ..arming(0) };
    let remind = DueKey::new(per_subject.name.clone(), Some(id("ask")));
    b.apply(arm(&b.view(), &per_subject, remind.subject, Some(Trigger::At(m(0))), &none(), &at_subject));
    let items = due(&b.view(), m(0), &here());
    let location = |job: &str| items.iter().find(|i| i.key.job.as_str() == job).map(|i| i.location);
    assert_eq!(location("pack.upkeep"), Some(Location::Vault));
    assert_eq!(location("pack.remind"), Some(Location::At(subject_place)));
    // Every move keeps it: a start, a stop at the budget, a failure, a run asked for now, a finish, a restore.
    let key = DueKey::new(upkeep.name.clone(), None);
    let kept = |b: &Bench, key: &DueKey| b.row(key).map(|r| r.location());
    b.apply(start(&b.view(), &key, m(0), &here()));
    b.apply(stop_at_budget(&b.view(), &key, m(1), b"page 2".to_vec()));
    assert_eq!(kept(&b, &key), Some(Location::Vault));
    b.apply(start(&b.view(), &key, m(1), &here()));
    b.apply(fail(&b.view(), &key, m(2)));
    assert_eq!(kept(&b, &key), Some(Location::Vault));
    b.apply(ask_for_run_now(&b.view(), &key, m(3)));
    b.apply(start(&b.view(), &key, m(3), &here()));
    b.apply(finish(&b.view(), &key, m(4)));
    assert_eq!(kept(&b, &key), Some(Location::Vault));
    b.apply(rebase(&b.view(), m(500)));
    assert_eq!(kept(&b, &key), Some(Location::Vault));
    b.apply(start(&b.view(), &remind, m(0), &here()));
    b.apply(fail(&b.view(), &remind, m(1)));
    assert_eq!(kept(&b, &remind), Some(Location::At(subject_place)));
}

#[test]
fn a_due_row_is_stored_by_name_and_read_by_its_one_reader() {
    // The body is the stored form (version byte, fields by name), so a field added with a default reads old bytes.
    let mut b = Bench::new();
    let job = every("core.compact", 100).under_power(Name::new("core.compact.run"));
    let by_agent = Arming { armed_by: Some(ArmedBy { who: id("agent"), grant: Some(id("grant")), by_arming_power: false }), ..arming(0) };
    b.apply(arm(&b.view(), &job, Some(id("subject")), None, &none(), &by_agent));
    let key = DueKey::new(job.name.clone(), Some(id("subject")));
    b.apply(start(&b.view(), &key, m(0), &here()));
    b.apply(stop_at_budget(&b.view(), &key, m(1), b"page 2".to_vec()));
    let stored = b.view().get(&key.row_key()).expect("armed");
    assert_eq!(stored.body[0], core_rows::form::FORM_V1);
    assert!(stored.body.windows(b"next_due".len()).any(|w| w == b"next_due"), "fields by name");
    assert!(!stored.body.windows(b"paid".len()).any(|w| w == b"paid"), "a field at its default is not written");
    let read = DueRow::from_row(&stored).expect("the one reader");
    // The bytes the crate wrote for this row while its ids went through a 33-byte adapter of its own: an `Id` writes
    // itself so now, so the same row is written to the same bytes and the bytes written before read back as the row.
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
    let old = core_rows::store::Row { body: (0..before.len()).step_by(2).map(|i| u8::from_str_radix(&before[i..i + 2], 16).unwrap()).collect(), ..stored.clone() };
    assert_eq!(DueRow::from_row(&old), Some(read.clone()));
    assert_eq!((read.cursor(), read.armed_by(), read.power()), (Some(&b"page 2"[..]), by_agent.armed_by, Some(&Name::new("core.compact.run"))));
    // A body that is not the stored form of a due row reads as none.
    let other = core_rows::store::Row { body: vec![core_rows::form::FORM_V1, 0xc0], ..stored };
    assert_eq!(DueRow::from_row(&other), None);
}

#[path = "tests_about_row.rs"]
mod about_row;

#[path = "tests_switch.rs"]
mod switch;

mod install {
    //! Card T17: a pack's declared jobs and their first due rows, a part of the install's one batch.
    use super::*;
    use core_rows::scope::Location;
    use proptest::prelude::*;

    #[derive(Clone, Debug)]
    enum Shape {
        Every { period_ms: u64, first: Option<i64> },
        Cadence { period_ms: u64 },
        Deadline,
        PerArming,
    }

    fn shape() -> impl Strategy<Value = Shape> {
        prop_oneof![
            (1u64..10_000, proptest::option::of(-5_000i64..5_000))
                .prop_map(|(period_ms, first)| Shape::Every { period_ms, first }),
            (1u64..10_000).prop_map(|period_ms| Shape::Cadence { period_ms }),
            Just(Shape::Deadline),
            Just(Shape::PerArming),
        ]
    }

    /// A pack's declaration of up to six jobs, with what each says of power, place, "paid" and the home machine.
    fn declared() -> impl Strategy<Value = Vec<(Shape, bool, bool, bool, bool)>> {
        proptest::collection::vec((shape(), any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()), 0..6)
    }

    const NAMES: [&str; 6] = ["pack.j0", "pack.j1", "pack.j2", "pack.j3", "pack.j4", "pack.j5"];
    const KEYS: [&str; 6] = ["pack.k0", "pack.k1", "pack.k2", "pack.k3", "pack.k4", "pack.k5"];

    proptest! {
        /// A property of the batch part (the install commit that applies it and the first tick that runs the job
        /// are the Gate's, tested there): every job the core arms by itself gets one due row, due at the first
        /// occurrence its declaration gives (the install's moment for an interval with no first moment), armed by
        /// the core whatever armer is handed in, at the vault's level, with its declared power and "paid"; a
        /// deadline, a job armed per arming, and a home-only job off the home machine get none; such a job declared
        /// at its subject refuses the part (it has no subject); and the part applied again over its own rows is
        /// refused as a stale write.
        #[test]
        fn t17_the_install_part_holds_a_first_due_row_for_each_job_the_core_arms_by_itself(
            jobs in declared(), now in 10_000u64..1_000_000, home in any::<bool>(),
        ) {
            let mut in_force = none();
            // Each job, with the first occurrence its declaration gives when the core arms it by itself.
            let decls: Vec<(JobDecl, Option<Moment>)> = jobs.iter().enumerate().map(|(i, (shape, power, at_subject, paid, home_only))| {
                let name = Name::new(NAMES[i]);
                let (mut job, first) = match shape {
                    Shape::Every { period_ms, first } => {
                        let first = first.map(|d| m(now.saturating_add_signed(d)));
                        // A first moment is said by a cadence key; a fixed interval has none.
                        if first.is_some() {
                            in_force.insert(Name::new(KEYS[i]), Trigger::Every { period_ms: *period_ms, first }.to_value());
                            (JobDecl::new(name, When::Setting(Name::new(KEYS[i]))), first)
                        } else {
                            (JobDecl::new(name, When::Every { period_ms: *period_ms }), Some(m(now)))
                        }
                    }
                    Shape::Cadence { period_ms } => {
                        in_force.insert(Name::new(KEYS[i]), cadence(*period_ms));
                        (JobDecl::new(name, When::Setting(Name::new(KEYS[i]))), Some(m(now)))
                    }
                    Shape::Deadline => (JobDecl::new(name, When::Deadline), None),
                    Shape::PerArming => (JobDecl::new(name, When::PerArming), None),
                };
                if *power { job = job.under_power(Name::new("pack.jobs.run")); }
                if *at_subject { job = job.at_its_subject(); }
                if *paid { job = job.paid(); }
                let first = if *home_only {
                    job = job.on_the_home_machine().may_be_taken_again();
                    first.filter(|_| home)
                } else {
                    first
                };
                (job, first)
            }).collect();
            let jobs_only: Vec<JobDecl> = decls.iter().map(|(job, _)| job.clone()).collect();
            // An installer's Grant handed in is not the row's: the core arms the pack's jobs.
            let installer = ArmedBy { who: id("installer"), grant: Some(id("installer's grant")), by_arming_power: false };
            let at_install = Arming { armed_by: Some(installer), ..arming(now) };

            let mut b = Bench::new();
            let part = first_due_rows(&jobs_only, &in_force, &at_install, home);
            if decls.iter().any(|(job, first)| first.is_some() && job.place == JobPlace::Subject) {
                prop_assert_eq!(part.map(|_| ()).map_err(|r| r.word), Err(words::BAD_DECLARATION));
                return Ok(());
            }
            b.apply(part.clone());

            let armed: Vec<(&JobDecl, Moment)> = decls.iter().filter_map(|(job, first)| first.map(|f| (job, f))).collect();
            prop_assert_eq!(b.rows(), armed.len());
            for (job, first) in &armed {
                let at = (*first).max(m(now));
                if first.0 > now {
                    prop_assert!(due(&b.view(), m(at.0 - 1), &here()).iter().all(|i| i.key.job != job.name), "not due early");
                }
                let item = due(&b.view(), at, &here()).into_iter().find(|i| i.key.job == job.name);
                let item = item.expect("due at its first occurrence");
                prop_assert_eq!(item.occurrence, *first);
                prop_assert_eq!(item.verdict, Verdict::Start);
                prop_assert_eq!(item.armed_by, None);
                prop_assert_eq!(item.location, Location::Vault);
                prop_assert_eq!(&item.power, &job.power);
                prop_assert_eq!(item.paid, job.paid);
            }
            // Applied again over its own rows, the part is refused as a stale write.
            if !armed.is_empty() {
                let stamp = core_rows::store::Stamp { who: id("gate"), when: m(now), basis: id("act"), machine: copy_a() };
                let again = b.write.apply(Change::from_batch(part.expect("the part is made"), &stamp));
                prop_assert_eq!(again.map(|_| ()).map_err(|r| r.word), Err(core_rows::store::words::STALE));
            }
        }
    }
}

mod wall_time {
    //! The civil-time vectors of `crates/oneiron-schedule-contract/src/trigger.rs`, in milliseconds, with the zone's
    //! rules handed in as values.
    use super::*;

    /// Tokyo: one offset, nine hours east of UTC.
    fn tokyo() -> ZoneOffsets {
        ZoneOffsets::fixed(9 * 3_600)
    }
    /// 2026-11-15 00:00:00 UTC, a Sunday: 09:00 in Tokyo.
    const SUNDAY_0900_JST: u64 = 1_794_700_800_000;
    use core_decls::schedule::DAY_MS as DAY;

    fn at_nine(days: Vec<Weekday>) -> Trigger {
        Trigger::Civil { hour: 9, minute: 0, zone: "Asia/Tokyo".to_owned(), days }
    }

    #[test]
    fn a_stored_wall_time_whose_zone_is_not_known_here_is_refused_unchanged_by_finish_lapse_and_rebase() {
        // The second reader's finding on the moves: a wall time with no rules of its zone was read as the end of its
        // series, and its row deleted. Each move takes the zone rules known here as one value; a zone not among them
        // refuses the move, so nothing is written, and with its zone the same move goes on to the next morning.
        let mut b = Bench::new();
        let zones = KnownZones(BTreeMap::from([("Asia/Tokyo".to_owned(), tokyo())]));
        let job = JobDecl::new(Name::new("core.morning"), When::PerArming).lapse_after(LapseAfter::Fixed { ms: 1_000 });
        let key = DueKey::new(job.name.clone(), None);
        let word = |batch: Result<Batch, Refusal>| batch.map(|_| ()).map_err(|r| r.word);
        let at = arming(SUNDAY_0900_JST);
        assert_eq!(word(arm(&b.view(), &job, None, Some(at_nine(Vec::new())), &none(), &at)), Err(words::NEVER_FIRES));
        b.apply(arm_with_zones(&b.view(), &job, None, Some(at_nine(Vec::new())), &none(), &at, &zones));
        assert_eq!(b.row(&key).map(|row| row.next_due()), Some(m(SUNDAY_0900_JST)));
        b.apply(start(&b.view(), &key, m(SUNDAY_0900_JST), &here()));
        let started = b.row(&key);
        assert_eq!(word(finish(&b.view(), &key, m(SUNDAY_0900_JST + 10))), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(b.row(&key), started, "kept as it was");
        b.apply(finish_with_zones(&b.view(), &key, m(SUNDAY_0900_JST + 10), &zones));
        assert_eq!(b.row(&key).map(|row| row.next_due()), Some(m(SUNDAY_0900_JST + DAY)));
        let late = m(SUNDAY_0900_JST + DAY + 5_000);
        assert_eq!(word(lapse(&b.view(), &key, late)), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(word(rebase(&b.view(), late)), Err(words::ZONE_NOT_KNOWN));
        assert!(b.row(&key).is_some(), "never deleted");
        b.apply(lapse_with_zones(&b.view(), &key, late, &zones));
        assert_eq!(b.row(&key).map(|row| row.next_due()), Some(m(SUNDAY_0900_JST + 2 * DAY)));
        b.apply(rebase_with_zones(&b.view(), m(SUNDAY_0900_JST + 3 * DAY + 5_000), &zones));
        assert_eq!(b.row(&key).map(|row| row.next_due()), Some(m(SUNDAY_0900_JST + 4 * DAY)));
    }

    /// SC13: an overdue wall time keeps the occurrence of its recorded trigger when its zone is named in the table but
    /// carries no offsets. No offsets means no rules, so the zone is not known here: arming refuses, and finish, lapse,
    /// rebase and the answer after a restore refuse the row as it is; none reads it as the end of its series and deletes it.
    #[test]
    fn an_overdue_wall_time_whose_zone_is_named_with_no_offsets_is_refused_unchanged_and_never_deleted() {
        let mut b = Bench::new();
        let known = KnownZones(BTreeMap::from([("Asia/Tokyo".to_owned(), tokyo())]));
        let no_rules = KnownZones(BTreeMap::from([("Asia/Tokyo".to_owned(), ZoneOffsets { offsets: Vec::new() })]));
        let job = JobDecl::new(Name::new("core.morning"), When::PerArming).lapse_after(LapseAfter::Fixed { ms: 1_000 });
        let key = DueKey::new(job.name.clone(), None);
        let word = |batch: Result<Batch, Refusal>| batch.map(|_| ()).map_err(|r| r.word);
        let at = arming(SUNDAY_0900_JST);
        assert_eq!(word(arm_with_zones(&b.view(), &job, None, Some(at_nine(Vec::new())), &none(), &at, &no_rules)), Err(words::NEVER_FIRES));
        b.apply(arm_with_zones(&b.view(), &job, None, Some(at_nine(Vec::new())), &none(), &at, &known));
        b.apply(start(&b.view(), &key, m(SUNDAY_0900_JST), &here()));
        let started = b.row(&key);
        let overdue = m(SUNDAY_0900_JST + 10);
        assert_eq!(word(finish_with_zones(&b.view(), &key, overdue, &no_rules)), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(b.row(&key), started, "finish keeps the row as it was");
        b.apply(finish_with_zones(&b.view(), &key, overdue, &known));
        let armed = b.row(&key);
        let late = m(SUNDAY_0900_JST + DAY + 5_000);
        assert_eq!(word(lapse_with_zones(&b.view(), &key, late, &no_rules)), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(word(rebase_with_zones(&b.view(), late, &no_rules)), Err(words::ZONE_NOT_KNOWN));
        let row = armed.clone().expect("armed for the next morning");
        assert_eq!(after_absence(&row, late, Away::Restored, &here(), &no_rules).map_err(|r| r.word), Err(words::ZONE_NOT_KNOWN));
        assert_eq!(b.row(&key), armed, "lapse and rebase keep the row as it was");
        assert_eq!(b.rows(), 1, "never deleted");
    }

    #[test]
    fn a_wall_time_fires_at_its_next_occurrence_on_its_days() {
        let zone = tokyo();
        let zone = Some(&zone);
        let daily = at_nine(Vec::new());
        assert_eq!(daily.first_due(m(SUNDAY_0900_JST), zone), Some(m(SUNDAY_0900_JST)));
        assert_eq!(daily.first_due(m(SUNDAY_0900_JST + 1), zone), Some(m(SUNDAY_0900_JST + DAY)));
        // A week missed: one run, then the next morning.
        let late = m(SUNDAY_0900_JST + 7 * DAY + 5_000);
        assert_eq!(daily.next_after(m(SUNDAY_0900_JST), late, zone), Some(m(SUNDAY_0900_JST + 8 * DAY)));
        let weekdays = at_nine(vec![Weekday::Monday, Weekday::Friday]);
        assert_eq!(weekdays.first_due(m(SUNDAY_0900_JST), zone), Some(m(SUNDAY_0900_JST + DAY)));
        let monday = m(SUNDAY_0900_JST + DAY);
        assert_eq!(weekdays.next_after(monday, monday, zone), Some(m(SUNDAY_0900_JST + 5 * DAY)));
        // With no rules of its zone handed in, a wall time has no due time.
        assert_eq!(daily.first_due(m(SUNDAY_0900_JST), None), None);
    }

    #[test]
    fn a_wall_time_that_can_never_fire_is_refused() {
        let civil = |hour, days| Trigger::Civil { hour, minute: 0, zone: "Asia/Tokyo".to_owned(), days };
        assert!(civil(24, Vec::new()).refusal(true).is_some());
        assert!(civil(9, Vec::new()).refusal(false).is_some(), "a zone the look-up does not know");
        assert!(civil(9, vec![Weekday::Monday, Weekday::Monday]).refusal(true).is_some());
        assert!(civil(9, Vec::new()).refusal(true).is_none());
        // Its value in a Setting reads back; the zone is judged at arming, and no zone's rules reach an arming yet.
        assert_eq!(Trigger::from_value(&civil(9, vec![Weekday::Friday]).to_value()), Ok(civil(9, vec![Weekday::Friday])));
        let mut b = Bench::new();
        let own_timer = JobDecl::new(Name::new("agent.timer"), When::PerArming);
        let refused = arm(&b.view(), &own_timer, None, Some(civil(9, Vec::new())), &none(), &arming(0)).unwrap_err();
        assert_eq!(refused.word, words::NEVER_FIRES);
        // A cadence key changed to a wall time is refused the same way, not left on its old trigger in silence.
        let key = Name::new("core.digest.cadence");
        let digest = JobDecl::new(Name::new("core.digest"), When::Setting(key.clone()));
        b.apply(arm(&b.view(), &digest, None, None, &BTreeMap::from([(key.clone(), cadence(100))]), &arming(0)));
        let changed = arm_again_from_changed_key(&b.view(), &table(vec![digest]), &key, &civil(9, Vec::new()).to_value(), m(1));
        assert_eq!(changed.unwrap_err().word, words::NEVER_FIRES);
    }

    #[test]
    fn a_wall_time_a_change_of_offset_skips_fires_after_the_gap_and_one_it_repeats_fires_once_at_the_earlier() {
        // A zone one hour east of UTC that moves to two hours at 01:00 UTC on day 0 and back at 01:00 UTC on day 1.
        let (spring, autumn) = (3_600, 86_400 + 3_600);
        let zone = ZoneOffsets { offsets: vec![(i64::MIN, 3_600), (spring, 7_200), (autumn, 3_600)] };
        let day0 = CivilDate::from_days_since_epoch(0).unwrap();
        // 02:30 on day 0 is skipped (02:00 became 03:00): it falls on the first instant after the gap.
        assert_eq!(zone.wall_to_utc(day0, 2, 30), Some(spring as u64));
        // 02:30 on day 1 comes twice (03:00 became 02:00): the earlier instant.
        let day1 = day0.plus_days(1).unwrap();
        assert_eq!(zone.wall_to_utc(day1, 2, 30), Some(86_400 + 1_800));
        assert_eq!(zone.date_of(86_400 - 1), Some(day1), "23:59:59 UTC is past midnight two hours east");
        // A daily 02:30 fires once on the day it comes twice: at the earlier instant, then on the next day.
        let half_past_two = Trigger::Civil { hour: 2, minute: 30, zone: "Test/Shift".to_owned(), days: Vec::new() };
        let first = half_past_two.first_due(m(86_400_000), Some(&zone));
        assert_eq!(first, Some(m((86_400 + 1_800) * 1_000)));
        let after = first.unwrap();
        assert_eq!(half_past_two.next_after(after, after, Some(&zone)), Some(m((2 * 86_400 + 9_000 - 3_600) * 1_000)));
    }
}
