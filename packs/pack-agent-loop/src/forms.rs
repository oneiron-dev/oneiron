//! The forms this pack reads and writes: its own (the stored step, the read of steps, a moment), and the path here to
//! those of other packs. Those are written once, each in the crate of its port: the port `dispatch.seat` this pack
//! fills (`forms-dispatch`), the call of a model (`forms-model-call`), a definition and what a run was started with
//! (`forms-agentdef`), the board (`forms-board`), the tool servers (`forms-tools`). Recall has no such crate yet: its
//! ask stands below, spelt as recall-ranking writes it.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

// A model's answer is read whole. Of what `model.bind` answers only its head is: the Gate keeps that answer for a
// repeat, and one kept from before is shorter than today's.
pub use forms_model_call::{
    Bind, BoundHead, CallAnswered, CallAsked, CallKind, Finish, HealReport, ImageContent, Message,
    OffersAsked, OffersWithContexts, Part, ReasoningKind, Role, ToolSpec,
};

pub use forms_board::{
    BuildArgs as BoardAsked, Frame as BoardFrame, FrameLine as BoardLine,
    FrameSection as BoardSection, Part as BoardPart, SectionView as BoardSectionView,
};

pub use forms_dispatch::{
    Cause, ChildStart, MessageClass, Narrowing, RunRef, SeatDescribed, SeatEnd, SeatEnded,
    SeatNote, SeatNoted, SeatRun, StreamLeft, WakeCarried,
};

/// Of agent-definitions: `agentdef.get`, and `agentdef.resolve` (a read, under the power of `agentdef.get`): what a run
/// was started with. Of its questions this pack asks `ResolveInput::Run` alone.
pub mod agentdef {
    pub use forms_agentdef::{
        Bound, Definition, DefinitionSeen, DialValue, Edit, Entry, GetArgs, IN_CONTEXT, Patch,
        ResolveInput, Resolved, ResolvedInContext, SkillRef, VersionRef,
    };
}

/// Of tool-connectors: `tools.catalog`, the read of the tool servers shown at a place and of their tools. It carries no
/// schema of a tool's arguments.
pub mod connectors {
    pub use forms_tools::{
        Catalog, CatalogArgs, DataClass, ServerSeen, ServerState, ToolClass, ToolSeen, ToolState,
        Transport,
    };
}

pub mod names {
    use core_pack_api::base::register::Name;
    /// The stored form of one `loop.step` row.
    pub const STEP: Name = Name::new("loop.form.step");
    pub const STEPS_ASKED: Name = Name::new("loop.form.steps_asked");
    pub const STEPS_SHOWN: Name = Name::new("loop.form.steps_shown");
    pub const MOMENT: Name = Name::new("loop.form.moment");
    pub const NOTHING: Name = Name::new("loop.form.nothing");
    pub const WINDOW_ASKED: Name = Name::new("loop.form.window_asked");
    pub const WINDOW: Name = Name::new("loop.form.window");
    // NAMES[agent-dispatch]: the forms of the port `dispatch.seat`.
    pub const SEAT_NOTHING: Name = Name::new("dispatch.form.seat_nothing");
    pub const SEAT_DESCRIBED: Name = Name::new("dispatch.form.seat_described");
    pub const SEAT_RUN: Name = Name::new("dispatch.form.seat_run");
    pub const SEAT_ENDED: Name = Name::new("dispatch.form.seat_ended");
    pub const SEAT_NOTE: Name = Name::new("dispatch.form.seat_note");
    pub const SEAT_NOTED: Name = Name::new("dispatch.form.seat_noted");
    /// One try at the door (`loop.try`) and its answer; the work of one carried call (`loop.carry`).
    pub const TRY_ASKED: Name = Name::new("loop.form.try_asked");
    pub const TRY_DONE: Name = Name::new("loop.form.try_done");
    pub const CARRIED: Name = Name::new("loop.form.carried");
}

/// `loop.try`: the agent's own call at the door. The room and the task's turn its answer is posted after, and the rows
/// the model reads (the task's turn, the lane's page note), in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryAsked {
    pub room: Id,
    pub turn: Id,
    pub rows: Vec<RowKey>,
}

