//! The pack's published forms: the arguments and the output of each verb. Every one is encoded with postcard,
//! fields in the order written here. Another pack spells these again in its own crate: do not change one.
//!
//! A run is named by its id. The log's turns are named by their row keys, in the log's order: the pack reads them
//! through the caller's view and never takes a turn's words from an input.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use core_pack_api::room_binding::read_tail;
use serde::{Deserialize, Serialize};

pub use crate::fold_ledger::FoldKind;
/// Outcome tag of a closed `loop.step`, as `forms-agent-loop` publishes it.
pub use forms_agent_loop::StepEnd as ClosedStepEnd;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const WINDOW_ARGS: Name = Name::new("fold.form.window_args");
    pub const WINDOW: Name = Name::new("fold.form.window");
    pub const MARK_ARGS: Name = Name::new("fold.form.mark_args");
    pub const MARKED: Name = Name::new("fold.form.marked");
    pub const FOLD_REF: Name = Name::new("fold.form.fold_ref");
    pub const UNMARKED: Name = Name::new("fold.form.unmarked");
    pub const PACKET_ARGS: Name = Name::new("fold.form.packet_args");
    pub const PACKET_PUT: Name = Name::new("fold.form.packet_put");
    pub const COMPACT_ARGS: Name = Name::new("fold.form.compact_args");
    pub const COMPACT_ASKED: Name = Name::new("fold.form.compact_asked");
    pub const WRITE_ORDER: Name = Name::new("fold.form.write_order");
    pub const WRITTEN: Name = Name::new("fold.form.written");
    pub const STUB_ARGS: Name = Name::new("fold.form.stub_args");
    pub const STUB_PUT: Name = Name::new("fold.form.stub_put");
    pub const UNFOLD_ARGS: Name = Name::new("fold.form.unfold_args");
    pub const UNFOLDED: Name = Name::new("fold.form.unfolded");
    pub const IDLE_NOTE_ARGS: Name = Name::new("fold.form.idle_note_args");
    pub const IDLE_NOTED: Name = Name::new("fold.form.idle_noted");
    /// The input of the armed job `fold.idle.check`: the core's frame of the wait row it is about.
    pub const ARMED_ROW: Name = Name::new("fold.form.armed_row");
    pub const IDLE_CHECKED: Name = Name::new("fold.form.idle_checked");
    pub const IDLE_REBUILT: Name = Name::new("fold.form.idle_rebuilt");
    pub const LIST_ARGS: Name = Name::new("fold.form.list_args");
    pub const FOLD_LIST: Name = Name::new("fold.form.fold_list");
    pub const FOLD_DESCRIPTION: Name = Name::new("fold.form.fold_description");
    pub const OUTPUT_READ_ARGS: Name = Name::new("fold.form.output_read_args");
    pub const OUTPUT_BYTES: Name = Name::new("fold.form.output_bytes");
    pub const SURF_ARGS: Name = Name::new("fold.form.surf_args");
    pub const SURF_PAGE: Name = Name::new("fold.form.surf_page");
    /// The names of the board's two forms of its port, as the board publishes them.
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
    /// The input of `fold.land`, the act of the work `fold.write` (no other caller).
    pub const LAND_ORDER: Name = Name::new("fold.form.land_order");
    pub const LANDING: Name = Name::new("fold.form.landing");
}

// ---------------------------------------------------------------------------------------------
// fold.window (read; its answer is not kept)
// ---------------------------------------------------------------------------------------------

/// What to put in the model's window before one model call of a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowArgs {
    pub run: Id,
    /// The run's log, its turns in order (turn `n` is `turns[n]`).
    pub turns: Vec<RowKey>,
    /// The step the run is at.
    pub step: u64,
    /// The tokens the window holds now.
    pub used_tokens: u64,
    /// The model's window, in tokens.
    pub window_tokens: u64,
}

