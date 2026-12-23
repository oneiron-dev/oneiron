//! The input and output forms of `recall.ask` and `recall.step` (the `args` inside the core's frame, and the output
//! bytes), in postcard. Frozen for the packs that call them (`context-board`, `meetings`, `voice`): a field is never
//! added in the middle, a value of an enum only at its end; the core never reads them. `Served` took its two times at
//! its end in one change with every copy of it in this tree (`agent-loop`, `voice`): postcard reads the fields in order,
//! so a copy without them misreads a reply that holds a row.

use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const ASK_ARGS: Name = Name::new("recall.form.ask_args");
    pub const STEP_ARGS: Name = Name::new("recall.form.step_args");
    pub const REPLY: Name = Name::new("recall.form.reply");
    pub const RUN_WORK: Name = Name::new("recall.form.run_work");
    pub const RUN_ROW: Name = Name::new("recall.form.run_row");
}

/// The bytes of one piece of the work `recall.run.record`, made by the hook after `recall.ask`: the id of the ask's
/// act, never its question or a row it served (work keeps no sources an erase could follow).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunWork {
    pub act: Id,
}

/// The run row of one ask, keyed by its run id (`crate::run_of`): which act, and when it was recorded. It holds no
/// word of a question or of a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRow {
    pub run: Id,
    pub act: Id,
    pub at: core_pack_api::rows::scope::Moment,
}

/// `recall.ask`: a question, how hard to work on it, and how much of an answer the reader can take.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct AskArgs {
    /// The question's words. Empty with a `vector`: a search by the vector alone.
    pub question: String,
    /// The question's vector, made by the caller's embedder; the pack never invents a missing one.
    pub vector: Option<Vec<f32>>,
    /// The space `vector` was made in (the id the embedder names); `None`: an embedder that names none.
    pub vector_space: Option<Id>,
    /// Only rows of these kinds; empty: every kind.
    pub kinds: Vec<Name>,
    /// Rows to walk the graph from (medium effort and above): an entity from itself, a claim from its subject; a row
    /// with no entity starts nothing. Empty: the word read's best rows.
    pub seeds: Vec<RowKey>,
    /// A window by time; `None`: the effort's anchor of now.
    pub window: Option<TimeWindow>,
    /// `light`, `medium`, `high`, `xhigh`, `max`, or `call` (light under the call deadline, 100 ms); `None`:
    /// `recall.effort.default`. Another word: `recall.unknown_effort`.
    pub effort: Option<String>,
    /// How many rows to serve; `None`: `recall.rows.default`.
    pub rows: Option<u32>,
    /// The model that reads the reply, by the name `recall.reader_budget` keys its budget under; `None`: the default.
    pub reader: Option<String>,
    /// The reader's budget in tokens, which wins over `recall.reader_budget`; `Some(0)`: no cut.
    pub reader_tokens: Option<u64>,
    /// The deadline in milliseconds; `None`: 5,000 (100 in call mode). It cuts the plan by the time the act has spent.
    /// Zero is refused; no upper bound refuses one.
    pub deadline_ms: Option<u64>,
    /// The form the reply's text is written in: `toon`, `md`, `json`, `yaml`, `txt`, `openai-compat`,
    /// `anthropic-messages`, `gemini`; `None`: rows only, no text. Another word: `recall.unknown_form`.
    pub form: Option<String>,
}

/// A window by time on a row's clocks, in milliseconds since the epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TimeWindow {
    pub from_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub clock: Clock,
}

/// Which clock of a row a window reads. A row that names no time it occurred (a record, an entity, a claim that holds
/// at all times) has the learned clock alone: `Occurred` and `Both` never find it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Clock {
    /// When the thing happened (a claim's `holds`): a moment of it lies in the window.
    Occurred,
    /// When the vault learned it (the row's write).
    Learned,
    /// Either clock may meet the window.
    #[default]
    Either,
    /// Both clocks must meet it.
    Both,
}

/// `recall.step`: one step of an agent's own loop on the handle the last step answered. The handle is the
/// caller's to keep; it is data and gives no power: every step reads again through the view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepArgs {
    /// The handle of the last step (`Reply::handle`); `None` only with `Step::Search`. One that does not read:
    /// `recall.no_such_handle`.
    pub handle: Option<Vec<u8>>,
    pub step: Step,
}

/// The steps of the loop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// A new search; the handle, if any, is dropped.
    Search(AskArgs),
    /// The next rows after those already served.
    Continue,
    /// The same question with twice the rows, the window widened.
    Widen,
    /// The rows a served row was written from (its sources), as the reader is shown them.
    Drill { row: RowKey },
    /// The next rung of a document read back summary first (a reference of the ladder).
    Expand { reference: String },
    /// The loop ends; nothing is read.
    Stop,
}

