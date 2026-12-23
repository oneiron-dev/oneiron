//! The forms of one row of `loop.step`: a step of a run in the two parts it is written in, what its request was made
//! from, what the model said and how the step ended. Every other crate that sends or reads one names this crate:
//! `pack-agent-loop` is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in
//! the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-agent-loop` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use forms_agentdef::VersionRef;
use serde::{Deserialize, Serialize};

/// The one kind of row `agent-loop` keeps: a step of a run, in two parts each written once.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub const STEP: Name = Name::new("loop.step");
}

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
    pub chain: Vec<VersionRef>,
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
