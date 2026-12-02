//! The forms of this pack's verbs and of its port, and the forms of `lens` it calls with. Every form is encoded with
//! postcard, fields in the order written. The forms of `lens` are spelt again here from its published names (a pack's
//! crate names no other pack's crate); `tests/gate/lens_stand_in.rs` speaks them byte for byte.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

/// The names of the forms.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SELECT_ARGS: Name = Name::new("lensadopt.form.select_args");
    pub const CLEAR_ARGS: Name = Name::new("lensadopt.form.clear_args");
    pub const SLOT_WRITTEN: Name = Name::new("lensadopt.form.slot_written");
    pub const SLOT_ARGS: Name = Name::new("lensadopt.form.slot_args");
    pub const LIVE: Name = Name::new("lensadopt.form.live");
    pub const OFFERS: Name = Name::new("lensadopt.form.offers");
    pub const REGEN_ARGS: Name = Name::new("lensadopt.form.regen_args");
    pub const REGENERATED: Name = Name::new("lensadopt.form.regenerated");
    pub const COMPARE_ARGS: Name = Name::new("lensadopt.form.compare_args");
    pub const COMPARED: Name = Name::new("lensadopt.form.compared");
    pub const INTENT_ARGS: Name = Name::new("lensadopt.form.intent_args");
    pub const INTENT_SAVED: Name = Name::new("lensadopt.form.intent_saved");
    pub const GENERATE_REQUEST: Name = Name::new("lensadopt.form.generate_request");
    pub const GENERATED: Name = Name::new("lensadopt.form.generated");
    // NAMES[lens]: the forms of `lens`, as `shared/names/lens.md` publishes them.
    pub const LENS_FILE: Name = Name::new("lens.form.file");
    pub const LENS_CHECKED: Name = Name::new("lens.form.checked");
    pub const LENS_PROPOSED: Name = Name::new("lens.form.proposed");
    pub const LENS_EXPORT_ARGS: Name = Name::new("lens.form.export_args");
    pub const LENS_EXPORTED: Name = Name::new("lens.form.exported");
    pub const LIVE_REQUEST: Name = Name::new("lens.form.live_request");
    pub const LIVE_ANSWER: Name = Name::new("lens.form.live_answer");
}

// ---- the forms of `lens` (NAMES[lens], as of its forms at c573689f) ---------------------------------------------------

/// One view of one pack: `view` is a wire token (`inbox`) of the pack `pack`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Slot {
    pub pack: Name,
    pub view: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ReadRole {
    ClaimSet,
    EntitySet,
    Timeline,
    QueryResult,
    ActionTarget,
}

/// A read a lens names: its handle in the tree, what it gives, the read verb and that verb's arguments, and whether
/// the call's place goes in the verb's frame (lens' names, line 6c7f716e).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ReadDecl {
    pub handle: String,
    pub role: ReadRole,
    pub verb: Name,
    pub args: Vec<u8>,
    pub place_in_frame: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionDecl {
    pub command: String,
    pub verb: Name,
    pub input: Vec<u8>,
}

/// A lens file: the tree (JSON text of the wire's `GeneratedLens`), its reads, its actions and the intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LensFile {
    pub slot: Slot,
    pub tree: String,
    pub reads: Vec<ReadDecl>,
    pub actions: Vec<ActionDecl>,
    pub intent: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtomCount {
    pub primitive: String,
    pub count: u32,
}

/// What `lens.check` answers. `fingerprint` is over the reads alone; `structure` over the layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    pub fingerprint: Id,
    pub structure: Id,
    pub reads: Vec<ReadDecl>,
    pub referenced: Vec<String>,
    pub atoms: Vec<AtomCount>,
    pub kit_version: u16,
    pub apps_contract_version: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    pub version: Id,
    pub fingerprint: Id,
}

/// The input of `lens.export`: with `with_intent` false the exported file's `intent` is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportArgs {
    pub version: Id,
    pub with_intent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exported {
    pub version: Id,
    pub fingerprint: Id,
    pub file: Option<LensFile>,
    pub file_hash: Option<Id>,
}

/// The request of `lens.live.version`, asked at the place where the lens is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveRequest {
    pub slot: Slot,
}

