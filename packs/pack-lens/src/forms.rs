//! The pack's input and output forms: the arguments inside the core's frame and the output bytes of each verb, and
//! the ports `lens.live`, `artifacts.kind` and `hubs.taker`. All are encoded with postcard, fields in the order written
//! here. Where a field holds a tree, a render or a surface it holds the JSON TEXT of the wire's type ([`crate::wire`]):
//! the wire is JSON, and a host reads it as such.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
pub use core_pack_api::declaration::ExpectedPackage;
use core_pack_api::rows::store::RowKey;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The forms other packs write or read, written once in the crate `forms-lens`: a lens as a file with its reads and its
/// actions, what the checks say of it, its export, and the port `lens.live`.
pub use forms_lens::{
    ActionDecl, AtomCount, Checked, ExportArgs, Exported, LensFile, LiveAnswer, LiveRequest,
    Proposed, ReadDecl, ReadRole, Slot,
};

pub use forms_lens::theme::*;

pub use forms_artifacts::{
    ArtifactAsked, Carried, CarryAsked, FileMade, Pinned, Unit, VersionAsked, VersionSeen,
};

// Only the tree entry operation still lives in pack-artifacts rather than forms-artifacts.
// Keep its two postcard forms in the publisher's field order.
#[derive(Serialize, Deserialize)]
pub struct EntryAsked {
    pub artifact: RowKey,
    pub version: u64,
    pub path: String,
}

#[derive(Serialize, Deserialize)]
pub struct EntryMade {
    pub bytes: Vec<u8>,
}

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
    pub const SLOTS_ARGS: Name = Name::new("lens.form.slots_args");
    pub const SLOTS: Name = Name::new("lens.form.slots");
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
    pub const ARTIFACT_ASKED: Name = Name::new("artifacts.form.artifact_asked");
    pub const VERSION_ASKED: Name = Name::new("artifacts.form.version_asked");
    pub const VERSIONS: Name = Name::new("artifacts.form.versions");
    pub const UNITS: Name = Name::new("artifacts.form.units");
    pub const CARRY_ASKED: Name = Name::new("artifacts.form.carry_asked");
    pub const CARRIED: Name = Name::new("artifacts.form.carried");
    pub const FILE_MADE: Name = Name::new("artifacts.form.file_made");
    pub const PINNED: Name = Name::new("artifacts.form.pinned");
    pub const ENTRY_ASKED: Name = Name::new("artifacts.form.entry_asked");
    pub const ENTRY_MADE: Name = Name::new("artifacts.form.entry_made");
    /// The port `hubs.taker`: a fetched package in, the new version and its state out.
    pub const FETCHED: Name = Name::new("hubs.form.fetched");
    pub const TAKEN: Name = Name::new("hubs.form.taken");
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

/// `lens.slots`: the slots that have at least one version standing at the call's place (a withdrawn one is archived
/// and not listed), newest standing version first, from `after` on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotsArgs {
    /// The last slot's version of the page before; none: from the newest.
    pub after: Option<Id>,
    /// How many; none or more than `lens.slots.page_max`: that key's value.
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedSlots {
    pub slots: Vec<ListedSlot>,
    /// True when more slots follow the last one given.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedSlot {
    pub pack: Name,
    pub view: String,
    /// The id of the slot's newest standing version at the call's place.
    pub version: Id,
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
    /// Optional HTTP-style `If-None-Match` ETag for skipping serialization and wire transfer on unchanged renders.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "core_pack_api::room_binding::read_tail"
    )]
    pub if_none_match: Option<String>,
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// Reads that returned `Refused` or `DoneNotAtHand`, not rows omitted by a read.
    /// A held read suspends the whole drawing: there is no `Rendered` answer yet.
    pub withheld: u32,
    /// For the default view: the reference of every atom that shows a row, made from the row as this viewer read it.
    pub refs: Vec<AtomRef>,
    /// How many atoms were lowered to their fallback text for this surface.
    pub lowered: u32,
    /// `Some(true)` when `RenderArgs.if_none_match` matched `etag` (`render`, `reads`, `refs` omitted empty).
    pub not_modified: Option<bool>,
    /// Strong BLAKE3 ETag covering lens identity, lowered render, theme, reads, and refs.
    pub etag: Option<String>,
}

