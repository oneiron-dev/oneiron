//! Finding the bad change of a red batch: its staged paths are halved, then a deletion pass minimizes the failing
//! group; every decision is kept in order.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE A: signatures only; the port stands for the old `merge_queue/diagnosis.rs`.
#![allow(unused_variables)]

use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeMap;

/// The fast verdict of one staged path, by its id: passed, or red (failed, could not run or gave no verdict).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathVerdict {
    pub verdict: Id,
    pub red: bool,
}

/// One decision of the diagnosis, in the order it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskDecision {
    pub parent_mask: u64,
    pub checked_mask: u64,
    pub verdict: Id,
    pub red: bool,
}

/// What the diagnosis answers over the verdicts at hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Diagnosis {
    /// The verdict of this staged path is needed next. The decisions made so far are kept with it.
    Needs { parent_mask: u64, checked_mask: u64, decisions: Vec<MaskDecision> },
    /// The smallest failing group: its proposals by index, the failing path and its verdict, every decision in order.
    Found { members: Vec<usize>, failing_mask: u64, verdict: Id, decisions: Vec<MaskDecision> },
    /// No staged path is red.
    NoRedPath { decisions: Vec<MaskDecision> },
    /// A path the diagnosis must judge is not staged.
    PathNotStaged { mask: u64 },
}

/// The diagnosis of a batch of `count` proposals staged in windows of `width`, over the verdicts at hand, by mask.
/// The same verdicts give the same decisions in the same order: called again with one more verdict, it goes on
/// where it stood, and no path is asked for twice. Past one window, the first red path in staged order is
/// diagnosed: its earlier windows passed whole, so its own window is halved over them. The deletion pass repeats
/// after each reduction and does not assume that failures are monotonic.
pub fn diagnose_red(count: usize, width: usize, staged: &[u64], verdicts: &BTreeMap<u64, PathVerdict>) -> Diagnosis {
    todo!()
}
