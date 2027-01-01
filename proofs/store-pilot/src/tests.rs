//! Replay crash schedules and minimized counterexamples against both disk engines.

use crate::calls::Call::*;
use crate::calls::OpPlan::{Delete, DropBlob, Owe, UseBlob, UseBlobFor};
use crate::calls::PackingPlan::{Packed, Whole};
use crate::calls::PairsPlan::{MemoryWithFolder, One, Two};
use crate::calls::{Call, ChangePlan, OpPlan, PairsPlan, Plan, PrunePlan, ScanView, Source, Target};
use crate::model::Break;
use crate::pilot::{DiskEngine, HELD, Pilot, Tally, take_tally};
use crate::runs::{CASES_BEFORE_MERGE, LARGE_FILE_CASES_BEFORE_MERGE, config, mix, report};
use core_rows::store::words;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, RngSeed, TestRunner};

const RAW: Call = TakeSnapshot { shown: false };
const REOPEN: Call = Reopen { wrong_stamp_first: false };
const PACK: Call = PackUnit { step: None };
const SHAPES: [PairsPlan; 3] = [One(Packed), Two(Whole, Packed), MemoryWithFolder(Packed, Whole)];

fn replay(calls: &[Call], broken: Option<Break>) -> Result<Pilot, String> {
    let mut pilot = Pilot::new(Plan { broken })?;
    for call in calls {
        pilot.step(call)?;
    }
    Ok(pilot)
}

fn run(calls: &[Call]) -> Tally {
    take_tally();
    replay(calls, None).unwrap_or_else(|e| panic!("{e}"));
    take_tally()
}

fn put(key: usize, kind: usize, value: u8) -> OpPlan {
    OpPlan::Put { key, kind, value, place: 0 }
}

fn change(ops: impl Into<Vec<OpPlan>>) -> ChangePlan {
    ChangePlan { expects: vec![], ops: ops.into() }
}

fn apply(ops: impl Into<Vec<OpPlan>>) -> Call {
    Apply(change(ops))
}

fn bind_first_blob(value: u8) -> Call {
    apply([put(0, 0, value), UseBlobFor { key: 0, blob: 0 }])
}

fn detect(calls: &[Call], broken: Break, reason: &str) {
    run(calls);
    let Err(error) = replay(calls, Some(broken)) else { panic!("missed {broken:?}") };
    assert!(error.contains(reason), "{broken:?}: {error}");
}

#[test]
fn the_run_catches_a_model_that_clears_a_marker_with_any_token() {
    let calls = [
        apply([Owe { work: 0, key: 0 }]),
        TakeMarker { pick: 0 },
        ClearTaken { pick: 0, made_up: true },
    ];
    detect(&calls, Break::ClearIgnoresTheToken, "store.marker_not_yours");
}

#[test]
fn the_run_catches_a_model_that_lets_a_cursor_move_back() {
    let calls = [
        apply([put(0, 0, 1)]),
        Acknowledge { reader: 0, to: Target::Last },
        Acknowledge { reader: 0, to: Target::Back(1) },
    ];
    detect(&calls, Break::CursorMayMoveBack, "store.cursor_back");
}

#[test]
fn the_run_catches_a_model_whose_delete_tells_the_feed_nothing() {
    let calls = [apply([put(0, 0, 1)]), apply([Delete { key: 0 }])];
    detect(&calls, Break::DeleteTellsTheFeedNothing, "ST-2/ST-8: the feed kept");
}

#[test]
fn the_store_holds() {
    mix::<false>("store pilot", config(CASES_BEFORE_MERGE));
}

#[test]
fn the_large_file_mix_holds_the_model() {
    mix::<true>("store pilot large files", config(LARGE_FILE_CASES_BEFORE_MERGE));
}

#[test]
fn a_move_of_a_large_file_is_a_call_of_the_pilot() {
    let fixed = Config { rng_seed: RngSeed::Fixed(52), ..config(CASES_BEFORE_MERGE) };
    let t = mix::<false>("moves of the generator", fixed);
    assert!(t.move_calls > 0, "{t:?}");
}

