// PORTED FROM crates/oneiron/src/claim/demotion.rs @ fc850abbb26
// (the rungs of lines 43 to 248, with `decay_transition` of
// crates/oneiron-store/src/write_envelope/claim_body/source_trust.rs, FIX 22387)
//! The ladder of demotion: the least force first. A decay lowers the weight of the claim's edge to its
//! subject; a weakening lowers its confidence (Memory writes it as a replacement); a stale mark flags it.
//! Rungs only move forward. This module says which rung a lever reaches, or why it may not.

/// The rung a claim stands on after a demotion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum DemotionRung {
    Decayed,
    Weakened,
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DemotionLever {
    /// A new weight of the claim's edge to its subject.
    Decay { new_weight: f32 },
    /// A new confidence: written by Memory as a replacement at the lower confidence.
    Weaken { new_confidence: f32 },
    MarkStale,
}

/// What the ladder reads of the claim: its rung, the weight of its edge to its subject, its confidence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DemotionState {
    pub rung: Option<DemotionRung>,
    pub weight: f32,
    pub confidence: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemotionRefusal {
    /// A decay's weight is not a finite value in `[0, 1]`.
    InvalidWeight,
    /// A decay after a weakening or a stale mark: decay is the first rung.
    OutOfOrder,
    /// A decay's weight is not strictly below the current one (an equal one changes nothing; a current
    /// weight that is not a number orders below nothing).
    NotLower,
    /// A confidence that is not a finite value in `[0, 1]`.
    InvalidConfidence,
    /// A weakening needs a decayed (or already weakened) claim.
    WeakenBeforeDecay,
    /// A weakening may not raise the confidence (an equal one is taken).
    ConfidenceIncrease,
    AlreadyStale,
}

/// The rung `lever` brings the claim to, checked in the old door's order: the value's range first, then the
/// rung order, then the comparison with the current value.
pub fn demotion_rung_after(state: DemotionState, lever: DemotionLever) -> Result<DemotionRung, DemotionRefusal> {
    let unit = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
    match lever {
        DemotionLever::Decay { new_weight } => {
            if !unit(new_weight) {
                return Err(DemotionRefusal::InvalidWeight);
            }
            if matches!(state.rung, Some(DemotionRung::Weakened | DemotionRung::Stale)) {
                return Err(DemotionRefusal::OutOfOrder);
            }
            if new_weight.partial_cmp(&state.weight) != Some(std::cmp::Ordering::Less) {
                return Err(DemotionRefusal::NotLower);
            }
            Ok(DemotionRung::Decayed)
        }
        DemotionLever::Weaken { new_confidence } => {
            if !unit(new_confidence) {
                return Err(DemotionRefusal::InvalidConfidence);
            }
            if !matches!(state.rung, Some(DemotionRung::Decayed | DemotionRung::Weakened)) {
                return Err(DemotionRefusal::WeakenBeforeDecay);
            }
            if new_confidence > state.confidence {
                return Err(DemotionRefusal::ConfidenceIncrease);
            }
            Ok(DemotionRung::Weakened)
        }
        DemotionLever::MarkStale if state.rung == Some(DemotionRung::Stale) => Err(DemotionRefusal::AlreadyStale),
        DemotionLever::MarkStale => Ok(DemotionRung::Stale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rung: Option<DemotionRung>) -> DemotionState {
        DemotionState { rung, weight: 0.8, confidence: 0.6 }
    }

    /// FIX 22387: a decay needs a strictly lower weight; a decayed claim decays again lower; a decay after a
    /// weakening or a stale mark is out of order; a weight out of range is named before the order.
    #[test]
    fn fix_22387_a_decay_needs_a_strictly_lower_weight_and_comes_first() {
        assert_eq!(demotion_rung_after(at(None), DemotionLever::Decay { new_weight: 0.5 }), Ok(DemotionRung::Decayed));
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Decayed)), DemotionLever::Decay { new_weight: 0.5 }), Ok(DemotionRung::Decayed));
        assert_eq!(demotion_rung_after(at(None), DemotionLever::Decay { new_weight: 0.8 }), Err(DemotionRefusal::NotLower));
        let nan_weight = DemotionState { weight: f32::NAN, ..at(None) };
        assert_eq!(demotion_rung_after(nan_weight, DemotionLever::Decay { new_weight: 0.1 }), Err(DemotionRefusal::NotLower));
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Weakened)), DemotionLever::Decay { new_weight: 0.1 }), Err(DemotionRefusal::OutOfOrder));
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Stale)), DemotionLever::Decay { new_weight: 2.0 }), Err(DemotionRefusal::InvalidWeight));
    }

    #[test]
    fn a_weakening_follows_a_decay_and_never_raises_confidence() {
        let weaken = |c| DemotionLever::Weaken { new_confidence: c };
        assert_eq!(demotion_rung_after(at(None), weaken(0.3)), Err(DemotionRefusal::WeakenBeforeDecay));
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Decayed)), weaken(0.3)), Ok(DemotionRung::Weakened));
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Weakened)), weaken(0.6)), Ok(DemotionRung::Weakened));
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Decayed)), weaken(0.7)), Err(DemotionRefusal::ConfidenceIncrease));
        assert_eq!(demotion_rung_after(at(None), weaken(f32::NAN)), Err(DemotionRefusal::InvalidConfidence));
    }

    #[test]
    fn a_stale_mark_is_taken_once() {
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Weakened)), DemotionLever::MarkStale), Ok(DemotionRung::Stale));
        assert_eq!(demotion_rung_after(at(Some(DemotionRung::Stale)), DemotionLever::MarkStale), Err(DemotionRefusal::AlreadyStale));
    }
}
