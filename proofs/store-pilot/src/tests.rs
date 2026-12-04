//! The runs. The main run is `CASES_BEFORE_MERGE` cases, a constant here (no variable or feature
//! changes it); each case is 1 to 60 calls. `STORE_PILOT_TMPDIR` puts the stores
//! on another disk; `STORE_PILOT_ENGINE=lmdb` (with `--features lmdb`) runs every call through
//! the Store's LMDB engine.

use crate::calls::{Call, ChangePlan, OpPlan, Plan, PrunePlan, ScanView, Source, StoreCalls, StoreCallsWithBrokenModel, Target};
use crate::pilot::{BrokenPilot, DiskEngine, Pilot, Tally, take_tally};
use proptest::test_runner::{Config, TestError, TestRunner};
use proptest_state_machine::{ReferenceStateMachine, StateMachineTest};
use std::time::Instant;

const LENGTH: std::ops::RangeInclusive<usize> = 1..=60;

/// The cases of the main run in the tests a change runs before its merge (`tools/test_change.py`):
/// few, so that the edit to green stays quick (4.8 s of the pilot's 26.7 s measured per test on the
/// builders' host). A longer run is a change of this line, as the runs under `runs/` were.
const CASES_BEFORE_MERGE: u32 = 16;

fn config(cases: u32) -> Config {
    Config { cases, failure_persistence: None, ..Config::default() }
}

fn by_step(of: &[u64; 8], and: &[u64; 8]) -> String {
    (1..=7).map(|s| format!("{s}:{}/{}", of[s], of[s] + and[s])).collect::<Vec<_>>().join(" ")
}

fn report(what: &str, t: &Tally, seconds: f64) {
    let armed = t.crashes + t.compaction_crashes + t.armed_not_reached;
    eprintln!(
        "{what} ({:?}): {} cases, {} calls, {} commits, {} refusals, {seconds:.1} s",
        DiskEngine::chosen(),
        t.cases,
        t.transitions,
        t.commits,
        t.refusals,
    );
    eprintln!(
        "{what}: {armed} crash points armed: {} cut a commit (landed/all by step {}; {} alike), {} cut a compaction \
         (new image/all by step {}; {} alike), {} went with a call that did not reach them",
        t.crashes,
        by_step(&t.crash_landed, &t.crash_lost),
        t.crash_alike,
        t.compaction_crashes,
        by_step(&t.compaction_switched, &t.compaction_kept),
        t.compaction_alike,
        t.armed_not_reached,
    );
    eprintln!(
        "{what}: {} opens again, {} second opens, {} gaps told, {} resyncs, {} proofs checked, {} cut changes gave no proof, \
         {} compactions, {} not needed, {} bounded scans, {} puts that changed a kind, {} tables that changed what is shown",
        t.reopens,
        t.second_opens,
        t.gaps_told,
        t.resyncs,
        t.proofs,
        t.no_proof_at_crash,
        t.compactions,
        t.compactions_skipped,
        t.scans,
        t.kind_changes,
        t.shown_changes,
    );
    eprintln!(
        "{what}: fourth pass: {} witnessed proofs checked, {} foreign proofs refused, {} commits with a use by row, {} scrubs, {} blob files they removed",
        t.witnessed, t.foreign_refused, t.uses_by_row, t.scrubs, t.scrub_files_removed,
    );
    eprintln!("{what}: refusals by word: {:?}", t.refused_by);
}

/// Runs `calls` on a fresh pilot; the error names the first difference.
fn run(calls: &[Call]) -> Result<(), String> {
    let mut pilot = Pilot::new(Plan::default())?;
    for c in calls {
        pilot.step(c)?;
    }
    Ok(())
}

#[test]
fn the_store_holds_what_the_reference_model_says() {
    let config = config(CASES_BEFORE_MERGE);
    let started = Instant::now();
    take_tally();
    let mut runner = TestRunner::new(config.clone());
    let result = runner.run(&StoreCalls::sequential_strategy(LENGTH), |(plan, calls, seen)| {
        Pilot::test_sequential(config.clone(), plan, calls, seen);
        Ok(())
    });
    report("store pilot", &take_tally(), started.elapsed().as_secs_f64());
    if let Err(e) = result {
        panic!("{e}");
    }
}

