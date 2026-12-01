//! The ONE list of reasons: the placing side's fit, the serving side's refusal of a launch and the reads say why
//! work cannot run in the same words (`crate::words`), each with how it clears.
//!
//! Ported from the old `crates/oneiron/src/work_order/blocker.rs`: values in, values out.
#![allow(unused_variables)]

use crate::forms::Blocker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// How a reason clears. Old: `Clearing`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clearing {
    /// The Owner or the one who placed the order acts.
    Authority,
    /// The next period, or the Owner.
    Money,
    /// The Owner, the machine, or time.
    Standing,
    /// Never by waiting.
    Capability,
    /// By waiting: every running attempt has a cutoff.
    Capacity,
    /// Another order or a time.
    Condition,
    /// A person reads it; it says nothing about the order's fit.
    Fault,
}

/// How the reason `word` clears; a word that is no reason is a `Fault`. Old: `Blocker::clearing`.
pub fn clearing(word: &Name) -> Clearing {
    todo!("port work_order/blocker.rs: Blocker::clearing")
}

/// A reason with nothing but its word and the machine it is about.
pub fn because(word: Name, machine: Option<Id>) -> Blocker {
    todo!("a blocker of this word: `key` from `key_of`, no moment")
}

/// The Setting key that would let the order through, when the reason is a Setting's (`gpu.execution_off` names
/// `gpu.machine.execution`): a check that refuses names the key.
pub fn key_of(word: &Name) -> Option<Name> {
    todo!("the key behind a reason")
}

/// The earliest moment one of the reasons could clear; `None` when none says. Old: the queue view's earliest.
pub fn earliest(blocked: &[Blocker]) -> Option<Moment> {
    todo!("port work_order/blocker.rs: the earliest clearing moment")
}

/// True when every machine is blocked by a reason that never clears by waiting: such an order is refused at once.
/// `per_machine` holds one list of reasons for each allowed machine; an empty slice (no machine at all) is true.
/// Old: the capability rule of `work_order/blocker.rs` ("An order every allowed machine blocks this way is refused
/// at once").
pub fn never_by_waiting(per_machine: &[Vec<Blocker>]) -> bool {
    todo!("port work_order/blocker.rs: the capability rule")
}

/// The word of this list for a refusal word a scope's filler answered; an unknown word stays itself only when it
/// is a word of this pack, else `gpu.no_scope`. Old: `Blocker::of_node_reason`.
pub fn of_scope_refusal(word: &Name) -> Name {
    todo!("port work_order/blocker.rs: Blocker::of_node_reason")
}
