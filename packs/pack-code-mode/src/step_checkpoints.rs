// PORTED FROM crates/oneiron/src/code_run/replay/pending_step.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/code_run/replay/checkpoint.rs @ fc850abbb26
//! A run's steps over its journal: what a run started with (the frozen clock and seed, CMODE-I4), the checkpoint a
//! finished step leaves (FIX 6354, 14541), and a step stopped before its program ended (FIX 7703), whose program is
//! run again from the journal before any new effect. The checks are those the old codec held for these forms
//! (`crates/oneiron/src/code_run/codec/checkpoint.rs`, `codec/pending_step.rs`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The longest label of a checkpoint, in bytes.
pub const MAX_LABEL_BYTES: usize = 512;

/// The length of a run's random seed, in bytes.
pub const SEED_BYTES: usize = 32;

/// The most steps one run's row names: a ceiling on a count the program chooses.
pub const MAX_STEPS: usize = 1 << 16;

/// What a run was started with: its moment and its random seed. A program reads its clock and its random numbers
/// from these alone, so a replay sees what the first run saw (CMODE-I4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStart {
    pub frozen_unix_ms: u64,
    pub seed: [u8; SEED_BYTES],
}

/// Why a step's form is not one fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepFault {
    BadLabel,
    DuplicateStep,
    CallsEndOutsideTheJournal,
    OwnCallsPastTheJournal,
    TooManySteps,
    PendingOutsideTheJournal,
    PendingCallsOutOfOrder,
    PendingStartsBeforeItsFirstCall,
    PendingNamesNoCall,
}

/// The checkpoint a finished step leaves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepCheckpoint {
    pub step: u64,
    pub label: String,
    pub state_digest: [u8; 32],
    pub created_at_ms: u64,
    /// Where the step's calls end in the run's journal, exclusive, nested calls included (FIX 6354). A step with
    /// no call ends where it started.
    pub calls_end: u64,
    /// The step's own calls, `[start, end)` of the journal: what a fold of its program keeps (FIX 14541). A call
    /// made between two steps lies in neither.
    pub own_calls: Option<(u64, u64)>,
}

impl StepCheckpoint {
    pub fn new(step: u64, label: &str, state_digest: [u8; 32], created_at_ms: u64) -> Result<Self, StepFault> {
        check_label(label)?;
        Ok(StepCheckpoint { step, label: label.to_owned(), state_digest, created_at_ms, calls_end: 0, own_calls: None })
    }

    pub fn ending_at(mut self, calls_end: u64) -> Self {
        self.calls_end = calls_end;
        self
    }

    /// The step's own calls; an end before the start is read as the start.
    pub fn with_own_calls(mut self, start: u64, end: u64) -> Self {
        self.own_calls = Some((start, end.max(start)));
        self
    }
}

/// A label holds a word and at most [`MAX_LABEL_BYTES`].
pub fn check_label(label: &str) -> Result<(), StepFault> {
    if label.trim().is_empty() || label.len() > MAX_LABEL_BYTES {
        return Err(StepFault::BadLabel);
    }
    Ok(())
}

/// The checkpoints of a run over a journal of `calls` entries: one per step, each labelled, each ending inside the
/// journal and not before an earlier step's end; a step's own calls end inside the journal.
pub fn check_checkpoints(checkpoints: &[StepCheckpoint], calls: u64) -> Result<(), StepFault> {
    if checkpoints.len() > MAX_STEPS {
        return Err(StepFault::TooManySteps);
    }
    let mut steps = BTreeSet::new();
    let mut calls_end = 0;
    for checkpoint in checkpoints {
        if !steps.insert(checkpoint.step) {
            return Err(StepFault::DuplicateStep);
        }
        check_label(&checkpoint.label)?;
        if checkpoint.calls_end < calls_end || checkpoint.calls_end > calls {
            return Err(StepFault::CallsEndOutsideTheJournal);
        }
        calls_end = checkpoint.calls_end;
        if checkpoint.own_calls.is_some_and(|(_, end)| end > calls) {
            return Err(StepFault::OwnCallsPastTheJournal);
        }
    }
    Ok(())
}

/// A step stopped before its program ended, after every call it made had settled and its answer was kept (FIX
/// 7703). It has no checkpoint. Its program's calls are the journal's entries from `first_call` to `frontier`; a
/// program run again meets each of them in order before any call runs live.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingStep {
    pub step: u64,
    pub first_call: u64,
    /// The entries the step's own program called, in order; those between two of them are a callable's calls.
    pub program_calls: Vec<u64>,
    /// The journal's length when the step stopped. Past it, the program's calls run live.
    pub frontier: u64,
    /// The count of the run's kept results when the step stopped.
    pub results_frontier: u64,
    /// The digest of the program as stored, and of the JavaScript a TypeScript program ran as (FIX 8276).
    pub program_digest: [u8; 32],
    pub prepared_digest: Option<[u8; 32]>,
    /// The digest of the interface the program was linked to.
    pub interface_digest: [u8; 32],
    pub start: RunStart,
    /// How many times the step stopped before this stop, from zero: every stop writes a new one.
    pub stop_generation: u64,
}

