//! The bounds of the runner join's memory and its doors at START (need G23, run J1's second pass). Each test proves
//! a promise or a door of `Bindings`, with a runner that answers every START with one import.

use super::*;
use core_base::register::Name;
use core_pack_api::ContentHash;

/// A runner whose every guest asks `code.tool.search` with its input at step 1; it counts the guests it holds.
#[derive(Default)]
struct OneImport(BTreeSet<RunnerInstance>);

impl LocalRunner for OneImport {
    fn start(
        &mut self,
        _act: [u8; 32],
        instance: RunnerInstance,
        start: &RunnerStart,
        _code: &[u8],
    ) -> RunnerStep {
        self.0.insert(instance);
        RunnerStep::Import {
            instance,
            step: 1,
            import: SEARCH,
            args: start.input.clone(),
        }
    }
    fn resume(&mut self, _act: [u8; 32], _resume: &RunnerResume) -> RunnerStep {
        RunnerStep::Done { output: Vec::new() }
    }
    fn drop_guest(&mut self, _act: [u8; 32], drop: &RunnerDrop) {
        self.0.remove(&drop.instance);
    }
}

const SEARCH: Name = Name::new("code.tool.search");
const ACT: [u8; 32] = [1; 32];

fn request(input: &[u8]) -> RunnerStart {
    RunnerStart::new(
        ContentHash::of(b"code"),
        input.to_vec(),
        Name::new("test.fence"),
        vec![SEARCH],
    )
}

fn handle(n: usize) -> [u8; 32] {
    *Id::of(Purpose::new("test.runner_slot"), &[&n.to_le_bytes()]).as_bytes()
}

/// One START on slot `n` with `input`, as `runner_call` makes it: bound, started, its step checked, the bounds kept.
fn start(bindings: &mut Bindings, local: &mut OneImport, n: usize, input: &[u8]) -> RunnerStep {
    let call = CallId::of(&[b"an act"]);
    let start = request(input);
    let step = match bindings.start(handle(n), (ACT, call), &start, &[0; 32], local) {
        Ok(instance) => local.start(ACT, instance, &start, b"code"),
        Err(diverged) => return diverged,
    };
    let step = bindings
        .slots
        .get_mut(&handle(n))
        .expect("bound")
        .after(step);
    bindings.forget_past_the_bounds(local);
    step
}

fn diverged() -> RunnerStep {
    RunnerStep::Trapped {
        word: runner::REPLAY_DIVERGED,
    }
}

/// The door at the bound: the open Gate keeps the steps of at most `MAX_RUNNER_SLOTS` slots; the slot past it forgets
/// the oldest, whose guest ends, and whose re-run's START answers `REPLAY_DIVERGED` with nothing started; a slot
/// within the bound replays as before.
#[test]
fn past_the_bound_of_slots_the_oldest_is_forgotten_and_its_rerun_diverges() {
    let (mut bindings, mut local) = (Bindings::default(), OneImport::default());
    for n in 0..MAX_RUNNER_SLOTS {
        assert!(matches!(
            start(&mut bindings, &mut local, n, b"in"),
            RunnerStep::Import { .. }
        ));
    }
    assert_eq!(
        (bindings.slots.len(), local.0.len()),
        (MAX_RUNNER_SLOTS, MAX_RUNNER_SLOTS),
        "at the bound, none is forgotten"
    );
    assert!(matches!(
        start(&mut bindings, &mut local, MAX_RUNNER_SLOTS, b"in"),
        RunnerStep::Import { .. }
    ));
    assert_eq!(
        bindings.slots.len(),
        MAX_RUNNER_SLOTS,
        "one past the bound forgets one"
    );
    assert_eq!(
        local.0.len(),
        MAX_RUNNER_SLOTS,
        "the forgotten slot's guest ended"
    );
    let held = local.0.len();
    assert_eq!(
        start(&mut bindings, &mut local, 0, b"in"),
        diverged(),
        "the oldest slot's re-run"
    );
    assert_eq!(local.0.len(), held, "nothing started for it");
    assert!(
        matches!(
            start(&mut bindings, &mut local, 1, b"in"),
            RunnerStep::Import { .. }
        ),
        "a slot within the bound replays"
    );
}

