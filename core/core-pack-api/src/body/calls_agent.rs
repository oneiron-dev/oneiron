use super::*;
use core_rows::store::KEY_PART;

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

/// The table, and the kind, of the rows in which the context board keeps layouts.
pub const BOARD_LAYOUT: Name = Name::new("board.layout");

const PURPOSE_BOARD_LAYOUT: Purpose = Purpose::new("board.layout");

/// The key of a layout row of the context board: its reader, so that the row goes with the erase of
/// that person or agent; then `/` and the fingerprint of the place; for a dispatch child's own
/// layout, then `/` and the child run. One rule for the board, which keeps the rows, and for the
/// Gate, which finds there the layout a new child starts with.
pub fn board_layout_key(reader: Id, place: &Place, child: Option<Id>) -> RowKey {
    let place = postcard::to_allocvec(place).expect("plain data");
    let place = Id::of(PURPOSE_BOARD_LAYOUT, &[&place]);
    let mut key = reader.to_stored().to_vec();
    for part in std::iter::once(place).chain(child) {
        key.push(KEY_PART);
        key.extend_from_slice(&part.to_stored());
    }
    RowKey::new(BOARD_LAYOUT, key)
}

/// The dispatch child an act of the context board is made in ([`CoreCalls::child_layout`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildLayout {
    /// The child run, as the Gate proved it for the act: never a run the caller named.
    pub child: Id,
    /// The agent that does the child's work: the reader the child's layout is kept for.
    pub agent: Id,
    /// The layout bound to the child at the act's place when it was opened. `None`: none is (the
    /// child was opened at another place, or with no board, or the seed left with an erase).
    pub seed: Option<LayoutSeed>,
}

/// The layout a dispatch child starts with, as it stood when the child was opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutSeed {
    /// The applied layout of the run or the person that opened the child: the stored form
    /// ([`form`]) of the board's own `Layout`, with no count and no note in it.
    Applied(#[serde(with = "form::bytes")] Vec<u8>),
    /// They had set none: the value in force of the board's default layout.
    Default(Value),
}

macro_rules! methods {
    () => {
        /// The proved agent run this act belongs to, supplied from Gate-only context (`None` for
        /// direct calls, lookalikes, and unrelated work). Observation only: it grants no privilege and
        /// selects no caller.
        fn agent_run(&self) -> Option<AgentRun> {
            None
        }
        /// The dispatch child this act is made in, with the layout bound to that child when it was
        /// opened. Told to the context board alone; `None` for every other pack and for an act made in
        /// no dispatch child. It gives no row and no other run's layout. A refusal: the child's run or
        /// its cut is no longer live.
        fn child_layout(&self) -> Result<Option<ChildLayout>, Refusal> {
            Ok(None)
        }
        /// Checks whether `agent` is a live (in-standing) agent in the vault's folded People roster,
        /// narrowed to `agentdef.bind` (`false` for any other pack or verb, any human, any person who
        /// is out or unknown, or any stopped act). Does not expose the roster, labels, keys, or Grants.
        fn person_is_live_agent(&self, agent: Id) -> bool {
            let _ = agent;
            false
        }
        /// True when the current act's Gate-proved actor chain or bound run ancestry includes
        /// `person` (the person themselves, or a bound run / nested act descending from them).
        /// Pure observation for conflict-of-interest guards: exposes no ancestry list, run keys,
        /// or credentials, and grants no privilege.
        fn actor_in_lineage_of(&self, person: Id) -> bool {
            let _ = person;
            false
        }
    };
}
pub(super) use methods;
