//! The pack's input and output forms: the arguments inside the core's frame and the output bytes of each verb, and
//! the request and the answer of the port `lens.live`. All are encoded with postcard, fields in the order written
//! here. Where a field holds a tree, a render or a surface it holds the JSON TEXT of the wire's type ([`crate::wire`]):
//! the wire is JSON, and a host reads it as such.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const RENDER_ARGS: Name = Name::new("lens.form.render_args");
    pub const RENDERED: Name = Name::new("lens.form.rendered");
    pub const ACTION_ARGS: Name = Name::new("lens.form.action_args");
    pub const ACTION: Name = Name::new("lens.form.action");
    pub const REF_MAKE_ARGS: Name = Name::new("lens.form.ref_make_args");
    pub const REF: Name = Name::new("lens.form.ref");
    pub const REF_RESOLVED: Name = Name::new("lens.form.ref_resolved");
    pub const FILE: Name = Name::new("lens.form.file");
    pub const CHECKED: Name = Name::new("lens.form.checked");
    pub const LIST_ARGS: Name = Name::new("lens.form.list_args");
    pub const LISTED: Name = Name::new("lens.form.listed");
    pub const VERSION_ARGS: Name = Name::new("lens.form.version_args");
    pub const EXPORT_ARGS: Name = Name::new("lens.form.export_args");
    pub const EXPORTED: Name = Name::new("lens.form.exported");
    pub const PROPOSED: Name = Name::new("lens.form.proposed");
    pub const WITHDRAWN: Name = Name::new("lens.form.withdrawn");
    pub const CARD_EMIT_ARGS: Name = Name::new("lens.form.card_emit_args");
    pub const CARD_PATCH_ARGS: Name = Name::new("lens.form.card_patch_args");
    pub const CARD_RESPOND_ARGS: Name = Name::new("lens.form.card_respond_args");
    pub const CARD_ARGS: Name = Name::new("lens.form.card_args");
    pub const CARD_READ_ARGS: Name = Name::new("lens.form.card_read_args");
    pub const CARD_STATE: Name = Name::new("lens.form.card_state");
    pub const CARD_READ: Name = Name::new("lens.form.card_read");
    pub const LIVE_REQUEST: Name = Name::new("lens.form.live_request");
    pub const LIVE_ANSWER: Name = Name::new("lens.form.live_answer");
}

/// A slot: the view `view` of the pack `pack`. WHERE it is read is the place of the call, never a field.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Slot {
    pub pack: Name,
    /// The view's name inside its pack: a wire token (`inbox`, `ledger`).
    pub view: String,
}

/// What a read of a lens gives, as the wire's handle roles (`claim_set`, `entity_set`, `timeline`, `query_result`,
/// `action_target`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ReadRole {
    ClaimSet,
    EntitySet,
    Timeline,
    QueryResult,
    /// Reach for an action only: its rows are never shown.
    ActionTarget,
}

/// One read a lens names: the handle its atoms refer to, what it gives, the read verb and its arguments.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ReadDecl {
    /// The handle's name in the tree (a wire token).
    pub handle: String,
    pub role: ReadRole,
    /// A READ verb of any pack or of the core; it is called as the viewer.
    pub verb: Name,
    /// That verb's arguments, in that verb's own input form.
    pub args: Vec<u8>,
    /// True for a read verb that reads its place from its input's frame (`PlaceFrom::Input`): the frame of the call
    /// then names the place of the drawing. False for a verb that acts at the place of the call.
    pub place_in_frame: bool,
}

/// One action a lens names: the command of a control, and the ONE verb call it stands for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// The prompt the tree was compiled from. It travels beside the tree and is never run by this pack.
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

/// The input of `lens.withdraw`: one version by its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionArgs {
    pub version: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdrawn {
    pub version: Id,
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

/// `lens.list`: the versions of a slot that stand at the call's place (a withdrawn one is archived and not listed),
/// newest first, from `after` on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub slot: Slot,
    /// The last version of the page before; none: from the newest.
    pub after: Option<Id>,
    /// How many; none or more than `lens.list.page_max`: that key's value.
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub versions: Vec<ListedVersion>,
    /// True when more versions follow the last one given.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedVersion {
    pub version: Id,
    pub fingerprint: Id,
}