/// Runs the model broken in one place until the run fails; gives the reason and the length of
/// the shrunk sequence.
fn caught<const BREAK: u8>() -> (String, Vec<Call>) {
    let config = Config { cases: 1024, failure_persistence: None, ..Config::default() };
    let mut runner = TestRunner::new(config.clone());
    let result = runner.run(&StoreCallsWithBrokenModel::<BREAK>::sequential_strategy(LENGTH), |(plan, calls, seen)| {
        BrokenPilot::<BREAK>::test_sequential(config.clone(), plan, calls, seen);
        Ok(())
    });
    take_tally();
    match result {
        Err(TestError::Fail(why, (_, calls, _))) => (why.to_string(), calls),
        Err(other) => panic!("the run with a broken model ended otherwise: {other}"),
        Ok(()) => panic!("a model broken on purpose passed 1,024 cases: the run proves nothing here"),
    }
}

#[test]
fn the_run_catches_a_model_that_clears_a_marker_with_any_token() {
    let (why, calls) = caught::<0>();
    eprintln!("caught in {} calls: {why}", calls.len());
    assert!(why.contains("store.marker_not_yours"), "{why}");
}

#[test]
fn the_run_catches_a_model_that_lets_a_cursor_move_back() {
    let (why, calls) = caught::<1>();
    eprintln!("caught in {} calls: {why}", calls.len());
    assert!(why.contains("store.cursor_back"), "{why}");
}

#[test]
fn the_run_catches_a_model_whose_delete_tells_the_feed_nothing() {
    let (why, calls) = caught::<2>();
    eprintln!("caught in {} calls: {why}", calls.len());
    assert!(why.contains("feed"), "{why}");
}

fn put(key: usize, kind: usize, value: u8) -> OpPlan {
    OpPlan::Put { key, kind, value, place: 0 }
}
fn change(ops: Vec<OpPlan>) -> ChangePlan {
    ChangePlan { expects: vec![], ops }
}