impl Serialize for Rendered {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            let extra = usize::from(self.not_modified.is_some()) + usize::from(self.etag.is_some());
            let mut s = to.serialize_struct("Rendered", 8 + extra)?;
            s.serialize_field("source", &self.source)?;
            s.serialize_field("version", &self.version)?;
            s.serialize_field("fingerprint", &self.fingerprint)?;
            s.serialize_field("render", &self.render)?;
            s.serialize_field("reads", &self.reads)?;
            s.serialize_field("withheld", &self.withheld)?;
            s.serialize_field("refs", &self.refs)?;
            s.serialize_field("lowered", &self.lowered)?;
            if self.not_modified.is_some() {
                s.serialize_field("not_modified", &self.not_modified)?;
            }
            if self.etag.is_some() {
                s.serialize_field("etag", &self.etag)?;
            }
            s.end()
        } else {
            let tail = if self.etag.is_some() {
                2
            } else if self.not_modified.is_some() {
                1
            } else {
                0
            };
            let mut s = to.serialize_struct("Rendered", 8 + tail)?;
            s.serialize_field("source", &self.source)?;
            s.serialize_field("version", &self.version)?;
            s.serialize_field("fingerprint", &self.fingerprint)?;
            s.serialize_field("render", &self.render)?;
            s.serialize_field("reads", &self.reads)?;
            s.serialize_field("withheld", &self.withheld)?;
            s.serialize_field("refs", &self.refs)?;
            s.serialize_field("lowered", &self.lowered)?;
            if tail >= 1 {
                s.serialize_field("not_modified", &self.not_modified)?;
            }
            if tail >= 2 {
                s.serialize_field("etag", &self.etag)?;
            }
            s.end()
        }
    }
}

impl<'de> Deserialize<'de> for Rendered {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "Rendered")]
            struct Human {
                source: RenderSource,
                version: Option<Id>,
                fingerprint: Id,
                render: String,
                reads: Vec<ReadAnswer>,
                withheld: u32,
                refs: Vec<AtomRef>,
                lowered: u32,
                #[serde(default)]
                not_modified: Option<bool>,
                #[serde(default)]
                etag: Option<String>,
            }
            let h = Human::deserialize(from)?;
            Ok(Self {
                source: h.source,
                version: h.version,
                fingerprint: h.fingerprint,
                render: h.render,
                reads: h.reads,
                withheld: h.withheld,
                refs: h.refs,
                lowered: h.lowered,
                not_modified: h.not_modified,
                etag: h.etag,
            })
        } else {
            #[derive(Deserialize)]
            struct Wire {
                source: RenderSource,
                version: Option<Id>,
                fingerprint: Id,
                render: String,
                reads: Vec<ReadAnswer>,
                withheld: u32,
                refs: Vec<AtomRef>,
                lowered: u32,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                not_modified: Option<bool>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                etag: Option<String>,
            }
            let w = Wire::deserialize(from)?;
            Ok(Self {
                source: w.source,
                version: w.version,
                fingerprint: w.fingerprint,
                render: w.render,
                reads: w.reads,
                withheld: w.withheld,
                refs: w.refs,
                lowered: w.lowered,
                not_modified: w.not_modified,
                etag: w.etag,
            })
        }
    }
}

impl Rendered {
    /// Only this payload goes to isolated components, not the host's
    /// private view or any of the data reads alongside the drawing.
    pub fn isolated_theme(&self) -> serde_json::Result<ThemeProjection> {
        #[derive(Deserialize)]
        struct Public {
            #[serde(rename = "oneiron.theme")]
            theme: ThemeProjection,
        }
        serde_json::from_str::<Public>(&self.render).map(|p| p.theme)
    }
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
    /// The read verb's output in its own form; `None` for `Refused` or `DoneNotAtHand`.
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
    /// A range in the row's own kind: `form` is the kind name and `bytes` is a postcard
    /// pair of `u64` byte offsets as in `TextSpan`. It addresses the document, claim value,
    /// or record, turn or message text. `from..to` must be nonempty and on UTF-8 boundaries.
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
    /// Optional HTTP-style `If-None-Match` ETag for skipping replay and wire transfer on unchanged cards.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "core_pack_api::room_binding::read_tail"
    )]
    pub if_none_match: Option<String>,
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardRead {
    pub phase: CardPhase,
    /// The JSON text of the wire's `GeneratedUiRender`, lowered to the surface; a card not yet whole gives what its
    /// parts hold.
    pub render: String,
    /// The fingerprint of a whole card's tree, before any lowering: what `lens.card.respond` names as `saw`. None
    /// for a card that is not whole yet.
    pub fingerprint: Option<Id>,
    pub lowered: u32,
    /// `Some(true)` when `CardReadArgs.if_none_match` matched `etag` (`render` omitted empty).
    pub not_modified: Option<bool>,
    /// Strong BLAKE3 ETag covering the card's changes, lowered render, and public theme.
    pub etag: Option<String>,
}

