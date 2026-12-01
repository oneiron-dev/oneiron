//! The survivors of a quarantined batch: decided once, for a person or for the queue's own step.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE A: signatures only; the port stands for the old `merge_queue/survivors.rs`.
#![allow(unused_variables)]

use crate::forms::BatchState;
use core_pack_api::base::fingerprint::Id;

/// Who asks for a quarantined batch's survivors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorCaller {
    /// A person's call.
    Person,
    /// The queue's own step.
    Step,
}

/// Why a survivor formation wrote no disposition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorRefusal {
    /// The source is not quarantined.
    NotQuarantined,
    /// A landing or a roll-back in flight is settled first.
    NeedsRecovery,
    /// The head or green moved past the source's base: its survivors need a newly reviewed proposal; nothing rebases.
    NeedsNewBase,
}

/// The one disposition of a quarantined batch's survivors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurvivorLink {
    /// They were queued again in this batch.
    Batch(Id),
    /// Every member was quarantined: there is no survivor.
    Empty,
}

/// What one survivor formation answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurvivorFormation {
    /// The source's one disposition, and the survivors in the source's order. `written` is false when an earlier
    /// call kept it.
    Decided { link: SurvivorLink, survivors: Vec<Id>, written: bool },
    /// No disposition was written.
    Refused(SurvivorRefusal),
}

/// What a formation reads of its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuarantinedSource {
    pub state: BatchState,
    pub base: Id,
    pub proposals: Vec<Id>,
    pub quarantined: Vec<Id>,
    pub disposition: Option<SurvivorLink>,
    /// A landing or a roll-back of the repository has started and is not settled.
    pub effect_in_flight: bool,
}

/// Decides a quarantined batch's survivors once: a survivor has at most one disposition. `survivors_batch` is the
/// id the new batch takes when one is formed; `head` and `green` are the pointers now.
pub fn form_survivors(source: &QuarantinedSource, caller: SurvivorCaller, head: Id, green: Id, survivors_batch: Id) -> SurvivorFormation {
    todo!()
}
