use core_rows::form::{decode, encode};
use core_rows::time::{GuestPhase, GuestSpan, Measured, NotMeasured, ReadKind, Step, StepObserver, StepTimes};
use proptest::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

#[test]
fn a_measurement_of_zero_and_each_reason_for_no_measurement_have_distinct_bytes() {
    use NotMeasured::*;
    let reasons = [Imported, FromBeforeThisWasKept, TheFarSideDidNotSay, NotSupportedHere, CutShort, SpannedARestart];
    let mut written = std::collections::BTreeSet::new();
    for value in reasons.map(Measured::NotMeasured).into_iter().chain([Measured::Micros(0), Measured::Micros(3_000)]) {
        let stored = encode(&value).unwrap();
        assert_eq!(decode::<Measured>(&stored), Ok(value));
        assert!(written.insert(stored));
    }
    assert_eq!(Measured::Micros(0).micros(), Some(0));
    assert_eq!(Measured::NotMeasured(CutShort).micros(), None);
}

fn script(gaps: &[u64]) -> (StepObserver, impl Fn() -> usize) {
    let mut now = 0;
    let timestamps: Vec<_> = gaps.iter().map(|gap| { now += gap; now }).collect();
    let reads = Arc::new(AtomicUsize::new(0));
    let next = reads.clone();
    let observer = StepObserver::new(Arc::new(move || timestamps[next.fetch_add(1, Relaxed)]));
    (observer, move || reads.load(Relaxed))
}

// Clock reads bracket the profile. Each memory read inside the body contributes another pair.
fn check_profile(gaps: &[u64], inside: usize) -> StepTimes {
    let (observer, reads) = script(gaps);
    let call = observer.line_read();
    for step in Step::ALL {
        call.begin(step);
        match step {
            Step::Admission | Step::CommitPrepare => assert!(call.read_span().is_none()),
            Step::PackBody => {
                for _ in 0..inside {
                    drop(call.read_span());
                }
            }
            _ => {}
        }
    }
    assert_eq!(call.profile_times(), None);
    call.end();
    let observed = call.times().unwrap();
    let logged = call.profile_times().unwrap();
    let count = 14 + 2 * inside;
    assert_eq!(reads(), count);
    assert_eq!(observed.whole, gaps[1..count].iter().sum::<u64>());
    assert_eq!(logged.whole, gaps[2..count - 1].iter().sum::<u64>());
    assert_eq!(logged.steps, observed.steps);
    assert_eq!(logged.steps.iter().sum::<u64>(), logged.whole);
    assert_eq!(logged.of(Step::Queue), gaps[2]);
    assert_eq!(logged.of(Step::Reply), gaps[count - 2]);
    let memory = (0..inside).map(|i| gaps[6 + 2 * i]).sum::<u64>();
    let body = gaps[5..=5 + 2 * inside].iter().sum::<u64>();
    assert_eq!(logged.of(Step::MemoryReads), memory);
    assert_eq!(logged.of(Step::PackBody), body - memory);
    assert_eq!(logged.reads, inside as u64);
    assert_eq!(observed.reads, logged.reads);
    observed
}

proptest! {
    #[test]
    fn the_twelve_steps_sum_to_the_span_from_line_read_to_reply_flushed_with_no_gap_or_overlap(
        inside in 0usize..24,
        gaps in prop::collection::vec(0u64..50_000, 62),
    ) {
        check_profile(&gaps, inside);
    }

    #[test]
    fn the_log_uses_the_queue_and_reply_marks_even_with_pauses_on_both_sides(
        before in 100_000u64..1_000_000,
        after in 100_000u64..1_000_000,
        gaps in prop::array::uniform13(0u64..10_000),
    ) {
        check_profile(&[&[17, before][..], &gaps, &[after]].concat(), 1);
    }
}

#[test]
fn each_interval_keeps_its_name_and_position() {
    let times = check_profile(&[100, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], 1);
    assert_eq!(times.steps, [2, 3, 4, 12, 6, 8, 9, 10, 11, 12, 13, 14]);
    assert_eq!(times.whole, 120);
    assert_eq!(times.of(Step::JournalSync), 11);
    assert_eq!(Step::ALL.map(Step::name), [
        "queue", "parse", "admission", "pack_body", "memory_reads", "commit_prepare",
        "store_build", "journal_append", "journal_sync", "publish", "receipt_view", "reply",
    ]);
    assert_eq!(GuestPhase::ALL.map(GuestPhase::name), [
        "view_call", "pack_input", "prepare", "list_verbs", "surface", "runner", "wasm_start",
        "wasm_run", "wasm_drop",
    ]);
}

