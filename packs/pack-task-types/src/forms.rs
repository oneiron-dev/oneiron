//! The pack's input and output forms, encoded with postcard inside the core's frame (`ActInput::args`), and the
//! stored forms of its rows. Fields are in the order written; an enum's variants are numbered from 0 in that order.
//! A field added later goes at the END of its form with `#[serde(default, skip_serializing_if = ...)]`.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const PLACE_ARGS: Name = Name::new("tasktype.form.place_args");
    pub const PIN_ARGS: Name = Name::new("tasktype.form.pin_args");
    pub const PLACED_REF: Name = Name::new("tasktype.form.placed_ref");
    pub const PLACED: Name = Name::new("tasktype.form.placed");
    pub const TYPE_OF: Name = Name::new("tasktype.form.type_of");
    pub const PROPOSE_ARGS: Name = Name::new("tasktype.form.propose_args");
    pub const PROPOSED: Name = Name::new("tasktype.form.proposed");
    pub const TREE_ARGS: Name = Name::new("tasktype.form.tree_args");
    pub const TREE_SEEN: Name = Name::new("tasktype.form.tree_seen");
    pub const PATH_ARGS: Name = Name::new("tasktype.form.path_args");
    pub const PATH_SEEN: Name = Name::new("tasktype.form.path_seen");
}

// ---------------------------------------------------------------------------------------------
// The tree's values
// ---------------------------------------------------------------------------------------------

/// The seven seed types, children of the root, in canon order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Seed {
    Generate,
    Refine,
    Solve,
    Research,
    Judge,
    Build,
    Negotiate,
}

/// A decision read from the tree. A type splits on one of these, never on topic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Axis {
    WinningPattern,
    WinningModel,
    TrustedCritic,
}

/// One type of the tree. `node` is the type's node id: `root`, a seed's word (`generate`, ...), or for a child a
/// split made the lower-case hex of its fingerprint (66 characters).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub node: String,
    pub parent: Option<String>,
    /// The name shown: the seed's word, or `<parent> where <axis> is <winner>`.
    pub name: String,
    pub seed: Option<Seed>,
    /// The decision this type was split out on, and the winner it collects, when a split made it.
    pub split_axis: Option<Axis>,
    pub split_winner: Option<String>,
    /// Set when this type merged away; a placement made before the merge reads through it.
    pub merged_into: Option<String>,
}

/// Which tree a version is of: a world's tree (kept at the whole of the world), or one project's fork of it (the
/// project is the place of the tree's row).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    /// A world's tree. The name stays as first published: neighbours match on it, and a stored version holds the
    /// variant's number, not its name, so a new name would change no byte and break their code.
    Vault,
    Project {
        /// The version of the world's tree this fork left.
        forked_from_version: Version,
        /// True when the fork was made at the project's birth (a domain known to be different), false when
        /// divergent receipts earned it.
        seeded_at_birth: bool,
    },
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

/// One version of a tree: its types in node-id order. `version` is its name (`tree::Tree::sealed` makes the mark).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    pub version: Version,
    pub scope: Scope,
    pub nodes: Vec<Node>,
}

/// A type in one version of the tree: the stamp a placement and a reader carry.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TypeRef {
    pub node: String,
    pub version: Version,
}

// ---------------------------------------------------------------------------------------------
// The placement
// ---------------------------------------------------------------------------------------------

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

/// `tasktype.place`: the row placed (a task's entity, a spawn's need) and what a placer may look at. Call it AT the
/// placed row's place (`ActInput::place`). The words are read for this one call and kept nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceArgs {
    pub placed: RowKey,
    pub label: Option<String>,
    pub spec_text: Option<String>,
    /// A weak prior from a typed surface, never the placement itself.
    pub kind_hint: Option<Seed>,
}

/// `tasktype.pin`: a person places a row by hand at a live type of the tree in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinArgs {
    pub placed: RowKey,
    pub node: String,
}

/// `tasktype.unpin` and `tasktype.of`: the placed row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedRef {
    pub placed: RowKey,
}

/// A placement as the verbs answer it: the type's id ([`crate::tree::type_id`]: a seeded type's is one in every world;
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

// ---------------------------------------------------------------------------------------------
// A new version of the tree
// ---------------------------------------------------------------------------------------------

