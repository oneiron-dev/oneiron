use super::*;

/// Gate-proved identity of the active agent run an act belongs to ([`CoreCalls::agent_run`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRun {
    /// The run's own Gate-minted identifier (session-derived on a declared Run entry).
    pub id: Id,
    /// The proved agent/person id for this run.
    pub agent: Id,
    /// The immediate parent run id when this run was spawned inside another cut run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
}

macro_rules! methods {
    () => {
    /// The proved agent run this act belongs to, supplied from Gate-only context (`None` for
    /// direct calls, lookalikes, and unrelated work). Observation only: it grants no privilege and
    /// selects no caller.
    fn agent_run(&self) -> Option<AgentRun> {
        None
    }
    /// Checks whether `agent` is a live (in-standing) agent in the vault's folded People roster,
    /// narrowed to `agentdef.bind` (`false` for any other pack or verb, any human, any person who
    /// is out or unknown, or any stopped act). Does not expose the roster, labels, keys, or Grants.
    fn person_is_live_agent(&self, agent: Id) -> bool {
        let _ = agent;
        false
    }
    };
}
pub(super) use methods;
