//! The pack's input and output forms (the `args` inside the core's frame, and each verb's output), the forms of the
//! port it fills, and the stored forms of its rows. All encoded with postcard, fields in the order written; an enum's
//! variants are numbered from 0 in the order written. The core never reads them.

use crate::labels::OutcomeLabel;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const WITNESS_ARGS: Name = Name::new("attribution.form.witness_args");
    pub const WITNESSED: Name = Name::new("attribution.form.witnessed");
    pub const RETRACT_ARGS: Name = Name::new("attribution.form.retract_args");
    pub const JUDGE_ARGS: Name = Name::new("attribution.form.judge_args");
    pub const JUDGED: Name = Name::new("attribution.form.judged");
    pub const WITHDRAW_ARGS: Name = Name::new("attribution.form.withdraw_args");
    pub const LABEL_ARGS: Name = Name::new("attribution.form.label_args");
    pub const LESSON_ARGS: Name = Name::new("attribution.form.lesson_args");
    pub const LESSON_PROPOSED: Name = Name::new("attribution.form.lesson_proposed");
    pub const RETIRE_ARGS: Name = Name::new("attribution.form.retire_args");
    pub const RETIRE_ASKED: Name = Name::new("attribution.form.retire_asked");
    pub const RELIABILITY_ASKED: Name = Name::new("attribution.form.reliability_asked");
    pub const RELIABILITY_ANSWER: Name = Name::new("attribution.form.reliability_answer");
    pub const OUTCOMES_ASKED: Name = Name::new("attribution.form.outcomes_asked");
    pub const OUTCOMES_SEEN: Name = Name::new("attribution.form.outcomes_seen");
    pub const LESSONS_ASKED: Name = Name::new("attribution.form.lessons_asked");
    pub const LESSONS_SEEN: Name = Name::new("attribution.form.lessons_seen");
    /// The forms of the port `skills.rank`, by the names `skills` publishes.
    pub const RANK_REQUEST: Name = Name::new("skills.form.rank_request");
    pub const RANK_ANSWER: Name = Name::new("skills.form.rank_answer");
    /// The hearing entry's input is the core's stretch of heard changes; it answers counts.
    pub const HEARD_ARGS: Name = Name::new("attribution.form.heard_args");
    pub const HEARD: Name = Name::new("attribution.form.heard");
}

// ---------------------------------------------------------------------------------------------------------------
// The reads other packs lean on (published in NAMES.md).

/// `attribution.reliability`'s question: the estimate of one executor (an agent, a model, a critic's definition) at
/// one type of work (`task-types`' `Placed::type_id`), over every skill. Spelt as `critic-review` asks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReliabilityAsked {
    pub executor: Id,
    pub work_type: Option<Id>,
}

/// `attribution.reliability`'s answer: the Beta form's two parameters in thousandths and the outcomes counted. All
/// three are 0 when the caller is shown no judgment of that executor at that type: no estimate, not the prior.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReliabilityAnswer {
    pub alpha_milli: u64,
    pub beta_milli: u64,
    pub runs: u64,
}

/// The axis a run is won on, in the order of `task-types`' `Axis` (its bytes are the same).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Axis {
    WinningPattern,
    WinningModel,
    TrustedCritic,
}

/// What won a run on one axis, as attribution counts it: a skill's version id in lower-case hex (a pattern), the
/// executor's id in lower-case hex (a model or an agent), a critic definition's id in lower-case hex.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Winner {
    pub axis: Axis,
    pub winner: String,
}

/// `attribution.outcomes`' question. `type_id`: only runs placed under that type (`None`: every type). `rows`: when
/// not empty, only these rows (a proposal's `rests_on`), each answered as a run's outcome or named in `not_runs`; at
/// most 4,096. `count`: at most 1,000; 0 gives 1,000.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomesAsked {
    pub type_id: Option<Id>,
    pub rows: Vec<RowKey>,
    pub count: u32,
}

/// How a run's outcome stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutcomeState {
    /// Judged: the shares are settled.
    Judged,
    /// Held as unclear: a question is open; its shares change no number.
    Unclear,
    /// Its source was erased: sealed; read only by whom the core lets read it.
    Sealed,
}

/// One run's outcome as a caller may read it. `row` is the key of its `attribution.judgment` row: the row a proposal
/// of `task-types` names in `rests_on`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutcomeSeen {
    pub row: RowKey,
    pub run: Id,
    pub type_id: Option<Id>,
    pub succeeded: bool,
    pub state: OutcomeState,
    /// The share of each label, per mille, in the order of [`OutcomeLabel::ALL`]; only labels that hold a share.
    pub shares: Vec<(OutcomeLabel, u16)>,
    pub winners: Vec<Winner>,
    pub at: Moment,
}

/// `attribution.outcomes`' answer. `not_runs`: rows of the question that are no run's outcome the caller is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutcomesSeen {
    pub outcomes: Vec<OutcomeSeen>,
    pub not_runs: Vec<RowKey>,
    pub more: bool,
}

/// `attribution.lessons`' question: the caller's own lessons in force. `count`: at most 256; 0 gives 256.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonsAsked {
    pub count: u32,
}

/// One lesson about the caller, as it loads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonSeen {
    pub lesson: Id,
    pub text: String,
    pub at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonsSeen {
    pub lessons: Vec<LessonSeen>,
}

