//! The forms of a lens: its file with the reads and the actions it declares, what the checks say of it, its export,
//! and the port `lens.live` that names the version in a slot. Every other crate that sends or reads one names this
//! crate: `pack-lens` is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in
//! the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-lens` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To name a
//! kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

/// Additive JSON contracts for GenUI themes; not part of a frozen lens file.
pub mod theme;
pub use theme::*;

/// The kinds of row `lens` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One frozen version of a lens: an entity of Memory's whose document is the JSON text of a [`crate::LensFile`].
    pub const LENS: Name = Name::new("lens.lens");
    /// One state of one card sent into a conversation; each change is a new row of the card.
    pub const CARD: Name = Name::new("lens.card");
    /// The table of the card rows.
    pub const TABLE_CARD: Name = CARD;
}

/// A slot: the view `view` of the pack `pack`. WHERE it is read is the place of the call, never a field.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Slot {
    pub pack: Name,
    /// The view's name inside its pack: a wire token (`inbox`, `ledger`).
    pub view: String,
}

/// What a read of a lens gives, as the wire's handle roles (`claim_set`, `entity_set`, `timeline`, `query_result`,
/// `action_target`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ReadRole {
    ClaimSet,
    EntitySet,
    Timeline,
    QueryResult,
    /// Reach for an action only: its rows are never shown.
    ActionTarget,
}

/// One read a lens names: the handle its atoms refer to, what it gives, the read verb and its arguments.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReadDecl {
    /// The handle's name in the tree (a wire token).
    pub handle: String,
    pub role: ReadRole,
    /// A READ verb of any pack or of the core; it is called as the viewer.
    pub verb: Name,
    /// That verb's arguments, in that verb's own input form.
    pub args: Vec<u8>,
    /// True for a read verb that reads its place from its input's frame (`PlaceFrom::Input`): the frame of the call
    /// then names the place of the drawing. False for a verb that acts at the place of the call; a read written as JSON
    /// may leave it out for that.
    #[serde(default)]
    pub place_in_frame: bool,
}

/// One action a lens names: the command of a control, and the ONE verb call it stands for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ActionDecl {
    /// The control's command in the tree (a wire token: the `command` of its `action`).
    pub command: String,
    pub verb: Name,
    /// That verb's arguments, in that verb's own input form.
    pub input: Vec<u8>,
}

/// One lens as a file: what a pack ships, what `lens.propose` freezes, what `lens.export` answers. Its JSON text is
/// the `Tree` document of a `lens.lens` entity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LensFile {
    pub slot: Slot,
    /// The JSON text of the wire's `GeneratedLens` (the root node, the kit version, the apps contract version).
    pub tree: String,
    /// The reads its atoms are bound to, by handle.
    pub reads: Vec<ReadDecl>,
    /// What its controls may resolve to (`lens.action.resolve` answers no other).
    pub actions: Vec<ActionDecl>,
    /// The prompt the tree was compiled from. It travels beside the tree; `lens` never runs it.
    pub intent: String,
}

/// `lens.check` answers this for a file of the closed set; `lens.propose` checks the same way first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    /// The core's fingerprint, purpose `lens.fingerprint`, over what the version DOES: every read named (handle, role,
    /// verb, arguments), the handles the atoms point at, and every action named (command, verb, input), each sorted.
    /// Two files with the same value read the same rows for the same viewer and resolve each command to the same
    /// verb call, whatever their layout and their words.
    pub fingerprint: Id,
    /// The same purpose over the atom structure, the bound handles and the atom inventory (no text, no node id): it
    /// changes with the layout.
    pub structure: Id,
    /// The reads the file names, sorted.
    pub reads: Vec<ReadDecl>,
    /// The handles its atoms really point at (a row's target, a select-all's predicate), sorted.
    pub referenced: Vec<String>,
    /// How many atoms of each primitive the tree holds, by the primitive's wire name, sorted.
    pub atoms: Vec<AtomCount>,
    /// The pair THE FILE carries: the `kit_version` and the `apps_contract_version` its tree's JSON states, as
    /// decoded (never worked out from its atoms, never the build's).
    pub kit_version: u16,
    pub apps_contract_version: u16,
    /// The pair of the INSTALLED pack `lens` itself: the atom kit and the apps contract this build draws and
    /// proposes at. A file whose own pair is another is drawn where it is stored and is not proposed anew: a
    /// regeneration targets THIS pair.
    pub current_kit_version: u16,
    pub current_apps_contract_version: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AtomCount {
    pub primitive: String,
    pub count: u32,
}

/// What `lens.propose` answers: ids only (a write's answer is kept).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    /// The id of the `lens.lens` entity: the frozen version.
    pub version: Id,
    pub fingerprint: Id,
}

/// The input of `lens.export`: one version by its id, and whether the prompt it was compiled from travels with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportArgs {
    pub version: Id,
    /// False: the exported file's `intent` is empty. The old engine sent the prompt unless the sharer said no.
    pub with_intent: bool,
}

/// What `lens.export` answers: the file and the hash of its encoded bytes; a reader whose view is narrowed gets no
/// tree (`file` is none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exported {
    pub version: Id,
    pub fingerprint: Id,
    pub file: Option<LensFile>,
    /// The fingerprint of `file`'s postcard bytes, purpose `lens.fingerprint`; none when the file is withheld.
    pub file_hash: Option<Id>,
    /// Who proposed the version: the writer the Gate proved for the act that froze it (the stamp of the version's
    /// row). None only where the row does not say.
    pub proposer: Option<Id>,
}

/// The request of the port operation `lens.live.version`: asked at the place where the lens is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveRequest {
    pub slot: Slot,
}

/// Its answer: the id of the live `lens.lens` version of that slot at the call's place, or none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveAnswer {
    pub version: Option<Id>,
}
