//! The runs before a merge. The main run is `CASES_BEFORE_MERGE` cases, a constant in `runs.rs` (no
//! variable or feature changes it); each case is 1 to 60 calls. `STORE_PILOT_TMPDIR` puts the stores
//! on another disk; `STORE_PILOT_ENGINE=lmdb` (with `--features lmdb`) runs every call through
//! the Store's LMDB engine.

use crate::calls::{Call, ChangePlan, OpPlan, Plan, PrunePlan, ScanView, Source, Target};
use crate::calls::{PackingPlan, PairsPlan};
use crate::pilot::{DiskEngine, HELD, Pilot, take_tally};
use crate::runs::{
    CASES_BEFORE_MERGE, LARGE_FILE_CASES_BEFORE_MERGE, config, large_file_run, main_run, report,
    run_cases,
};
use core_rows::store::words;
use proptest::test_runner::{Config, RngSeed};

/// Runs `calls` on a fresh pilot; the error names the first difference.
fn run(calls: &[Call]) -> Result<(), String> {
    let mut pilot = Pilot::new(Plan::default())?;
    for c in calls {
        pilot.step(c)?;
    }
    Ok(())
}

/// The main run: the Store holds what the reference model says, after every call of
/// `CASES_BEFORE_MERGE` cases, the move of a large file among the calls.
#[test]
fn the_store_holds() {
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

// ---------------------------------------------------------------------------------------------
// Objective 52, row 1: the move of a large file is a call of the pilot (`WriteHandle::move_large`),
// whole and stopped after each of its steps, and finding 1 of the hold on 8f43f7f8a0 is a named
// case. After every call a blob a row uses reads whole; after an open or a scrub no file of the
// folder holds a blob no row uses.
// ---------------------------------------------------------------------------------------------

/// The generator makes moves: a run of the main run's count of cases, from one fixed seed, calls
/// `move_large` at the door.
#[test]
fn a_move_of_a_large_file_is_a_call_of_the_pilot() {
    let fixed = Config { rng_seed: RngSeed::Fixed(52), ..config(CASES_BEFORE_MERGE) };
    let t = run_cases("moves of the generator", fixed);
    assert!(t.move_calls > 0, "{t:?}");
}

/// A move stopped after each of its seven steps, then an open. `WriteHandle::move_large`: "Stopped
/// at any step before the switch the store has all it had, and the next open removes what was
/// written; stopped after it the next open removes the old bytes." After each open the blob reads
/// whole and no file of the folder holds a blob no row uses; the bytes are at the old pairs before
/// step 6, "the fresh log in place" (the switch), and at the new pairs from it.
#[test]
fn a_move_stopped_after_each_of_its_steps_then_an_open_holds_the_model() {
    take_tally();
    let by_row = OpPlan::UseBlobFor { key: 0, blob: 1 };
    let uses = vec![put(0, 0, 1), OpPlan::UseBlob { blob: 0 }, by_row];
    let mut calls = vec![
        Call::StageBlob { blob: 0 },
        Call::StageBlob { blob: 1 },
        Call::Apply(change(uses)),
        // A large file moves once the journal's head names a list, which a compaction writes: from
        // here each stop cuts the move itself.
        Call::Compact,
    ];
    let shapes = [
        PairsPlan::One(PackingPlan::Packed),
        PairsPlan::Two(PackingPlan::Whole, PackingPlan::Packed),
        PairsPlan::MemoryWithFolder(PackingPlan::Packed, PackingPlan::Whole),
    ];
    // Each move names pairs other than the ones its bytes are at, so that the open shows which.
    for step in 1..=7 {
        for blob in 0..2 {
            calls.push(Call::CrashMoveLarge { blob, pairs: shapes[(step + blob) % 3], step });
        }
    }
    calls.push(Call::Reopen { wrong_stamp_first: false });
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    report("moves stopped by hand", &t, 0.0);
    if !DiskEngine::chosen().keeps_pages() {
        // No large file moves where no files of pages are kept: refused before a first step.
        assert_eq!((t.move_crashes, t.armed_not_reached), (0, 14), "{t:?}");
        return;
    }
    for step in 1..=7 {
        let after_the_switch = if step >= 6 { (2, 0) } else { (0, 2) };
        let at = (t.move_switched[step], t.move_kept[step]);
        assert_eq!(at, after_the_switch, "moves cut at step {step}: new pairs, old pairs");
    }
}

/// Finding 1 of the hold on 8f43f7f8a0, as a named case: a large file staged, used, moved, its last
/// use dropped, the same bytes staged and used again, then an open, with no head of the journal
/// written since the drop. The bytes staged again are then the only copy, and after the open the
/// blob a row uses reads whole (S1, S3).
#[test]
fn the_five_steps_of_finding_one_hold_as_a_named_case() {
    take_tally();
    let calls = [
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![OpPlan::UseBlob { blob: 0 }])),
        Call::MoveLarge { blob: 0, pairs: PairsPlan::One(PackingPlan::Packed) },
        Call::Apply(change(vec![OpPlan::DropBlob { blob: 0 }])),
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![OpPlan::UseBlob { blob: 0 }])),
        Call::Reopen { wrong_stamp_first: false },
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    // The case is the move's: where large files move, the move landed whole.
    let t = take_tally();
    assert_eq!(t.moves, u64::from(DiskEngine::chosen().keeps_pages()), "{t:?}");
}

