//! The forms of the pack's verbs and stored rows. ENCODING: postcard, fields in the order written here, enum variants
//! numbered from 0 in the order written. A field added later is added at the end with `#[serde(default)]`.

use crate::criteria::QuestionCriteria;
use crate::outcome_binding::OutcomeBinding;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{ClaimId, EntityId};
use core_pack_api::rows::scope::Moment;
/// The row of `standq.label` ([`LabelRow`]: the labelled answer the fit of `typed-judgments` reads) and the read
/// `standq.labels` that serves it, as `forms-typed-judgments` publishes them.
pub use forms_typed_judgments::{
    AnswerRoute, LabelledAnswer as LabelRow, LabelsAsked, LabelsShown, PlacedLabel, Rung,
};
use serde::{Deserialize, Serialize};

/// What a question's answer is, and so how its rubric is worded (fix 2181).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnswerType {
    YesNo,
    /// One of these options.
    Choice { options: Vec<String> },
    /// A whole number from `lowest` to `highest`.
    Score { lowest: i64, highest: i64 },
    /// A place in the unit (a box or a point).
    Location,
}

/// When a question is asked again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keeping {
    /// Asked once (the default: STANDQ-2).
    Once,
    /// Kept running: asked again when a unit changes (`on_arrival`) and every `every_seconds` (`None`: never on a
    /// schedule).
    Standing { on_arrival: bool, every_seconds: Option<u64> },
}

/// One unit with the sources its answer must rest on (a backfill's join, fix 2383).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinAuthored {
    pub unit: EntityId,
    pub sources: Vec<EntityId>,
}

/// A question as its author writes it: no id and no version (fix 1586).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionAuthored {
    pub words: String,
    pub answer_type: AnswerType,
    pub criteria: QuestionCriteria,
    /// The units, frozen for the version. A narrowing set, never a grant: each read is the Gate's view.
    pub units: Vec<EntityId>,
    /// Units asked with the sources named here; the other units are shown their neighbourhood.
    pub joins: Vec<JoinAuthored>,
    pub keeping: Keeping,
    /// The later fact that labels an answer. None by default (STANDQ-2).
    pub binding: Option<OutcomeBinding>,
}

/// `standq.edit`: a new version of `question` written over `from_version`, which must be its current one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionEdited {
    pub question: EntityId,
    pub from_version: u32,
    pub authored: QuestionAuthored,
}

/// `standq.pause`, `standq.resume`, `standq.end`: the question by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionNamed {
    pub question: EntityId,
}

/// The answer of a write on a question: its id, its current version and its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionWritten {
    pub question: EntityId,
    pub version: u32,
    pub state: QuestionState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestionState {
    Running,
    Paused,
    Ended,
}

/// `standq.read`: one question, at a version (`None`: its current one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAsked {
    pub question: EntityId,
    pub version: Option<u32>,
}

/// One version of a question as `standq.read` shows it: the words, answer type and criteria read back from the
/// version's entity and its claims, the rest from its row (`VersionRow`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionRow {
    pub question: EntityId,
    pub version: u32,
    pub authored: QuestionAuthored,
    /// When this version was written.
    pub written_at: Moment,
    /// Who wrote this version: the asker its refreshes run for (fix 1588).
    pub asker: Id,
}

/// What the pack's own table keeps of one version (`standq.version`, `standq.form.version_row`): ids, selectors,
/// numbers and moments only. The words are the label of `entity`; the answer type, the options and the criteria are
/// claims about it, named here by id in the author's order (the lead's ruling SQ2-1 a).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionRow {
    pub question: EntityId,
    pub version: u32,
    /// This version's entity of Memory's.
    pub entity: EntityId,
    pub answer: AnswerForm,
    pub criteria: QuestionCriteria<ClaimId>,
    pub units: Vec<EntityId>,
    pub joins: Vec<JoinAuthored>,
    pub keeping: Keeping,
    pub binding: Option<OutcomeBinding>,
    pub written_at: Moment,
    pub asker: Id,
}