/// Who folds the window, as `fold.mode` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// This pack folds.
    Own,
    /// The harness folds its own window: this pack answers the raw window and writes nothing.
    Harness,
    /// No fold: the raw window and no summary.
    Off,
}

/// How full the window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Pressure {
    None,
    /// A fold is owed; the turn goes on.
    Soft,
    /// The run waits for the fold.
    Hard,
}

/// An epoch by key and version, with its span of turns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpochRef {
    pub key: RowKey,
    /// The epoch row's version as read.
    pub version: Id,
    /// The epoch's number in its log, from 1.
    pub number: u64,
    /// The first and the last turn it stands for.
    pub from: u64,
    pub through: u64,
}

/// One stub in the window, in place of the turns it folds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StubLine {
    /// The fold's number; its handle is `f<fold>`.
    pub fold: u64,
    pub from: u64,
    pub through: u64,
    /// A fold by kind; `None` folds whole turns.
    pub kind: Option<FoldKind>,
    /// The stub's text, `None` once a source is erased.
    pub text: Option<String>,
}

/// The answer of `fold.window`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub mode: Mode,
    /// The standing epoch; `None` with no fold, with `fold.mode` not `self`, or for a reader not shown every turn of it.
    pub epoch: Option<EpochRef>,
    pub stubs: Vec<StubLine>,
    /// The first turn that stays raw.
    pub raw_from: u64,
    /// Folds appended back at the end of the log: the fold and the step after which its raw turns come again.
    pub unfolded: Vec<(u64, u64)>,
    pub pressure: Pressure,
    /// Every turn of the caller's list this reader reads raw, by its place in the list, in order: the turns no
    /// standing epoch covers that the reader is shown, the holes before the last covered turn too (an earlier epoch
    /// gone or not shown while a later one stands: old `compaction/conversation/log/read_plan.rs`). A turn the reader
    /// is not shown is in no list. Added at the end of the form.
    pub raw: Vec<u64>,
}

/// The extended answer of `fold.window`: `Window` stays the exact postcard wire prefix for legacy
/// byte readers, followed by the typed `SeatPlan` for seat renderers that never parse a stub back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowWithPlan {
    pub window: Window,
    pub plan: SeatPlan,
}

/// One visibility-checked row identity (`key` and live `version`) needed to journal a `SeatPlan`
/// projection. Never carries denied keys or counts of unseen rows.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceIdentity {
    pub key: RowKey,
    pub version: Id,
}

/// How a standing keyframe represents its covered span: either the escaped document of a generated
/// epoch summary, or a reserved reference-only cut carrying no generated summary text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyframeBody {
    /// Escaped text (`escape_compacted_text`) of the epoch entity's document, read once under the viewer.
    EscapedDocument(String),
    /// Reserved reference-only cut carrying no generated summary text.
    ReferenceOnly,
}

/// Summary-free in-log reference for a standing epoch (never carries summary prose).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyframeInLogRef {
    pub fold: u64,
    pub handle: String,
    pub epoch: EpochRef,
    pub stub_key: RowKey,
    pub stub_version: Id,
    /// Summary-free rendered reference label (e.g. `⟨f1 · epoch 1 · t0–t2⟩`), never containing summary prose.
    pub text: String,
    pub handles: Vec<String>,
    pub ids: Vec<String>,
}

/// One standing keyframe: distinguishes the escaped document (or reserved reference-only cut)
/// from its summary-free in-log reference.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingKeyframe {
    pub epoch: EpochRef,
    pub fold: u64,
    pub handle: String,
    pub stub_key: RowKey,
    pub stub_version: Id,
    pub body: KeyframeBody,
    pub in_log_ref: KeyframeInLogRef,
}