// ---------------------------------------------------------------------------------------------
// Objective 52, row 2: one list (memory == disk head after every call, stop and open), finding 1's
// twin through the sweep, erase with a stop after each step (S2), and the large-file mix.
// ---------------------------------------------------------------------------------------------

/// Requirement (a) and (b): across moves, ordinary deletes, stopped deletes swept at open, held
/// stagings scrubbed, erases, compactions and opens, the list of large files in memory equals the
/// list of the head on disk after every call, every stop and every open, and no copy named by the
/// disk head is ever missing from the folder.
#[test]
fn the_list_in_memory_equals_the_head_on_the_disk_after_every_call_and_open() {
    take_tally();
    let calls = vec![
        Call::StageBlob { blob: 0 },
        Call::StageBlob { blob: 1 },
        Call::Apply(change(vec![
            put(0, 0, 1),
            OpPlan::UseBlobFor { key: 0, blob: 0 },
            put(1, 0, 2),
            OpPlan::UseBlobFor { key: 1, blob: 1 },
        ])),
        Call::MoveLarge { blob: 0, pairs: PairsPlan::One(PackingPlan::Packed) },
        Call::MoveLarge {
            blob: 1,
            pairs: PairsPlan::MemoryWithFolder(PackingPlan::Whole, PackingPlan::Packed),
        },
        Call::Reopen { wrong_stamp_first: false },
        // Ordinary delete drops blob 0 from head and removes its copy.
        Call::Apply(change(vec![OpPlan::Delete { key: 0 }])),
        Call::Reopen { wrong_stamp_first: false },
        // File blob 0 again, move it to two copies, then stop delete at step 5 (before BlobsFreed)
        // so the reopen's sweep drops it from head and removes its copies.
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![put(0, 0, 3), OpPlan::UseBlobFor { key: 0, blob: 0 }])),
        Call::MoveLarge {
            blob: 0,
            pairs: PairsPlan::Two(PackingPlan::Whole, PackingPlan::Packed),
        },
        Call::CrashApply {
            change: change(vec![OpPlan::Delete { key: 0 }]),
            step: 5,
            proved: false,
        },
        // Hold staging on blob 1 across delete, then scrub drops it from head and removes its copy.
        Call::StageBlob { blob: 1 },
        Call::Apply(change(vec![OpPlan::Delete { key: 1 }])),
        Call::Scrub,
        Call::Reopen { wrong_stamp_first: false },
        // File blob 0 again, move, erase cleanly, then reopen.
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![put(0, 0, 4), OpPlan::UseBlobFor { key: 0, blob: 0 }])),
        Call::MoveLarge { blob: 0, pairs: PairsPlan::One(PackingPlan::Packed) },
        Call::Erase { key: 0 },
        Call::Reopen { wrong_stamp_first: false },
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    if DiskEngine::chosen().keeps_pages() {
        assert!(t.moves >= 4 && t.erases == 1 && t.reopens >= 5, "{t:?}");
        #[cfg(feature = "one-list")]
        assert!(t.one_list_checks >= calls.len() as u64, "{t:?}");
    }
}

