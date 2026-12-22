//! The runs before a merge. The main run is `CASES_BEFORE_MERGE` cases, a constant in `runs.rs` (no
//! variable or feature changes it); each case is 1 to 60 calls. `STORE_PILOT_TMPDIR` puts the stores
//! on another disk; `STORE_PILOT_ENGINE=lmdb` (with `--features lmdb`) runs every call through
//! the Store's LMDB engine.

use crate::calls::{Call, ChangePlan, OpPlan, Plan, PrunePlan, ScanView, Source, Target};
use crate::pilot::{DiskEngine, Pilot, take_tally};
use crate::runs::{CASES_BEFORE_MERGE, main_run, report};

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
    main_run("store pilot", CASES_BEFORE_MERGE);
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
