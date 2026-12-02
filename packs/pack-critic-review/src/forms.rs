//! The pack's input and output forms (the `args` inside the core's frame, and each verb's output),
//! and the bodies of its records. All encoded with postcard, fields in the order written; an enum's
//! variants are numbered from 0 in the order written. The core never reads them.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const REVIEW_ARGS: Name = Name::new("critic.form.review_args");
    pub const REVIEW_STARTED: Name = Name::new("critic.form.review_started");
    pub const FINDING_ARGS: Name = Name::new("critic.form.finding_args");
    pub const FINDING_ADDED: Name = Name::new("critic.form.finding_added");
    pub const TRIAGE_ARGS: Name = Name::new("critic.form.triage_args");
    pub const TRIAGED: Name = Name::new("critic.form.triaged");
    pub const OUTCOME_ARGS: Name = Name::new("critic.form.outcome_args");
    pub const OUTCOME_RECORDED: Name = Name::new("critic.form.outcome_recorded");
    pub const OWNER_VERDICT_ARGS: Name = Name::new("critic.form.owner_verdict_args");
    pub const GET_ARGS: Name = Name::new("critic.form.get_args");
    pub const REVIEW_SEEN: Name = Name::new("critic.form.review_seen");
    pub const LIST_ARGS: Name = Name::new("critic.form.list_args");
    pub const REVIEWS_SEEN: Name = Name::new("critic.form.reviews_seen");
    /// The hearing entry's input is the core's stretch of heard changes; it answers how many outcomes it wrote.
    pub const HEARD_ARGS: Name = Name::new("critic.form.heard_args");
    pub const HEARD: Name = Name::new("critic.form.heard");
}

/// A critique's verdict (old `CritiqueVerdict`), least cautious first: accept, revise, discard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Verdict {
    Accept,
    Revise,
    Discard,
}

/// How severe a finding is (old `CritiqueSeverity`), least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Low,
    Medium,
    High,
    Blocking,
}

/// Where a flaw sits in the reviewed work, in the reviewed kind's own address (old `FlawLocation`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlawPlace {
    /// The whole work.
    WholeTarget,
    /// The bytes `start..end` of the work's text, on character boundaries.
    BodyBytes { start: u64, end: u64 },
}

/// What the flaw is and where it sits (old `FlawIdentity`): a token of lowercase ASCII letters,
/// digits and underscores that starts with a letter, at most `critic.flaw_kind_bytes_max` bytes;
/// never its severity, lens or model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flaw {
    pub kind: String,
    pub place: FlawPlace,
}

/// One critic asked in a review: the agent definition it runs as, and the lens it reads with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CriticAsked {
    pub definition: Id,
    /// The lens: a token (lowercase ASCII letters, digits, underscores; a letter first), each lens once per review.
    pub lens: String,
    /// The lens has a hard check: its critic must answer it, and a check not passed vetoes the work.
    pub hard_check: bool,
}

/// `critic.review.run`, called AT THE PLACE OF THE REVIEWED ROW (the frame's place). The quoted
/// maximum is the frame's `amount` (unit `model.unit.micro_usd`), the payer the frame's `payer`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewArgs {
    /// The reviewed row's key, as Memory stores it.
    pub subject: RowKey,
    pub critics: Vec<CriticAsked>,
    /// The reference to the text the critics are told to read (an artifact's id).
    pub prompt: String,
}

/// What `critic.review.run` answers: ids and counts only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewStarted {
    pub review: Id,
    /// The child each spawn answered (`Spawned::child`), in the order asked; a critic held or refused has none here.
    pub runs: Vec<Id>,
    /// How many of them `dispatch.spawn` held for a person.
    pub waiting: u32,
    /// How many critics `dispatch.spawn` refused after an earlier one had started: they do not run, and the
    /// review's row names them (`ReviewBody::not_started`).
    pub refused: u32,
}