/// Every kind of call once, by hand, with a crash after each of the seven steps of a commit and
/// of a compaction. The Store's notes say a change is there after a crash from step 4 (journal)
/// or step 5 (LMDB), absent before it; and that an open follows the new image from step 6 of a
/// compaction ("the fresh log in place").
#[test]
fn every_call_by_hand_and_a_crash_after_each_step() {
    take_tally();
    let mut calls = vec![
        Call::SetKinds { known: 0b011 },
        Call::Resync { reader: 0, from: Source::Fresh },
        Call::Resync { reader: 1, from: Source::Fresh },
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![put(0, 0, 1), OpPlan::Owe { work: 0, key: 0 }, OpPlan::UseBlob { blob: 0 }])),
        Call::TakeMarker { pick: 0 },
        Call::TakeSnapshot { shown: false },
        Call::Apply(change(vec![put(0, 0, 2), OpPlan::Owe { work: 0, key: 0 }])),
        Call::ClearTaken { pick: 0, made_up: false },
        Call::TakeMarker { pick: 0 },
        Call::ClearTaken { pick: 1, made_up: false },
        Call::ApplyProved(change(vec![put(1, 2, 3), put(3, 1, 4), put(3, 1, 5), OpPlan::Delete { key: 1 }])),
        Call::ScanRange { table: 0, from: 1, to: Some(5), limit: 2, view: ScanView::Shown },
        Call::ScanRange { table: 0, from: 0, to: None, limit: 4, view: ScanView::Held(0) },
        Call::ReadFeed { reader: 0, limit: 1, then_acknowledge: true },
        Call::Acknowledge { reader: 0, to: Target::Back(1) },
        Call::Acknowledge { reader: 0, to: Target::Ahead(0) },
        Call::Apply(change(vec![put(2, 1, 6)])),
        Call::Apply(change(vec![put(2, 2, 7)])),
        Call::Compact,
        Call::Prune(PrunePlan { later: 30, retention: 2 }),
        Call::ReadFeed { reader: 1, limit: 5, then_acknowledge: false },
        Call::Resync { reader: 1, from: Source::Held(0) },
        Call::Resync { reader: 1, from: Source::Fresh },
        Call::SetKinds { known: 0b111 },
        Call::ReadFeed { reader: 0, limit: 5, then_acknowledge: true },
        Call::Resync { reader: 0, from: Source::Fresh },
        Call::CompactWhenLarger { limit: u64::MAX, crash_step: Some(3) },
        Call::CompactWhenLarger { limit: 0, crash_step: None },
        Call::SecondOpen,
        Call::Reopen { wrong_stamp_first: true },
        Call::TakeSnapshot { shown: true },
    ];
    for step in 1..=7 {
        let ops = vec![put(2, 0, step as u8), OpPlan::Delete { key: 0 }, OpPlan::Owe { work: 1, key: 2 }, OpPlan::DropBlob { blob: 0 }];
        calls.push(Call::Apply(change(vec![OpPlan::UseBlob { blob: 0 }])));
        calls.push(Call::CrashApply { change: change(ops.clone()), step, proved: false });
        calls.push(Call::Apply(change(vec![OpPlan::UseBlob { blob: 0 }])));
        calls.push(Call::CrashApply { change: change(ops), step, proved: true });
        calls.push(Call::Apply(change(vec![put(1, 0, step as u8)])));
        calls.push(Call::CrashCompact { step });
    }
    calls.push(Call::CrashSetKinds { known: 0b001, step: 5 });
    calls.push(Call::CrashSetKinds { known: 0b011, step: 7 });
    calls.push(Call::CrashPrune { prune: PrunePlan { later: 100, retention: 0 }, step: 2 });
    calls.push(Call::Reopen { wrong_stamp_first: false });
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    report("by hand", &t, 0.0);
    let lands_from = DiskEngine::chosen().lands_from_commit_step();
    for step in 1..=7 {
        let (landed, cut) = (t.crash_landed[step], t.crash_lost[step]);
        assert_eq!((landed > 0, cut > 0), (step >= lands_from, step < lands_from), "step {step}: landed {landed}, cut {cut}");
        let (switched, kept) = (t.compaction_switched[step], t.compaction_kept[step]);
        assert_eq!((switched > 0, kept > 0), (step >= 6, step < 6), "compaction step {step}: new image {switched}, old log {kept}");
    }
    assert!(t.proofs >= 1 && t.no_proof_at_crash == 7 && t.kind_changes >= 2 && t.shown_changes >= 2, "{t:?}");
    assert!(t.armed_not_reached >= 2, "{t:?}");
}

// ---------------------------------------------------------------------------------------------
// Finding PF-1, kept as regressions (PILOT.md). The second wave found them with the strict
// comparison of the readers' copies and kept them ignored; card T8 decided the mend (the feed
// tells every change of every key, whatever its kind), and the comparison is strict in every run.
// ---------------------------------------------------------------------------------------------

