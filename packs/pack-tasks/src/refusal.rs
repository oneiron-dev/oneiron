//! The refusal dial: what an agent that runs a task may do when it objects to it. Voice records one objection and
//! the task goes on; veto or full gives it back; only the agent that runs a task refuses it. Pure.
// PORTED FROM crates/oneiron/src/task_verb/refusal.rs and crates/oneiron/src/agent_def/refusal.rs @ fc850abbb26

use serde::{Deserialize, Serialize};

/// The dial's four values, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RefusalLevel {
    None,
    Voice,
    Veto,
    Full,
}

impl RefusalLevel {
    /// The level's word, as the key `tasks.refusal` holds it (`none`, `voice`, `veto`, `full`).
    pub fn word(self) -> &'static str {
        todo!("pure module A: the refusal dial")
    }
    pub fn from_word(_word: &str) -> Option<RefusalLevel> {
        todo!("pure module A: the refusal dial")
    }
}

/// The kind of vault, for the dial's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VaultKind {
    Work,
    Personal,
}

/// What the task is about, for the dial's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefusalDomain {
    Logistics,
    Bond,
}

/// The level a domain takes when the dial is not set: never `None` or `Full`.
pub fn default_refusal(_vault: VaultKind, _domain: RefusalDomain) -> RefusalLevel {
    todo!("pure module A: the refusal dial")
}

/// Where the dial sits: a set level wins; else the default of the vault's kind.
pub fn resolve(_set: Option<RefusalLevel>, _vault: VaultKind, _domain: RefusalDomain) -> RefusalLevel {
    todo!("pure module A: the refusal dial")
}

/// What `tasks.refuse` does at a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalOutcome {
    /// The dial does not let the holder object: the move is refused.
    NotAllowed,
    /// One objection is recorded and the task goes on (a second objection records nothing new).
    Objected,
    /// The task is given back: the try is closed, the promise stands.
    GivenBack,
}

/// What a refusal by the holder of a task's open try does. `already_objected`: a report "objected" of this try
/// exists.
pub fn judge(_level: RefusalLevel, _already_objected: bool) -> RefusalOutcome {
    todo!("pure module A: the refusal dial")
}