#[test]
fn every_call_by_hand_and_a_crash_after_each_step() {
    let mut calls = vec![
        SetKinds { known: 0b011 },
        Resync { reader: 0, from: Source::Fresh },
        Resync { reader: 1, from: Source::Fresh },
        StageBlob { blob: 0 },
        apply([put(0, 0, 1), Owe { work: 0, key: 0 }, UseBlob { blob: 0 }]),
        TakeMarker { pick: 0 },
        RAW,
        apply([put(0, 0, 2), Owe { work: 0, key: 0 }]),
        ClearTaken { pick: 0, made_up: false },
        TakeMarker { pick: 0 },
        ClearTaken { pick: 1, made_up: false },
        ApplyProved(change([put(1, 2, 3), put(3, 1, 4), put(3, 1, 5), Delete { key: 1 }])),
        ScanRange { table: 0, from: 1, to: Some(5), limit: 2, view: ScanView::Shown },
        ScanRange { table: 0, from: 0, to: None, limit: 4, view: ScanView::Held(0) },
        ReadFeed { reader: 0, limit: 1, then_acknowledge: true },
        Acknowledge { reader: 0, to: Target::Back(1) },
        Acknowledge { reader: 0, to: Target::Ahead(0) },
        apply([put(2, 1, 6)]),
        apply([put(2, 2, 7)]),
        Compact,
        Prune(PrunePlan { later: 30, retention: 2 }),
        ReadFeed { reader: 1, limit: 5, then_acknowledge: false },
        Resync { reader: 1, from: Source::Held(0) },
        Resync { reader: 1, from: Source::Fresh },
        SetKinds { known: 0b111 },
        ReadFeed { reader: 0, limit: 5, then_acknowledge: true },
        Resync { reader: 0, from: Source::Fresh },
        CompactWhenLarger { limit: u64::MAX, crash_step: Some(3) },
        CompactWhenLarger { limit: 0, crash_step: None },
        SecondOpen,
        Reopen { wrong_stamp_first: true },
        TakeSnapshot { shown: true },
    ];
    for step in 1..=7 {
        for proved in [false, true] {
            let change = change([
                put(2, 0, step as u8), Delete { key: 0 }, Owe { work: 1, key: 2 }, DropBlob { blob: 0 },
            ]);
            calls.push(apply([UseBlob { blob: 0 }]));
            calls.push(CrashApply { change, step, proved });
        }
        calls.push(apply([put(1, 0, step as u8)]));
        calls.push(CrashCompact { step });
    }
    calls.extend([
        CrashSetKinds { known: 0b001, step: 5 },
        CrashSetKinds { known: 0b011, step: 7 },
        CrashPrune { prune: PrunePlan { later: 100, retention: 0 }, step: 2 },
        REOPEN,
    ]);
    let t = run(&calls);
    report("by hand", &t, 0.0);
    let from = DiskEngine::chosen().lands_from_commit_step();
    for step in 1..=7 {
        let commit = (t.crash_landed[step] > 0, t.crash_lost[step] > 0);
        let compact = (t.compaction_switched[step] > 0, t.compaction_kept[step] > 0);
        assert_eq!(commit, (step >= from, step < from), "commit step {step}: {t:?}");
        assert_eq!(compact, (step >= 6, step < 6), "compaction step {step}: {t:?}");
    }
    assert!(t.proofs >= 1 && t.no_proof_at_crash == 7 && t.kind_changes >= 2 && t.shown_changes >= 2, "{t:?}");
    assert!(t.armed_not_reached >= 2, "{t:?}");
}

// The journal switches to the new copy list when the fresh log lands at step six.
fn two_moves_per_step(switched: [u64; 8], kept: [u64; 8]) {
    assert_eq!(&switched[1..], &[0, 0, 0, 0, 0, 2, 2]);
    assert_eq!(&kept[1..], &[2, 2, 2, 2, 2, 0, 0]);
}

#[test]
fn a_move_stopped_after_each_of_its_steps_then_an_open_holds_the_model() {
    let mut calls = vec![
        StageBlob { blob: 0 },
        StageBlob { blob: 1 },
        apply([put(0, 0, 1), UseBlob { blob: 0 }, UseBlobFor { key: 0, blob: 1 }]),
        Compact,
    ];
    for step in 1..=7 {
        for blob in 0..2 {
            calls.push(CrashMoveLarge { blob, pairs: SHAPES[(step + blob) % SHAPES.len()], step });
        }
    }
    calls.push(REOPEN);
    let t = run(&calls);
    report("moves stopped by hand", &t, 0.0);
    if DiskEngine::chosen().keeps_pages() {
        assert_eq!(t.move_crashes, 14, "{t:?}");
        two_moves_per_step(t.move_switched, t.move_kept);
    } else {
        assert_eq!((t.move_crashes, t.armed_not_reached), (0, 14), "{t:?}");
    }
}

