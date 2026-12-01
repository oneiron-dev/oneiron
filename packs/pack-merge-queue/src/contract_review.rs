// PORTED FROM crates/oneiron/src/merge_queue/contract_review.rs @ fc850abbb26
//! A removed public name goes to a person; an approval does not change a failed verdict (FIX 4365, MQ-I2).
//! Rules over values: no row, no view, no clock and no Setting inside.

use crate::contract_oracle::ContractDiff;
use crate::forms::CheckPhase;
use core_pack_api::base::fingerprint::Id;

/// What a person is shown of a verdict that lists a removed public name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewEvidence {
    pub verdict: Id,
    /// The contract the verdict compared to.
    pub baseline: Id,
    pub batch: Id,
    pub tree: Id,
    /// The proposals of the judged path, in batch order.
    pub proposals: Vec<Id>,
}

/// The public names `diffs` lists as removed, in their order.
pub fn removed_names(diffs: &[ContractDiff]) -> Vec<&str> {
    diffs
        .iter()
        .filter_map(|diff| match diff {
            ContractDiff::RemovedPublicName { name } => Some(name.as_str()),
            ContractDiff::SchemaDrift { .. } | ContractDiff::OutputDrift { .. } | ContractDiff::SchemaBytesDrift { .. } => None,
        })
        .collect()
}

/// The evidence of a verdict judged on the path `mask` of a batch at `tree`, when it lists a removed public name.
/// Only a FAST verdict has evidence: a slow check judges the tree its fast path already judged, and its red rolls
/// the landed head back at once.
#[allow(clippy::too_many_arguments)]
pub fn contract_review_evidence(batch: Id, proposals: &[Id], mask: u64, phase: CheckPhase, tree: Id, verdict: Id, baseline: Id, diffs: &[ContractDiff]) -> Option<ReviewEvidence> {
    if phase != CheckPhase::Fast || removed_names(diffs).is_empty() {
        return None;
    }
    // A member past the mask's 63 bits is on no path: `checked_shr` answers `None` for it, never a wrapped bit.
    let on_path = |index: usize| u32::try_from(index).ok().and_then(|shift| mask.checked_shr(shift)).is_some_and(|bits| bits & 1 == 1);
    let proposals = proposals.iter().enumerate().filter(|(index, _)| on_path(*index)).map(|(_, proposal)| *proposal).collect();
    Some(ReviewEvidence { verdict, baseline, batch, tree, proposals })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    const T: Purpose = Purpose::new("test.review");

    fn id(n: u8) -> Id {
        Id::of(T, &[&[n]])
    }

    fn removed(name: &str) -> ContractDiff {
        ContractDiff::RemovedPublicName { name: name.to_owned() }
    }

    /// FIX 4365: a removed public name goes to a person, with the judged path's proposals in batch order; the
    /// verdict and its baseline are carried as they are (MQ-I2: an approval does not turn the red verdict).
    #[test]
    fn a_removed_name_on_a_fast_path_is_evidence_with_the_path_in_batch_order() {
        let proposals = [id(1), id(2), id(3)];
        let diffs = [ContractDiff::OutputDrift { contract: "api".into() }, removed("lib::gone"), removed("lib::also")];
        let evidence = contract_review_evidence(id(9), &proposals, 0b101, CheckPhase::Fast, id(7), id(8), id(6), &diffs);
        assert_eq!(evidence, Some(ReviewEvidence { verdict: id(8), baseline: id(6), batch: id(9), tree: id(7), proposals: vec![id(1), id(3)] }));
        assert_eq!(removed_names(&diffs), vec!["lib::gone", "lib::also"]);
    }

    /// Only a FAST verdict has evidence; a verdict with no removed name has none.
    #[test]
    fn a_slow_verdict_or_one_without_a_removed_name_has_no_evidence() {
        let proposals = [id(1)];
        assert_eq!(contract_review_evidence(id(9), &proposals, 1, CheckPhase::Slow, id(7), id(8), id(6), &[removed("x")]), None);
        let drift = [ContractDiff::SchemaBytesDrift { contract: "s".into(), offset: 3 }, ContractDiff::SchemaDrift { contract: "s".into(), pointer: "/a".into() }];
        assert_eq!(contract_review_evidence(id(9), &proposals, 1, CheckPhase::Fast, id(7), id(8), id(6), &drift), None);
    }

    /// A member past the mask's width is on no path (the old shift would overflow there).
    #[test]
    fn a_member_past_the_mask_width_is_on_no_path() {
        let proposals: Vec<Id> = (0..70).map(id).collect();
        let evidence = contract_review_evidence(id(200), &proposals, u64::MAX, CheckPhase::Fast, id(201), id(202), id(203), &[removed("x")]);
        assert_eq!(evidence.map(|e| e.proposals.len()), Some(64));
    }
}
