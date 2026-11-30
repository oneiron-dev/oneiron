//! Naming a machine for an agent (GR-8; ARCH-0093 1.6, AGENT-MACHINE-NAMING = A): "A Grant ...
//! counts for an agent's act on a machine only where that machine is named for the agent: by the
//! spawn that started it there, or by the explicit move act." The naming is Machine's signed act
//! `machine.agent_named`; this module gives the value the Gate hands to the judgement.

use crate::{MachineId, MachinePart};
use core_people::{PeoplePart, PersonId, PersonKind, Rooting};
use serde::{Deserialize, Serialize};

/// How far an actor's Grant counts on the machine the act runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentReach {
    /// The Grant counts as judged.
    Acts,
    /// "Where the answer is no, the agent's reach on that machine is 'propose': its writes wait,
    /// and a holder taps" (ARCH-0093 1.6).
    Proposes,
}

/// The value the Gate hands to the judgement for an act of `actor` on `machine` (the machine the
/// act is applied on). A human's Grant needs no naming; an agent's counts only where the machine is
/// named for it and is in. "A vault with no authority root is one machine, so its agents are named
/// by definition."
pub fn agent_reach(part: &MachinePart, people: &PeoplePart, rooting: &Rooting, actor: &PersonId, machine: Option<MachineId>) -> AgentReach {
    if *rooting == Rooting::None || people.kind(actor) != Some(PersonKind::Agent) {
        return AgentReach::Acts;
    }
    match machine {
        Some(m) if part.is_named(actor, &m) => AgentReach::Acts,
        _ => AgentReach::Proposes,
    }
}
