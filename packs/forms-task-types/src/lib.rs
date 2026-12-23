//! The forms of `tasktype.of`: the type a task or a spawn was placed in, by the version of the tree it was placed by;
//! and the axis a type is split on. Every other crate that sends or reads one names this crate: `pack-task-types` is
//! the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written
//! here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-task-types` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The kinds of row `task-types` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One version of a tree (a world's, or one project's fork): a row of the pack's own table, written once.
    pub const TREE: Name = Name::new("tasktype.tree");
    /// This task or this spawn is of this type in this version of the tree, by a judgment or by a person's pin. A
    /// row of the pack's own table that names the placed row as its source: read by the readers of that row, and
    /// erased with it.
    pub const PLACEMENT: Name = Name::new("tasktype.placement");
}

/// A decision read from the tree. A type splits on one of these, never on topic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Axis {
    WinningPattern,
    WinningModel,
    TrustedCritic,
}

/// The name of one version of a tree: what the version IS. `number` counts from 1; `mark` is the fingerprint of
/// the number, the scope and the types. Two machines that propose apart can each make a version of one number: they
/// are two versions under two names, and no name ever stands for two structures (old FIX 5216). The same rows give
/// the same names on every machine and at every read: a version keeps its name for ever. Carry it whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Version {
    pub number: u64,
    pub mark: Id,
}

/// A type in one version of the tree: the stamp a placement and a reader carry.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TypeRef {
    pub node: String,
    pub version: Version,
}

/// How a placement was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlacedBy {
    /// The typed judgment answered a type with a chance outside the unsure band.
    Judgment,
    /// The rule rung (the keyword reading) answered alone: no model is seated.
    Rule,
    /// Nothing answered surely: the root ("unsure uses the root").
    Unsure,
    /// A person's pin: it stands over any judgment.
    Pin,
}

/// `tasktype.unpin` and `tasktype.of`: the placed row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedRef {
    pub placed: RowKey,
}

/// A placement as the verbs answer it: the type's id (a seeded type's is one in every world;
/// any other type's is its world's, one in the world's tree and in every fork of it), its stamp, whether the tree
/// was a project's fork, and how it was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub type_id: Id,
    pub type_ref: TypeRef,
    pub forked: bool,
    pub by: PlacedBy,
}

/// What `tasktype.of` and `tasktype.unpin` answer: the placement in force (the newest pin no unpin lifted, else
/// the judgment of the tree the place belongs to); `None` when the row has none, or the caller is not shown it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeOf {
    pub placed: Option<Placed>,
}

impl Axis {
    pub const ALL: [Axis; 3] = [
        Axis::WinningPattern,
        Axis::WinningModel,
        Axis::TrustedCritic,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Axis::WinningPattern => "winning_pattern",
            Axis::WinningModel => "winning_model",
            Axis::TrustedCritic => "trusted_critic",
        }
    }

    /// The decision's short word, as a split child's id spells it (old `SplitDecision`).
    pub const fn decision(self) -> &'static str {
        match self {
            Axis::WinningPattern => "pattern",
            Axis::WinningModel => "model",
            Axis::TrustedCritic => "critic",
        }
    }
}
