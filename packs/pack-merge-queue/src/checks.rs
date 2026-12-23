//! Whether every path of a batch agrees: paths may finish in any order, and all must pass before a landing.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PORTED FROM crates/oneiron/src/merge_queue/checks.rs @ fc850abbb26 (the agreement of paths), and the binding rule
// of crates/oneiron/src/merge_queue/check_execute.rs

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
    /// A check has no standing verdict yet, or a path is not staged yet: by name, it holds; it is not a red
    /// verdict. `missing` is in the order of `owed`.
    Waiting { missing: Vec<OwedCheck> },
    /// A check failed: the failing verdicts, in the order of `owed`.
    Red { failing: Vec<Id> },
    /// Every owed check has a verdict, none failed, and one at least could not run or gave no verdict: neither a
    /// pass nor a failure. Nothing lands.
    NotJudged { verdicts: Vec<Id> },
}

/// Whether the staged paths agree. Paths may finish in any order, and all must pass. A verdict whose tree, item,
/// phase or inputs differ from the owed check does not stand for it, whatever its outcome. `Red` wins over
/// `Waiting` (the halving then says which path it needs next, so no check runs that it does not need), and
/// `Waiting` over `NotJudged`. A batch whose staged paths are not exactly `staging::speculative_masks(count,
/// width)`, or that pins no width, is never `AllPass`. A batch that owes no check at all (no fast check was named
/// when it was staged) has nothing to wait for: it agrees once its paths are staged.
pub fn all_paths_pass(count: usize, width: usize, staged: &[u64], owed: &[OwedCheck], verdicts: &[BoundVerdict]) -> PathsAgree {
    let (mut missing, mut failing, mut not_judged) = (Vec::new(), Vec::new(), Vec::new());
    for check in owed {
        match verdict_for(check, verdicts) {
            None => missing.push(check.clone()),
            Some(verdict) if verdict.outcome == CheckOutcome::Fail => failing.push(verdict.verdict),
            Some(verdict) if verdict.outcome != CheckOutcome::Pass => not_judged.push(verdict.verdict),
            Some(_) => {}
        }
    }
    let mut every_path: Vec<u64> = staged.to_vec();
    every_path.sort_unstable();
    every_path.dedup();
    // Of a batch that owes checks, a staged path that owes none is no pass.
    let judged = |mask: &u64| owed.is_empty() || owed.iter().any(|check| check.mask == *mask);
    let all_staged = width > 0
        && every_path == crate::staging::speculative_masks(count, width)
        && staged.iter().all(judged);
    if !failing.is_empty() {
        PathsAgree::Red { failing }
    } else if !missing.is_empty() || !all_staged {
        PathsAgree::Waiting { missing }
    } else if !not_judged.is_empty() {
        PathsAgree::NotJudged { verdicts: not_judged }
    } else {
        PathsAgree::AllPass
    }
}

/// The standing verdict that answers `owed`, when one is at hand: bound to the same tree, item, phase and inputs.
/// Of two that both stand, the one with the smaller id (the same rows give the same answer).
pub fn verdict_for<'a>(owed: &OwedCheck, verdicts: &'a [BoundVerdict]) -> Option<&'a BoundVerdict> {
    verdicts.iter().filter(|verdict| verdict.stands && verdict.tree == owed.tree && verdict.item == owed.item && verdict.phase == owed.phase && verdict.inputs == owed.inputs).min_by_key(|verdict| verdict.verdict)
}