/// The answer type as the row keeps it: a choice's options by the ids of their claims, a score's bounds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnswerForm {
    YesNo,
    Choice { options: Vec<ClaimId> },
    Score { lowest: i64, highest: i64 },
    Location,
}

/// The state of a question across its versions (`standq.head`, `standq.form.head_row`): ids, states, moments only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadRow {
    pub question: EntityId,
    pub version: u32,
    pub state: QuestionState,
    /// When a scheduled refresh last landed; none before the first.
    pub last_refresh: Option<Moment>,
    /// A failed refresh holds the question until this moment.
    pub retry_at: Option<Moment>,
}

/// The typed value of an answer (the claim's value, `standq.form.answer_value`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnswerValue {
    YesNo(bool),
    Choice(String),
    Score(i64),
    /// A box or a point in the unit, in the unit's own coordinates.
    Location(Vec<i64>),
}

/// One answer as `standq.read` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerShown {
    pub answer: Id,
    pub unit: EntityId,
    pub version: u32,
    pub value: AnswerValue,
    pub at: Moment,
}

/// `standq.read`'s answer: the version asked for, and what of it the caller may read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionShown {
    pub row: QuestionRow,
    pub state: QuestionState,
    pub answers: Vec<AnswerShown>,
    pub labels: Vec<LabelRow>,
    pub windows: Vec<WindowRow>,
}

/// One question as `standq.list` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionListed {
    pub question: EntityId,
    pub version: u32,
    pub state: QuestionState,
    pub words: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionsShown {
    pub questions: Vec<QuestionListed>,
}

/// `standq.ask`: the question's current version, of every unit, or of these units only (each must be one of the
/// version's units).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskAsked {
    pub question: EntityId,
    pub units: Option<Vec<EntityId>>,
}

/// What one ask or refresh did: units landed, units not evaluated (no "no"), units left as they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AskDone {
    pub landed: u32,
    pub not_evaluated: u32,
    pub unchanged: u32,
}

/// `standq.withdraw`: what the asks of `version` landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithdrawAsked {
    pub question: EntityId,
    pub version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Withdrawn {
    pub withdrawn: u32,
}

/// The job's run: questions asked, and the sum of their units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RefreshDone {
    pub questions: u32,
    pub units: AskDone,
    /// Windows past their end closed by this run.
    pub windows_closed: u32,
}

/// A stored window (`standq.window`, `standq.form.window_row`): one answer's window, with the numbers of the decision
/// that gave the answer, which each label of the answer carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRow {
    pub answer: Id,
    /// The answered unit: the answer's claim is about it.
    pub unit: EntityId,
    pub question: EntityId,
    pub version: u32,
    /// When the window ends (the answer's moment plus the binding's horizon).
    pub ends_at: Moment,
    /// When it closed; `None` while open.
    pub closed_at: Option<Moment>,
    /// Whether a fact came inside it.
    pub fact_came: bool,
    pub chance_permille: u16,
    pub route: AnswerRoute,
    pub model: Id,
    pub policy: u32,
    pub yes_no: Option<bool>,
}

/// `standq.project`'s answer: labels written, windows closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LabelsWritten {
    pub labels: u32,
    pub windows: u32,
}

/// `standq.close`'s answer: whether the window closed in this act, and whether a label by silence was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WindowClosed {
    pub closed: bool,
    pub labelled_by_silence: bool,
}

/// A question's name, as a decision and a fit key it: `standq.question.<id>`.
pub fn question_name(question: &EntityId) -> String {
    format!("standq.question.{}", question.id().to_hex())
}

impl Keeping {
    /// The cadence the refresh rules read.
    pub fn cadence(&self) -> crate::refresh_plan::RefreshCadence {
        match *self {
            Keeping::Once => crate::refresh_plan::RefreshCadence { on_arrival: false, every_seconds: None },
            Keeping::Standing { on_arrival, every_seconds } => crate::refresh_plan::RefreshCadence { on_arrival, every_seconds },
        }
    }
}