/// The evidence a proposal rests on: the runs under `node` that `winner` won on `axis`, one row of `rests_on` for
/// each run (attribution's rows). The form carries no count: the verb counts the rows its act's view gives at the
/// call's place, each once in a proposal, and a reference it is not given refuses the proposal.
// CHOICE[split-evidence]: the numbers are `outcome-attribution`'s rows; the input names the rows and the verb counts
// them. What counts as a run is a row that pack's read verb gives as a run's outcome. No such verb is published
// yet, so a proposal that rests on rows is refused today (`tasktype.not_a_run`): a row of another kind is no run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub node: String,
    pub axis: Axis,
    pub winner: String,
    pub rests_on: Vec<RowKey>,
}

/// One change of the tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    /// Split `node` on `axis`: one child for each winner with enough runs.
    Split { node: String, axis: Axis, evidence: Vec<Evidence> },
    /// Merge two siblings that agree on every decision back into their parent.
    Merge { a: String, b: String, evidence: Vec<Evidence> },
    /// Fork the world's tree for the project the call is made at. Refused at a place that is not a project.
    Fork { seeded_at_birth: bool },
    /// Offer a leaf of the fork in force at `fork` (a place inside the call's) to the tree the call is made at (the
    /// world's): it takes the upstream name when the held-out runs it won (`won`, one row each) outnumber those it
    /// lost (`lost`) over enough runs. The fork and the rows are read through the caller's view, inside the call's
    /// place; the world's new version is written at the whole of the world.
    Promote { fork: Place, node: String, won: Vec<RowKey>, lost: Vec<RowKey> },
    /// Propose the shape of an earlier version again, as a new version (the undo of a proposal).
    Restore { version: Version },
    /// A person's authored tree (old Owner's door `pin_tree_as`), as the next version of the tree in force: its
    /// structure only (no seed, split or merge marks). Added at the end of the form after its first publication.
    Author { nodes: Vec<AuthoredType> },
}

/// One type of an authored tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthoredType {
    pub node: String,
    pub parent: Option<String>,
    pub name: String,
}

/// `tasktype.tree.propose`: a change of the tree in force at the call's place, read from the version `based_on`
/// (the name `tasktype.tree.read` answered: `TreeSeen::tree.version`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeArgs {
    pub based_on: Version,
    pub change: Change,
}

/// What a promotion came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Promotion {
    /// The world's tree has the leaf (or its live twin) under this stamp.
    Promoted(TypeRef),
    /// Not enough held-out runs yet: the fork keeps the leaf.
    HeldOutInsufficient,
    /// The held-out runs did not hold up: the fork keeps the leaf.
    NotUsefulUpstream,
}

/// What `tasktype.tree.propose` answers: the version written (`None` when nothing was written: a promotion that did
/// not carry, or one whose type the world's tree already holds), the types it made or names, and a promotion's end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    pub version: Option<Version>,
    pub types: Vec<TypeRef>,
    pub promotion: Option<Promotion>,
}

// ---------------------------------------------------------------------------------------------
// The reads
// ---------------------------------------------------------------------------------------------

/// `tasktype.tree.read`: the tree in force at the call's place (the project's fork when it holds one), or the
/// version asked of that tree.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TreeArgs {
    pub version: Option<Version>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeSeen {
    pub tree: Tree,
}

/// `tasktype.path`: a type's path to the root in the tree in force (or the version asked).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathArgs {
    pub node: String,
    pub version: Option<Version>,
}

/// The path from the type (first) to the root (last), each with its type id, and the thin-leaf number in force
/// (`tasktype.thin_leaf.min_receipts`): a reader whose own count for a type is below it borrows the next one's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathSeen {
    pub path: Vec<(Id, TypeRef)>,
    pub thin_leaf_min_receipts: u64,
}

// ---------------------------------------------------------------------------------------------
// The stored forms (by name)
// ---------------------------------------------------------------------------------------------

/// A row of `tasktype.placement`, written once, at the placed row's own place. Key: the placed row's table, a zero byte, its key bytes, then
/// `/judged/`, the tree's version (8 bytes, big-endian), `v` (a world's tree) or `p` (a project's fork) and the act's id; or
/// `/pin/` and the act's id; or, for the row that lifts a pin, `/unpin/` and the id of the act that pinned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacementRow {
    pub placed: RowKey,
    /// `None` on the row that lifts a pin.
    pub type_ref: Option<TypeRef>,
    pub forked: bool,
    pub by: PlacedBy,
}
