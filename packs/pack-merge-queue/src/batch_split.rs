// PORTED FROM crates/oneiron/src/merge_queue/batch_split.rs @ fc850abbb26
//! Consecutive batches of one request: a line longer than a mask is wide is split, and each later batch stages
//! only on the head its predecessor reached, with no rebase.
//! Rules over values: no row, no view, no clock and no Setting inside.

use crate::forms::BatchState;
use crate::staging::MASK_WIDTH;
use crate::survivors::SurvivorLink;
use core_pack_api::base::fingerprint::Id;
use std::collections::{BTreeMap, BTreeSet};

/// `proposals` in request order, cut into consecutive groups of at most `width` (`staging::MASK_WIDTH`); one
/// group when they fit one batch.
pub fn split_proposals<T>(proposals: Vec<T>, width: usize) -> Vec<Vec<T>> {
    let width = width.clamp(1, MASK_WIDTH);
    let mut groups = Vec::with_capacity(proposals.len().div_ceil(width).max(1));
    let mut rest = proposals.into_iter().peekable();
    while rest.peek().is_some() {
        groups.push(rest.by_ref().take(width).collect());
    }
    if groups.is_empty() {
        groups.push(Vec::new());
    }
    groups
}

/// Where a batch may stage, by the batch it follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FollowedBase {
    /// The first batch of its request: it stages on the head it was formed on.
    First,
    /// The batch it follows, or the survivors that carry it, has not landed.
    Waiting,
    /// That batch landed as this head; this one stages there.
    Landed(Id),
    /// That batch ended without landing: this one never stages.
    Ended,
}

/// What `followed_base` reads of one batch on the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowedBatch {
    pub state: BatchState,
    pub follows: Option<Id>,
    pub landed: Option<Id>,
    /// The one disposition of its survivors, when it is quarantined.
    pub survivors: Option<SurvivorLink>,
    /// Its survivors wait for a new base: they are never formed.
    pub needs_new_base: bool,
}

/// The links between batches do not end, a linked batch is missing, or a landed one names no head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrokenLinks;

/// Where a batch that follows `follows` may stage. A quarantined followed batch is followed on to the batch its
/// survivors were queued in; each survivors batch holds fewer proposals than its source, so the walk ends within
/// `width` links.
pub fn followed_base(follows: Option<Id>, batches: &BTreeMap<Id, FollowedBatch>, width: usize) -> Result<FollowedBase, BrokenLinks> {
    let Some(mut followed) = follows else { return Ok(FollowedBase::First) };
    for _ in 0..=width.min(MASK_WIDTH) {
        let predecessor = batches.get(&followed).ok_or(BrokenLinks)?;
        match predecessor.state {
            BatchState::Landed | BatchState::Green => return predecessor.landed.map(FollowedBase::Landed).ok_or(BrokenLinks),
            BatchState::Queued | BatchState::Staged | BatchState::Ready => return Ok(FollowedBase::Waiting),
            BatchState::Quarantined => match predecessor.survivors {
                Some(SurvivorLink::Batch(child)) => followed = child,
                Some(SurvivorLink::Empty) => return Ok(FollowedBase::Ended),
                // Its survivors wait to be formed, unless the queue moved past its base: they never are then.
                None if predecessor.needs_new_base => return Ok(FollowedBase::Ended),
                None => return Ok(FollowedBase::Waiting),
            },
            BatchState::RolledBack | BatchState::Ended => return Ok(FollowedBase::Ended),
        }
    }
    Err(BrokenLinks)
}

