use core_rows::time::{Step, StepObserver};
use proptest::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

proptest! {
    #[test]
    fn the_log_uses_the_queue_and_reply_marks_even_with_pauses_on_both_sides(
        before in 100_000u64..1_000_000,
        after in 100_000u64..1_000_000,
        gaps in prop::array::uniform13(0u64..10_000),
    ) {
        // Observer start, queue, ten more outer steps plus one read pair, end, observer end.
        let mut at = [17u64; 16];
        at[1] = at[0] + before;
        for (i, gap) in gaps.into_iter().enumerate() {
            at[i + 2] = at[i + 1] + gap;
        }
        at[15] = at[14] + after;
        let next = AtomicUsize::new(0);
        let clock = move || at[next.fetch_add(1, Ordering::Relaxed)];
        let observer = StepObserver::new(Arc::new(clock));
        let call = observer.line_read();
        for step in Step::ALL {
            call.begin(step);
            if matches!(step, Step::Admission | Step::PackBody | Step::CommitPrepare) {
                drop(call.read_span());
            }
        }
        prop_assert_eq!(call.profile_times(), None);
        call.end();
        let logged = call.profile_times().unwrap();
        let observed = call.times().unwrap();
        prop_assert_eq!(logged.whole, at[14] - at[1]);
        prop_assert_eq!(observed.whole, at[15] - at[0]);
        prop_assert_eq!(logged.steps, observed.steps);
        prop_assert_eq!(logged.steps.iter().sum::<u64>(), logged.whole);
        prop_assert_eq!(logged.of(Step::Queue), at[2] - at[1]);
        prop_assert_eq!(logged.of(Step::Reply), at[14] - at[13]);
        prop_assert_eq!(logged.reads, 1);
        prop_assert_eq!(logged.of(Step::MemoryReads), at[6] - at[5]);
        prop_assert_eq!(logged.of(Step::PackBody), (at[5] - at[4]) + (at[7] - at[6]));
    }
}

#[test]
fn a_kept_call_without_a_body_has_no_profile_even_after_end() {
    let observer = StepObserver::new(Arc::new(|| 10));
    let call = observer.line_read();
    call.keep("notes.create");
    call.begin(Step::Parse);
    call.begin(Step::Admission);
    call.begin(Step::Reply);
    call.end();
    assert_eq!(call.profile_times(), None);
}
