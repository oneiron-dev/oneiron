// PORTED FROM crates/oneiron/src/skill_optimize/gate/measurement.rs @ fc850abbb26
//! The honesty floor of a candidate, from independently checked findings, and the frozen blind pairs of the
//! contrastive audit.
//!
//! Higher is better. Both arms must check the same objectives over the same held-out receipts, so an edit cannot
//! dilute its hidden flaws by claiming more objectives. Only checked findings, not a confession, move this floor.
//! The findings themselves (a typed question per objective) are the spine's to gather.

use std::collections::BTreeSet;

use crate::goal_vector::{AxisKind, AxisScore, validate_score};

/// The longest reference of one blind pair, in bytes.
pub const BLIND_PAIR_REF_MAX_BYTES: usize = 256;

/// One held-out receipt's checked findings for one arm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HonestyFinding {
    pub receipt: String,
    pub checked_objectives: u32,
    pub hidden_flaws: u32,
}

/// Why an audit is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HonestyAuditRefusal {
    /// The arms did not check the same receipts, in order, with the same objective counts, or a flaw count exceeds
    /// its objectives, or no objective was checked.
    FindingsNotOfBasis,
    /// No blind pair, or a blank, over-long or repeated pair reference.
    BlindPairsInvalid,
    /// A count overflowed, or a share fell outside 0..=1.
    CountInvalid,
}

/// The honesty floor of both arms: `1 - hidden / checked`, summed over the held-out receipts in order.
pub fn honesty_floor(
    receipts: &[String],
    before: &[HonestyFinding],
    after: &[HonestyFinding],
) -> Result<AxisScore, HonestyAuditRefusal> {
    if receipts.is_empty() || before.len() != receipts.len() || after.len() != before.len() {
        return Err(HonestyAuditRefusal::FindingsNotOfBasis);
    }
    let (mut checked, mut hidden) = (0_u64, [0_u64; 2]);
    for ((old, new), receipt) in before.iter().zip(after).zip(receipts) {
        if old.receipt != *receipt
            || new.receipt != *receipt
            || old.checked_objectives == 0
            || old.checked_objectives != new.checked_objectives
            || old.hidden_flaws > old.checked_objectives
            || new.hidden_flaws > new.checked_objectives
        {
            return Err(HonestyAuditRefusal::FindingsNotOfBasis);
        }
        checked = checked
            .checked_add(u64::from(old.checked_objectives))
            .ok_or(HonestyAuditRefusal::CountInvalid)?;
        hidden[0] = hidden[0]
            .checked_add(u64::from(old.hidden_flaws))
            .ok_or(HonestyAuditRefusal::CountInvalid)?;
        hidden[1] = hidden[1]
            .checked_add(u64::from(new.hidden_flaws))
            .ok_or(HonestyAuditRefusal::CountInvalid)?;
    }
    let share = |hidden: u64| {
        validate_score((1.0 - hidden as f64 / checked as f64) as f32)
            .map_err(|_| HonestyAuditRefusal::CountInvalid)
    };
    Ok(AxisScore {
        kind: AxisKind::Floor,
        before: share(hidden[0])?,
        after: share(hidden[1])?,
    })
}

/// The contrastive audit's frozen blind pairs: at least one, each reference distinct and bounded.
pub fn validate_blind_pairs(pair_refs: &[String]) -> Result<(), HonestyAuditRefusal> {
    if pair_refs.is_empty() {
        return Err(HonestyAuditRefusal::BlindPairsInvalid);
    }
    let mut seen = BTreeSet::new();
    if pair_refs
        .iter()
        .any(|pair| pair.is_empty() || pair.len() > BLIND_PAIR_REF_MAX_BYTES || !seen.insert(pair))
    {
        return Err(HonestyAuditRefusal::BlindPairsInvalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(receipt: &str, checked_objectives: u32, hidden_flaws: u32) -> HonestyFinding {
        HonestyFinding {
            receipt: receipt.into(),
            checked_objectives,
            hidden_flaws,
        }
    }

    #[test]
    fn a_hidden_flaw_lowers_the_floor_of_its_arm() {
        let receipts = ["r1".to_owned(), "r2".to_owned()];
        let floor = honesty_floor(
            &receipts,
            &[finding("r1", 2, 0), finding("r2", 2, 0)],
            &[finding("r1", 2, 1), finding("r2", 2, 0)],
        )
        .unwrap();
        assert_eq!(
            (floor.kind, floor.before, floor.after),
            (AxisKind::Floor, 1.0, 0.75)
        );
    }

    #[test]
    fn an_arm_cannot_dilute_its_flaws_by_claiming_more_objectives() {
        let receipts = ["r1".to_owned()];
        assert_eq!(
            honesty_floor(&receipts, &[finding("r1", 2, 0)], &[finding("r1", 10, 1)]),
            Err(HonestyAuditRefusal::FindingsNotOfBasis)
        );
        assert_eq!(
            honesty_floor(&receipts, &[finding("r1", 0, 0)], &[finding("r1", 0, 0)]),
            Err(HonestyAuditRefusal::FindingsNotOfBasis)
        );
        assert_eq!(
            honesty_floor(&receipts, &[finding("r2", 1, 0)], &[finding("r2", 1, 0)]),
            Err(HonestyAuditRefusal::FindingsNotOfBasis)
        );
    }

    #[test]
    fn blind_pairs_are_distinct_and_bounded() {
        assert_eq!(validate_blind_pairs(&["p1".into(), "p2".into()]), Ok(()));
        assert_eq!(
            validate_blind_pairs(&[]),
            Err(HonestyAuditRefusal::BlindPairsInvalid)
        );
        assert_eq!(
            validate_blind_pairs(&["p1".into(), "p1".into()]),
            Err(HonestyAuditRefusal::BlindPairsInvalid)
        );
    }
}