/// One per-position replacement carried by an active by-kind stub (never inferred for an absent output).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionReplacement {
    /// Vector position in `WindowArgs::turns`.
    pub position: u64,
    /// Exact row key at `WindowArgs::turns[position]`.
    pub key: RowKey,
    /// Rendered replacement text for this position (for `ReplOutput`: console stub; for `Program`: comment stub).
    pub text: String,
    /// Typed handles kept for this position, preserving exact order.
    pub handles: Vec<String>,
    /// Typed ids kept for this position, preserving exact order.
    pub ids: Vec<String>,
}

/// One standing, active fold span in `SeatPlan`, ordered by `(from, fold)` (position then handle).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveStub {
    pub fold: u64,
    pub handle: String,
    pub from: u64,
    pub through: u64,
    /// `None` for a whole-span epoch fold; `Some(FoldKind)` for a fold by kind.
    pub kind: Option<FoldKind>,
    /// The `fold.stub` row's key and live version as read in this act.
    pub row_key: RowKey,
    pub row_version: Id,
    /// Exact positional keys from `WindowArgs::turns[from..=through]`.
    pub source_keys: Vec<RowKey>,
    /// Standing epoch reference when `kind` is `None`.
    pub epoch: Option<EpochRef>,
    /// Summary-free head carried once: `kind_head` for a by-kind fold, or summary-free reference for an epoch fold.
    pub head: String,
    /// Aggregate typed handles and ids preserved on this stub.
    pub handles: Vec<String>,
    pub ids: Vec<String>,
    /// Per-position replacements in ascending `position` order (only for recorded outputs; never inferred).
    pub replacements: Vec<PositionReplacement>,
}

/// One standing, dated unfold append event, ordered by `(at, fold)` (insertion point then handle).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppendEvent {
    /// Insertion point in the log (`step + 1` from `fold.unfold`).
    pub at: u64,
    pub fold: u64,
    pub handle: String,
    pub from: u64,
    pub through: u64,
    pub kind: Option<FoldKind>,
    pub stub_key: RowKey,
    pub stub_version: Id,
    pub source_keys: Vec<RowKey>,
    /// When the standing `fold.stub` row carrying this unfold was stamped.
    pub stamped_at: core_pack_api::rows::scope::Moment,
}

/// Compact typed reference to one standing dated append event, ordered by `(at, fold)`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AppendEventRef {
    pub at: u64,
    pub fold: u64,
    pub stub_key: RowKey,
    pub stub_version: Id,
    pub stamped_at: core_pack_api::rows::scope::Moment,
}

/// Reply half of a closed `loop.step`, when the step closed with a reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedStepReply {
    pub model: String,
    pub program: Option<String>,
    pub speech: Option<String>,
    /// The heal's refusal feedback (`HealSeen::refusal`), if the reply did not heal.
    pub feedback: Option<String>,
}

/// Caller-visible projection of one closed `loop.step` row.
/// Program, console and feedback come from that closed half, not a new record.
/// An unreplied close consumes its vector position with `reply: None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosedStepProjection {
    /// The step number stored in `StepRow::step` (distinct from vector position).
    pub step: u64,
    pub reply: Option<ClosedStepReply>,
    pub console: String,
    pub end: ClosedStepEnd,
}

/// Caller-visible projection of one `memory.message` row with its turn evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TalkMessageProjection {
    pub conversation: Id,
    pub turn: Id,
    pub turn_key: RowKey,
    pub turn_version: Id,
    pub author: Id,
    /// Talk message ordinal (`MessageBody::order`), distinct from vector position.
    pub order: u32,
    pub text: String,
    /// True when this message belongs to a verified complete Talk turn group in this vector.
    pub turn_complete: bool,
}

/// Caller-visible raw item at one uncovered position of `WindowArgs::turns`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RawItem {
    TalkMessage(TalkMessageProjection),
    ClosedStep(ClosedStepProjection),
    Record {
        kind: core_pack_api::base::register::Name,
        text: String,
    },
    Row {
        kind: core_pack_api::base::register::Name,
    },
}

