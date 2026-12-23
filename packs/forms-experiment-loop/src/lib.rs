//! The forms of the port `experiment.target` (a version made, a version run on a case, two versions compared) and of
//! the read of verdicts. Every other crate that sends or reads one names this crate: `pack-experiment-loop` is the
//! publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-experiment-loop` keeps are in [`kinds`]: a pack that hears or reads one names the constant.
//! To name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The kinds of row `experiment-loop` keeps. All but one sit in a plain table of their own of the same name and hold
/// ids, hashes, counts, states and moments: no word of a case, of a candidate or of an output. The one kind that holds
/// words a caller wrote, [`GOAL_AXES`](kinds::GOAL_AXES), is a record of Memory's.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One campaign: the target, the goal's pinned revision and axes, the incumbent's hash, its state.
    pub const CAMPAIGN: Name = Name::new("experiment.campaign");
    /// One candidate of a campaign: its hash, its one or two parents, what was measured, its state.
    pub const CANDIDATE: Name = Name::new("experiment.candidate");
    /// A cohort of cases for one thing: its purpose, the date cut, sealed or not, retired or not, its servings.
    pub const CASES: Name = Name::new("experiment.cases");
    /// One case of a cohort, keyed under the cohort: its source row, its family, its label's digest.
    pub const CASE: Name = Name::new("experiment.case");
    /// One pair a cut's near-copy audit flagged for review: a case of the cut and a case of another purpose, with
    /// the counts of their score. It names both sources and goes with either.
    pub const FLAG: Name = Name::new("experiment.flag");
    /// The one purpose of a family of sources for one thing, and the cohort it was cut into.
    pub const FAMILY: Name = Name::new("experiment.family");
    /// The family a source belongs to for one thing: a source has one family, whatever a later cut calls it.
    pub const SOURCE: Name = Name::new("experiment.source");
    /// The names of a goal's axes as one campaign pins them: a record of Memory's, written from the campaign. The
    /// one kind of the pack that holds words a caller wrote.
    pub const GOAL_AXES: Name = Name::new("experiment.goal_axes");
    /// Where that record stands, keyed under its campaign: an id.
    pub const GOAL_AXES_AT: Name = Name::new("experiment.goal_axes_at");
    /// One serving of a sealed cohort to a scoring act, written before any case is opened.
    pub const EXPOSURE: Name = Name::new("experiment.exposure");
    /// One run the target's filler made of one version on one case of a cohort, kept so that it is asked once.
    pub const RUN: Name = Name::new("experiment.run");
    /// One verdict: a candidate hash against an incumbent hash on one revision of the goal.
    pub const VERDICT: Name = Name::new("experiment.verdict");
    /// A step of the job that waits for a person's yes: the job opens no second ask for it.
    pub const WAITING: Name = Name::new("experiment.waiting");
    /// A pick between a candidate and the incumbent on a trade-off, and who made it: keyed under the goal, whose
    /// preference a person's pick becomes.
    pub const PICK: Name = Name::new("experiment.pick");
}

/// The content hash of one version of a thing, as the thing's own pack names it: 32 bytes. In postcard an array of
/// 32 bytes is those 32 bytes, with no length before them.
pub type VersionHash = [u8; 32];

/// A score or a share in parts per million: 0 to 1,000,000. Higher is better on every axis (a cost axis is scored
/// so that cheaper is higher).
pub type PartsPerMillion = u32;

/// `experiment.target.make`: make a candidate from one parent (a fork) or two (a weave) and a change. The entry is a
/// WRITE of the filler's: it keeps the candidate as a version of its own that is NOT in use, and admits nothing.
/// A thing its pack protects is no target: the entry refuses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MakeRequest {
    /// The campaign that asks. The filler keeps it beside its candidate: it is half of what `experiment.verdict.get`
    /// is asked by.
    pub campaign: Id,
    /// The thing the campaign improves: a row of the filler's own (a skill, a model seat, a claim).
    pub thing: RowKey,
    /// One hash or two: the versions the candidate is made from. Each is the incumbent or a candidate of the
    /// campaign, lost ones too.
    pub parents: Vec<VersionHash>,
    /// The row that holds the change (a writer's draft), which the entry reads under its own view; `None`: the
    /// filler makes the change itself.
    pub change: Option<RowKey>,
}

/// The answer of `experiment.target.make`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    /// The candidate's content hash: what a verdict is for.
    pub hash: VersionHash,
    /// The filler's own row of the candidate version.
    pub version: RowKey,
}

