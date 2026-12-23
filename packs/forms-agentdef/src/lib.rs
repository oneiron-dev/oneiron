//! The forms of `agentdef`'s reads: a definition and its versions, the blocks of its instructions, what was made from
//! it, the seat an agent stands on. Every other crate that sends or reads one names this crate: `pack-agent-
//! definitions` is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the
//! order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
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