// 8f43f7f8a0 lost the sole copy of a restaged blob when no new head followed the drop.
#[test]
fn the_five_steps_of_finding_one_hold_as_a_named_case() {
    let t = run(&[
        StageBlob { blob: 0 },
        apply([UseBlob { blob: 0 }]),
        MoveLarge { blob: 0, pairs: One(Packed) },
        apply([DropBlob { blob: 0 }]),
        StageBlob { blob: 0 },
        apply([UseBlob { blob: 0 }]),
        REOPEN,
    ]);
    assert_eq!(t.moves, u64::from(DiskEngine::chosen().keeps_pages()), "{t:?}");
}

#[test]
fn the_list_in_memory_equals_the_head_on_the_disk_after_every_call_and_open() {
    let calls = [
        StageBlob { blob: 0 },
        StageBlob { blob: 1 },
        apply([
            put(0, 0, 1), UseBlobFor { key: 0, blob: 0 },
            put(1, 0, 2), UseBlobFor { key: 1, blob: 1 },
        ]),
        MoveLarge { blob: 0, pairs: One(Packed) },
        MoveLarge { blob: 1, pairs: MemoryWithFolder(Whole, Packed) },
        REOPEN,
        apply([Delete { key: 0 }]),
        REOPEN,
        StageBlob { blob: 0 },
        bind_first_blob(3),
        MoveLarge { blob: 0, pairs: Two(Whole, Packed) },
        CrashApply { change: change([Delete { key: 0 }]), step: 5, proved: false },
        StageBlob { blob: 1 },
        apply([Delete { key: 1 }]),
        Scrub,
        REOPEN,
        StageBlob { blob: 0 },
        bind_first_blob(4),
        MoveLarge { blob: 0, pairs: One(Packed) },
        Erase { key: 0 },
        REOPEN,
    ];
    let t = run(&calls);
    if DiskEngine::chosen().keeps_pages() {
        assert!(t.moves >= 4 && t.erases == 1 && t.reopens >= 5, "{t:?}");
        #[cfg(feature = "one-list")]
        assert!(t.one_list_checks >= calls.len() as u64, "{t:?}");
    }
}

#[test]
fn finding_ones_twin_through_the_sweep_holds_as_a_named_case() {
    let deletion = change([Delete { key: 0 }]);
    for delete in [
        vec![Apply(deletion.clone()), REOPEN],
        // Step 6 publishes the delete. Reopening after the crash must sweep the old file.
        vec![CrashApply { change: deletion, step: 6, proved: false }],
    ] {
        let mut calls = vec![
            StageBlob { blob: 0 },
            bind_first_blob(1),
            MoveLarge { blob: 0, pairs: One(Packed) },
        ];
        calls.extend(delete);
        calls.extend([StageBlob { blob: 0 }, bind_first_blob(2), REOPEN]);
        let t = run(&calls);
        assert_eq!(t.moves, u64::from(DiskEngine::chosen().keeps_pages()), "{t:?}");
    }
}

#[test]
fn an_erase_that_says_done_left_no_copy_under_a_stop_at_each_step() {
    let mut calls = Vec::new();
    for in_compaction in [false, true] {
        for step in 1..=7 {
            calls.extend([
                StageBlob { blob: 0 },
                bind_first_blob(step as u8),
                Compact,
                apply([put(0, 0, (step + 1) as u8)]),
                MoveLarge { blob: 0, pairs: SHAPES[step % SHAPES.len()] },
                CrashErase { key: 0, in_compaction, step },
                Erase { key: 0 },
            ]);
        }
    }
    let t = run(&calls);
    report("erase stopped by hand", &t, 0.0);
    assert_eq!((t.erases, t.erase_commit_crashes, t.erase_compaction_crashes), (14, 7, 7), "{t:?}");
}

fn draws(n: usize) -> impl Iterator<Item = Call> {
    let mut runner = TestRunner::deterministic();
    let strategy = crate::calls::call();
    (0..n).map(move |_| strategy.new_tree(&mut runner).expect("a call is drawn").current())
}

#[test]
fn a_long_texts_move_is_a_call_of_the_pilot() {
    let (packed, whole) = (Some(Packed), Some(Whole));
    let t = run(&[
        apply([put(0, 0, 1), put(1, 0, 2), put(2, 0, 3)]),
        MoveText { key: 0, packing: packed },
        REOPEN,
        apply([put(1, 0, 4)]),
        MoveText { key: 1, packing: whole },
        MoveText { key: 2, packing: packed },
        MoveText { key: 0, packing: whole },
        MoveText { key: 0, packing: whole },
        MoveText { key: 3, packing: packed },
        Compact,
        Scrub,
        MoveText { key: 1, packing: None },
        apply([put(0, 0, 5)]),
        Erase { key: 2 },
        Scrub,
        REOPEN,
    ]);
    report("a text moved by hand", &t, 0.0);
    let moved = if DiskEngine::chosen().keeps_pages() { 5 } else { 0 };
    assert_eq!((t.text_move_calls, t.text_moves), (7, moved), "{t:?}");

    let mut drawn = [0; 2];
    for call in draws(2000) {
        match call {
            MoveText { .. } => drawn[0] += 1,
            CrashMoveText { .. } => drawn[1] += 1,
            _ => {}
        }
    }
    assert!(drawn.iter().all(|times| *times > 0), "{drawn:?}");
}

