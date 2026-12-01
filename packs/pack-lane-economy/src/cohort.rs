// PORTED FROM crates/oneiron/src/gpu_line/cohort.rs @ fc850abbb26
//! The comparison's cohorts. With two rules in force, a period holds a 32-byte seed; its row keeps the seed's commit,
//! and nobody reads the seed before the period ends. Arms take positions in admission order within (period, track);
//! positions fill blocks of four, and each block holds two arms of each rule in the order the seed picks. The pick
//! reads no ceiling, no room and no request size. The seed is an argument: this module draws nothing.

use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};

use crate::policy::{RuleRef, Track};

/// The purpose of a seed's commit (the pack declares it).
pub const PURPOSE_COHORT_SEED_COMMIT: Purpose = Purpose::new("lane.cohort_seed_commit");
/// The purpose of a block's pick (the pack declares it).
pub const PURPOSE_COHORT_BLOCK: Purpose = Purpose::new("lane.cohort_block");

/// The arms one block holds: two of each rule.
pub const BLOCK_ARMS: u32 = 4;

/// The six orders of a block: 0 is the period's first rule, 1 its second.
const BLOCK_ARRANGEMENTS: [[usize; 4]; 6] = [[0, 0, 1, 1], [0, 1, 0, 1], [0, 1, 1, 0], [1, 0, 0, 1], [1, 0, 1, 0], [1, 1, 0, 0]];

/// The commit a period's row keeps for its cohort seed.
pub fn cohort_seed_commit(seed: &[u8; 32]) -> Id {
    Id::of_secret(PURPOSE_COHORT_SEED_COMMIT, &[seed])
}

/// The rule of the arm at `position` (0-based, admission order within the period and `track`) among the period's
/// `rules`. `None` when the period runs one rule, holds no seed (a preview), or `track` is the new-idea track (a new
/// idea has no cohort).
pub fn cohort_rule(rules: &[RuleRef], seed: Option<&[u8; 32]>, track: Track, position: u32) -> Option<RuleRef> {
    if rules.len() != 2 {
        return None;
    }
    let seed = seed?;
    let tag: &[u8] = match track {
        Track::Demand => b"demand",
        Track::Interest => b"interest",
        Track::NewIdea => return None,
    };
    let block = Fingerprinter::new(PURPOSE_COHORT_BLOCK).part(seed).part(tag).u64(u64::from(position / BLOCK_ARMS)).finish();
    let mut low = [0u8; 8];
    low.copy_from_slice(&block.as_bytes()[..8]);
    let arrangement = BLOCK_ARRANGEMENTS[(u64::from_le_bytes(low) % 6) as usize];
    rules.get(arrangement[(position % BLOCK_ARMS) as usize]).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::ShareRule;

    #[test]
    fn each_block_of_four_holds_two_arms_of_each_rule() {
        let rules = [RuleRef::current(ShareRule::Payoff), RuleRef::current(ShareRule::Even)];
        let seed = [7u8; 32];
        for block in 0..8 {
            let picks: Vec<RuleRef> =
                (block * 4..block * 4 + 4).filter_map(|at| cohort_rule(&rules, Some(&seed), Track::Demand, at)).collect();
            assert_eq!(picks.iter().filter(|rule| **rule == rules[0]).count(), 2);
            assert_eq!(picks.len(), 4);
        }
        assert_eq!(cohort_rule(&rules, Some(&seed), Track::Interest, 5), cohort_rule(&rules, Some(&seed), Track::Interest, 5));
    }

    #[test]
    fn no_cohort_without_two_rules_a_seed_or_on_a_new_idea() {
        let rules = [RuleRef::current(ShareRule::Payoff), RuleRef::current(ShareRule::Even)];
        assert_eq!(cohort_rule(&rules[..1], Some(&[1; 32]), Track::Demand, 0), None);
        assert_eq!(cohort_rule(&rules, None, Track::Demand, 0), None);
        assert_eq!(cohort_rule(&rules, Some(&[1; 32]), Track::NewIdea, 0), None);
        assert_ne!(cohort_seed_commit(&[1; 32]), cohort_seed_commit(&[2; 32]));
    }
}
