use super::*;
use crate::ContentHash;
use crate::definition::{Block, ContextPatch, Cut, Layer, Reference};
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
    /// The views of the one that opened the child, as they were applied then: whole, so that the
    /// child reads nobody's definition to have them. None where the opener had made none.
    pub views: Vec<AppliedView>,
    /// What the child's opening changes of the view it is given; `None`: nothing, or the act is made at another place.
    pub context: Option<ChildContext>,
}

/// What the opening of a dispatch child changes of the view of one kind it starts with, bound to the child when it was
/// opened. Until the child makes a view of its own, its view is the given one with these changes laid over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildContext {
    /// The kind of view that is changed.
    pub view: Name,
    /// The very version of a view the child starts with, in place of the one the opener was shown.
    pub pin: Option<Cut>,
    /// In the order they are laid in.
    pub changes: Vec<ChildChange>,
}

/// Changes a child starts with, and whose they are: of the opener's view, of the definition the child was started from, or
/// of the call that opened it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildChange {
    pub layer: Layer,
    pub says: ChangeSaid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeSaid {
    /// Kept by this version of a definition. They are read there, by whoever is shown it, and held to the digest.
    Kept { at: Reference, digest: ContentHash },
    /// Said in the call that opened the child, or in the one that opened its opener, and the rows that call is of: an
    /// erase of one of them takes what was said.
    Call {
        says: ContextPatch,
        made_from: Vec<RowKey>,
    },
    /// Said in such a call, and taken by an erase since. The view it was of is not there to be shown.
    Erased,
}

/// One view of the context board as it was applied: what a reader made of a preset of the board, at the
/// exact version it had, and the preset it was made from. The board keeps it in the reader's layout row
/// and the Gate copies it to a child; neither reads the definition again for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedView {
    /// The kind of definition it is.
    pub kind: Name,
    pub cut: Cut,
    pub blocks: Vec<Block>,
    pub made_from: Cut,
    /// The blocks of the preset it was made from, as they were then.
    pub preset: Vec<Block>,
}

/// What of a layout row waits for the reader's next turn: the layout and the views as they will be. The
/// board writes it beside the edits themselves, so that the Gate, which knows no edit of a layout, can
/// tell what a later run of the reader was shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextLayout<L> {
    /// When the last of the edits was made.
    pub at: Moment,
    /// The run they were made in ([`CoreCalls::agent_run`]); `None`: in none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<Id>,
    pub layout: L,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<AppliedView>,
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
        /// narrowed to a verb whose pack marks it [`crate::VerbMark::AsksLiveAgent`] (`false` for any other
        /// verb, any human, any person who is out or unknown, or any stopped act). Does not expose the
        /// roster, labels, keys, or Grants.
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
