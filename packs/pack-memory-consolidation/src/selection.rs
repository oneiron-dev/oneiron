// PORTED FROM crates/oneiron/src/dreamer_consolidation/selection.rs @ fc850abbb26
//! Which candidates a round works first, by numbers only (no verdict). A candidate younger than the soak, or
//! with fewer sources than the minimum, is held and named; the rest are ordered by strength first, the cheap
//! fan-in rank second, the claim's id last.

use crate::strength::{StrengthRefusal, StrengthSignals, StrengthWeights, strength_score};
use core_pack_api::rows::memory::ClaimId;

/// Ceiling of candidates in one call (a caller chooses it); the sort is `n log n`.
pub const CANDIDATES_AT_MOST: usize = 65_536;

#[derive(Clone, Debug, PartialEq)]
pub struct SelectionCandidate {
    pub claim: ClaimId,
    pub first_seen_ms: u64,
    pub evidence_count: u64,
    pub fan_in: u64,
    pub new_refs: u64,
    pub signals: StrengthSignals,
}

/// Why a candidate waits: younger than `consolidate.soak_ms`, or under `consolidate.min_sources`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionHold {
    Soak,
    EvidenceCount,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectionPlan {
    /// Strength first, fan-in rank second, id last.
    pub ready: Vec<ClaimId>,
    /// Ascending by id.
    pub held: Vec<(ClaimId, SelectionHold)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionRefusal {
    /// Every candidate's score is made first, so one bad signal or bad weights refuse the whole call.
    Strength(StrengthRefusal),
    TooManyCandidates { at_most: usize },
}

/// Plans one round's order at `now_ms`. A candidate first seen after `now_ms` is held for its soak.
pub fn select_candidates(
    candidates: &[SelectionCandidate],
    now_ms: u64,
    soak_ms: u64,
    evidence_minimum: u64,
    weights: &StrengthWeights,
) -> Result<SelectionPlan, SelectionRefusal> {
    if candidates.len() > CANDIDATES_AT_MOST {
        return Err(SelectionRefusal::TooManyCandidates { at_most: CANDIDATES_AT_MOST });
    }
    let mut ready = Vec::new();
    let mut held = Vec::new();
    for c in candidates {
        let score = strength_score(c.signals, weights).map_err(SelectionRefusal::Strength)?;
        if now_ms < c.first_seen_ms || now_ms - c.first_seen_ms < soak_ms {
            held.push((c.claim, SelectionHold::Soak));
        } else if c.evidence_count < evidence_minimum {
            held.push((c.claim, SelectionHold::EvidenceCount));
        } else {
            let rank = u128::from(c.fan_in) * (1 + u128::from(c.new_refs));
            ready.push((c.claim, score, rank));
        }
    }
    ready.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.2.cmp(&a.2)).then_with(|| a.0.cmp(&b.0)));
    held.sort_by_key(|h| h.0);
    Ok(SelectionPlan { ready: ready.into_iter().map(|r| r.0).collect(), held })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(seed: u8, first_seen_ms: u64, evidence_count: u64, fan_in: u64, type_prior: f64) -> SelectionCandidate {
        let signals = StrengthSignals { type_prior, frequency: 0.0, recency: 0.0, diversity: 0.0 };
        SelectionCandidate { claim: ClaimId::of(&[&[seed]]), first_seen_ms, evidence_count, fan_in, new_refs: 0, signals }
    }

    /// Held before ready: the soak first, then the evidence minimum; ready ones by strength, then fan-in,
    /// then id.
    #[test]
    fn a_young_or_thin_candidate_is_held_and_named_and_the_rest_ordered_by_strength_then_fan_in() {
        let set = [
            candidate(1, 95, 5, 0, 0.9),
            candidate(2, 0, 0, 0, 0.9),
            candidate(3, 0, 5, 1, 0.2),
            candidate(4, 0, 5, 9, 0.2),
            candidate(5, 0, 5, 0, 0.8),
        ];
        let plan = select_candidates(&set, 100, 10, 1, &StrengthWeights::default()).unwrap();
        assert_eq!(plan.ready, vec![set[4].claim, set[3].claim, set[2].claim]);
        let mut held = vec![(set[0].claim, SelectionHold::Soak), (set[1].claim, SelectionHold::EvidenceCount)];
        held.sort_by_key(|h| h.0);
        assert_eq!(plan.held, held);
        let future = select_candidates(&[candidate(6, 101, 5, 0, 0.5)], 100, 0, 1, &StrengthWeights::default()).unwrap();
        assert_eq!(future.held, vec![(ClaimId::of(&[&[6]]), SelectionHold::Soak)]);
    }

    #[test]
    fn one_bad_signal_refuses_the_whole_plan_even_when_held() {
        let bad = candidate(1, 1_000, 0, 0, 2.0);
        assert_eq!(
            select_candidates(&[bad], 0, 10, 1, &StrengthWeights::default()),
            Err(SelectionRefusal::Strength(StrengthRefusal::SignalOutsideUnit))
        );
    }
}