/// The shrunk sequence of the second wave's run: a put of a kind the machine does not know over
/// a row of a known kind. The feed tells a removal under the old kind first, then the put (card T8).
#[test]
fn pf_1_a_row_put_over_with_an_unknown_kind_is_told_to_the_readers() {
    let calls = [
        Call::SetKinds { known: 0b110 },
        Call::Resync { reader: 0, from: Source::Fresh },
        Call::Apply(change(vec![put(3, 1, 0)])),
        Call::Apply(change(vec![put(3, 0, 0)])),
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
}

/// The same fault by hand, with a delete: the row is deleted while its kind is not known; the
/// kind is known again. Card T8: the delete is told whatever the kind; a change of the kinds known
/// moves no reader, so the resyncs of a reader at its place are refused as the model says.
#[test]
fn pf_1_a_delete_made_while_the_kind_was_unknown_is_told_to_the_readers() {
    let calls = [
        Call::SetKinds { known: 0b001 },
        Call::Resync { reader: 0, from: Source::Fresh },
        Call::Apply(change(vec![put(0, 0, 1)])),
        Call::ReadFeed { reader: 0, limit: 8, then_acknowledge: true },
        Call::SetKinds { known: 0b000 },
        Call::ReadFeed { reader: 0, limit: 8, then_acknowledge: true },
        Call::Resync { reader: 0, from: Source::Fresh },
        Call::Apply(change(vec![OpPlan::Delete { key: 0 }])),
        Call::ReadFeed { reader: 0, limit: 8, then_acknowledge: true },
        Call::SetKinds { known: 0b001 },
        Call::ReadFeed { reader: 0, limit: 8, then_acknowledge: true },
        Call::Resync { reader: 0, from: Source::Fresh },
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
}

/// A third shape of the same fault: a reader takes its first place from a state held from before
/// a change of the kinds known. Since card T8 that state is a place like any other (the feed
/// before it is kept), and the delete after it is told; the second resync is refused as the
/// model says. (The name is kept from the mend it replaced.)
#[test]
fn pf_1_a_state_older_than_a_change_of_the_kinds_gives_no_place() {
    let calls = [
        Call::Apply(change(vec![put(1, 2, 1), put(2, 0, 2)])),
        Call::TakeSnapshot { shown: true },
        Call::SetKinds { known: 0b111 },
        Call::Resync { reader: 1, from: Source::Held(0) },
        Call::Resync { reader: 1, from: Source::Fresh },
        Call::Apply(change(vec![OpPlan::Delete { key: 1 }])),
        Call::ReadFeed { reader: 1, limit: 8, then_acknowledge: true },
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
}

// ---------------------------------------------------------------------------------------------
// Need G3 in the model: a blob staged again while a row uses it is held until a commit binds it.
// The landing run of the fan-out found the model without that hold (a random case, shrunk to the
// four calls below): the Store kept the file after the commit that dropped the last use, as its
// `stage_blob` says ("until a commit binds them or `unstage_blob` takes them back, no commit
// removes their file"); the model had removed it.
// ---------------------------------------------------------------------------------------------

/// The shrunk sequence: staged, bound, staged again while in use, then the last use dropped by a
/// proved commit that binds nothing. The file stays: the second staging still holds it.
fn staged_again_then_the_last_use_dropped() -> Vec<Call> {
    vec![
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![OpPlan::UseBlob { blob: 0 }])),
        Call::StageBlob { blob: 0 },
        Call::ApplyProved(change(vec![OpPlan::DropBlob { blob: 0 }, put(2, 2, 1), OpPlan::Owe { work: 1, key: 0 }])),
    ]
}

#[test]
fn a_blob_staged_again_while_in_use_keeps_its_file_after_its_last_use_is_dropped() {
    run(&staged_again_then_the_last_use_dropped()).unwrap_or_else(|e| panic!("{e}"));
}

/// The held file is no erased content kept for good: the scrub removes it (the pilot compares the
/// files the scrub names with the model's and then finds the file gone), and a use after the scrub
/// is refused until the bytes are staged again. An open removes it likewise.
#[test]
fn the_scrub_and_an_open_remove_a_staged_file_whose_last_use_was_dropped() {
    let refused_after_the_scrub = Call::Apply(change(vec![OpPlan::UseBlob { blob: 0 }]));
    let mut scrubbed = staged_again_then_the_last_use_dropped();
    scrubbed.extend([Call::Scrub, refused_after_the_scrub, Call::StageBlob { blob: 0 }, Call::Apply(change(vec![OpPlan::UseBlob { blob: 0 }]))]);
    run(&scrubbed).unwrap_or_else(|e| panic!("scrub: {e}"));
    let mut opened = staged_again_then_the_last_use_dropped();
    opened.push(Call::Reopen { wrong_stamp_first: false });
    run(&opened).unwrap_or_else(|e| panic!("open: {e}"));
}
