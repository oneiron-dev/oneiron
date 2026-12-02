// PORTED FROM crates/oneiron/src/engine_executor/continuation.rs @ fc850abbb26 (where a continuation starts, its words)
//! Where an owner-approved continuation of a failed run starts, and the words that refuse one.
//!
//! A continuation starts before the model call of a step of the failed run: the step of its latest captured start
//! (by lease generation, then step), else the number of closed steps. When a call after that start may have made an
//! effect, or a write past it may have run (FIX 4199), and the failed step was closed, it starts after the failed
//! step instead, so the calls that settled are never made again (FIX 3694). Whether a call may have made an effect
//! is asked of the rows by the spine; the note's text and its turn are in [`crate::model_request`].

/// Why a continuation cannot be written or forked: the stable codes the card's apply door shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinuationRefusal {
    /// No start for the step, or that start no longer proves the run's row.
    NoCheckpoint,
    /// The failing step made effects after the cut, or a write past it may have run.
    EffectTail,
    /// The failed try, the run or its steps are not there; or the successor carries no continuation.
    SourceMissing,
    /// The successor already holds another continuation, or its run is another one's.
    Occupied,
}

impl ContinuationRefusal {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoCheckpoint => "continuation_no_checkpoint",
            Self::EffectTail => "continuation_effect_tail",
            Self::SourceMissing => "continuation_source_missing",
            Self::Occupied => "continuation_occupied",
        }
    }
}

/// A captured start of a step of the failed run: the lease generation it was captured under, and the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapturedStart {
    pub lease_generation: u32,
    pub step: u64,
}

/// The latest captured start: by lease generation, then by step.
#[must_use]
pub fn latest_start(starts: &[CapturedStart]) -> Option<CapturedStart> {
    starts.iter().copied().max_by_key(|start| (start.lease_generation, start.step))
}

/// Whether the spine must ask if a call after `latest` may have made an effect: only when steps past it closed.
#[must_use]
pub fn effect_check_needed(latest: Option<CapturedStart>, closed_steps: u64) -> bool {
    latest.is_some_and(|start| closed_steps > start.step)
}

/// The step a continuation starts at: the latest start's step, unless an effect may follow it (then the number of
/// closed steps, the cut after the failed step); with no start, the number of closed steps (0 with no steps).
#[must_use]
pub fn continuation_step(latest: Option<CapturedStart>, closed_steps: u64, effect_after_latest: bool) -> u64 {
    match latest {
        Some(start) if !effect_after_latest => start.step,
        _ => closed_steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn start(lease_generation: u32, step: u64) -> CapturedStart {
        CapturedStart { lease_generation, step }
    }

    #[test]
    fn the_latest_start_is_by_lease_generation_then_step() {
        assert_eq!(latest_start(&[start(1, 9), start(2, 3), start(2, 1)]), Some(start(2, 3)));
        assert_eq!(latest_start(&[]), None);
    }

    #[test]
    fn a_continuation_starts_at_the_latest_start_unless_an_effect_may_follow_it_fix_4199() {
        let latest = Some(start(1, 3));
        assert!(effect_check_needed(latest, 4));
        assert!(!effect_check_needed(latest, 3), "no closed step past the start: nothing to ask");
        assert!(!effect_check_needed(None, 4));
        assert_eq!(continuation_step(latest, 4, false), 3);
        assert_eq!(continuation_step(latest, 4, true), 4, "the cut after the failed step: no settled call again");
        assert_eq!(continuation_step(None, 4, false), 4);
        assert_eq!(continuation_step(None, 0, false), 0);
    }

    #[test]
    fn the_refusal_codes_are_the_old_words() {
        let codes = [
            ContinuationRefusal::NoCheckpoint,
            ContinuationRefusal::EffectTail,
            ContinuationRefusal::SourceMissing,
            ContinuationRefusal::Occupied,
        ]
        .map(ContinuationRefusal::code);
        assert_eq!(codes, ["continuation_no_checkpoint", "continuation_effect_tail", "continuation_source_missing", "continuation_occupied"]);
    }
}
