// PORTED FROM crates/oneiron/src/merge_queue/diagnosis.rs @ fc850abbb26
//! Finding the bad change of a red batch: its staged paths are halved, then a deletion pass minimizes the failing
//! group; every decision is kept in order.
//! Rules over values: no row, no view, no clock and no Setting inside.

use crate::staging::{MASK_WIDTH, window_width};
use core_pack_api::base::fingerprint::Id;
use std::collections::{BTreeMap, BTreeSet};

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
    if count == 0 || count > MASK_WIDTH {
        return Diagnosis::PathNotStaged { mask: if count == 0 { 0 } else { u64::MAX } };
    }
    let full = (1_u64 << count) - 1;
    let mut walk = Walk { full, staged: staged.iter().copied().collect(), verdicts, decisions: Vec::new() };
    search(count, window_width(width), staged, &mut walk).unwrap_or_else(|asked| asked)
}

/// The decisions made so far over the verdicts at hand.
struct Walk<'a> {
    full: u64,
    staged: BTreeSet<u64>,
    verdicts: &'a BTreeMap<u64, PathVerdict>,
    decisions: Vec<MaskDecision>,
}

impl Walk<'_> {
    /// The verdict of a staged path of this batch; `Err` answers the path not staged, or the verdict needed next.
    fn verdict(&mut self, parent_mask: u64, checked_mask: u64) -> Result<PathVerdict, Diagnosis> {
        if checked_mask == 0 || checked_mask & !self.full != 0 || !self.staged.contains(&checked_mask) {
            return Err(Diagnosis::PathNotStaged { mask: checked_mask });
        }
        let decisions = &mut self.decisions;
        self.verdicts.get(&checked_mask).copied().ok_or_else(|| Diagnosis::Needs { parent_mask, checked_mask, decisions: std::mem::take(decisions) })
    }

    /// One decision: the path's verdict, reused when at hand, kept in order. Answers whether the path is red.
    fn decide(&mut self, parent_mask: u64, checked_mask: u64) -> Result<bool, Diagnosis> {
        let PathVerdict { verdict, red } = self.verdict(parent_mask, checked_mask)?;
        self.decisions.push(MaskDecision { parent_mask, checked_mask, verdict, red });
        Ok(red)
    }
}

/// The old loop over a runner, asked again with the verdicts at hand: the full path first; the first red path in
/// staged order when it is not red or the batch is wider than a window; the red window halved over its earlier
/// windows (left half first; both halves passing keep the group); then a deletion pass repeated after each
/// reduction.
fn search(count: usize, width: usize, staged: &[u64], walk: &mut Walk<'_>) -> Result<Diagnosis, Diagnosis> {
    let full = walk.full;
    let mut mask = full;
    let full_red = walk.decide(full, full)?;
    if !full_red || count > width {
        // A batch can pass while a path that leaves members out fails; that also blocks landing.
        let mut red = None;
        for path in staged {
            if walk.decide(full, *path)? {
                red = Some(*path);
                break;
            }
        }
        let Some(path) = red else { return Ok(Diagnosis::NoRedPath { decisions: std::mem::take(&mut walk.decisions) }) };
        mask = path;
    }
    // The red mask's window starts here; every earlier window stays whole.
    let top = 63 - mask.leading_zeros() as usize;
    let start = top / width * width;
    let prefix = (1_u64 << start) - 1;
    mask &= !prefix;
    while mask.count_ones() > 1 {
        let bits: Vec<usize> = (start..count).filter(|bit| mask & (1 << bit) != 0).collect();
        let left = bits[..bits.len() / 2].iter().fold(0_u64, |acc, bit| acc | (1 << bit));
        let right = mask ^ left;
        let parent = prefix | mask;
        if walk.decide(parent, prefix | left)? {
            mask = left;
        } else if walk.decide(parent, prefix | right)? {
            mask = right;
        } else {
            break;
        }
    }
    // Repeat after each reduction: a removal can change which interaction fails.
    'reduce: loop {
        for index in start..count {
            let without = mask & !(1 << index);
            if without != mask && without != 0 && walk.decide(prefix | mask, prefix | without)? {
                mask = without;
                continue 'reduce;
            }
        }
        break;
    }
    let failing_mask = prefix | mask;
    let PathVerdict { verdict, .. } = walk.verdict(failing_mask, failing_mask)?;
    let members = (start..count).filter(|index| mask & (1 << index) != 0).collect();
    Ok(Diagnosis::Found { members, failing_mask, verdict, decisions: std::mem::take(&mut walk.decisions) })
}