/// Finding 1's twin through the sweep: a moved large file is deleted, closed, opened, filed again,
/// closed, and opened again — both cleanly and with the delete stopped before `BlobsFreed` so the
/// first open's sweep itself drops the entry from the disk head before removing its copy.
#[test]
fn finding_ones_twin_through_the_sweep_holds_as_a_named_case() {
    // 1. Clean delete -> close -> open -> file again -> close -> open.
    take_tally();
    let clean = [
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![put(0, 0, 1), OpPlan::UseBlobFor { key: 0, blob: 0 }])),
        Call::MoveLarge { blob: 0, pairs: PairsPlan::One(PackingPlan::Packed) },
        Call::Apply(change(vec![OpPlan::Delete { key: 0 }])),
        Call::Reopen { wrong_stamp_first: false },
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![put(0, 0, 2), OpPlan::UseBlobFor { key: 0, blob: 0 }])),
        Call::Reopen { wrong_stamp_first: false },
    ];
    run(&clean).unwrap_or_else(|e| panic!("clean twin: {e}"));
    let t1 = take_tally();
    assert_eq!(t1.moves, u64::from(DiskEngine::chosen().keeps_pages()), "{t1:?}");

    // 2. Delete stopped at step 6 (Published, before BlobsFreed) -> close -> open (sweep drops the
    //    entry from disk head and removes its copy) -> file again -> close -> open.
    take_tally();
    let via_sweep = [
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![put(0, 0, 1), OpPlan::UseBlobFor { key: 0, blob: 0 }])),
        Call::MoveLarge { blob: 0, pairs: PairsPlan::One(PackingPlan::Packed) },
        Call::CrashApply {
            change: change(vec![OpPlan::Delete { key: 0 }]),
            step: 6,
            proved: false,
        },
        Call::StageBlob { blob: 0 },
        Call::Apply(change(vec![put(0, 0, 2), OpPlan::UseBlobFor { key: 0, blob: 0 }])),
        Call::Reopen { wrong_stamp_first: false },
    ];
    run(&via_sweep).unwrap_or_else(|e| panic!("sweep twin: {e}"));
    let t2 = take_tally();
    assert_eq!(t2.moves, u64::from(DiskEngine::chosen().keeps_pages()), "{t2:?}");
}

/// Requirement (d) and S2: an erase stopped after every step of its delete commit (steps 1..=7)
/// and after every step of its `compact_erasing` (steps 1..=7), with a moved large file and older
/// versions in page files; after each stop the store reopens clean, and once the erase runs to
/// completion ("says done") no file or piece in the folder holds any copy of the erased bytes.
#[test]
fn an_erase_that_says_done_left_no_copy_under_a_stop_at_each_step() {
    take_tally();
    let shapes = [
        PairsPlan::One(PackingPlan::Packed),
        PairsPlan::Two(PackingPlan::Whole, PackingPlan::Packed),
        PairsPlan::MemoryWithFolder(PackingPlan::Packed, PackingPlan::Whole),
    ];
    let mut calls = Vec::new();
    for in_compaction in [false, true] {
        for step in 1..=7 {
            calls.push(Call::StageBlob { blob: 0 });
            calls.push(Call::Apply(change(vec![
                put(0, 0, step as u8),
                OpPlan::UseBlobFor { key: 0, blob: 0 },
            ])));
            calls.push(Call::Compact);
            calls.push(Call::Apply(change(vec![put(0, 0, (step + 1) as u8)])));
            calls.push(Call::MoveLarge { blob: 0, pairs: shapes[step % shapes.len()] });
            calls.push(Call::CrashErase { key: 0, in_compaction, step });
            calls.push(Call::Erase { key: 0 });
        }
    }
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    report("erase stopped by hand", &t, 0.0);
    assert_eq!(t.erases, 14, "{t:?}");
    assert_eq!(t.erase_commit_crashes, 7, "{t:?}");
    assert_eq!(t.erase_compaction_crashes, 7, "{t:?}");
}