/// What `loop.try` answers: the verbs of the reply's program, in order (each enqueued as one carried call), the model
/// that served the reply, and the number of model calls the try made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TryDone {
    pub calls: Vec<String>,
    pub model: String,
    pub model_calls: u32,
}

// ---- this pack's own ----

/// One row of `loop.step`: one of the two parts of one step of one run, each written once. The opened part is
/// committed in a try of its own before the step's request leaves (LOOP-I2, the journal of the request); the closed
/// part, with the reply, by the one try that sends it. Both are written FROM the row the step was made from, so its
/// erase takes them with the reply they kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRow {
    /// The run's id (`SeatRun.id`).
    pub run: Id,
    /// The step's number in the run, 0 first.
    pub step: u64,
    pub part: StepPart,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepPart {
    Opened(StepOpened),
    Closed(StepClosed),
    /// The opened part of a step whose run has a recorded context, with what the request takes of it. A run with none
    /// keeps `Opened`: the rows written before this part, and their bytes, stand as they are.
    OpenedInContext {
        opened: StepOpened,
        context: ContextMade,
    },
    /// Why the board this step was sent was as it was: the record the context board made with it, as it answered it. It
    /// is written with the closed part, from every row the board was made from.
    Board(#[serde(with = "core_pack_api::rows::form::bytes")] Vec<u8>),
}

/// What a run's recorded context (`agentdef.resolve`, asked for the run) gave one request: evidence of what was sent,
/// never what a later request is made from (every try asks for the recorded context again, through its own view). It
/// holds references and fingerprints and no word of the instructions, so an erased version leaves none here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextMade {
    /// The kind of context, as agent-definitions names it (`role`, `function`).
    pub kind: String,
    /// The fingerprint of the request's whole system text, as sent: the effective instructions once, and the teaching.
    pub prefix: Id,
    /// The exact versions the instructions were made from, root first.
    pub chain: Vec<agentdef::VersionRef>,
    /// The fingerprint of the last change on the way, as it was recorded: one made for a single launch stands in no
    /// saved version. None: no change.
    pub change: Option<Id>,
    /// The models the call was narrowed to, in order (an empty list admits none); None: the house's routing.
    pub models: Option<Vec<String>>,
    /// The tool connectors chosen, by name.
    pub connectors: Vec<String>,
    /// The tools offered of them, as `<connector>/<tool>`.
    pub tools: Vec<String>,
}

/// What a step's request is made from and which try sends it, committed in a try of its own BEFORE the request
/// leaves (the journal of the request): a later try that finds it with no closed part knows that a request may have
/// left, and sends nothing again (old `models/media/calls.rs`, FIX 2245).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepOpened {
    /// The id of the context board's frame the model was sent (`board.frame.build`); None: no board rode.
    pub frame: Option<Id>,
    /// The key of the fold's epoch the window was cut at (`fold.window`'s `EpochRef.key`); None: the log was sent
    /// unfolded (`context-folding` not installed, `CHOICE[cycle-context-folding]`).
    pub fold_epoch: Option<RowKey>,
    /// What the request was assembled from (#9382). It records; it never picks what is sent.
    pub request: RequestMade,
    /// The one try that sends the request: the run's `landed` count of that try. Any other try finds the step open
    /// and closes it not confirmed.
    pub calls_at: u32,
}

/// What the model said, as healed: kept in the closed part, which the try that called commits with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replied {
    /// Which model answered, as model-routing's `ServedBy.model` names it.
    pub model: String,
    /// The reply as the heal cleaned it: the program, then the speech; empty when the reply did not heal (no word
    /// of a reply whose blocks cannot be told apart is kept, LOOP-I4).
    pub reply: String,
    /// The heal of the reply onto the bare wire.
    pub heal: HealSeen,
    /// The program as healed; None when the reply did not heal (`heal.refusal` says why).
    pub program: Option<String>,
    /// The speech after the program, as healed.
    pub speech: Option<String>,
}