/// The answer of `lens.live.version`: the live version of the slot at that place, or none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveAnswer {
    pub version: Option<Id>,
}

// ---- this pack's forms ------------------------------------------------------------------------------------------

/// `lensadopt.select`: the exact version (its id and its fingerprint) and the version the caller expects to replace
/// (`None`: the slot is empty now). Called at the slot's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectArgs {
    pub slot: Slot,
    pub version: Id,
    pub fingerprint: Id,
    pub replaces: Option<Id>,
}

/// `lensadopt.clear`: the slot and the version the caller expects to take away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClearArgs {
    pub slot: Slot,
    pub replaces: Option<Id>,
}

/// What a write of a slot answers: the key's id of the row written and the live version after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotWritten {
    pub row: Id,
    pub live: Option<Id>,
}

/// The input of `lensadopt.live` and `lensadopt.offers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotArgs {
    pub slot: Slot,
}

/// What `lensadopt.live` answers: the live version (the newest selection by the core's stamp) and who selected it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Live {
    pub version: Option<Id>,
    pub fingerprint: Option<Id>,
    pub selected_by: Option<Id>,
}

/// How a regenerated version differs from the live one in what it reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Comparison {
    /// The same reads (same fingerprint), another layout.
    LayoutOnly,
    /// One more read verb, one less, or the same verb with another filter: the reads added and taken away.
    ReadsChanged { added: Vec<ReadDecl>, removed: Vec<ReadDecl> },
    /// The same reads and the same layout.
    Same,
}

/// One open offer of a slot: a version nobody has selected yet. `layout_only` is the label its regeneration stored.
/// `against` and `comparison`: the version it was compared with and how it differs, made again for this caller;
/// both `None` when the caller is not shown that version or the two cannot be compared (a first version has no
/// `against` and reads all it reads as added).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub version: Id,
    pub fingerprint: Id,
    pub layout_only: bool,
    pub against: Option<Id>,
    pub comparison: Option<Comparison>,
    pub proposer: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offers {
    pub offers: Vec<Offer>,
}

/// `lensadopt.regen`: the slot, and the read verbs the new lens may name (a generated file that names another is
/// rolled back). The amount held and the payer's line come in the input's frame (`ActInput::amount`,
/// `ActInput::payer`), never in these bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegenArgs {
    pub slot: Slot,
    pub read_verbs: Vec<Name>,
}

/// Where a regeneration stopped (the old `LensRegenFailurePhase`, its phases that remain in this pack).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegenPhase {
    /// The generator answered no tree.
    Compile,
    /// `lens.check` refused the tree (an unknown atom, a bound), it names a read verb the caller did not allow, or
    /// it is of another kit or apps contract than the request targeted.
    Validate,
    /// The two versions could not be compared.
    BehaviorDiff,
}

/// What `lensadopt.regen` answers: ids and counts, never words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Regenerated {
    /// A new version was offered: `layout_only` or not, with how many reads were added and taken away.
    Offered { version: Id, layout_only: bool, added: u32, removed: u32 },
    /// The generated file was the live one again, whole: nothing was offered.
    Unchanged { version: Id },
    /// Nothing was kept; the live version stays.
    RolledBack { phase: RegenPhase },
}

/// `lensadopt.compare`: two versions of `lens`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareArgs {
    pub from: Id,
    pub to: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compared {
    pub comparison: Comparison,
}

/// `lensadopt.intent.save`: the words a slot's lens is made from, and the pack that fills `lensadopt.generator` for
/// THIS slot (`None`: no new version is made). Called at the slot's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentArgs {
    pub slot: Slot,
    pub text: String,
    pub generator: Option<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentSaved {
    pub intent: Id,
}

/// The request of `lensadopt.generator.generate`: the intent, the kit and the apps contract the tree is written for
/// (both 0: a first version, none targeted), and the read verbs the lens may name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerateRequest {
    pub slot: Slot,
    pub intent: String,
    pub kit_version: u16,
    pub apps_contract_version: u16,
    pub read_verbs: Vec<Name>,
}

/// The answer of `lensadopt.generator.generate`: a tree, with its reads and actions (`tree` empty: no tree).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generated {
    pub tree: String,
    pub reads: Vec<ReadDecl>,
    pub actions: Vec<ActionDecl>,
}