/// Objective 52, row 2: the second mix, heavy in large files (stage, use, move, drop, delete,
/// erase, file again, open), holds the reference model and checks (a), (b), S1, S2 and S3.
#[test]
fn the_large_file_mix_holds_the_model() {
    large_file_run("store pilot large files", LARGE_FILE_CASES_BEFORE_MERGE);
}

// ---------------------------------------------------------------------------------------------
// Objective 52, piece A2: a long text's move is a call of the pilot.
// ---------------------------------------------------------------------------------------------

/// `WriteHandle::move_texts` by hand, among the calls it must hold beside: the body of a row
/// leaves its page, the store is opened, another row is written and moved, a body is packed
/// another way, a compaction and a scrub pass over them, a body comes back into its page, a row
/// whose body left is written again and another erased, and the store is opened once more. After
/// every call every row reads as the model says, each body lies where the model says, the list of
/// the files of bodies in memory is the one of the head on the disk, and no file it names is
/// missing. And the weighted mix draws the two calls.
#[test]
fn a_long_texts_move_is_a_call_of_the_pilot() {
    take_tally();
    let (packed, whole) = (Some(PackingPlan::Packed), Some(PackingPlan::Whole));
    let calls = [
        Call::Apply(change(vec![put(0, 0, 1), put(1, 0, 2), put(2, 0, 3)])),
        Call::MoveText { key: 0, packing: packed },
        Call::Reopen { wrong_stamp_first: false },
        Call::Apply(change(vec![put(1, 0, 4)])),
        Call::MoveText { key: 1, packing: whole },
        Call::MoveText { key: 2, packing: packed },
        // Packed another way: out of the one file of bodies, into a new one.
        Call::MoveText { key: 0, packing: whole },
        // Kept so already, and a key with no row: passed over.
        Call::MoveText { key: 0, packing: whole },
        Call::MoveText { key: 3, packing: packed },
        Call::Compact,
        Call::Scrub,
        // Back into the page of its row.
        Call::MoveText { key: 1, packing: None },
        // A row whose body left is written again: it lies whole in its page.
        Call::Apply(change(vec![put(0, 0, 5)])),
        // A row whose body left is erased.
        Call::Erase { key: 2 },
        Call::Scrub,
        Call::Reopen { wrong_stamp_first: false },
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    report("a text moved by hand", &t, 0.0);
    assert_eq!(t.text_move_calls, 7, "{t:?}");
    // Where no files of pages are kept no text moves: each call is refused `store.stopped`.
    let moved = if DiskEngine::chosen().keeps_pages() { 5 } else { 0 };
    assert_eq!(t.text_moves, moved, "{t:?}");

    // The mix of the main run draws both calls.
    use proptest::strategy::{Strategy, ValueTree};
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let (mut whole_moves, mut stopped_moves) = (0, 0);
    for _ in 0..2000 {
        let drawn = crate::calls::call().new_tree(&mut runner).expect("a call is drawn");
        match drawn.current() {
            Call::MoveText { .. } => whole_moves += 1,
            Call::CrashMoveText { .. } => stopped_moves += 1,
            _ => {}
        }
    }
    assert!(whole_moves > 0 && stopped_moves > 0, "{whole_moves} {stopped_moves}");
}

/// The move of a text with a stop after each of its seven steps, out of the page and back into
/// it; then an open. The journal holds no record when a move begins, so each stop cuts the move
/// itself: before step 6, "the fresh log in place" (the switch), the body lies where it lay, and
/// from it where the move put it; every row reads the same bytes either way.
#[test]
fn a_text_move_stopped_after_each_of_its_steps_then_an_open_holds_the_model() {
    take_tally();
    let mut calls = vec![
        Call::Apply(change(vec![put(0, 0, 1), put(1, 0, 2)])),
        // A move writes no record: from this compaction on each stop cuts the move itself.
        Call::Compact,
    ];
    let shapes = [PackingPlan::Packed, PackingPlan::Whole];
    for step in 1..=7 {
        let packing = Some(shapes[step % 2]);
        calls.push(Call::CrashMoveText { key: 0, packing, step });
        // Where the stop came before the switch the move is done now, not stopped.
        calls.push(Call::MoveText { key: 0, packing });
        calls.push(Call::CrashMoveText { key: 0, packing: None, step });
        calls.push(Call::MoveText { key: 0, packing: None });
    }
    calls.push(Call::Reopen { wrong_stamp_first: false });
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    report("text moves stopped by hand", &t, 0.0);
    if !DiskEngine::chosen().keeps_pages() {
        // No text moves where no files of pages are kept: refused before a first step.
        assert_eq!((t.text_move_crashes, t.armed_not_reached), (0, 14), "{t:?}");
        return;
    }
    assert_eq!(t.text_move_crashes, 14, "{t:?}");
    for step in 1..=7 {
        let after_the_switch = if step >= 6 { (2, 0) } else { (0, 2) };
        let at = (t.text_switched[step], t.text_kept[step]);
        assert_eq!(at, after_the_switch, "text moves cut at step {step}: where put, where it was");
    }
    // Each stop before the switch left the move to the call after it: seven out and seven back.
    assert_eq!(t.text_moves, 10, "{t:?}");
}

// Objective 52, piece A3 (row `copies-and-the-cold-unit-of-a-moved-thing`): the acts of the piece are
// calls of the pilot, the model written from the doc comments of the Store's door.

/// A move into two copies, a damaged first copy's read, a cold unit's packing and its wake, and an
/// erase through a sleeping unit, each by hand among commits, opens and a scrub. After every call
/// the Store holds the model, every copy of every body is told as the model has it, the list in
/// memory is the one of the head on the disk, and no file it names is missing from the folder.
#[test]
fn two_copies_and_a_cold_unit_are_calls_of_the_pilot() {
    take_tally();
    let (packed, whole) = (PackingPlan::Packed, PackingPlan::Whole);
    let two = |key, first, second| Call::MoveTextTwo { key, first, second, step: None };
    let calls = [
        Call::Apply(change(vec![put(0, 0, 1), put(1, 0, 2), put(2, 0, 3)])),
        // A move into two copies, a light one read first and a heavy one.
        two(0, whole, packed),
        // Kept so already: passed over.
        two(0, whole, packed),
        Call::Reopen { wrong_stamp_first: false },
        // One byte of the first copy is changed: the second answers, nothing is removed, and the
        // copy is written again.
        Call::ReadDamagedCopy { key: 0, step: None },
        // A row with no second copy: there is no first copy to damage.
        Call::ReadDamagedCopy { key: 2, step: None },
        // An erase takes every copy.
        two(1, packed, packed),
        Call::Erase { key: 1 },
        // The cold unit: one file holds every body, packed hardest. Then it is kept so already.
        Call::PackUnit { step: None },
        Call::PackUnit { step: None },
        Call::Reopen { wrong_stamp_first: false },
        // The first thing opened of the sleeping unit, and its wake.
        Call::WakeUnit { key: 2, step: None },
        // A row comes to the unit's rows: the unit is packed again, whole, into one file.
        Call::Apply(change(vec![put(3, 0, 4)])),
        Call::PackUnit { step: None },
        Call::Reopen { wrong_stamp_first: false },
        // An erase through a sleeping unit: its file is written again without the body.
        Call::Erase { key: 0 },
        Call::Scrub,
        Call::WakeUnit { key: 2, step: None },
        Call::Reopen { wrong_stamp_first: false },
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    report("two copies and a cold unit by hand", &t, 0.0);
    if !DiskEngine::chosen().keeps_pages() {
        // Where no files of pages are kept no text moves: each move is refused `store.stopped`.
        assert_eq!((t.text_move_calls, t.text_moves), (6, 0), "{t:?}");
        return;
    }
    // Three moves into two copies, three packings of the unit, one copy written again.
    assert_eq!(t.text_move_calls, 7, "{t:?}");
    // One body into two copies, its copy written again, one more into two copies, two bodies into
    // the unit, and three when a row came to it.
    assert_eq!(t.text_moves, 8, "{t:?}");
    // The pilot's bodies are four bytes: its unit is one piece, which the first thing opened read.
    assert_eq!((t.unit_wakes, t.unit_pieces_woken), (2, 0), "{t:?}");

    // The mix of the main run draws the four calls, whole and with a stop.
    use proptest::strategy::{Strategy, ValueTree};
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let mut drawn = [0u32; 8];
    for _ in 0..4000 {
        let call = crate::calls::call().new_tree(&mut runner).expect("a call is drawn");
        match call.current() {
            Call::MoveTextTwo { step, .. } => drawn[usize::from(step.is_some())] += 1,
            Call::ReadDamagedCopy { step, .. } => drawn[2 + usize::from(step.is_some())] += 1,
            Call::PackUnit { step } => drawn[4 + usize::from(step.is_some())] += 1,
            Call::WakeUnit { step, .. } => drawn[6 + usize::from(step.is_some())] += 1,
            _ => {}
        }
    }
    assert!(drawn.iter().all(|times| *times > 0), "{drawn:?}");
}

/// A fault of the pilot this row found and mends (the main run, with the new calls drawn, showed
/// it): a move of a text writes files of rows again and the files it was written from go, so a
/// snapshot of an EARLIER open may end `store.moment_gone` after it, as after any compaction; the
/// pilot held such a snapshot to its moment after `MoveText` and failed ST-5 on a Store that kept
/// its word. Here a snapshot is taken, the store opened again, and a text of a file that snapshot
/// read is moved, by each way to move a text: the run holds. A snapshot of the open the move
/// runs in is held to its moment all the same.
#[test]
fn a_snapshot_of_an_earlier_open_holds_or_ends_moment_gone_after_a_move_of_texts() {
    let (whole, packed) = (PackingPlan::Whole, PackingPlan::Packed);
    let calls = [
        Call::Apply(change(vec![put(1, 0, 2)])),
        Call::Compact,
        Call::TakeSnapshot { shown: false },
        Call::Reopen { wrong_stamp_first: false },
        Call::Apply(change(vec![put(0, 0, 2), put(3, 0, 3)])),
        Call::PackUnit { step: None },
        Call::TakeSnapshot { shown: false },
        Call::Reopen { wrong_stamp_first: false },
        Call::Apply(change(vec![put(2, 0, 1)])),
        Call::MoveText { key: 1, packing: Some(packed) },
        Call::TakeSnapshot { shown: false },
        Call::Reopen { wrong_stamp_first: false },
        Call::TakeSnapshot { shown: false },
        Call::MoveTextTwo { key: 0, first: whole, second: packed, step: None },
        Call::MoveText { key: 0, packing: None },
    ];
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
}

/// The first six calls of the shrunk case. Only the current open pins the replaced file.
fn before_deferred_unlink(with_sibling: bool) -> Result<Pilot, String> {
    let mut pilot = Pilot::new(Plan::default())?;
    for call in [
        Call::Apply(change(vec![put(2, 0, 0)])),
        Call::Erase { key: 0 },
        Call::TakeSnapshot { shown: false },
        Call::CrashApply {
            change: change(vec![put(0, 2, 2)]),
            step: 3,
            proved: true,
        },
        Call::TakeSnapshot { shown: true },
    ] {
        pilot.step(&call)?;
    }
    if with_sibling {
        pilot.step(&Call::TakeSnapshot { shown: false })?;
    }
    pilot.step(&Call::MoveTextTwo {
        key: 2,
        first: PackingPlan::Packed,
        second: PackingPlan::Whole,
        step: None,
    })?;
    assert_eq!(pilot.held_snapshots_len(), 2 + usize::from(with_sibling));
    Ok(pilot)
}

#[test]
fn drop_snapshot_retires_earlier_open_snapshot_after_deferred_unlink() -> Result<(), String> {
    let mut pilot = before_deferred_unlink(false)?;
    // This clone shares the earlier snapshot's fault cell, not the current open's pin.
    let earlier = pilot.held[0].0.clone();
    let drop_pin = Call::DropSnapshot { pick: 1 };
    pilot.step(&drop_pin)?;
    if DiskEngine::chosen().keeps_pages() {
        assert_eq!(earlier.fault().map(|r| r.word), Some(words::MOMENT_GONE));
        assert!(pilot.held.is_empty());
    }

    // With a second pin, ST-5 must still read both the earlier moment and the sibling.
    let mut pinned = before_deferred_unlink(true)?;
    pinned.step(&drop_pin)?;
    assert!(matches!(
        pinned.held.as_slice(),
        [(_, _, true), (sibling, _, false)] if sibling.fault().is_none()
    ));
    Ok(())
}

#[test]
fn take_snapshot_eviction_retires_earlier_open_snapshot_after_deferred_unlink()
-> Result<(), String> {
    let mut pilot = before_deferred_unlink(false)?;
    // FIFO would evict the earlier reader first. Put the pin in the eviction slot instead.
    pilot.held.swap(0, 1);
    let take = Call::TakeSnapshot { shown: false };
    for _ in pilot.held.len()..HELD {
        pilot.step(&take)?;
    }
    assert_eq!(pilot.held_snapshots_len(), HELD);
    pilot.step(&take)?;
    if DiskEngine::chosen().keeps_pages() {
        assert_eq!(pilot.held_snapshots_len(), HELD - 1);
        assert!(pilot.held.iter().all(|(_, _, earlier)| !earlier));
    }
    Ok(())
}

/// The move into two copies and the packing of a unit with a stop after each of their seven steps,
/// then an open; a damaged first copy's read with the copy written again under the same stop; a
/// unit's wake under an armed stop, then an open; and an erase through the sleeping unit stopped
/// in its compaction. The journal holds no record when a move begins, so each stop cuts the move
/// itself: before step 6 (the switch) every body lies as it lay, from it as the move put it, and
/// every row reads the same bytes either way.
#[test]
fn a_copy_move_and_a_units_wake_stopped_after_each_step_then_an_open_hold_the_model() {
    take_tally();
    let (packed, whole) = (PackingPlan::Packed, PackingPlan::Whole);
    let two = |step| Call::MoveTextTwo { key: 0, first: whole, second: packed, step };
    let mut calls = vec![Call::Apply(change(vec![put(0, 0, 1), put(1, 0, 2)]))];
    for step in 1..=7 {
        // A third row for the unit, which the round's erase takes out again. A move writes no
        // record: from this compaction on each stop cuts the move itself.
        calls.push(Call::Apply(change(vec![put(2, 0, step as u8)])));
        calls.push(Call::Compact);
        calls.push(two(Some(step)));
        // Where the stop came before the switch the move is done now, not stopped.
        calls.push(two(None));
        calls.push(Call::ReadDamagedCopy { key: 0, step: Some(step) });
        calls.push(Call::PackUnit { step: Some(step) });
        calls.push(Call::PackUnit { step: None });
        // The store is opened after the wake: the unit sleeps when the erase comes.
        calls.push(Call::WakeUnit { key: 1, step: Some(step) });
        calls.push(Call::CrashErase { key: 2, in_compaction: true, step });
        calls.push(Call::WakeUnit { key: 0, step: None });
        // Back into their pages, for the next step.
        calls.push(Call::MoveText { key: 0, packing: None });
        calls.push(Call::MoveText { key: 1, packing: None });
        calls.push(Call::MoveText { key: 2, packing: None });
    }
    calls.push(Call::Reopen { wrong_stamp_first: false });
    run(&calls).unwrap_or_else(|e| panic!("{e}"));
    let t = take_tally();
    report("copies and a unit stopped by hand", &t, 0.0);
    if !DiskEngine::chosen().keeps_pages() {
        assert_eq!(t.text_move_crashes, 0, "{t:?}");
        return;
    }
    // By step: a move into two copies, a copy written again and a unit's packing, each cut once.
    assert_eq!(t.text_move_crashes, 21, "{t:?}");
    for step in 1..=7 {
        let after_the_switch = if step >= 6 { (2, 0) } else { (0, 2) };
        let at = (t.text_switched[step], t.text_kept[step]);
        assert_eq!(at, after_the_switch, "moves cut at step {step}: where put, where it was");
    }
    assert_eq!(t.text_alike, 0, "{t:?}");
    assert!(t.unit_wakes >= 7, "{t:?}");
}

/// Regression for the 10-call shrunk counterexample from `the_store_holds`:
/// 1. Under the pilot's normal `TINY_MEMORY`, the exact 10-call sequence passes cleanly.
/// 2. Even when the earlier open holds a 1024-byte page cache so the unlinked unit body page
///    stays cached through `s.raw_rows()`, `held_let_go` exercises `s.get(&k)` across `key_space`
///    and retires the earlier-open snapshot cleanly on `store.moment_gone`.
/// 3. A same-open snapshot (no reopen) is never retired and keeps its full moment across
///    `PackUnit` with zero `store.moment_gone`.
#[test]
fn an_earlier_open_snapshot_with_cached_body_evicted_after_pack_unit_retires_cleanly() {
    let calls = [
        Call::Apply(ChangePlan {
            expects: vec![],
            ops: vec![OpPlan::Put { key: 0, kind: 0, value: 0, place: 0 }],
        }),
        Call::ScanRange { table: 0, from: 0, to: Some(0), limit: 0, view: ScanView::Raw },
        Call::Prune(PrunePlan { later: 7, retention: 6 }),
        Call::ClearTaken { pick: 6, made_up: false },
        Call::Scrub,
        Call::PackUnit { step: None },
        Call::CrashApply {
            change: ChangePlan {
                expects: vec![],
                ops: vec![OpPlan::Put { key: 2, kind: 1, value: 2, place: 1 }],
            },
            step: 7,
            proved: false,
        },
        Call::TakeSnapshot { shown: false },
        Call::MoveTextTwo {
            key: 1,
            first: PackingPlan::Whole,
            second: PackingPlan::Whole,
            step: Some(4),
        },
        Call::PackUnit { step: None },
    ];
    // 1. Exact 10-call shrunk sequence under the pilot's default configuration.
    run(&calls).unwrap_or_else(|e| panic!("default run: {e}"));

    // 2. Exact 10-call sequence with a 1024-byte cache on the snapshot's open so the body page
    //    is actually cached before Call 10 and evicted only when `held_let_go` probes `s.get`.
    let mut cached = Pilot::new(Plan::default()).unwrap_or_else(|e| panic!("{e}"));
    for c in &calls[..7] {
        cached.step(c).unwrap_or_else(|e| panic!("cached setup: {e}"));
    }
    cached.hold_pages_under(Some(1024));
    cached.step(&calls[7]).unwrap_or_else(|e| panic!("cached snapshot: {e}"));
    if DiskEngine::chosen().keeps_pages() {
        assert!(
            cached.pages_held_count().is_some_and(|pages| pages > 0),
            "expected the 1024-byte cache to retain the body page before reopen"
        );
    }
    cached.step(&calls[8]).unwrap_or_else(|e| panic!("cached crash move: {e}"));
    assert_eq!(cached.held_snapshots_len(), 1);
    cached.step(&calls[9]).unwrap_or_else(|e| panic!("cached pack unit: {e}"));
    if DiskEngine::chosen().keeps_pages() {
        assert_eq!(
            cached.held_snapshots_len(),
            0,
            "earlier-open snapshot with unlinked body must retire cleanly after PackUnit"
        );
    }

    // 3. Same-open snapshot without reopen must stay held and keep its full moment across
    //    PackUnit with zero `store.moment_gone`.
    let same_open_calls = [
        Call::Apply(change(vec![put(0, 0, 0)])),
        Call::Scrub,
        Call::PackUnit { step: None },
        Call::Apply(change(vec![put(2, 1, 2)])),
        Call::TakeSnapshot { shown: false },
        Call::PackUnit { step: None },
        Call::MoveText { key: 0, packing: None },
    ];
    let mut same_open = Pilot::new(Plan::default()).unwrap_or_else(|e| panic!("{e}"));
    for c in &same_open_calls {
        same_open.step(c).unwrap_or_else(|e| panic!("same-open: {e}"));
    }
    assert_eq!(
        same_open.held_snapshots_len(),
        1,
        "same-open snapshot must stay held across PackUnit without retiring"
    );
}