/// A pending step over a journal of `calls` entries: its entries lie inside the journal, its program's calls are
/// in order inside them, the first of them opens the step, and a step with entries names at least one call.
pub fn check_pending_step(step: &PendingStep, calls: u64) -> Result<(), StepFault> {
    if step.first_call > step.frontier || step.frontier > calls {
        return Err(StepFault::PendingOutsideTheJournal);
    }
    let mut next = step.first_call;
    for &call in &step.program_calls {
        if call < next || call >= step.frontier {
            return Err(StepFault::PendingCallsOutOfOrder);
        }
        next = call.saturating_add(1);
    }
    match step.program_calls.first() {
        Some(&first) if first != step.first_call => Err(StepFault::PendingStartsBeforeItsFirstCall),
        None if step.first_call != step.frontier => Err(StepFault::PendingNamesNoCall),
        _ => Ok(()),
    }
}

/// Where the call at `position` of a pending step run again is answered from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallSource {
    /// From the journal, by the strict match.
    Journal,
    /// Live: the step's program has passed what it made before it stopped.
    Live,
}

/// The source of the call at `position` of `step` run again: the journal before its frontier, live from there.
pub fn resumed_call_source(step: &PendingStep, position: u64) -> CallSource {
    if position < step.frontier { CallSource::Journal } else { CallSource::Live }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn pending(first_call: u64, program_calls: Vec<u64>, frontier: u64) -> PendingStep {
        PendingStep {
            step: 1,
            first_call,
            program_calls,
            frontier,
            results_frontier: 0,
            program_digest: [1; 32],
            prepared_digest: None,
            interface_digest: [2; 32],
            start: RunStart { frozen_unix_ms: 5, seed: [3; SEED_BYTES] },
            stop_generation: 0,
        }
    }

    #[test]
    fn a_label_holds_a_word_and_at_most_512_bytes() {
        assert!(StepCheckpoint::new(0, "step", [0; 32], 1).is_ok());
        assert_eq!(StepCheckpoint::new(0, "  ", [0; 32], 1).err(), Some(StepFault::BadLabel));
        assert_eq!(check_label(&"x".repeat(MAX_LABEL_BYTES + 1)), Err(StepFault::BadLabel));
    }

    #[test]
    fn checkpoints_end_inside_the_journal_and_in_order_fix_6354() {
        let a = StepCheckpoint::new(0, "a", [0; 32], 1).unwrap().ending_at(2).with_own_calls(0, 2);
        let b = StepCheckpoint::new(1, "b", [0; 32], 2).unwrap().ending_at(5);
        assert_eq!(check_checkpoints(&[a.clone(), b.clone()], 5), Ok(()));
        assert_eq!(check_checkpoints(&[b.clone(), a.clone()], 5), Err(StepFault::CallsEndOutsideTheJournal));
        assert_eq!(check_checkpoints(&[a.clone(), b], 4), Err(StepFault::CallsEndOutsideTheJournal));
        assert_eq!(check_checkpoints(&[a.clone(), a.clone()], 5), Err(StepFault::DuplicateStep));
        let wide = a.with_own_calls(1, 9);
        assert_eq!(check_checkpoints(&[wide], 5), Err(StepFault::OwnCallsPastTheJournal));
    }

    #[test]
    fn a_steps_own_calls_never_end_before_they_start_fix_14541() {
        let c = StepCheckpoint::new(0, "a", [0; 32], 1).unwrap().with_own_calls(4, 2);
        assert_eq!(c.own_calls, Some((4, 4)));
    }

    #[test]
    fn a_pending_steps_calls_lie_in_order_inside_the_journal_fix_7703() {
        assert_eq!(check_pending_step(&pending(2, vec![2, 4], 6), 6), Ok(()));
        assert_eq!(check_pending_step(&pending(2, vec![2], 7), 6), Err(StepFault::PendingOutsideTheJournal));
        assert_eq!(check_pending_step(&pending(3, vec![2], 4), 6), Err(StepFault::PendingCallsOutOfOrder));
        assert_eq!(check_pending_step(&pending(2, vec![4, 3], 6), 6), Err(StepFault::PendingCallsOutOfOrder));
        assert_eq!(check_pending_step(&pending(2, vec![2, 6], 6), 6), Err(StepFault::PendingCallsOutOfOrder));
        assert_eq!(check_pending_step(&pending(2, vec![3], 6), 6), Err(StepFault::PendingStartsBeforeItsFirstCall));
        assert_eq!(check_pending_step(&pending(2, vec![], 6), 6), Err(StepFault::PendingNamesNoCall));
        assert_eq!(check_pending_step(&pending(6, vec![], 6), 6), Ok(()));
    }

    proptest! {
        // FIX 7703: a resumed step answers every call before its frontier from the journal and none after it.
        #[test]
        fn calls_before_the_frontier_come_from_the_journal(frontier in 0u64..50, position in 0u64..100) {
            let step = pending(0, if frontier == 0 { vec![] } else { vec![0] }, frontier);
            let source = resumed_call_source(&step, position);
            prop_assert_eq!(source == CallSource::Journal, position < frontier);
        }
    }
}
