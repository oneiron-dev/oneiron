//! A removed public name goes to a person; an approval does not change a failed verdict.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE B: signatures only; the port stands for the old `merge_queue/contract_review.rs`.
#![allow(unused_variables)]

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
    todo!()
}

/// The evidence of a verdict judged on the path `mask` of a batch at `tree`, when it lists a removed public name.
/// Only a FAST verdict has evidence: a slow check judges the tree its fast path already judged, and its red rolls
/// the landed head back at once.
#[allow(clippy::too_many_arguments)]
pub fn contract_review_evidence(batch: Id, proposals: &[Id], mask: u64, phase: CheckPhase, tree: Id, verdict: Id, baseline: Id, diffs: &[ContractDiff]) -> Option<ReviewEvidence> {
    todo!()
}