/// The door of the bound on steps: past `MAX_RUNNER_STEPS` digests in all, the oldest slot is forgotten too.
#[test]
fn past_the_bound_of_steps_the_oldest_slot_is_forgotten() {
    let (mut bindings, mut local) = (Bindings::default(), OneImport::default());
    assert!(matches!(
        start(&mut bindings, &mut local, 0, b"in"),
        RunnerStep::Import { .. }
    ));
    let slot = bindings.slots.get_mut(&handle(0)).expect("bound");
    for n in 2..=MAX_RUNNER_STEPS as u32 {
        slot.steps
            .insert(n, digest(PURPOSE_RUNNER_ASKED, &[&n.to_le_bytes()]));
    }
    assert!(
        matches!(
            start(&mut bindings, &mut local, 1, b"in"),
            RunnerStep::Import { .. }
        ),
        "one step past the bound"
    );
    assert!(!bindings.slots.contains_key(&handle(0)) && bindings.slots.contains_key(&handle(1)));
    assert_eq!(start(&mut bindings, &mut local, 0, b"in"), diverged());
}

/// A read that answered leaves no slot: nothing would ever find its commit landed. One that ended refused keeps its
/// steps for its run again, and a write that answered keeps them until its commit is found.
#[test]
fn only_a_read_that_answered_forgets_its_slots_at_its_end() {
    for (answered, kept, left) in [(true, false, 0), (false, false, 1), (true, true, 1)] {
        let (mut bindings, mut local) = (Bindings::default(), OneImport::default());
        assert!(matches!(
            start(&mut bindings, &mut local, 0, b"in"),
            RunnerStep::Import { .. }
        ));
        bindings.end_act(ACT, (answered, kept), Some(&mut local));
        assert_eq!(
            (bindings.slots.len(), local.0.len()),
            (left, 0),
            "{answered} {kept}"
        );
    }
}

/// The door of a START with another request on a slot that keeps steps: a re-run whose body builds another START
/// (an input made from a read that changed in the hold) answers `REPLAY_DIVERGED` and starts nothing; the same
/// request replays under a new instance.
#[test]
fn a_start_with_another_request_on_a_slot_with_kept_steps_diverges() {
    let (mut bindings, mut local) = (Bindings::default(), OneImport::default());
    let RunnerStep::Import {
        instance: first, ..
    } = start(&mut bindings, &mut local, 0, b"in")
    else {
        panic!("an import")
    };
    assert_eq!(start(&mut bindings, &mut local, 0, b"other"), diverged());
    assert!(
        local.0.is_empty(),
        "the guest left waiting ended, and nothing started"
    );
    let RunnerStep::Import { instance, .. } = start(&mut bindings, &mut local, 0, b"in") else {
        panic!("the same request replays")
    };
    assert_ne!(instance, first);
}

/// An act runs again at a later time: the guest that replays the steps a slot keeps is told what the one that asked them
/// was told, and a slot that keeps none tells its guest what this START says.
#[test]
fn a_replay_is_told_what_its_steps_were_asked_under() {
    let said = |n: u8| RunValues {
        unix_ms: n.into(),
        seed: [n; 32],
    };
    let (mut bindings, mut local) = (Bindings::default(), OneImport::default());
    start(&mut bindings, &mut local, 0, b"in");
    let slot = bindings.slots.get_mut(&handle(0)).expect("bound");
    let asked = std::mem::take(&mut slot.steps);
    assert_eq!([slot.told(said(1)), slot.told(said(2))], [said(1), said(2)]);
    slot.steps = asked;
    assert_eq!(slot.told(said(3)), said(2));
}

// Guards against untrusted guest code receiving a host import it was never granted.
#[test]
fn an_import_the_start_does_not_name_ends_the_guest() {
    let (mut bindings, mut local) = (Bindings::default(), OneImport::default());
    let RunnerStep::Import { instance, .. } = start(&mut bindings, &mut local, 0, b"in") else {
        panic!("an import")
    };
    let slot = bindings.slots.get_mut(&handle(0)).expect("bound");
    let unnamed = RunnerStep::Import {
        instance,
        step: 2,
        import: Name::new("code.tool.write"),
        args: Vec::new(),
    };
    assert_eq!(
        slot.after(unnamed),
        RunnerStep::Trapped {
            word: runner::IMPORT_NOT_NAMED
        }
    );
    assert_eq!(slot.waits, Some(1), "the step it waited on is unchanged");
}