/// `critic.finding.add`: a critic's own act in its run (the actor is the critic's run).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingArgs {
    pub review: Id,
    /// The flaw it names; `None`: a finding that joins no other.
    pub flaw: Option<Flaw>,
    pub verdict: Verdict,
    pub severity: Severity,
    /// The answer to the lens's hard check: given exactly when the lens has one.
    pub hard_check_passed: Option<bool>,
    pub out_of_scope: bool,
    /// References to evidence, each 1 to `critic.ref_bytes_max` bytes; their count refuses nothing.
    pub evidence: Vec<String>,
    /// The edit the critic proposes, 1 to `critic.edit_bytes_max` bytes.
    pub suggested_edit: Option<String>,
    /// The rows of Memory's the critic's run was served and drew on: each is a further source of the finding, so
    /// the erase of any of them takes the finding. A key that is no record or entity of Memory's at hand in the
    /// caller's view at the call's place refuses the finding, `critic.no_such_served_row`.
    pub served: Vec<RowKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingAdded {
    pub finding: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageArgs {
    pub review: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Triaged {
    pub triage: Id,
    pub verdict: Verdict,
    /// Findings read, and how many remain after the join of doubles.
    pub findings: u32,
    pub joined: u32,
}

/// What anchors an outcome (CRIT-I2). Agreement among critics is none of these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Anchor {
    /// A person's own verdict under the power `critic.outcome.owner_verdict`, which no role preset gives: written
    /// only by that verb, for a human's own act, and it names the person who gave it.
    OwnerVerdict { by: Id },
    /// A held-out run judged the work: a row of Memory's at hand at the call's place. The row proves nothing of its
    /// kind (no pack publishes the kind of a held-out run yet): stored as stated by the caller, it scores none.
    HeldOutRun { run: RowKey },
    /// An audit judged the work: as a held-out run, stated by the caller, and it scores none.
    Audit { audit: RowKey },
    /// An outcome in the world, by reference.
    World { reference: String },
    /// A task's result (`tasks.result`), written by the hearing entry only, with what the result says: its state,
    /// who wrote it and against what it was judged. It scores none (old `critic/review/team_outcome.rs`).
    TaskResult { task: Id, result: Id, outcome: TaskOutcome, by: Id, judged: Option<TaskJudged> },
}

/// What an outcome weighs (old `critic/review/team_outcome.rs`: "an owner verdict scores as one, a held-out outcome
/// as a held-out eval; any other anchor names its critics and scores none").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scoring {
    /// Recorded and weighs nothing: a task's result, an outcome in the world, no anchor.
    #[default]
    ScoresNone,
    /// A held-out run or an audit, stated by the outcome's writer (`OutcomeBody::by`): it weighs nothing until a
    /// pack publishes the kind of a held-out run or of an audit.
    StatedScoresNone,
    /// The Owner's verdict, by the verb `critic.outcome.owner_verdict`.
    Scores,
}


/// `critic.outcome.record`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeArgs {
    pub review: Id,
    pub triage: Id,
    /// Whether the work held (true) or not.
    pub held: bool,
    pub anchor: Option<Anchor>,
}

/// `critic.outcome.owner_verdict`: the Owner's own verdict on the reviewed work. The anchor is the verb judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerVerdictArgs {
    pub review: Id,
    pub triage: Id,
    pub held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeRecorded {
    pub outcome: Id,
    /// False when written with no anchor (the key `critic.outcome.needs_anchor` off).
    pub anchored: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetArgs {
    pub review: Id,
}

/// `critic.list`: the reviews at the call's place, in the order of their ids.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ListArgs {
    /// Only the reviews of this row.
    pub subject: Option<RowKey>,
    /// How many at most, up to `critic.list`'s ceiling in code (1,000); 0 gives that many.
    pub count: u32,
}

/// A finding as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingSeen {
    pub finding: Id,
    pub body: FindingBody,
}