/// One visible raw position in `SeatPlan`, in ascending `position` order.
/// Unseen rows are omitted completely (no placeholders).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPosition {
    pub position: u64,
    pub key: RowKey,
    pub version: Id,
    pub item: RawItem,
}

/// Typed distinction between a cut eligible for generated summary text and a reference-only cut
/// (no generated text).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PrefixCutKind {
    /// Complete prefix eligible for a generated summary on the proven writer route.
    GeneratedSummary,
    /// Reserved reference-only cut carrying no generated summary text.
    ReferenceOnly,
}

/// One eligible complete prefix end before/at the hot-policy boundary (`fold.hot_steps`),
/// never splitting a multi-message Talk turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EligiblePrefixEnd {
    /// Inclusive end position in `WindowArgs::turns`.
    pub end: u64,
    /// Exact row key at `WindowArgs::turns[end]`.
    pub key: RowKey,
    pub cut_kind: PrefixCutKind,
    /// Latest standing append event covered by the prefix ending at `end` (`event.at <= end`).
    pub latest_append_covered: Option<AppendEventRef>,
}

/// Typed seat rendering plan returned after the legacy `Window` prefix of `fold.window`.
/// Carries only standing, caller-visible evidence of this vector; no denied keys or counts,
/// and no board summary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatPlan {
    /// Selected standing keyframe (highest-numbered standing epoch), distinguishing its escaped
    /// document from its summary-free in-log reference.
    pub keyframe: Option<StandingKeyframe>,
    /// Any earlier standing keyframes before `keyframe`, in position order.
    pub earlier_keyframes: Vec<StandingKeyframe>,
    /// All standing epoch references in position order.
    pub epochs: Vec<EpochRef>,
    /// Standing active stubs (whole-span and by-kind) in `(from, fold)` (position then handle) order.
    pub spans: Vec<ActiveStub>,
    /// Visible uncovered raw positions (including raw holes before a later standing epoch) in position order.
    /// Visible fork handoffs follow as `Record` items of kind `fold.packet`, numbered from
    /// `turns.len()`; these are not turns and never change the legacy `Window::raw` indices.
    pub raw: Vec<RawPosition>,
    /// Standing dated unfold append events in `(at, fold)` (insertion point then handle) order.
    pub append_events: Vec<AppendEvent>,
    /// Hot-policy setting (`fold.hot_steps`) and derived boundaries (`owed_fold.rs:104-111`).
    pub hot_steps: u64,
    pub hot_from: u64,
    pub max_cold_end: Option<u64>,
    /// Ordered set (strictly ascending by `end`) of eligible complete prefix ends before/at `max_cold_end`.
    pub eligible_prefix_ends: Vec<EligiblePrefixEnd>,
    /// Latest standing append event covered by the standing keyframe's prefix (`event.at <= keyframe.epoch.through`).
    pub latest_append_covered: Option<AppendEventRef>,
    /// Visibility-checked source identities (`key` + live `version`) needed to journal this projection
    /// (never denied keys or counts), deduplicated and sorted by `(key, version)`.
    pub sources: Vec<SourceIdentity>,
}

// ---------------------------------------------------------------------------------------------
// fold.mark, fold.unmark, fold.compact, fold.stub.put, fold.unfold
// ---------------------------------------------------------------------------------------------

/// The agent's mark of turns `from..=through` of its run, during step `step`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkArgs {
    pub run: Id,
    /// The run's log, its turns in order: the marked span's turns are the mark's sources.
    pub turns: Vec<RowKey>,
    pub from: u64,
    pub through: u64,
    /// A fold by kind; `None` folds whole turns.
    pub kind: Option<FoldKind>,
    pub note: Option<String>,
    pub step: u64,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// The answer of `fold.mark`: the mark's number and the span it holds (a fold by kind reaches at most `step`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marked {
    pub fold: u64,
    pub from: u64,
    pub through: u64,
}