// ---------------------------------------------------------------------------------------------------------------
// The port `skills.rank` this pack fills: the forms of `skills`, byte for byte (shared/names/skills.md, part 2).
// NAMES[skills]: `pack-skills` is not on the branch yet; a test decodes a fixture of the published form.

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankRequest {
    pub task_type: Option<Name>,
    pub found: Vec<RankCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankCandidate {
    pub skill: Id,
    pub name: String,
    pub hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankAnswer {
    pub scores: Vec<RankScore>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankScore {
    pub skill: Id,
    pub score: i64,
}

// ---------------------------------------------------------------------------------------------------------------
// The writes.

/// How a use of a skill is witnessed (design, "Attribution of outcomes": a load is not a use and a use is not a cause).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UseHow {
    /// A step of the run was taken under the skill.
    StepTaken,
    /// The skill's callable was called.
    CallableCalled,
    /// An output of the run cites the skill.
    OutputCites,
}

/// `attribution.witness`: the run's load of a version (a `skills.load` row the caller is shown) was a use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WitnessArgs {
    pub load: RowKey,
    pub how: UseHow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Witnessed {
    pub use_row: RowKey,
}

/// `attribution.witness.retract`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetractArgs {
    pub use_row: RowKey,
}

/// `attribution.judge`: the outcome to judge, by the key of its source row (a correction record, a try's end).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeArgs {
    pub outcome: RowKey,
}

/// What a judge, withdraw or label left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judged {
    pub judgment: RowKey,
    pub state: OutcomeState,
}

/// `attribution.judge.withdraw`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithdrawArgs {
    pub judgment: RowKey,
}

/// `attribution.label`: a person's answer to an unclear judgment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelArgs {
    pub judgment: RowKey,
    pub label: OutcomeLabel,
    /// A split labelled by hand: each label of the try's lane once, with its share per mille, summing to 1,000.
    /// Empty: the whole outcome is `label`. When it is not empty it is the outcome's split and `label` is not read.
    /// (Added at the end of the form after its first publication; the first form, which ends at `label`, still
    /// calls.)
    #[serde(default)]
    pub shares: Vec<(OutcomeLabel, u16)>,
}

/// The first form of [`LabelArgs`], which ends at `label`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelArgsFirst {
    pub judgment: RowKey,
    pub label: OutcomeLabel,
}

/// `attribution.lesson.propose`: a proposed lesson about an agent, from the judgments that show its lapses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonArgs {
    pub agent: Id,
    pub text: String,
    pub sources: Vec<RowKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonProposed {
    pub lesson: Id,
}

/// `attribution.retire.propose`: ask the holders of `skills.archive` about a weak version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireArgs {
    pub skill: Id,
    pub executor: Id,
    pub work_type: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireAsked {
    pub asked: bool,
}

/// What the hearing entry did with a stretch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    pub owed: u32,
    pub skipped: u32,
}


// ---------------------------------------------------------------------------------------------------------------
// The stored forms of the pack's rows (written by name: `Draft::in_form`).

/// A row of `attribution.judgment`: one outcome, judged. Key: the judgment's id (made from the outcome's row key).
/// Written from the outcome's row alone, so it is read by the readers of that row and goes with its erase.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JudgmentRow {
    /// The outcome's row (a `tasks.result`).
    pub outcome: RowKey,
    /// The try: the result's attempt, else its task.
    pub run: Id,
    pub task: Id,
    /// Who did the try (its holder, as `tasks.get` names it; else the result's writer): the executor its estimate is
    /// kept for.
    pub doer: Id,
    /// Who ended the try (the result's writer: the holder who finished it, or the task's owner who failed it).
    pub ended_by: Id,
    pub type_id: Option<Id>,
    pub succeeded: bool,
    pub state: OutcomeState,
    /// Per mille, only labels with a share, in [`OutcomeLabel::ALL`] order.
    pub shares: Vec<(OutcomeLabel, u16)>,
    /// The pin of the judge that answered: the rule tier's, or `label` for a person's word.
    pub judge: String,
    /// The person whose label settled it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labelled_by: Option<Id>,
}

/// A row of `attribution.use`: a run used a version. Key: made from the load's row key. Written from the load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseRow {
    pub run: Id,
    pub skill: Id,
    pub hash: String,
    pub how: UseHow,
}

// The forms of other packs this pack reads, spelt again as their names pages publish them.

/// `tasks`' `Outcome` (shared/names/tasks.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskOutcome {
    Done,
    Failed,
}

/// `tasks`' `Judged`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskJudged {
    pub brief_revision: u32,
    pub by: Id,
}

/// A row of `tasks.result`, by name (shared/names/tasks.md): the end of a try.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskResultRow {
    pub task: Id,
    pub attempt: Option<Id>,
    pub outcome: TaskOutcome,
    pub text: String,
    pub by: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behind: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judged: Option<TaskJudged>,
}

/// `skills`' `LoadSeen`, the JSON of a `skills.load` record's field `load` (shared/names/skills.md part 4).
// NAMES[skills]: `pack-skills` is not on the branch; read by field name as the page says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadSeen {
    pub run: Id,
    pub skill: Id,
    pub hash: String,
    pub whole: bool,
    pub at: Moment,
}

/// A row of `attribution.retire`: the ask of one question about one version, written from no row (its key is the
/// version, the executor, the type and the answered ask it follows; `None`: the ask's id was not at hand).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireRow {
    pub ask: Option<Id>,
}

/// `tasks`' `TaskRef`, the question of `tasks.get`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// The head of `tasks`' `TaskSeen` (shared/names/tasks.md), as far as the try's holder: the rest is not read.
/// `role` and `state` are unit enums of that page, read as their variant's number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSeenHead {
    pub task: Id,
    pub line: String,
    pub role: u32,
    pub state: u32,
    pub ready: bool,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub owner: Option<Id>,
    pub assignee: Option<Id>,
    pub holder: Option<Id>,
    pub attempt: Option<Id>,
}

/// `task-types`' `PlacedRef`, the question of `tasktype.of`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedRef {
    pub placed: RowKey,
}
