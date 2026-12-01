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
