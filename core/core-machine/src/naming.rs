//! Naming a machine for an agent (GR-8; ARCH-0093 1.6, AGENT-MACHINE-NAMING = A): "A Grant ...
//! counts for an agent's act on a machine only where that machine is named for the agent: by the
//! spawn that started it there, or by the explicit move act." The naming is Machine's signed act
//! `machine.agent_named`; this module gives the value the Gate hands to the judgement.
//!
//! The vault Setting `machine.agent_reach_default` ([`AgentReachDefault`]) says which machines an
//! agent reaches when none is named for it: by default every machine that is in the vault (the
//! owner's ask of 29 Dec 2026: one agent works from any of his machines, and another machine takes
//! over when one is away); with `named_only`, the naming above decides.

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

/// Which machines of a rooted vault an agent's Grant counts on, read from the vault Setting
/// `machine.agent_reach_default` ([`crate::settings::KEY_AGENT_REACH_DEFAULT`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentReachDefault {
    /// Every machine that is in the vault (`MachinePart::is_in`): the default. A removed machine,
    /// a machine the vault does not hold, and an act on no machine stay "propose".
    #[default]
    AnyAdmittedMachine,
    /// Only a machine named for the agent (`machine.name_agent`), and the one machine of a rooted
    /// vault that has one machine in, which counts as named for every agent there.
    NamedOnly,
}

impl AgentReachDefault {
    /// The value of `machine.agent_reach_default` this is; `None` for any other word.
    pub fn from_setting(name: &str) -> Option<Self> {
        match name {
            "any_admitted_machine" => Some(Self::AnyAdmittedMachine),
            "named_only" => Some(Self::NamedOnly),
            _ => None,
        }
    }

    /// The word of the Setting for this value.
    pub const fn setting(self) -> &'static str {
        match self {
            Self::AnyAdmittedMachine => "any_admitted_machine",
            Self::NamedOnly => "named_only",
        }
    }
}

/// The value the Gate hands to the judgement for an act of `actor` on `machine` (the machine the
/// act is applied on), under the vault's `default` ([`AgentReachDefault`]). A human's Grant needs
/// no naming. "A vault with no authority root is one machine, so its agents are named by
/// definition." In a rooted vault an agent acts on a machine that is in, under the default
/// [`AgentReachDefault::AnyAdmittedMachine`]; under [`AgentReachDefault::NamedOnly`] only where
/// the machine is named for it and is in, or where that machine is the only one in the vault (an
/// agent enrolled on a vault of one machine never falls into "propose"; once a second machine is
/// in, the naming decides on both).
pub fn agent_reach(
    part: &MachinePart,
    people: &PeoplePart,
    rooting: &Rooting,
    default: AgentReachDefault,
    actor: &PersonId,
    machine: Option<MachineId>,
) -> AgentReach {
    if *rooting == Rooting::None || people.kind(actor) != Some(PersonKind::Agent) {
        return AgentReach::Acts;
    }
    let Some(m) = machine else {
        return AgentReach::Proposes;
    };
    let reaches = match default {
        AgentReachDefault::AnyAdmittedMachine => part.is_in(&m),
        AgentReachDefault::NamedOnly => part.is_named(actor, &m) || part.is_only_machine_in(&m),
    };
    if reaches { AgentReach::Acts } else { AgentReach::Proposes }
}