/// Which lens to draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderWhat {
    /// One named version, by the id `lens.propose` answered.
    Version(Id),
    /// The lens of a slot: the live version (the port `lens.live`); else the file the slot's pack shipped; else the
    /// default view.
    Slot(Slot),
}

/// `lens.render`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderArgs {
    pub what: RenderWhat,
    /// What the calling host can draw: the JSON text of the wire's `GeneratedUiSurfaceCapabilities`; empty: every
    /// atom of the kit.
    pub surface: String,
}

/// Where the drawn lens came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderSource {
    /// The version named in the call.
    Named,
    /// The version the filler of `lens.live` named.
    Live,
    /// The file the slot's pack shipped.
    Shipped,
    /// The default view.
    Default,
}

/// What `lens.render` answers. A read: nothing of it is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    pub source: RenderSource,
    /// The version drawn; none for a shipped file and for the default view.
    pub version: Option<Id>,
    pub fingerprint: Id,
    /// The JSON text of the wire's `GeneratedUiRender`, lowered to the surface. It holds no row: an atom names a
    /// handle, and the rows of a handle are in `reads`.
    pub render: String,
    /// One answer per read the lens names, in the file's order: what the read verb answered THIS viewer.
    pub reads: Vec<ReadAnswer>,
    /// How many READS of the lens gave this viewer no answer (refused, or waiting): counted, and their rows never
    /// shown. It counts reads, not rows: the rows a read's own verb leaves out are that verb's to count.
    pub withheld: u32,
    /// For the default view: the reference of every atom that shows a row, made from the row as this viewer read it.
    pub refs: Vec<AtomRef>,
    /// How many atoms were lowered to their fallback text for this surface.
    pub lowered: u32,
}

/// The reference of one atom of a rendering: which row it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtomRef {
    /// The atom's id in the render.
    pub atom: String,
    pub reference: LensRef,
}

/// What one read of a lens answered the viewer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadAnswer {
    pub handle: String,
    pub verb: Name,
    /// The read verb's output, in that verb's own output form; none when the viewer was refused it (or it waits).
    pub output: Option<Vec<u8>>,
    /// The word the viewer's own call of the read was refused with, when it was.
    pub refused: Option<Name>,
}

/// `lens.action.resolve`: what a control of a rendering means.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionArgs {
    pub what: RenderWhat,
    /// The JSON text of the wire's `GeneratedUiActionEvent`, as the host got it from the control.
    pub event: String,
    /// What the clicker SAW: the `fingerprint` that `lens.render` answered for the drawing the control was on. A
    /// click on a drawing that the lens named by `what` no longer gives (the slot moved to a version that reads or
    /// resolves otherwise) is refused `lens.stale_ref`: the host draws again.
    pub saw: Id,
}

/// One verb call, for the host to make AS THE CLICKER. This pack executes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub verb: Name,
    /// The arguments of that verb, in its own input form.
    pub input: Vec<u8>,
}

/// Where in a row a reference points.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locator {
    /// The whole row (an atom).
    Whole,
    /// Bytes `from..to` of the row's text, on character boundaries.
    TextSpan { from: u64, to: u64 },
    /// A locator in a form of the row's own kind (a span of time of an artifact): the form's name and its bytes.
    InForm { form: Name, bytes: Vec<u8> },
}

/// `lens.ref.make`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefMakeArgs {
    pub row: RowKey,
    pub locator: Locator,
}

/// A reference: the form another pack stores and hands back. It grants nothing: `lens.ref.resolve` reads the row
/// again under the reader's own view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LensRef {
    pub row: RowKey,
    pub locator: Locator,
    /// The fingerprint, purpose `lens.ref`, of what the locator covered when the reference was made.
    pub pinned: Id,
}

/// What `lens.ref.resolve` answers; `lens.not_visible` for a row that is missing or not shown, `lens.stale_ref`
/// when what the locator covers has changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefResolved {
    pub row: RowKey,
    pub locator: Locator,
    /// What the locator covers: all of it, or its first `lens.ref.snippet_chars` characters where that is set.
    pub snippet: String,
}

