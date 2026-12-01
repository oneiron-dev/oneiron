// PORTED FROM crates/oneiron/src/edit_distance/miner/model.rs @ fc850abbb26
// may_propose_again: PORTED FROM crates/oneiron/src/edit_distance/miner/emission.rs @ fc850abbb26
// the threshold: PORTED FROM crates/oneiron/src/edit_distance/miner/mining.rs @ fc850abbb26
//! A pattern: the same correction made by one person in one place, counted once for each distinct piece of work
//! (Setting `attribution.pattern.times`, 3 today), and when a pattern may be proposed again
//! (`attribution.pattern.after_no`, 14 days today).

use std::collections::{BTreeMap, BTreeSet};

/// The most distinct pieces of work one bucket counts, and the most buckets one pass folds. Ceilings that keep the
/// process alive, not a policy: a pass that meets one stops folding and leaves the rest owed.
pub const MAX_RECEIPTS_PER_BUCKET: usize = 65_536;
pub const MAX_BUCKETS_PER_PASS: usize = 1 << 20;

/// One bucket under construction, for one key (one person, one place, one agent, one substitution).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternBucket<Receipt: Ord, Skill: Eq> {
    receipts: BTreeSet<Receipt>,
    /// The skill every fold so far named: `None` before the first fold, `Some(None)` when they agree none was.
    skill: Option<Option<Skill>>,
    skill_conflict: bool,
    /// At least one fold came from an amendment with no judgment of its own.
    pub unattributed: bool,
    /// The latest moment folded in.
    pub at: u64,
}

impl<Receipt: Ord, Skill: Eq> Default for PatternBucket<Receipt, Skill> {
    fn default() -> Self {
        Self { receipts: BTreeSet::new(), skill: None, skill_conflict: false, unattributed: false, at: 0 }
    }
}

impl<Receipt: Ord, Skill: Eq + Copy> PatternBucket<Receipt, Skill> {
    /// Folds one amendment that shows the substitution. Pieces of work count DISTINCTLY: one that shows it three
    /// times is one occurrence of a habit, not three. Two folds that name different skills name none.
    pub fn observe(&mut self, receipt: Receipt, skill: Option<Skill>, at: u64, unattributed: bool) {
        self.unattributed |= unattributed;
        if self.receipts.len() < MAX_RECEIPTS_PER_BUCKET {
            self.receipts.insert(receipt);
        }
        match self.skill {
            None => self.skill = Some(skill),
            Some(held) if held == skill => {}
            Some(_) => self.skill_conflict = true,
        }
        self.at = self.at.max(at);
    }

    /// The distinct pieces of work folded.
    #[must_use]
    pub fn count(&self) -> usize {
        self.receipts.len()
    }

    /// The skill all folds agreed on; `None` when none was named or two disagreed.
    #[must_use]
    pub fn skill(&self) -> Option<Skill> {
        if self.skill_conflict { None } else { self.skill.flatten() }
    }

    /// The pieces of work, in order.
    pub fn receipts(&self) -> impl Iterator<Item = &Receipt> {
        self.receipts.iter()
    }

    /// Whether the bucket makes a pattern under `attribution.pattern.times` (at least 1).
    #[must_use]
    pub fn makes_pattern(&self, times: i64) -> bool {
        let times = usize::try_from(times.max(1)).unwrap_or(usize::MAX);
        self.count() >= times
    }
}

/// Folds `(key, receipt, skill, at, unattributed)` observations into buckets by key, in key order. Observations
/// past [`MAX_BUCKETS_PER_PASS`] distinct keys are left for the next pass; the second value says whether any was.
pub fn fold_patterns<Key, Receipt, Skill, I>(observations: I) -> (BTreeMap<Key, PatternBucket<Receipt, Skill>>, bool)
where
    Key: Ord,
    Receipt: Ord,
    Skill: Eq + Copy,
    I: IntoIterator<Item = (Key, Receipt, Option<Skill>, u64, bool)>,
{
    let mut buckets: BTreeMap<Key, PatternBucket<Receipt, Skill>> = BTreeMap::new();
    let mut left = false;
    for (key, receipt, skill, at, unattributed) in observations {
        if buckets.len() >= MAX_BUCKETS_PER_PASS && !buckets.contains_key(&key) {
            left = true;
            continue;
        }
        buckets.entry(key).or_default().observe(receipt, skill, at, unattributed);
    }
    (buckets, left)
}