/// The base the members of a later batch were reviewed on: the head the first batch of its request staged on,
/// read along the `follows` links; `None` for a first batch.
pub fn request_base(batch: Id, follows: Option<Id>, batches: &BTreeMap<Id, (Option<Id>, Id)>) -> Result<Option<Id>, BrokenLinks> {
    let Some(mut followed) = follows else { return Ok(None) };
    let mut seen = BTreeSet::from([batch]);
    loop {
        if !seen.insert(followed) {
            return Err(BrokenLinks);
        }
        match batches.get(&followed).ok_or(BrokenLinks)? {
            (Some(next), _) => followed = *next,
            (None, head) => return Ok(Some(*head)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn id(n: u8) -> Id {
        Id::of(crate::purposes::BATCH, &[&[n]])
    }

    fn batch(state: BatchState, follows: Option<Id>) -> FollowedBatch {
        FollowedBatch { state, follows, landed: None, survivors: None, needs_new_base: false }
    }

    proptest! {
        /// Consecutive groups of at most the width, in request order; one group when they fit.
        #[test]
        fn a_long_request_is_cut_into_consecutive_groups_in_request_order(count in 0_usize..300, width in 0_usize..80) {
            let groups = split_proposals((0..count).collect::<Vec<_>>(), width);
            let width = width.clamp(1, MASK_WIDTH);
            prop_assert_eq!(groups.concat(), (0..count).collect::<Vec<_>>());
            prop_assert_eq!(groups.len(), count.div_ceil(width).max(1));
            prop_assert!(groups.iter().rev().skip(1).all(|group| group.len() == width));
        }
    }

    #[test]
    fn a_later_batch_stages_only_on_the_head_its_predecessor_landed() {
        let head = id(50);
        let followed = |state: BatchState, landed: Option<Id>| {
            let batches = BTreeMap::from([(id(1), FollowedBatch { landed, ..batch(state, None) })]);
            followed_base(Some(id(1)), &batches, MASK_WIDTH)
        };
        assert_eq!(followed_base(None, &BTreeMap::new(), MASK_WIDTH), Ok(FollowedBase::First));
        for state in [BatchState::Landed, BatchState::Green] {
            assert_eq!(followed(state, Some(head)), Ok(FollowedBase::Landed(head)));
            assert_eq!(followed(state, None), Err(BrokenLinks), "a landed batch names its head");
        }
        for state in [BatchState::Queued, BatchState::Staged, BatchState::Ready] {
            assert_eq!(followed(state, None), Ok(FollowedBase::Waiting));
        }
        for state in [BatchState::RolledBack, BatchState::Ended] {
            assert_eq!(followed(state, None), Ok(FollowedBase::Ended));
        }
        assert_eq!(followed(BatchState::Quarantined, None), Ok(FollowedBase::Waiting));
        assert_eq!(followed_base(Some(id(9)), &BTreeMap::new(), MASK_WIDTH), Err(BrokenLinks));
    }

    #[test]
    fn a_quarantined_predecessor_is_followed_on_to_its_survivors() {
        let quarantined = |survivors: Option<SurvivorLink>, needs_new_base: bool| FollowedBatch { survivors, needs_new_base, ..batch(BatchState::Quarantined, None) };
        let mut batches = BTreeMap::from([
            (id(1), quarantined(Some(SurvivorLink::Batch(id(2))), false)),
            (id(2), FollowedBatch { landed: Some(id(60)), ..batch(BatchState::Landed, None) }),
        ]);
        assert_eq!(followed_base(Some(id(1)), &batches, MASK_WIDTH), Ok(FollowedBase::Landed(id(60))));
        batches.insert(id(1), quarantined(Some(SurvivorLink::Empty), false));
        assert_eq!(followed_base(Some(id(1)), &batches, MASK_WIDTH), Ok(FollowedBase::Ended));
        batches.insert(id(1), quarantined(None, true));
        assert_eq!(followed_base(Some(id(1)), &batches, MASK_WIDTH), Ok(FollowedBase::Ended));
        // Survivor links that return never end: the walk stops within width + 1 links.
        batches.insert(id(1), quarantined(Some(SurvivorLink::Batch(id(2))), false));
        batches.insert(id(2), quarantined(Some(SurvivorLink::Batch(id(1))), false));
        assert_eq!(followed_base(Some(id(1)), &batches, MASK_WIDTH), Err(BrokenLinks));
    }

    #[test]
    fn a_later_batch_reads_its_request_base_from_the_first_batch() {
        let batches = BTreeMap::from([(id(1), (None, id(70))), (id(2), (Some(id(1)), id(71))), (id(3), (Some(id(2)), id(72)))]);
        assert_eq!(request_base(id(1), None, &batches), Ok(None));
        assert_eq!(request_base(id(3), Some(id(2)), &batches), Ok(Some(id(70))));
        assert_eq!(request_base(id(4), Some(id(9)), &batches), Err(BrokenLinks));
        let returning = BTreeMap::from([(id(1), (Some(id(2)), id(70))), (id(2), (Some(id(1)), id(71)))]);
        assert_eq!(request_base(id(3), Some(id(1)), &returning), Err(BrokenLinks));
        assert_eq!(request_base(id(1), Some(id(2)), &returning), Err(BrokenLinks));
    }
}
