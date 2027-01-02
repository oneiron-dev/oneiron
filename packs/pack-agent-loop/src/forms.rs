//! The forms this pack reads and writes: its own (the read of steps, a moment), and the path here to those written once
//! in a crate of published forms. This pack publishes the stored step (`forms-agent-loop`). Of other packs it reads the
//! port `dispatch.seat` it fills (`forms-dispatch`), the call of a model (`forms-model-call`), a definition and what a
//! run was started with (`forms-agentdef`), the board (`forms-board`), the tool servers (`forms-tools`) and the ask of
//! recall (`forms-recall-ranking`).

use core_pack_api::base::fingerprint::Id;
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

pub use forms_agent_loop::{
    ContextMade, EarlierLines, HealSeen, Replied, RequestAction, RequestMade, StepClosed, StepEnd,
    StepOpened, StepPart, StepRow,
};

/// Of recall-ranking: `recall.ask`. Of a reply this pack uses the rows served, by their keys and words, and nothing else.
pub use forms_recall_ranking::{AskArgs as RecallAsked, Reply as RecallReply};

/// Of agent-definitions: `agentdef.get`, and under its power `agentdef.resolve`, what a run was started with (of its
/// questions this pack asks `ResolveInput::Run` alone), and `agentdef.facet.resolve`, what a run of a facet is given.
pub mod agentdef {
    pub use forms_agentdef::{
        Bound, Definition, DefinitionSeen, DialValue, Edit, Entry, FacetResolveArgs,
        FacetResolvedOut, GetArgs, IN_CONTEXT, Patch, ResolveInput, Resolved, ResolvedInContext,
        SeatOf, SeatOfArgs, SkillRef, VersionRef,
    };
}

/// Of context-folding: `fold.window`, its arguments and the wire prefix of its answer
/// (`Window` and `WindowWithPlan` both begin with `mode` and `epoch`).
pub mod fold {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct WindowArgs {
        pub run: Id,
        pub turns: Vec<RowKey>,
        pub step: u64,
        pub used_tokens: u64,
        pub window_tokens: u64,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Mode {
        Own,
        Harness,
        Off,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct EpochRef {
        pub key: RowKey,
        pub version: Id,
        pub number: u64,
        pub from: u64,
        pub through: u64,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct WindowHead {
        pub mode: Mode,
        pub epoch: Option<EpochRef>,
    }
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