#[test]
fn read_spans_and_guest_phases_count_nested_work_once() {
    use GuestPhase::*;
    let (observer, reads) = script(&[1; 64]);
    let call = observer.line_read();
    assert!(call.read_span_of(ReadKind::Words).is_none());
    drop(GuestSpan::off());
    drop(call.guest_span(Prepare));
    call.note_guest_run();
    assert_eq!(reads(), 2);
    assert_eq!(call.guest_times(), None);

    for step in Step::ALL {
        call.begin(step);
        if step != Step::PackBody {
            continue;
        }
        let words = call.read_span_of(ReadKind::Words);
        let before = reads();
        assert!(call.read_span().is_none() && call.read_span_of(ReadKind::Time).is_none());
        assert_eq!(reads(), before);
        drop(words);
        drop(call.read_span());

        assert_eq!(call.guest_times(), None);
        call.note_guest_run();
        let _view = call.guest_span(ViewCall);
        drop(call.guest_span(Prepare));
        let _runner = call.guest_span(Runner);
        for phase in [WasmStart, WasmRun, WasmDrop] {
            drop(call.guest_span(phase));
        }
    }
    assert_eq!(call.guest_times().unwrap().runs, 1);
    call.end();
    let times = call.times().unwrap();
    assert_eq!(times.by_kind, [1, 1, 0, 0, 0]);
    assert_eq!((times.of(Step::MemoryReads), times.reads), (2, 2));
    let guest = call.guest_times().unwrap();
    assert_eq!(guest.runs, 1);
    for phase in [Prepare, WasmStart, WasmRun, WasmDrop] {
        assert_eq!(guest.of(phase), 1);
    }
    assert_eq!(guest.of(Runner), 4);
    assert!(guest.of(ViewCall) > guest.of(Runner));
}

#[test]
fn phases_follow_each_other_and_a_profile_switched_off_reads_no_clock() {
    static HEAP: AtomicU64 = AtomicU64::new(0);
    let (observer, reads) = script(&[5, 7, 11, 13]);
    let observer = observer.counting_heap(|| HEAP.fetch_add(100, Relaxed));
    observer.phase_before("process", 3);
    observer.phase("files");
    observer.phase("rows");
    observer.phase_count("records", 9);
    let (phases, counts) = observer.end_phases();
    let told: Vec<_> = phases.iter().map(|p| (p.name, p.micros, p.heap)).collect();
    assert_eq!(told, [("process", 3, 0), ("files", 7, 100), ("rows", 11, 100)]);
    assert_eq!(counts, [("records", 9)]);
    assert_eq!(observer.end_phases(), (Vec::new(), Vec::new()));

    let before = reads();
    observer.switch(false, None);
    observer.phase("files");
    assert!(observer.line_read_when_on().is_none() && !observer.records("notes.find"));
    assert_eq!(observer.end_phases(), (Vec::new(), Vec::new()));
    assert_eq!(reads(), before);
    observer.switch(true, Some(["memory.search".into()].into()));
    assert!(observer.records("memory.search") && !observer.records("notes.find"));
    observer.switch(true, None);
    assert!(observer.records("notes.find"));
}

#[test]
fn a_kept_call_without_a_body_has_no_profile_even_after_end() {
    let (observer, reads) = script(&[1; 5]);
    assert!(observer.take_armed().is_none());
    let call = observer.line_read();
    observer.arm(call);
    let call = observer.take_armed().unwrap();
    assert!(observer.take_armed().is_none());
    assert_eq!(call.kept(), None);
    call.keep("notes.find");
    call.keep("notes.create");
    assert_eq!(call.kept(), Some("notes.find"));

    for step in [Step::StoreBuild, Step::Queue, Step::MemoryReads] {
        call.begin(step);
    }
    assert!(call.read_span().is_none());
    assert_eq!(reads(), 2);
    call.begin(Step::Parse);
    call.begin(Step::Parse);
    assert_eq!(reads(), 3);
    call.begin(Step::Admission);
    for step in Step::ALL {
        if step != Step::PackBody {
            call.begin(step);
        }
    }
    call.end();
    assert_eq!(reads(), 5);
    assert_eq!(call.times(), None);
    assert_eq!(call.profile_times(), None);
}
