//! Whether every path of a batch agrees: paths may finish in any order, and all must pass before a landing.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE B: signatures only; the port stands for the pure parts of the old `merge_queue/checks.rs`.
#![allow(unused_variables)]

use crate::forms::{CheckOutcome, CheckPhase};
use core_pack_api::base::fingerprint::Id;

/// One check a path owes: the item of the repository's list, on the path's tree, with the digest of its inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwedCheck {
    pub mask: u64,
    pub tree: Id,
    pub item: String,
    pub phase: CheckPhase,
    pub inputs: Id,
}

/// One verdict at hand, as its row binds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundVerdict {
    pub verdict: Id,
    pub tree: Id,
    pub item: String,
    pub phase: CheckPhase,
    pub inputs: Id,
    pub outcome: CheckOutcome,
    /// False once a recheck was asked for: it stands for nothing.
    pub stands: bool,
}

/// What the paths of a batch say together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathsAgree {
    /// Every owed check of every staged path has a standing verdict bound to its tree and inputs, and each passed.
    AllPass,
    /// A check has no standing verdict yet: by name, it holds; it is not a red verdict.
    Waiting { missing: Vec<OwedCheck> },
    /// A check failed: the failing verdicts, in the order of `owed`.
    Red { failing: Vec<Id> },
    /// A check could not run or gave no verdict: neither a pass nor a failure. Nothing lands.
    NotJudged { verdicts: Vec<Id> },
}

/// Whether the staged paths agree. A batch whose staged paths are not exactly `staging::speculative_masks(count,
/// width)` is `Waiting`. A verdict whose tree, item, phase or inputs differ from the owed check does not stand for
/// it, whatever its outcome. `Red` wins over `NotJudged`, and `NotJudged` over `Waiting`.
pub fn all_paths_pass(count: usize, width: usize, staged: &[u64], owed: &[OwedCheck], verdicts: &[BoundVerdict]) -> PathsAgree {
    todo!()
}

/// The standing verdict that answers `owed`, when one is at hand.
pub fn verdict_for<'a>(owed: &OwedCheck, verdicts: &'a [BoundVerdict]) -> Option<&'a BoundVerdict> {
    todo!()
}