/// What one model request was assembled from (#9382).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestMade {
    /// The fingerprint of what the request is ABOUT: the row the step is written from with its words, the prefix,
    /// the opener and the kept steps; never the parts a query reads (the board's state, MEMORIES).
    pub digest: Id,
    pub earlier: EarlierLines,
    /// Whether the board's frame rode in the request.
    pub board_rode: bool,
    pub action: RequestAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EarlierLines {
    /// No earlier line: the run's first step.
    Cold,
    /// The run's own kept steps.
    RetainedLog,
    /// Lines the caller handed in (a continuation's kept steps).
    CallerLines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestAction {
    First,
    Retry,
    Continue,
}

/// The repairs the heal made (`reply_heal::WireRepairs`), and its refusal's word when the reply did not heal.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HealSeen {
    pub trimmed_transport_whitespace: bool,
    pub stripped_code_fence: bool,
    pub stripped_exec_wrapper: bool,
    pub discarded_console_blocks: u32,
    /// The text the model reads at its next step when the reply did not heal.
    pub refusal: Option<String>,
}

/// What a step did, after it ran.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepClosed {
    /// What the model said; None when no reply came back (the step closed failed, not confirmed or waiting).
    pub replied: Option<Replied>,
    /// The sandbox's true console (never a block the model wrote).
    pub console: String,
    /// The ids of the acts the program made, in order. NEEDS[CARRY-SEAT]: empty until a seat can carry a call as the
    /// agent's.
    pub acts: Vec<Id>,
    /// The id of the turn posted (the speech), when one was.
    pub turn: Option<Id>,
    pub end: StepEnd,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepEnd {
    /// The program ended; the next step follows.
    Ran,
    /// The program said it is done: the run rests.
    Rested,
    /// The step waits for the named thing (an ask, a fold's end, a model).
    Waits { on: Name },
    /// A call whose request changed since it settled was refused: the step is cut, with the acts that settled.
    Cut { settled: Vec<Id> },
    /// The agent declined: the run completes and speaks nothing.
    Declined,
    /// The reply did not heal: its refusal goes back to the model as the next step.
    Unreadable,
    /// The program's calls could not go out as the agent's (NEEDS[CARRY-SEAT]): nothing of the program ran.
    NotCarried,
    /// The request may have left and its end is not known (model-routing's `model.not_confirmed`, an answer not at
    /// hand, or a try that was to call and did not close the step): nothing is sent again, and the run fails.
    NotConfirmed,
    /// The request failed for good, with the word that ended it: nothing is sent again, and the run fails.
    Failed { word: Name },
}

/// The input of `loop.steps`: the steps of one run, from a step number, paged, in one projection (#8992).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepsAsked {
    pub run: Id,
    /// The first step number shown.
    pub from: u64,
    /// Steps in one page; None: `loop.steps.page_default`; more than `loop.steps.page_max` reads as that.
    pub size: Option<u32>,
    pub projection: Projection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Projection {
    Whole,
    CountOnly,
    ConsolesOnly,
    ActsOnly,
    /// What was recorded of each step's board ([`StepPart::Board`]), and nothing else of the step.
    BoardsOnly,
}

/// The answer of `loop.steps`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepsShown {
    pub run: Id,
    /// How many steps of the run the reader is shown in all.
    pub count: u64,
    /// The page (empty for `CountOnly`).
    pub steps: Vec<StepShown>,
    /// The first step number of the next page; None: none.
    pub next: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepShown {
    /// The reply is cut to `loop.reply.kept_bytes_max` bytes for the reader where that key is set, else whole.
    Whole { step: u64, opened: Option<StepOpened>, closed: Option<StepClosed> },
    Console { step: u64, console: Option<String> },
    Acts { step: u64, acts: Vec<Id>, turn: Option<Id> },
    /// [`StepShown::Whole`] of a step whose run has a recorded context, with what its request took of it.
    InContext {
        step: u64,
        opened: Option<StepOpened>,
        closed: Option<StepClosed>,
        context: ContextMade,
    },
    Board {
        step: u64,
        #[serde(with = "core_pack_api::rows::form::bytes")]
        board: Vec<u8>,
    },
}