/// A weight a triage used for one critic, and where it came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeightUsed {
    pub definition: Id,
    /// Per mille.
    pub weight: u16,
    pub source: WeightSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeightSource {
    /// `outcome-attribution` is not installed (or answers "no such verb"): every critic weighs the same.
    Equal,
    /// `attribution.reliability` answered it.
    Attribution,
}

/// A joined finding: the findings of one flaw at one place, with every critic that raised it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinedFinding {
    /// The flaw's id (the core's fingerprint), or the one finding's own id when it names no flaw.
    pub key: Id,
    /// Its findings, sorted.
    pub findings: Vec<Id>,
    /// The most cautious verdict among them: discard, then revise, then accept.
    pub verdict: Verdict,
    /// The highest severity among them.
    pub severity: Severity,
    /// The reliability of the critics that give `verdict`, per mille.
    pub confidence: u16,
    /// How many distinct evidence references its findings cite. No word of a finding is copied here: an erase of
    /// one finding must leave nothing of it in a triage (need CRIT-DERIVED-SOURCE).
    pub evidence: u32,
    /// The finding, by id, whose edit stands for the joined finding: the first, by finding id, that gives `verdict`
    /// and proposes one. Its words stay in that finding's row.
    pub edit_of: Option<Id>,
    /// No conflict, and `confidence` at or above the threshold.
    pub auto_resolved: bool,
    /// Its findings give more than one verdict: it never resolves without a person.
    pub conflict: bool,
}

/// The record of a review (kind `critic.review`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewBody {
    pub subject: RowKey,
    pub critics: Vec<CriticAsked>,
    pub prompt: String,
    /// The child of each critic as `dispatch.spawn` answered it (`Spawned::child`), in the order asked; `None` for a
    /// critic whose spawn was held for a person, refused, or answered with no bytes at hand.
    pub runs: Vec<Option<Id>>,
    /// The critics, by their place in `critics`, whose child run `dispatch.spawn` refused: they do not run and
    /// add no finding. (A field of the first build: no stored row of an earlier form exists.)
    pub not_started: Vec<u32>,
    /// How many findings were written for this review (a count, no content), as `critic.get` answers it: the count
    /// of the review's rows of `critic.finding_id`. The stored review row keeps 0: a field raised by each finding
    /// merges by the later stamp, and two findings written on two machines left 1.
    // `default` alone: this body also travels in `critic.get`'s postcard answer, where a skipped field breaks the read.
    #[serde(default)]
    pub findings: u32,
}

/// The record of a finding (kind `critic.finding`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingBody {
    pub review: Id,
    /// The critic's run that wrote it: the proved actor of its act, one of the review's runs.
    pub run: Id,
    /// The lens of that critic, as the review asked it.
    pub lens: String,
    pub flaw: Option<Flaw>,
    pub verdict: Verdict,
    pub severity: Severity,
    pub hard_check_passed: Option<bool>,
    pub out_of_scope: bool,
    pub evidence: Vec<String>,
    pub suggested_edit: Option<String>,
}

/// The record of a triage (kind `critic.triage`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageBody {
    pub review: Id,
    pub verdict: Verdict,
    /// The weighted sums for each verdict, per mille.
    pub scores: Scores,
    /// The findings that revise, discard or veto, sorted.
    pub acted_on: Vec<Id>,
    /// The findings whose lens's hard check did not pass, sorted.
    pub hard_vetoes: Vec<Id>,
    pub out_of_scope: Vec<Id>,
    /// Ranked: severity, then confidence, highest first; then by key.
    pub joined: Vec<JoinedFinding>,
    /// No joined finding in conflict, and the verdict's confidence at or above the threshold.
    pub auto_resolved: bool,
    /// The weight used for each critic, and where it came from.
    pub weights: Vec<WeightUsed>,
    /// The type of the work the weights were asked for (`tasktype.of`); `None`: no type (that pack not installed,
    /// or the row not placed). (A field of the first build: no stored row of an earlier form exists. A postcard
    /// answer cannot skip a field, so it is written always.)
    pub work_type: Option<Id>,
}