/// `experiment.target.run`: run one version on one case and keep the output. The entry is a WRITE of the filler's.
/// It is handed the case's SOURCE row and never the expected answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRequest {
    pub campaign: Id,
    pub thing: RowKey,
    /// The version to run: the incumbent's hash or a candidate's.
    pub version: VersionHash,
    /// The case's source: the row that holds the task. The entry reads it under its own view.
    pub case: RowKey,
}

/// The answer of `experiment.target.run`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    /// The output's ref: the row the filler kept the output in. It is a row of Memory's that the scoring act's view
    /// gives (a record, or an entity with a document; a row of a pack's plain table is given to no other pack): the
    /// loop reads its text and fingerprints it (the pack's `output_digest`); a case with a label passes when that equals
    /// the label.
    pub output: RowKey,
    /// The filler's own word for the output's digest. The loop does NOT score by it: a score is bound to the
    /// output's row, never to what a filler says of it.
    pub digest: VersionHash,
    /// What the run measured of itself, by the name of a goal's axis (its cost, its time).
    pub measures: Vec<RunMeasure>,
}

/// One measure a run reports of itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMeasure {
    /// The name of the goal's axis it is a value of.
    pub axis: String,
    pub value: PartsPerMillion,
}

/// `experiment.target.compare`: give the bytes by which a version is compared with another. The entry is a READ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareRequest {
    pub thing: RowKey,
    pub version: VersionHash,
}

/// The answer of `experiment.target.compare`: two versions are the same when these bytes are equal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareBytes {
    pub bytes: Vec<u8>,
}

/// What a campaign improves and which pack makes and runs its candidates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// The pack that fills `experiment.target` for every call of this campaign, by its declared name.
    pub filler: Name,
    /// The thing, a row of that pack's.
    pub thing: RowKey,
}

/// How a case's output is graded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scorer {
    /// Fixed code: a case passes when the digest of the run's output equals the case's label.
    Digest,
}

/// One candidate: a campaign and the candidate's hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRef {
    pub campaign: Id,
    pub hash: VersionHash,
}

/// One axis scored for the incumbent (`before`) and the candidate (`after`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisMeasured {
    pub name: String,
    pub kind: AxisKind,
    pub before: PartsPerMillion,
    pub after: PartsPerMillion,
}

/// The word of a verdict. `Better`: better on one axis and worse on none. A tie on every axis is `NotBetter`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerdictWord {
    Better,
    NotBetter,
    Tradeoff,
    Unknown,
}

/// One verdict of a campaign, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictRef {
    pub campaign: Id,
    pub verdict: Id,
}

/// The input of `experiment.verdict.get`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerdictAsk {
    /// Every verdict of one candidate hash in one campaign, the oldest first.
    OfCandidate(CandidateRef),
    /// The one verdict at the row key a pack that hears `experiment.verdict` was told.
    AtRow(RowKey),
}

/// One verdict as `experiment.verdict.get` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictShown {
    pub verdict: Id,
    pub campaign: Id,
    /// The thing the campaign improves, and the pack that fills its target.
    pub target: Target,
    pub candidate: VersionHash,
    /// The hash the candidate was compared with: the campaign's incumbent. A target admits on this verdict only
    /// while its version in use still has this hash.
    pub incumbent: VersionHash,
    pub goal: RowKey,
    pub goal_revision: u64,
    pub word: VerdictWord,
    pub axes: Vec<AxisMeasured>,
    /// The cases the verdict names: those of the cohort still there when it is read.
    pub cases: u32,
    /// The families of sources the cases come from.
    pub families: u32,
    pub cohort: Id,
    pub exposure: Id,
    pub scorer: Scorer,
    pub at: Moment,
    /// A later act voided it; the row stays.
    pub voided: bool,
    /// The cases the scoring act was shown and ran. The act of a person scores the cases that person's view gives:
    /// fewer than the cohort's count, less what `cases` lost since, says the verdict rests on a part of the cohort.
    pub scored: u32,
    /// The ask to the Owners that is open on a verdict "trade-off" (an ask of the pack `tasks`), when one was made.
    pub asked: Option<Id>,
}

/// The output of `experiment.verdict.get`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdicts {
    pub verdicts: Vec<VerdictShown>,
}

/// The part an axis plays in a goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisKind {
    Primary,
    Floor,
    Cost,
}
