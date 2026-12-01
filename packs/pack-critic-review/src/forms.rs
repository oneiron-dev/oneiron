//! The pack's input and output forms (the `args` inside the core's frame, and each verb's output),
//! and the bodies of its records. All encoded with postcard, fields in the order written; an enum's
//! variants are numbered from 0 in the order written. The core never reads them.

use core_pack_api::base::fingerprint::Id;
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
    /// The lens: a token like a flaw's kind (`correctness`, `scope`, ...).
    pub lens: String,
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
    /// The child runs started (or found started by an earlier try of this act), in the order asked.
    pub runs: Vec<Id>,
    /// How many of them `dispatch.spawn` held for a person.
    pub waiting: u32,
}

/// `critic.finding.add`: a critic's own act in its run (the actor is the critic's run).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingArgs {
    pub review: Id,
    /// The flaw it names; `None`: a finding that joins no other.
    pub flaw: Option<Flaw>,
    pub verdict: Verdict,
    pub severity: Severity,
    /// How sure the critic says it is, per mille (0..=1000).
    pub confidence: u16,
    /// The lens's hard check, when it has one.
    pub hard_check_passed: Option<bool>,
    pub out_of_scope: bool,
    /// What the finding says.
    pub text: String,
    /// References to evidence, each at most `critic.ref_bytes_max` bytes.
    pub evidence: Vec<String>,
    pub suggested_edit: Option<String>,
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
    /// The Owner's own verdict: only an act of the Owner's names it.
    OwnerVerdict,
    /// A held-out run judged the work.
    HeldOutRun { run: Id },
    /// An audit judged the work.
    Audit { audit: Id },
    /// An outcome in the world, by reference.
    World { reference: String },
    /// A task that read as done or failed (`tasks.result`): written by the hearing entry.
    TaskResult { task: Id, result: Id },
}

/// `critic.outcome.record`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeArgs {
    pub triage: Id,
    /// Whether the work held (true) or not.
    pub held: bool,
    pub anchor: Option<Anchor>,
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

/// `critic.list`: the reviews at the call's place, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ListArgs {
    /// Only the reviews of this row.
    pub subject: Option<RowKey>,
    /// How many at most; 0 gives every review at the place.
    pub count: u32,
}

/// A finding as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingSeen {
    pub finding: Id,
    /// The critic's run that wrote it.
    pub run: Id,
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
    pub findings: Vec<Id>,
    pub runs: Vec<Id>,
    /// The most cautious verdict among them.
    pub verdict: Verdict,
    pub severity: Severity,
    /// The weighted confidence of the critics that give `verdict`, per mille.
    pub confidence: u16,
    /// Its findings give more than one verdict: it never resolves without a person.
    pub conflict: bool,
    /// Its rank score (severity times weighted confidence), higher first.
    pub score: u32,
}

/// The record of a review (kind `critic.review`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewBody {
    pub subject: RowKey,
    pub critics: Vec<CriticAsked>,
    pub prompt: String,
    /// The child run of each critic, in the order asked (an id made from the review and the critic).
    pub runs: Vec<Id>,
}

/// The record of a finding (kind `critic.finding`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingBody {
    pub review: Id,
    pub run: Id,
    pub flaw: Option<Flaw>,
    pub verdict: Verdict,
    pub severity: Severity,
    pub confidence: u16,
    pub hard_check_passed: Option<bool>,
    pub out_of_scope: bool,
    pub text: String,
    pub evidence: Vec<String>,
    pub suggested_edit: Option<String>,
}

/// The record of a triage (kind `critic.triage`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageBody {
    pub review: Id,
    pub verdict: Verdict,
    /// Ranked, highest score first.
    pub joined: Vec<JoinedFinding>,
    pub weights: Vec<WeightUsed>,
}

/// The record of an outcome (kind `critic.outcome`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeBody {
    pub review: Id,
    pub triage: Id,
    pub held: bool,
    pub anchor: Option<Anchor>,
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
}

// NAMES[agent-dispatch]: the form of `dispatch.spawn` built against briefs/agent-dispatch.md section 2
// ("a definition, the need, the prompt as a reference, a narrowing, an optional id; a repeat returns
// the child that exists"). Replace with the published form when its names page is out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnArgs {
    pub definition: Id,
    pub need: String,
    pub prompt: String,
    pub narrowing: Narrowing,
    pub id: Option<Id>,
}

// NAMES[agent-dispatch]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Narrowing {
    /// The child reads and proposes; it writes nothing but the powers left in (here `critic.finding.add`).
    ProposeOnly,
}

// NAMES[agent-dispatch]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawned {
    pub child: Id,
}