/// One fold or mark of a run: the input of `fold.unmark` and `fold.describe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldRef {
    pub run: Id,
    pub fold: u64,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// The answer of `fold.unmark`: the mark it took back, with its span (the input of a `fold.mark` that undoes it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unmarked {
    pub fold: u64,
    pub from: u64,
    pub through: u64,
}

/// The agent's ask to fold at the next breakpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactArgs {
    pub run: Id,
    /// The run's log, its turns in order.
    pub turns: Vec<RowKey>,
    pub note: Option<String>,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// The answer of `fold.compact`: the pending marks the fold takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactAsked {
    pub folds: Vec<u64>,
}

/// A fold by kind of a pending mark: the stub names each folded turn's handles and ids; no model writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StubArgs {
    pub run: Id,
    pub fold: u64,
    /// The run's log, its turns in order; the folded span's turns are the stub's sources.
    pub turns: Vec<RowKey>,
    /// Per folded turn: the turn, its handles (its own first), the ids it names.
    pub outputs: Vec<FoldedTurn>,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// What a stub by kind keeps of one folded turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldedTurn {
    pub turn: u64,
    pub handles: Vec<String>,
    pub ids: Vec<String>,
}

/// The answer of `fold.stub.put` and of `fold.write` for each stub: the fold and its row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StubPut {
    pub fold: u64,
    pub key: RowKey,
}

/// The agent's unfold of a fold during step `step`: its raw turns are appended after this step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfoldArgs {
    pub run: Id,
    pub fold: u64,
    pub step: u64,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// The answer of `fold.unfold`: the span that comes back, appended after step `at - 1`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unfolded {
    pub fold: u64,
    pub from: u64,
    pub through: u64,
    pub at: u64,
}

// ---------------------------------------------------------------------------------------------
// fold.write (the owed work's entry) and fold.packet.put
// ---------------------------------------------------------------------------------------------

/// The order of one fold of a span of a run's log: the bytes of the owed work `fold.write`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteOrder {
    pub run: Id,
    /// The run's log, its turns in order.
    pub turns: Vec<RowKey>,
    pub from: u64,
    pub through: u64,
    /// Each folded turn's version as read when the order was made: a turn changed since makes the batch stale.
    pub versions: Vec<Id>,
    /// Whose kept frames of the folded turns the owed `board.frame.fold` folds: the one the ask was for.
    pub reader: Option<Id>,
    /// The asks this fold answers. Land checks that each ask row still exists and deletes only
    /// these asks, not those made in flight. The order carries no notes; land does not read them,
    /// send them to the writer or put them on the stub.
    pub asks: Vec<RowKey>,
}

/// The answer of `fold.write`: `fold.landed` with the epoch's key, or `fold.kept_raw` with none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub word: core_pack_api::base::register::Name,
    pub epoch: Option<RowKey>,
    pub stubs: Vec<StubPut>,
}

/// What the work `fold.write` hands its own act `fold.land`: the order and, on a try after a summary failed its
/// checks, that check and the try's number (`None` and 1 on a first attempt, so a try after a guarded one makes the
/// same request and finds the same act).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandOrder {
    pub order: WriteOrder,
    pub failed: Option<String>,
    pub number: u32,
}

/// The answer of `fold.land`: the fold landed (its epoch and stub), its summary failed the named check and the work
/// tries again, or the fold ended with the word (its asks answered in the act's own batch).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Landing {
    Landed(Written),
    Again(String),
    GaveUp(core_pack_api::base::register::Name),
}

/// What a fork wrote down to be kept in the next fold of one log, with the rows it read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PacketArgs {
    pub run: Id,
    pub text: String,
    /// The rows the packet was written from; each is its source.
    pub read: Vec<RowKey>,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// The answer of `fold.packet.put`: the packet's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PacketPut {
    pub key: RowKey,
}

// ---------------------------------------------------------------------------------------------
// fold.idle.*
// ---------------------------------------------------------------------------------------------