#[test]
fn a_text_move_stopped_after_each_of_its_steps_then_an_open_holds_the_model() {
    let mut calls = vec![apply([put(0, 0, 1), put(1, 0, 2)]), Compact];
    for step in 1..=7 {
        for packing in [Some([Packed, Whole][step % 2]), None] {
            calls.push(CrashMoveText { key: 0, packing, step });
            calls.push(MoveText { key: 0, packing });
        }
    }
    calls.push(REOPEN);
    let t = run(&calls);
    report("text moves stopped by hand", &t, 0.0);
    if DiskEngine::chosen().keeps_pages() {
        two_moves_per_step(t.text_switched, t.text_kept);
        assert_eq!((t.text_move_crashes, t.text_moves), (14, 10), "{t:?}");
    } else {
        assert_eq!((t.text_move_crashes, t.armed_not_reached), (0, 14), "{t:?}");
    }
}

#[test]
fn two_copies_and_a_cold_unit_are_calls_of_the_pilot() {
    let two = |key, first, second| MoveTextTwo { key, first, second, step: None };
    let t = run(&[
        apply([put(0, 0, 1), put(1, 0, 2), put(2, 0, 3)]),
        two(0, Whole, Packed),
        two(0, Whole, Packed),
        REOPEN,
        ReadDamagedCopy { key: 0, step: None },
        ReadDamagedCopy { key: 2, step: None },
        two(1, Packed, Packed),
        Erase { key: 1 },
        PACK,
        PACK,
        REOPEN,
        WakeUnit { key: 2, step: None },
        apply([put(3, 0, 4)]),
        PACK,
        REOPEN,
        Erase { key: 0 },
        Scrub,
        WakeUnit { key: 2, step: None },
        REOPEN,
    ]);
    report("two copies and a cold unit by hand", &t, 0.0);
    if !DiskEngine::chosen().keeps_pages() {
        assert_eq!((t.text_move_calls, t.text_moves), (6, 0), "{t:?}");
        return;
    }
    assert_eq!((t.text_move_calls, t.text_moves), (7, 8), "{t:?}");
    // The first body read already loaded the only piece.
    assert_eq!((t.unit_wakes, t.unit_pieces_woken), (2, 0), "{t:?}");

    let mut drawn = [0u32; 8];
    for call in draws(4000) {
        let (base, step) = match call {
            MoveTextTwo { step, .. } => (0, step),
            ReadDamagedCopy { step, .. } => (2, step),
            PackUnit { step } => (4, step),
            WakeUnit { step, .. } => (6, step),
            _ => continue,
        };
        drawn[base + usize::from(step.is_some())] += 1;
    }
    assert!(drawn.iter().all(|times| *times > 0), "{drawn:?}");
}

#[test]
fn a_copy_move_and_a_units_wake_stopped_after_each_step_then_an_open_hold_the_model() {
    let two = |step| MoveTextTwo { key: 0, first: Whole, second: Packed, step };
    let mut calls = vec![apply([put(0, 0, 1), put(1, 0, 2)])];
    for step in 1..=7 {
        calls.extend([
            apply([put(2, 0, step as u8)]),
            Compact,
            two(Some(step)),
            two(None),
            ReadDamagedCopy { key: 0, step: Some(step) },
            PackUnit { step: Some(step) },
            PACK,
            WakeUnit { key: 1, step: Some(step) },
            CrashErase { key: 2, in_compaction: true, step },
            WakeUnit { key: 0, step: None },
        ]);
        calls.extend((0..3).map(|key| MoveText { key, packing: None }));
    }
    calls.push(REOPEN);
    let t = run(&calls);
    report("copies and a unit stopped by hand", &t, 0.0);
    if DiskEngine::chosen().keeps_pages() {
        assert_eq!((t.text_move_crashes, t.text_alike), (21, 0), "{t:?}");
        two_moves_per_step(t.text_switched, t.text_kept);
        assert!(t.unit_wakes >= 7, "{t:?}");
    } else {
        assert_eq!(t.text_move_crashes, 0, "{t:?}");
    }
}

