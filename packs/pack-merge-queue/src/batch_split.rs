//! Consecutive batches of one request: a line longer than a mask is wide is split, and each later batch stages
//! only on the head its predecessor reached, with no rebase.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE A: signatures only; the port stands for the old `merge_queue/batch_split.rs`.
#![allow(unused_variables)]

use crate::forms::BatchState;
use crate::survivors::SurvivorLink;
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeMap;

/// `proposals` in request order, cut into consecutive groups of at most `width` (`staging::MASK_WIDTH`); one
/// group when they fit one batch.
pub fn split_proposals<T>(proposals: Vec<T>, width: usize) -> Vec<Vec<T>> {
    todo!()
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
    todo!()
}

/// The base the members of a later batch were reviewed on: the head the first batch of its request staged on,
/// read along the `follows` links; `None` for a first batch.
pub fn request_base(batch: Id, follows: Option<Id>, batches: &BTreeMap<Id, (Option<Id>, Id)>) -> Result<Option<Id>, BrokenLinks> {
    todo!()
}