/// Where the last proposal of a pattern stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastProposal {
    /// None was made, or it was erased: nothing stands for the pattern.
    None,
    /// It waits for its answer: the pattern has spoken.
    Open,
    /// Accepted, and still in force: proposing it again is nagging.
    Accepted,
    /// Accepted once, and no longer in force (a preference that lapsed).
    Lapsed,
    /// Answered "no" at this moment.
    Rejected { at: u64 },
}

/// Whether the pattern may be proposed again at `now`: nothing stands, an accepted preference lapsed, or a "no" is
/// older than `attribution.pattern.after_no` seconds (FIX 9809). Saturating: a moment near the end of time never
/// wraps into "long ago".
#[must_use]
pub fn may_propose_again(last: LastProposal, now: u64, after_no_seconds: i64) -> bool {
    match last {
        LastProposal::None | LastProposal::Lapsed => true,
        LastProposal::Open | LastProposal::Accepted => false,
        LastProposal::Rejected { at } => {
            now >= at.saturating_add(u64::try_from(after_no_seconds.max(0)).unwrap_or(u64::MAX))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_counts_distinct_pieces_of_work_and_a_skill_in_dispute_names_none() {
        let mut bucket = PatternBucket::<&str, u32>::default();
        bucket.observe("r1", Some(7), 10, false);
        bucket.observe("r1", Some(7), 30, false);
        bucket.observe("r2", Some(7), 20, false);
        assert_eq!(bucket.count(), 2);
        assert!(!bucket.makes_pattern(3));
        assert_eq!(bucket.skill(), Some(7));
        assert_eq!(bucket.at, 30);
        bucket.observe("r3", None, 5, true);
        assert!(bucket.makes_pattern(3));
        assert!(bucket.unattributed);
        assert_eq!(bucket.skill(), None, "two folds disagree");
        assert!(bucket.makes_pattern(0), "the count is at least one");
        assert_eq!(bucket.receipts().copied().collect::<Vec<_>>(), vec!["r1", "r2", "r3"]);
    }

    #[test]
    fn folding_groups_by_key_whatever_the_order() {
        let a = fold_patterns([(("p", "hi"), 1, None::<u8>, 1, false), (("p", "yo"), 2, None, 1, false), (("p", "hi"), 3, None, 2, false)]);
        let b = fold_patterns([(("p", "hi"), 3, None::<u8>, 2, false), (("p", "hi"), 1, None, 1, false), (("p", "yo"), 2, None, 1, false)]);
        assert_eq!(a, b);
        assert_eq!(a.0[&("p", "hi")].count(), 2);
        assert!(!a.1);
    }

    /// FIX 9809: a "no" holds the same pattern back for its wait; an open or accepted one is not proposed again.
    #[test]
    fn fix_9809_a_rejected_pattern_waits_and_an_open_one_is_not_proposed_again() {
        assert!(may_propose_again(LastProposal::None, 0, 1_209_600));
        assert!(may_propose_again(LastProposal::Lapsed, 0, 1_209_600));
        assert!(!may_propose_again(LastProposal::Open, u64::MAX, 0));
        assert!(!may_propose_again(LastProposal::Accepted, u64::MAX, 0));
        assert!(!may_propose_again(LastProposal::Rejected { at: 100 }, 100 + 1_209_599, 1_209_600));
        assert!(may_propose_again(LastProposal::Rejected { at: 100 }, 100 + 1_209_600, 1_209_600));
        assert!(!may_propose_again(LastProposal::Rejected { at: u64::MAX - 1 }, u64::MAX - 1, 10));
    }
}