/// What `recall.ask` and `recall.step` answer.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Reply {
    pub mark: Mark,
    /// Why the mark is not `Full`; also what a full reply left out by plan (a read the core lacks). A reply whose
    /// every row the reader's budget cut is `Degraded` with this empty: `empty` and each `cut` say so.
    pub why: Vec<Why>,
    /// The effort the reply was made at, by name.
    pub effort: String,
    /// The rows that bear on the question, best first. Where no window was named, the rows nearest now take the room
    /// they leave, after them, each with `Matched` 0.
    pub rows: Vec<Served>,
    /// Rows ranked but not served, and why.
    pub cut: Vec<Cut>,
    /// How many rows a floor withheld as no evidence (counted, never named).
    pub withheld_by_floor: u32,
    /// Nothing served: the reason and its hint.
    pub empty: Option<Empty>,
    /// Each read made, with how many hits it gave the reader.
    pub reads: Vec<ReadMade>,
    /// The run's id: `None` while `recall.capture.runs` is off (the default) and on a skipped reply. With it on, the
    /// id the hook's work writes the run row under; that work runs after the act, so the id may name no row (when
    /// the work fails or is not taken): a caller treats a run with no row as never recorded.
    pub run: Option<Id>,
    /// The rows written in the asked form; `None` when no form was asked.
    pub text: Option<String>,
    /// `recall.step`: the handle to hand the next step; `None` from `recall.ask` and after `Step::Stop`.
    pub handle: Option<Vec<u8>>,
}

/// The quality mark of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Mark {
    #[default]
    Full,
    /// A stage was not made (a model, a route, a read the core lacks); the rows are those of the other stages. Also
    /// a reply whose every row the reader's budget cut: that is said in `empty` (its reason and hint) and in each
    /// `cut` (`ReaderBudget`), not in `why`.
    Degraded,
    /// The deadline was reached; the rows are those ranked by then.
    Partial,
    /// The evidence floors found nothing that bears on the question; no row is served.
    Abstained,
    /// No ranked search was made (`recall.reader_budget` is `none`).
    Skipped,
    /// The caller's loop ended (`Step::Stop`): nothing was read.
    Stopped,
}

/// One reason a reply is not full.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Why {
    /// `recall.reader_budget` is `none`: no ranked search.
    SkippedByProfile,
    /// The deadline that cut the plan.
    Deadline { deadline_ms: u64 },
    /// A read of the plan was not made: the core has no such read yet; `need` is the need's id.
    ReadNotMade { read: Read, need: String },
    /// A model stage was not started; `why` names the reason (no model, it would ask, no line to pay on).
    StageNotStarted { stage: ModelStage, why: String },
    /// Every score lay under its floor with no word hit, or the question was malformed text.
    NoEvidence,
    /// A read met a ceiling of the code: it read `at_most` rows and stopped, so rows past them were not ranked.
    ReadCeiling { read: Read, at_most: u32 },
    /// The rows asked (0, no cut, or more than the ceiling) met the ceiling of the code: at most `at_most` rows are
    /// served, and more stood.
    RowsCeiling { at_most: u32 },
}

/// The reads of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Read {
    Words,
    Vector,
    Sounds,
    Time,
    /// A walk of the graph from the caller's seeds, or from the word read's best rows when none is named.
    Walk,
    /// The rows a row was written from.
    Sources,
    /// A rung of a document's ladder.
    Ladder,
}

/// The stages that call a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStage {
    /// A model-written answer as a second question.
    SecondQuestion,
    Rerank,
}

/// One served row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Served {
    pub key: RowKey,
    /// The version served (the row's own version).
    pub version: Id,
    pub kind: Name,
    pub place: Place,
    /// The rows it was written from that the reader is shown, and how many it is not shown.
    pub sources: Vec<RowKey>,
    pub sources_not_shown: u32,
    pub score: f32,
    /// Why it was kept: each signal that made its score.
    pub parts: Vec<Part>,
    /// Its words as the reader is given them, cut to the reader's budget.
    pub text: String,
    /// When what it says occurred: the start of the time a claim holds, or its end where it names no start. `None` for
    /// a claim that names no time and for a row that is no claim.
    pub occurred: Option<Moment>,
    /// When the vault learned it: the write of the version served.
    pub learned: Moment,
}

/// One signal of a score.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub signal: Signal,
    pub value: f32,
}

/// The signals a score is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    /// The word read's raw score.
    Words,
    /// The vector read's raw cosine.
    Vector,
    /// The channel relevance: each read's z in its own list, summed.
    Fused,
    /// Recency by the kind's half-life, `2^(-age/half_life)`: one modulator of the blend.
    Recency,
    /// The question matched it (1) or did not (0).
    Matched,
    /// The walk's raw weight of the entity the row is or is about: the row is linked to a seed. It is no match: it
    /// orders the rows the question did not match, below those it did.
    Walk,
}

/// A row ranked and not served.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub key: RowKey,
    pub why: CutWhy,
}

/// Why a ranked row was not served.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutWhy {
    /// Past the rows asked for.
    Rows,
    /// Past the reader's budget.
    ReaderBudget,
    /// A claim another claim replaced: the vault no longer believes it (the status gate).
    Replaced,
    /// A claim withdrawn: the vault no longer believes it (the status gate).
    Withdrawn,
    /// A claim not approved: proposed for review or rejected (the status gate).
    NotApproved,
}

/// Nothing served: why, and a hint for the reader.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Empty {
    pub reason: String,
    pub hint: String,
}

/// One read made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadMade {
    pub read: Read,
    pub hits: u32,
}

/// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`): the ask's and the step's arguments inside the core's frame and their reply; the run
/// record's work, inside the core's frame of a try, and the run row it answers.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<AskArgs>(names::ASK_ARGS);
    w.form::<StepArgs>(names::STEP_ARGS);
    w.form::<Reply>(names::REPLY);
    w.form::<RunWork>(names::RUN_WORK);
    w.form::<RunRow>(names::RUN_ROW);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its declaration names: every form the declaration
    /// names is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
        println!("forms walked: {count}");
    }
}
