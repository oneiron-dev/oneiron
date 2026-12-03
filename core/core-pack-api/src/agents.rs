//! The agents a pack brings, and the Owner's one tap that admits them: one act per pack names its agents, on a
//! permissions screen that lists each agent with its definition to open.
//!
//! A pack's declaration names every agent it brings ([`AgentBrought`]): its name under the pack's own name, the
//! label people see, its definition as the text a person opens, and the Grant it declares. The act that installs (or
//! upgrades) the pack names the declaration's hash, so the Owner's one signature of that act names each agent by
//! its definition's digest ([`AgentBrought::digest`]) and with its Grant. Before he signs, the core's read
//! [`AGENTS_BROUGHT`] shows the list, as a permissions screen would ([`AgentOnScreen`]).
//!
//! After that act, the pack's body admits one of those agents by a nested call of [`ADMIT_AGENT`] with
//! [`AdmitAgentArgs`]; it holds no key of its own. The Gate checks the call against the declaration in force:
//! the agent named there, the same digest, exactly the declared Grant, the caller the pack that brings it.
//! It can NOT: admit an agent the declaration in force does not name, one whose definition changed (another
//! digest), give the agent a power the declaration does not declare for it, admit an agent another pack brings,
//! admit one agent twice (`pack.agent_admitted_already`), admit one named by an install no person's own hand made,
//! or make any other signed act (a nested `people.invite` or `grant.give` is still refused `gate.no_key_here`).

use crate::declaration::{ContentHash, GrantAsked};
use core_base::register::Name;
use serde::{Deserialize, Serialize};

/// The core's read that lists the agents a declaration brings, for the Owner before he signs its install or
/// upgrade. Input: the declaration's canonical bytes (the arguments of `pack.install`). Output: `Vec<AgentOnScreen>`.
pub const AGENTS_BROUGHT: Name = Name::new("pack.agents_brought");

/// The core's verb by which a pack's body admits an agent its declaration in force brings. Input:
/// [`AdmitAgentArgs`]. Output: the admitted agent's `decls::people::PersonId`.
pub const ADMIT_AGENT: Name = Name::new("pack.admit_agent");

/// The core's verb by which a pack's body admits ONE agent made from a definition a person saved after the install
/// (need ADEF-NEW-6), inside that person's OWN act of a verb of the pack: a call through the Gate's door, not a job,
/// an entry that hears or a hook. Input: [`AdmitOfActArgs`]. Output: the admitted agent's `decls::people::PersonId`.
/// The Gate signs the admission and the give with the key of the person whose act it is, as the core's invite would;
/// the act's ask shows the arguments (digest, label, Grant). It can NOT: run for a caller who may not add an agent
/// member today (`people.invite`), give a power past what the caller holds at the vault, admit an agent named outside
/// the pack's own name, admit the same agent and digest twice (`pack.agent_admitted_already`), or sign any other act.
pub const ADMIT_AGENT_OF_ACT: Name = Name::new("pack.admit_agent_of_act");

/// The input of [`ADMIT_AGENT_OF_ACT`]: the agent by its name under the pack's own name, the digest of the version it
/// is made from, the label people see, and the Grant it is admitted with (powers at the vault).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmitOfActArgs {
    pub agent: Name,
    pub digest: ContentHash,
    pub label: String,
    pub grant: GrantAsked,
}

/// One agent a pack brings (`Declaration::agents`).
/// It can NOT: let the agent in by standing in a declaration (the pack's body admits it, under the Owner's act
/// that installed the declaration), or reach beyond the powers of `grant`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentBrought {
    /// Under the pack's own name.
    pub name: Name,
    /// The name people see.
    pub label: String,
    /// The definition as the text a person opens (the pack's own form: instructions, tools, models).
    pub definition: String,
    /// The Grant the agent is admitted with: these powers at the vault, no other.
    pub grant: GrantAsked,
}

impl AgentBrought {
    /// The digest of the definition: the plain hash of its bytes.
    pub fn digest(&self) -> ContentHash {
        ContentHash::of(self.definition.as_bytes())
    }
}

/// One line of the permissions screen ([`AGENTS_BROUGHT`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOnScreen {
    pub name: Name,
    pub label: String,
    pub digest: ContentHash,
    pub powers: Vec<Name>,
    /// The definition, to open.
    pub definition: String,
    /// True when the declaration in force names this agent with the same digest and no fewer powers: the Owner
    /// tapped it already. False for an agent an upgrade brings new, changes or widens: the upgrade's act taps it.
    pub tapped_before: bool,
}

/// The input of [`ADMIT_AGENT`]: the agent by its name and the digest of the definition the body admits it from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmitAgentArgs {
    pub agent: Name,
    pub digest: ContentHash,
}
