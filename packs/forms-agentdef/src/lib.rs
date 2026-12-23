//! The forms of `agentdef`'s reads: a definition and its versions, the blocks of its instructions, what was made from
//! it, the seat an agent stands on, what a launch runs on (`agentdef.resolve`). Every other crate that sends or reads
//! one names this crate: `pack-agent-definitions` is the publisher, and no other crate spells a type of it. Postcard,
//! the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::definition::{ContextPatch, Cut, ForkedContext};
use core_pack_api::rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

/// The fields of one version of a definition: the input of a save and the heart of what `get` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Definition {
    /// Shown to people; searched by words. Not empty.
    pub name: String,
    pub description: String,
    /// The text document of the version.
    pub instructions: String,
    pub skills: Vec<SkillRef>,
    /// The tool connectors it uses, by name.
    pub connectors: Vec<String>,
    /// The models it may use, in its owner's order. Empty: the house's routing.
    pub models: Vec<String>,
    /// The voice it names (a value of `agent-voices`).
    pub voice: Option<String>,
    /// The name of its persona hole (what fills it is `persona`'s); a definition holds no persona (ADEF-I6).
    pub persona_hole: Option<String>,
    /// The seat that runs it; `None` reads `agentdef.default_seat`.
    pub seat: Option<Name>,
    pub bound: Bound,
    /// Values for dials of other packs, by their key (`tasks.refusal`, `room.posture`, ...).
    pub dials: Vec<DialValue>,
}

/// A skill the definition names, with the least version it needs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SkillRef {
    pub name: String,
    pub min_version: Option<String>,
}

/// The bound: what an agent made from the version may do at most. At an admit it becomes the lines of the
/// resident's Grant, cut to what the giver may pass on; at a spawn, the narrowing the child's run carries.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
    /// The verbs (powers) it may use.
    pub verbs: Vec<Name>,
    /// The places it may act at; empty: the place it is made at.
    pub places: Vec<Place>,
    /// Its writes wait as proposals instead of landing (the old plan mode).
    pub propose_only: bool,
}

/// One dial's value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialValue {
    pub key: Name,
    pub value: Value,
}

/// One version of one definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct VersionRef {
    pub definition: Id,
    pub version: u32,
}

/// `agentdef.get`: one version (`None`: the newest) of one definition at the call's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetArgs {
    pub definition: Id,
    pub version: Option<u32>,
}

/// What `agentdef.get` answers. Its order is the encoding's. `F`: the publisher answers the fields with the names a save
/// gave their models behind their last byte, and a reader of the plain [`Definition`] reads up to there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionSeen<F = Definition> {
    pub made: VersionRef,
    pub version_id: Id,
    /// The newest version of the definition.
    pub newest: u32,
    pub on: bool,
    pub retired: bool,
    pub forked_from: Option<VersionRef>,
    pub place: Place,
    /// When the version was saved (the recording clock), and by whom.
    pub saved_at: Moment,
    pub saved_by: Id,
    /// The version's fields as saved: `seat` is `None` when it names none (the seat in force is `agentdef.seat_of`'s).
    pub fields: F,
}

/// `agentdef.list`: the definitions at the call's place, newest version each; `words` searches their names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub words: Option<String>,
    pub with_retired: bool,
}

/// One definition as `list` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionListed {
    pub newest: VersionRef,
    pub name: String,
    pub on: bool,
    pub retired: bool,
}

/// `agentdef.made_from`: who lives from a definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeFromArgs {
    pub definition: Id,
}

/// Whether a `made` row names a resident (a person of People's) or a child run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadeAs {
    Resident,
    Run,
}

/// One `agentdef.made` row as `made_from` gives it, and as it is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeSeen {
    pub from: VersionRef,
    pub made: Id,
    pub made_as: MadeAs,
    pub by: Id,
    pub at: Moment,
}

/// `agentdef.seat_of`: the agent, by its id (a person of People's, or a run's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOfArgs {
    pub agent: Id,
}