#[test]
fn a_snapshot_of_an_earlier_open_holds_or_ends_moment_gone_after_a_move_of_texts() {
    run(&[
        apply([put(1, 0, 2)]),
        Compact,
        RAW,
        REOPEN,
        apply([put(0, 0, 2), put(3, 0, 3)]),
        PACK,
        RAW,
        REOPEN,
        apply([put(2, 0, 1)]),
        MoveText { key: 1, packing: Some(Packed) },
        RAW,
        REOPEN,
        RAW,
        MoveTextTwo { key: 0, first: Whole, second: Packed, step: None },
        MoveText { key: 0, packing: None },
    ]);
}

// Only the current open pins the replaced file.
fn before_deferred_unlink(with_sibling: bool) -> Result<Pilot, String> {
    let mut pilot = replay(&[
        apply([put(2, 0, 0)]),
        Erase { key: 0 },
        RAW,
        CrashApply { change: change([put(0, 2, 2)]), step: 3, proved: true },
        TakeSnapshot { shown: true },
    ], None)?;
    if with_sibling {
        pilot.step(&RAW)?;
    }
    pilot.step(&MoveTextTwo { key: 2, first: Packed, second: Whole, step: None })?;
    assert_eq!(pilot.held.len(), 2 + usize::from(with_sibling));
    Ok(pilot)
}

#[test]
fn drop_snapshot_retires_earlier_open_snapshot_after_deferred_unlink() -> Result<(), String> {
    let mut pilot = before_deferred_unlink(false)?;
    // This clone shares the earlier snapshot's fault cell, not the current open's pin.
    let earlier = pilot.held[0].0.clone();
    let drop_pin = DropSnapshot { pick: 1 };
    pilot.step(&drop_pin)?;
    if DiskEngine::chosen().keeps_pages() {
        assert_eq!(earlier.fault().map(|r| r.word), Some(words::MOMENT_GONE));
        assert!(pilot.held.is_empty());
    }

    let mut pinned = before_deferred_unlink(true)?;
    pinned.step(&drop_pin)?;
    assert!(matches!(
        pinned.held.as_slice(),
        [(_, _, true), (sibling, _, false)] if sibling.fault().is_none()
    ));
    Ok(())
}

#[test]
fn take_snapshot_eviction_retires_earlier_open_snapshot_after_deferred_unlink() -> Result<(), String> {
    let mut pilot = before_deferred_unlink(false)?;
    // FIFO normally evicts the earlier reader first. Evict the pin instead.
    pilot.held.swap(0, 1);
    for _ in pilot.held.len()..HELD {
        pilot.step(&RAW)?;
    }
    assert_eq!(pilot.held.len(), HELD);
    pilot.step(&RAW)?;
    if DiskEngine::chosen().keeps_pages() {
        assert_eq!(pilot.held.len(), HELD - 1);
        assert!(pilot.held.iter().all(|(_, _, earlier)| !earlier));
    }
    Ok(())
}

#[test]
fn an_earlier_open_snapshot_with_cached_body_evicted_after_pack_unit_retires_cleanly() -> Result<(), String> {
    let calls = [
        apply([put(0, 0, 0)]),
        ScanRange { table: 0, from: 0, to: Some(0), limit: 0, view: ScanView::Raw },
        Prune(PrunePlan { later: 7, retention: 6 }),
        ClearTaken { pick: 6, made_up: false },
        Scrub,
        PACK,
        CrashApply {
            change: change([OpPlan::Put { key: 2, kind: 1, value: 2, place: 1 }]),
            step: 7,
            proved: false,
        },
        RAW,
        MoveTextTwo { key: 1, first: Whole, second: Whole, step: Some(4) },
        PACK,
    ];
    run(&calls);

    // Replaying with a cached page delays the missing-file fault until a keyed read.
    let [setup @ .., snapshot, interrupted, pack] = &calls;
    let mut cached = replay(setup, None)?;
    cached.hold_pages_under(Some(1024));
    cached.step(snapshot)?;
    let pages = DiskEngine::chosen().keeps_pages();
    if pages {
        assert!(cached.pages_held_count().is_some_and(|n| n > 0));
    }
    cached.step(interrupted)?;
    assert_eq!(cached.held.len(), 1);
    cached.step(pack)?;
    if pages {
        assert!(cached.held.is_empty());
    }

    let same = replay(&[
        apply([put(0, 0, 0)]),
        Scrub,
        PACK,
        apply([put(2, 1, 2)]),
        RAW,
        PACK,
        MoveText { key: 0, packing: None },
    ], None)?;
    assert_eq!(same.held.len(), 1);
    Ok(())
}