/// The state of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CardPhase {
    Generating,
    Active,
    /// One response or more was recorded AS ITS CALLER SAID IT. Nothing checks the receipt a response names, so
    /// this state closes nothing: the card takes a later response on the same checks. A host that needs to know
    /// that a click really ran reads the receipt of the verb call itself.
    Responded,
    Archived,
}

/// `lens.card.emit`: one part of a card (a segment of the wire), at the turn's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardEmitArgs {
    /// The row of the turn the card is sent into; the card goes with it on an erase.
    pub turn: RowKey,
    /// The JSON text of one `GeneratedUiSegment` of the wire.
    pub segment: String,
    /// The caller's word that this is the last part. It is kept with the row and decides nothing: the card is
    /// active from the part that makes its stream whole.
    pub last: bool,
}

/// `lens.card.patch`: RFC 6902 operations on the card's `$state`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardPatchArgs {
    pub turn: RowKey,
    pub card: String,
    /// The JSON text of the wire's `GeneratedUiStatePatch`.
    pub patch: String,
}

/// `lens.card.respond`: a response names the receipt of the verb call it stands for and the tree it saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRespondArgs {
    pub turn: RowKey,
    pub card: String,
    /// The act of the verb call the clicker made.
    pub receipt: Id,
    /// The fingerprint of the card's tree as the clicker saw it: the `fingerprint` that `lens.card.read` answered.
    /// A response to a card that reads otherwise now is refused `lens.stale_ref`.
    pub saw: Id,
}

/// `lens.card.read`: one card of a turn, for a surface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardReadArgs {
    pub turn: RowKey,
    pub card: String,
    /// What the calling host can draw, as for `lens.render`; empty: every atom of the kit.
    pub surface: String,
}

/// `lens.card.archive`: one card of a turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardArgs {
    pub turn: RowKey,
    pub card: String,
}

/// What a card's writes answer: a state and counts, no content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardState {
    pub phase: CardPhase,
    /// How many rows the card has now.
    pub rows: u32,
}

/// What `lens.card.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRead {
    pub phase: CardPhase,
    /// The JSON text of the wire's `GeneratedUiRender`, lowered to the surface; a card not yet whole gives what its
    /// parts hold.
    pub render: String,
    /// The fingerprint of a whole card's tree, before any lowering: what `lens.card.respond` names as `saw`. None
    /// for a card that is not whole yet.
    pub fingerprint: Option<Id>,
    pub lowered: u32,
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

/// Walks every form the declaration names, once each, with the Rust
/// type its bytes are (the FormWalker seam): an input is the `args`
/// inside the core's frame, an output the answer's bytes.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<RenderArgs>(names::RENDER_ARGS);
    w.form::<Rendered>(names::RENDERED);
    w.form::<ActionArgs>(names::ACTION_ARGS);
    w.form::<Action>(names::ACTION);
    w.form::<RefMakeArgs>(names::REF_MAKE_ARGS);
    w.form::<LensRef>(names::REF);
    w.form::<RefResolved>(names::REF_RESOLVED);
    w.form::<LensFile>(names::FILE);
    w.form::<Checked>(names::CHECKED);
    w.form::<ListArgs>(names::LIST_ARGS);
    w.form::<Listed>(names::LISTED);
    w.form::<VersionArgs>(names::VERSION_ARGS);
    w.form::<ExportArgs>(names::EXPORT_ARGS);
    w.form::<Exported>(names::EXPORTED);
    w.form::<Proposed>(names::PROPOSED);
    w.form::<Withdrawn>(names::WITHDRAWN);
    w.form::<CardEmitArgs>(names::CARD_EMIT_ARGS);
    w.form::<CardPatchArgs>(names::CARD_PATCH_ARGS);
    w.form::<CardRespondArgs>(names::CARD_RESPOND_ARGS);
    w.form::<CardArgs>(names::CARD_ARGS);
    w.form::<CardReadArgs>(names::CARD_READ_ARGS);
    w.form::<CardState>(names::CARD_STATE);
    w.form::<CardRead>(names::CARD_READ);
    w.form::<LiveRequest>(names::LIVE_REQUEST);
    w.form::<LiveAnswer>(names::LIVE_ANSWER);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form
    /// its declaration names: every form the declaration names is
    /// walked, none twice, and nothing else is walked.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        assert!(walked.against(&crate::declaration()).is_ok());
    }
}