/// What `agentdef.seat_of` answers: the definition and the version the agent was made from, the definition's state,
/// and the seat resolved (the version's seat, or the default seat in force, `agentdef.default_seat`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOf {
    pub definition: Id,
    pub version: u32,
    pub on: bool,
    pub retired: bool,
    pub seat: Name,
}

/// One entry of a tree, as a caller writes it. The order of the fields is the wire's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Stable: an edit names the entry by it.
    pub id: String,
    /// The zone it stands in; `None`: the root.
    pub parent: Option<String>,
    /// Its position among its siblings, which stand in the order of (key, id).
    pub key: String,
    pub labels: Vec<String>,
    /// The text of a block; `None`: a zone, which holds entries.
    pub text: Option<String>,
}

/// One edit of a tree. The order of the variants is the wire's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    /// The block with this id gets this text; its id, position and labels stay.
    Replace(String, String),
    /// The entry with this id goes, and it alone: a zone goes in one save with what stands in it.
    Drop(String),
    /// A new entry.
    Add(Entry),
}

/// What a fork changes of its base, and nothing else of it. Left out as text: its caller's own definition, followed
/// and not pinned, no edit, and every list as the base has it. An empty list is a list: none of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Patch {
    pub base: Option<VersionRef>,
    /// The base stays the version named. False: each new launch takes the newest of that definition.
    pub pin: bool,
    pub edits: Vec<Edit>,
    pub models: Option<Vec<String>>,
    pub connectors: Option<Vec<String>>,
    pub verbs: Option<Vec<Name>>,
    pub places: Option<Vec<Place>>,
}

/// `agentdef.resolve`: what a launch of a kind of agent runs on, expanded from its root. The first three are what
/// `agent-dispatch`, `agent-loop`, `seat-endpoint` and the Gate ask; the rest are for who asks for an exact version of a
/// document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResolveInput {
    /// The choice of a new launch by an agent made from `own`: the template of this name or selector, or its own
    /// version, with the change of this one launch.
    Select {
        own: VersionRef,
        kind: String,
        template: Option<String>,
        one_shot: Option<Patch>,
    },
    /// What a recorded launch ran on: the versions the Gate recorded, as they were then.
    Run { child: Id },
    /// One version as it stands under its label.
    Inspect { version: VersionRef },
    /// Every exact cut saved under a label: several where machines that did not know of each other each saved one.
    Cuts { version: VersionRef },
    /// One of those cuts, by itself.
    InspectCut { version: VersionRef, cut: Cut },
    /// A version (at one of its cuts) as blocks of every kind, in their order. Nothing is asked or run.
    Blocks {
        version: VersionRef,
        cut: Option<Cut>,
    },
    /// `Select` for a launch whose call changes the view its child is given: that change beside the rest.
    InContext {
        own: VersionRef,
        kind: String,
        template: Option<String>,
        one_shot: Option<Patch>,
        context: Box<ContextPatch>,
    },
}

/// What a launch runs on: `agentdef.resolve` answers the first three questions with an `Option` of it (`None`: a run
/// started before a launch recorded what it ran on). The digest the Gate records of it is of `fields` and `entries`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolved {
    pub kind: String,
    /// The exact versions it is made of, from the root to the leaf.
    pub chain: Vec<VersionRef>,
    /// The fields of all of them together, the instructions rendered.
    pub fields: Definition,
    pub entries: Vec<Entry>,
    /// What the leaf changes: the change of this one launch, else what a saved partial fork says.
    pub delta: Option<Patch>,
    /// The run the leaf was promoted from.
    pub from_child: Option<Id>,
}

/// What a launch runs on that changes the view its child is given, and what it changes of it. `agentdef.resolve` answers
/// it behind [`IN_CONTEXT`], where the answer for any other launch begins as an `Option` does: that one's bytes are what
/// they were.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedInContext {
    pub resolved: Resolved,
    pub context: ForkedContext,
}

/// The first byte of an answer of `agentdef.resolve` that is a [`ResolvedInContext`].
pub const IN_CONTEXT: u8 = 4;