impl Serialize for CardRead {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            let extra = usize::from(self.not_modified.is_some()) + usize::from(self.etag.is_some());
            let mut s = to.serialize_struct("CardRead", 4 + extra)?;
            s.serialize_field("phase", &self.phase)?;
            s.serialize_field("render", &self.render)?;
            s.serialize_field("fingerprint", &self.fingerprint)?;
            s.serialize_field("lowered", &self.lowered)?;
            if self.not_modified.is_some() {
                s.serialize_field("not_modified", &self.not_modified)?;
            }
            if self.etag.is_some() {
                s.serialize_field("etag", &self.etag)?;
            }
            s.end()
        } else {
            let tail = if self.etag.is_some() {
                2
            } else if self.not_modified.is_some() {
                1
            } else {
                0
            };
            let mut s = to.serialize_struct("CardRead", 4 + tail)?;
            s.serialize_field("phase", &self.phase)?;
            s.serialize_field("render", &self.render)?;
            s.serialize_field("fingerprint", &self.fingerprint)?;
            s.serialize_field("lowered", &self.lowered)?;
            if tail >= 1 {
                s.serialize_field("not_modified", &self.not_modified)?;
            }
            if tail >= 2 {
                s.serialize_field("etag", &self.etag)?;
            }
            s.end()
        }
    }
}

impl<'de> Deserialize<'de> for CardRead {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        if from.is_human_readable() {
            #[derive(Deserialize)]
            #[serde(rename = "CardRead")]
            struct Human {
                phase: CardPhase,
                render: String,
                fingerprint: Option<Id>,
                lowered: u32,
                #[serde(default)]
                not_modified: Option<bool>,
                #[serde(default)]
                etag: Option<String>,
            }
            let h = Human::deserialize(from)?;
            Ok(Self {
                phase: h.phase,
                render: h.render,
                fingerprint: h.fingerprint,
                lowered: h.lowered,
                not_modified: h.not_modified,
                etag: h.etag,
            })
        } else {
            #[derive(Deserialize)]
            struct Wire {
                phase: CardPhase,
                render: String,
                fingerprint: Option<Id>,
                lowered: u32,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                not_modified: Option<bool>,
                #[serde(default, deserialize_with = "core_pack_api::room_binding::read_tail")]
                etag: Option<String>,
            }
            let w = Wire::deserialize(from)?;
            Ok(Self {
                phase: w.phase,
                render: w.render,
                fingerprint: w.fingerprint,
                lowered: w.lowered,
                not_modified: w.not_modified,
                etag: w.etag,
            })
        }
    }
}

/// One file of a fetched package: its path inside the tree and its bytes (canonical `hubs.taker` wire form).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFile {
    pub path: String,
    pub content: Vec<u8>,
}

/// The label an Owner gave a hub (canonical `hubs.taker` wire form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HubTrust {
    Verified,
    Community,
    Untrusted,
}

/// The static scan's verdict of the fetched bytes (canonical `hubs.taker` wire form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScanVerdict {
    Clean,
    Suspicious,
    Malicious,
    Unknown,
}

/// The static scan's risk, in rising order (canonical `hubs.taker` wire form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ScanRisk {
    None,
    Low,
    Medium,
    High,
    Critical,
}

/// The hub's governance of the package (canonical `hubs.taker` wire form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScanGovernance {
    Recommended,
    Discouraged,
    Prohibited,
}

/// What the static pass says of a package: three of a signal's axes (canonical `hubs.taker` wire form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticScan {
    pub verdict: ScanVerdict,
    pub risk: ScanRisk,
    pub governance: ScanGovernance,
}

/// The request of `hubs.taker.take`: the canonical 9-field form of `pack-hubs`, in its field order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fetched {
    pub kind: Name,
    /// The package's main file: the one its listing names, else its `SKILL.md`, else its only file.
    pub bytes: Vec<u8>,
    /// Every other file of the package.
    pub files: Vec<PackageFile>,
    pub content_hash: String,
    pub hub_ref: String,
    pub trust: HubTrust,
    pub scan: Option<StaticScan>,
    pub advisory_ids: Vec<String>,
    pub expected: Option<ExpectedPackage>,
}

/// The answer of `hubs.taker.take`: the new version and the state it landed in, for a lens always `proposed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub version: Id,
    pub state: Name,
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
    w.form::<SlotsArgs>(names::SLOTS_ARGS);
    w.form::<ListedSlots>(names::SLOTS);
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
    w.form::<ArtifactAsked>(names::ARTIFACT_ASKED);
    w.form::<VersionAsked>(names::VERSION_ASKED);
    w.form::<Vec<VersionSeen>>(names::VERSIONS);
    w.form::<Vec<Unit>>(names::UNITS);
    w.form::<CarryAsked>(names::CARRY_ASKED);
    w.form::<Carried>(names::CARRIED);
    w.form::<FileMade>(names::FILE_MADE);
    w.form::<Pinned>(names::PINNED);
    w.form::<EntryAsked>(names::ENTRY_ASKED);
    w.form::<EntryMade>(names::ENTRY_MADE);
    w.form::<Fetched>(names::FETCHED);
    w.form::<Taken>(names::TAKEN);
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