/// The input of a moment verb: the run and the step it is the moment of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MomentAt {
    pub run: Id,
    pub step: u64,
}

/// The input of `loop.window`: the try as the dispatcher handed it to `loop.seat.run` (row keys and ids, never a
/// text): every part of the window is read from rows the act's view gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowAsked {
    pub run: SeatRun,
}

/// The parts of a person's window, as the person-window design (section b) names them; `Window.parts` lists those
/// that rode in the order the messages carry them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowPartName {
    /// The definition's instructions and soul, the kit, the board's grammar: byte-stable within an epoch.
    Prefix,
    /// The fold's epoch keyframe.
    Epoch,
    /// The log along HEAD from the epoch's watermark; today the run's own kept steps.
    Log,
    /// The board, state only.
    Board,
    /// The new turn: the text of the row the step is written from.
    NewTurn,
    /// What recall serves for the new turn.
    Memories,
    /// The opener of a run an event started.
    Opener,
}

/// One part that rode in the window, with the keys of the rows it was read from (none for a part made of this
/// pack's own text). A part that did not ride is not listed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPart {
    pub part: WindowPartName,
    pub rows: Vec<RowKey>,
}

/// How many rows of a part the leave judge kept out of the window (NEEDS[C2]: always empty until it is built).
/// Never a count of rows withheld from the caller's own view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub part: WindowPartName,
    pub count: u32,
}

/// The answer of `loop.window`: the messages of one model call, the parts in order, and the left-out counts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub messages: Vec<Message>,
    pub parts: Vec<WindowPart>,
    pub left_out: Vec<LeftOut>,
}

// ---- NAMES[recall-ranking]: `recall.ask`, spelt as its names file and its forms write them ----

/// The input of `recall.ask` (`AskArgs`). The window asks with the new turn's words and every other field at the
/// Owner's defaults, so `window` is always None (`TimeWindow` is not spelt here).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecallAsked {
    pub question: String,
    pub vector: Option<Vec<f32>>,
    pub vector_space: Option<Id>,
    pub kinds: Vec<Name>,
    pub seeds: Vec<RowKey>,
    pub window: Option<()>,
    pub effort: Option<String>,
    pub rows: Option<u32>,
    pub reader: Option<String>,
    pub reader_tokens: Option<u64>,
    pub deadline_ms: Option<u64>,
    pub form: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecallMark {
    Full,
    Degraded,
    Partial,
    Abstained,
    Skipped,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecallRead {
    Words,
    Vector,
    Sounds,
    Time,
    Walk,
    Sources,
    Ladder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecallStage {
    SecondQuestion,
    Rerank,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecallWhy {
    SkippedByProfile,
    Deadline { deadline_ms: u64 },
    ReadNotMade { read: RecallRead, need: String },
    StageNotStarted { stage: RecallStage, why: String },
    NoEvidence,
    ReadCeiling { read: RecallRead, at_most: u32 },
    RowsCeiling { at_most: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecallSignal {
    Words,
    Vector,
    Fused,
    Recency,
    Matched,
    Walk,
}

/// One row recall served (`Served`): its key and its words; the scores and the two times are read past, never sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecallServed {
    pub key: RowKey,
    pub version: Id,
    pub kind: Name,
    pub place: Place,
    pub sources: Vec<RowKey>,
    pub sources_not_shown: u32,
    pub score: f32,
    pub parts: Vec<(RecallSignal, f32)>,
    pub text: String,
    pub occurred: Option<Moment>,
    pub learned: Moment,
}

/// The first four fields of recall's `Reply`, up to the rows served; the rest (the rows cut, the count a floor
/// withheld, the empty reply, the reads) is left unread, so none of it can reach a model's window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecallReplyHead {
    pub mark: RecallMark,
    pub why: Vec<RecallWhy>,
    pub effort: String,
    pub rows: Vec<RecallServed>,
}