/// The weighted sums of a triage (old `CritiqueTriageScores`), per mille.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scores {
    pub accept: u64,
    pub revise: u64,
    pub discard: u64,
}

/// The record of an outcome (kind `critic.outcome`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeBody {
    pub review: Id,
    pub triage: Id,
    pub held: bool,
    pub anchor: Option<Anchor>,
    /// The proved actor of the act that wrote it (the Gate's, never the input's).
    pub by: Id,
    /// What it weighs: only the Owner's verdict scores (old `critic/review/team_outcome.rs`).
    // `default` alone: this body also travels in `critic.get`'s postcard answer, where a skipped field breaks the read.
    #[serde(default)]
    pub scoring: Scoring,
}

/// What `critic.get` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSeen {
    pub review: Id,
    pub body: ReviewBody,
    pub findings: Vec<FindingSeen>,
    /// Every triage made (a later one stands beside the earlier), oldest first.
    pub triages: Vec<(Id, TriageBody)>,
    /// Every outcome (a later settlement stands beside the earlier), oldest first.
    pub outcomes: Vec<(Id, OutcomeBody)>,
}

/// What `critic.list` answers: each review's id, its reviewed row and how far it went.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ReviewsSeen {
    pub reviews: Vec<ReviewListed>,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewListed {
    pub review: Id,
    pub subject: RowKey,
    pub findings: u32,
    pub triaged: bool,
    pub outcomes: u32,
}

/// What the hearing entry answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Heard {
    pub outcomes: u32,
    /// Outcomes that were refused and passed by: each lands or fails by itself, and the stretch is acknowledged.
    pub skipped: u32,
}

// NAMES[agent-dispatch]: the forms of `dispatch.spawn` as its published names page gives them, field for field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnArgs {
    pub definition: Id,
    pub version: Option<u32>,
    pub need: Name,
    /// The row the child is told to read: here the review's own row (the reviewed row, the critics, the prompt).
    pub prompt: RowKey,
    pub narrowing: Option<Narrowing>,
    /// The spawn's repeat key: the same id answers the child that exists.
    pub id: Option<Id>,
}

// NAMES[agent-dispatch]: "propose only" is the one verb left in, `critic.finding.add`, at the spawn's place
// (empty `places`). The names page says the narrowing binds nothing yet (need G31).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrowing {
    pub verbs: Vec<Name>,
    pub places: Vec<Place>,
}

// NAMES[agent-dispatch]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawned {
    pub child: Id,
}

// The forms of `tasks` this pack reads (shared/names/tasks.md, sections 3 and 4), spelt again as that page says.
/// `tasks`' `Outcome`.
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

/// A row of `tasks.result`, in the stored form by name.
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

// NAMES[outcome-attribution]: no names page yet; the question and the answer built against its brief
// (`attribution.reliability`, a read of the Beta estimate of an executor).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReliabilityAsked {
    pub executor: Id,
    /// The type of the work (`task-types`' `Placed::type_id`), when that pack placed it.
    pub work_type: Option<Id>,
}

// NAMES[outcome-attribution]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReliabilityAnswer {
    /// The Beta form's parameters, in thousandths.
    pub alpha_milli: u64,
    pub beta_milli: u64,
    pub runs: u64,
}

// The forms of `task-types` this pack reads (shared/names/task-types.md), spelt again as that page says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedRef {
    pub placed: RowKey,
}

/// `task-types`' `TypeRef`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskTypeRef {
    pub node: String,
    pub version: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlacedBy {
    Judgment,
    Rule,
    Unsure,
    Pin,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    pub type_id: Id,
    pub type_ref: TaskTypeRef,
    pub forked: bool,
    pub by: PlacedBy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeOf {
    pub placed: Option<Placed>,
}