/// The loop's note that a run parked or came back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdleNoteArgs {
    pub run: Id,
    /// True: the run parks now; false: it came back.
    pub parked: bool,
    /// The wait's class: `user` or `tool`.
    pub class: String,
    /// How the run's root was admitted: `connected` (a person's client), `hosted` (the host's own dispatch), else unknown.
    pub session: String,
    /// When the provider's cache of the run's prefix ends, in milliseconds since the epoch of the clock.
    pub cache_expires_ms: u64,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// The answer of `fold.idle.note`: the moment the idle check is armed for, or none (dropped).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdleNoted {
    pub armed_for_ms: Option<u64>,
}

/// The answer of the job `fold.idle.check`: `expire` (the cache is let go), `fold`, or `none` (the wait had ended).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdleChecked {
    pub choice: String,
}

/// The answer of the job `fold.idle.rebuild`: the return cells written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdleRebuilt {
    pub cells: u64,
}

// ---------------------------------------------------------------------------------------------
// fold.list, fold.describe, fold.output.read (reads)
// ---------------------------------------------------------------------------------------------

/// The input of `fold.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub run: Id,
}

/// One fold or pending mark of a run, as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldLine {
    pub fold: u64,
    pub from: u64,
    pub through: u64,
    pub kind: Option<FoldKind>,
    /// True: a pending mark, not folded yet.
    pub pending: bool,
    /// The stub's row, once landed.
    pub stub: Option<RowKey>,
    /// The epoch it belongs to, once landed by a summary.
    pub epoch: Option<EpochRef>,
    pub unfolded: bool,
}

/// The answer of `fold.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldList {
    pub folds: Vec<FoldLine>,
}

/// The answer of `fold.describe`: one fold whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldDescription {
    pub line: FoldLine,
    pub note: Option<String>,
    /// The stub's text, `None` once a source is erased.
    pub text: Option<String>,
    pub handles: Vec<String>,
    pub ids: Vec<String>,
    /// The rows the fold stands for (its `written_from`).
    pub sources: Vec<RowKey>,
}

/// A byte range of a kept console, by its run-scoped handle `out:<step>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputReadArgs {
    pub run: Id,
    pub handle: String,
    pub from: u64,
    pub len: u64,
    /// The generation of the claim the caller drives this run under (`dispatch.lane.claim`), where it has one. Said, it
    /// must be the claim that stands now, so a driver whose lane was taken over writes no more; it opens no run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "read_tail")]
    pub fence_generation: Option<u64>,
}

/// The answer of `fold.output.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputBytes {
    pub bytes: Vec<u8>,
    pub total: u64,
}

// ---------------------------------------------------------------------------------------------
// fold.surf (read; its answer is not kept)
// ---------------------------------------------------------------------------------------------

/// A place in a run's history: a step, or a fold, which stands right before the first step it folds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfAt {
    pub step: u64,
    pub fold: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfWay {
    /// To older steps, the newest first.
    #[default]
    Back,
    /// To newer steps, the oldest first.
    On,
}

/// The history of `run`, a page at a time. With no cursor a read back starts at the newest step, a read on at the first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfArgs {
    /// The caller's own run, or that of another fork whose rows the caller may read.
    pub run: Id,
    /// Past this place: the `next` of the page before, or any place the caller knows.
    pub cursor: Option<SurfAt>,
    #[serde(default)]
    pub way: SurfWay,
    /// At most 100 (none: 20).
    pub size: Option<u32>,
}

/// One closed step, as a reference to its row with its first line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfStep {
    pub step: u64,
    pub key: RowKey,
    pub version: Id,
    /// The first line of what the model said, or else of its program.
    pub line: Option<String>,
    pub model: Option<String>,
    /// The handle of what the step printed (`fold.output.read`) and its bytes in all.
    pub console: Option<(String, u64)>,
    pub end: ClosedStepEnd,
    /// The folds that stand for this step in the window.
    pub folds: Vec<u64>,
}

