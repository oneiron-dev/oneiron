//! How a hold closes: once, on evidence, and never by a guess.

use crate::evidence::TerminalEvidence;
use crate::not_built;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::Gate;
use core_gate::meter::{End, Reconciliation};
use core_gate::types::Times;

/// What the evidence makes of an open hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettleDecision {
    /// It closes with this end, within what was held.
    Close(End),
    /// More was charged than was held: the difference is written down and the domain is stopped.
    Excess(Reconciliation),
    /// The evidence does not settle it: the whole hold stays.
    Keep,
    /// It was closed already.
    Closed,
}

/// What `evidence` would do to the hold of `effect`. It changes nothing.
pub fn reconcile(
    _gate: &Gate,
    _effect: Id,
    _evidence: &TerminalEvidence,
    _times: Times,
) -> Result<SettleDecision, Refusal> {
    Err(not_built("the settling of a hold"))
}
