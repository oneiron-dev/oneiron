//! The pack's published forms: the arguments and the output of each verb. Every one is encoded with postcard,
//! fields in the order written here. Another pack spells these again in its own crate: do not change one.
//!
//! A run is named by its id. The log's turns are named by their row keys, in the log's order: the pack reads them
//! through the caller's view and never takes a turn's words from an input.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub use crate::fold_ledger::FoldKind;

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
    /// The board's forms of its port, spelt as the board publishes them.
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
    /// The asks this fold answers: the landing deletes these and no ask made while it was in flight. The asks' note
    /// is no part of the order: the land act reads it through each live ask's note row (the work's bytes travel and
    /// carry keys and versions only).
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

/// A range of a kept output, by its handle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputReadArgs {
    pub run: Id,
    pub handle: String,
    pub from: u64,
    pub len: u64,
}

/// The answer of `fold.output.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputBytes {
    pub bytes: Vec<u8>,
    pub total: u64,
}

// ---------------------------------------------------------------------------------------------
// The board's forms this pack is handed and answers, spelt as `context-board` publishes them (a pack's crate names
// no other pack's crate). A test compares their bytes with the board's own crate.
// ---------------------------------------------------------------------------------------------

pub mod board_forms {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
    pub enum Part {
        State,
        Query,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SectionRequest {
        pub part: Part,
        pub message: Option<String>,
        pub budget_tokens: u32,
        pub rows_max: u32,
        pub after: Option<RowKey>,
        pub layout: SectionLayoutState,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SectionLayoutState {
        pub folded: bool,
        pub keep: Vec<RowKey>,
        pub who: Option<WhoFilter>,
        pub status: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum WhoFilter {
        Mine,
        Actor(Id),
        Class(ActorClass),
        Group(Id),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ActorClass {
        Human,
        Agent,
        System,
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SectionAnswer {
        pub rows: Vec<TypedRow>,
        pub total: u64,
        pub counts: Vec<Count>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Count {
        pub label: String,
        pub count: u64,
        pub rows: Vec<RowKey>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TypedRow {
        pub key: RowKey,
        pub cells: Vec<Cell>,
        pub verbs: Vec<Name>,
        pub pinned: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Cell {
        pub label: String,
        pub value: CellValue,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum CellValue {
        Text(String),
        Int(i64),
        Flag(bool),
        At(Moment),
        Row(RowKey),
        Person(Id),
        Word(Name),
    }

    /// The input of `board.frame.fold`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct FoldArgs {
        pub reader: Option<Id>,
        pub run: Id,
        pub turns: Vec<RowKey>,
    }

    /// The answer of `board.frame.fold`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Folded {
        pub frames: u32,
    }
}

/// Walks every form `pack-context-folding` declares, once each, with its Rust type.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<WindowArgs>(names::WINDOW_ARGS);
    w.form::<Window>(names::WINDOW);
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
    w.form::<board_forms::SectionRequest>(names::SECTION_REQUEST);
    w.form::<board_forms::SectionAnswer>(names::SECTION_ANSWER);
    w.form::<LandOrder>(names::LAND_ORDER);
    w.form::<Landing>(names::LANDING);
}