/// One landed fold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfFold {
    pub fold: u64,
    pub handle: String,
    pub key: RowKey,
    pub version: Id,
    /// The steps it stands for. A fold of the talk before the run has none.
    pub steps: Vec<u64>,
    pub kind: Option<FoldKind>,
    /// The stub, cut to its first thousand bytes; `None` once a source is erased.
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfItem {
    Step(SurfStep),
    Fold(SurfFold),
}

impl SurfItem {
    pub fn at(&self) -> SurfAt {
        match self {
            SurfItem::Step(step) => SurfAt {
                step: step.step,
                fold: None,
            },
            SurfItem::Fold(fold) => SurfAt {
                step: fold.steps.iter().min().copied().unwrap_or(0),
                fold: Some(fold.fold),
            },
        }
    }
}

/// The items the caller is shown, in the order asked; `next` where one more that is shown follows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfPage {
    pub run: Id,
    pub items: Vec<SurfItem>,
    pub next: Option<SurfAt>,
}

// ---------------------------------------------------------------------------------------------
// The board's forms this pack is handed, sends and answers, from the crate of the forms `context-board` publishes.
// ---------------------------------------------------------------------------------------------

pub mod board_forms {
    pub use forms_board::{
        Cell, CellValue, Count, FoldArgs, Part, SectionAnswer, SectionRequest, TypedRow,
    };
}

/// Walks every form `pack-context-folding` declares, once each, with its Rust type.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<WindowArgs>(names::WINDOW_ARGS);
    w.form::<WindowWithPlan>(names::WINDOW);
    w.form::<MarkArgs>(names::MARK_ARGS);
    w.form::<Marked>(names::MARKED);
    w.form::<FoldRef>(names::FOLD_REF);
    w.form::<Unmarked>(names::UNMARKED);
    w.form::<PacketArgs>(names::PACKET_ARGS);
    w.form::<PacketPut>(names::PACKET_PUT);
    w.form::<CompactArgs>(names::COMPACT_ARGS);
    w.form::<CompactAsked>(names::COMPACT_ASKED);
    w.form::<WriteOrder>(names::WRITE_ORDER);
    w.form::<Written>(names::WRITTEN);
    w.form::<StubArgs>(names::STUB_ARGS);
    w.form::<StubPut>(names::STUB_PUT);
    w.form::<UnfoldArgs>(names::UNFOLD_ARGS);
    w.form::<Unfolded>(names::UNFOLDED);
    w.form::<IdleNoteArgs>(names::IDLE_NOTE_ARGS);
    w.form::<IdleNoted>(names::IDLE_NOTED);
    w.form::<RowKey>(names::ARMED_ROW);
    w.form::<IdleChecked>(names::IDLE_CHECKED);
    w.form::<IdleRebuilt>(names::IDLE_REBUILT);
    w.form::<ListArgs>(names::LIST_ARGS);
    w.form::<FoldList>(names::FOLD_LIST);
    w.form::<FoldDescription>(names::FOLD_DESCRIPTION);
    w.form::<OutputReadArgs>(names::OUTPUT_READ_ARGS);
    w.form::<OutputBytes>(names::OUTPUT_BYTES);
    w.form::<SurfArgs>(names::SURF_ARGS);
    w.form::<SurfPage>(names::SURF_PAGE);
    w.form::<board_forms::SectionRequest>(names::SECTION_REQUEST);
    w.form::<board_forms::SectionAnswer>(names::SECTION_ANSWER);
    w.form::<LandOrder>(names::LAND_ORDER);
    w.form::<Landing>(names::LANDING);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb through the form its declaration names: every form is walked, none twice, and nothing is
    /// walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let check = walked.against(&crate::declaration());
        assert!(check.is_ok(), "{check:?}");
    }
}
