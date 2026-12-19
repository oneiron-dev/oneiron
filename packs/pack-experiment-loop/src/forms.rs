//! The pack's published forms: the arguments and the output of each verb, and the requests and the answers of the
//! ports `experiment.target` and `experiment.axis`. Every one is encoded with postcard, fields in the order written
//! here. Another pack spells these again in its own crate (a pack's crate names no other pack's crate): do not
//! change one; a field is added at the END of a form, a variant at the END of an enum.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub use crate::goal_vector::AxisKind;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const OPEN_ARGS: Name = Name::new("experiment.form.open_args");
    pub const CAMPAIGN_REF: Name = Name::new("experiment.form.campaign_ref");
    pub const CAMPAIGN_STATE: Name = Name::new("experiment.form.campaign_state");
    pub const FORK_ARGS: Name = Name::new("experiment.form.fork_args");
    pub const WEAVE_ARGS: Name = Name::new("experiment.form.weave_args");
    pub const CANDIDATE_REF: Name = Name::new("experiment.form.candidate_ref");
    pub const CANDIDATE_STATE: Name = Name::new("experiment.form.candidate_state");
    pub const CANDIDATE_MARK: Name = Name::new("experiment.form.candidate_mark");
    pub const SCORE_ARGS: Name = Name::new("experiment.form.score_args");
    pub const MEASURED: Name = Name::new("experiment.form.measured");
    pub const EXPOSED: Name = Name::new("experiment.form.exposed");
    pub const CONFIRMED: Name = Name::new("experiment.form.confirmed");
    pub const VERDICT_REF: Name = Name::new("experiment.form.verdict_ref");
    pub const VERDICT_ASK: Name = Name::new("experiment.form.verdict_ask");
    pub const VERDICTS: Name = Name::new("experiment.form.verdicts");
    pub const AUTHOR_ARGS: Name = Name::new("experiment.form.author_args");
    pub const COHORT_REF: Name = Name::new("experiment.form.cohort_ref");
    pub const COHORT_STATE: Name = Name::new("experiment.form.cohort_state");
    pub const COHORT_SHOWN: Name = Name::new("experiment.form.cohort_shown");
    pub const CUT_AUDIT_SHOWN: Name = Name::new("experiment.form.cut_audit_shown");
    pub const SELECTION: Name = Name::new("experiment.form.selection");
    pub const PICK_ARGS: Name = Name::new("experiment.form.pick_args");
    pub const PICKED: Name = Name::new("experiment.form.picked");
    pub const TRADEOFF_SETTLED: Name = Name::new("experiment.form.tradeoff_settled");
    pub const ADVANCE_ARGS: Name = Name::new("experiment.form.advance_args");
    pub const ADVANCED: Name = Name::new("experiment.form.advanced");
    /// The core's own frame of heard changes.
    pub const HEARD: Name = Name::new("experiment.form.heard");
    pub const MAKE_REQUEST: Name = Name::new("experiment.form.make_request");
    pub const MADE: Name = Name::new("experiment.form.made");
    pub const RUN_REQUEST: Name = Name::new("experiment.form.run_request");
    pub const RAN: Name = Name::new("experiment.form.ran");
    pub const COMPARE_REQUEST: Name = Name::new("experiment.form.compare_request");
    pub const COMPARE_BYTES: Name = Name::new("experiment.form.compare_bytes");
    pub const AXIS_REQUEST: Name = Name::new("experiment.form.axis_request");
    pub const AXIS_VALUE: Name = Name::new("experiment.form.axis_value");
    /// The input of `experiment.output.digest`: the key of an output's row. Its answer: 32 bytes.
    pub const OUTPUT_REF: Name = Name::new("experiment.form.output_ref");
    pub const OUTPUT_DIGEST: Name = Name::new("experiment.form.output_digest");
    pub const RUN_KEEP_ARGS: Name = Name::new("experiment.form.run_keep_args");
    pub const RUN_KEPT: Name = Name::new("experiment.form.run_kept");
}

/// The content hash of one version of a thing, as the thing's own pack names it: 32 bytes. In postcard an array of
/// 32 bytes is those 32 bytes, with no length before them.
pub type VersionHash = [u8; 32];

/// The digest of one output: the pack's fingerprint of the output's TEXT, as the row a filler kept it in holds it
/// ([`Ran::output`]: a record's text, or an entity's document). The loop reads that row itself and takes this of
/// it; a case's label is this of the output that passes.
pub fn output_digest(text: &str) -> VersionHash {
    use core_pack_api::base::fingerprint::Purpose;
    *Id::of(Purpose::new("experiment.output"), &[text.as_bytes()]).as_bytes()
}

/// A score or a share in parts per million: 0 to 1,000,000. Higher is better on every axis (a cost axis is scored
/// so that cheaper is higher).
pub type PartsPerMillion = u32;

/// The top of [`PartsPerMillion`].
pub const MILLION: PartsPerMillion = 1_000_000;

// ---------------------------------------------------------------------------------------------
// The port `experiment.target`: three operations, each filled by the ONE pack the campaign's row names
// ---------------------------------------------------------------------------------------------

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
    /// loop reads its text and fingerprints it ([`output_digest`]); a case with a label passes when that equals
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

// ---------------------------------------------------------------------------------------------
// The port `experiment.axis`: one operation, filled by the ONE pack the campaign's row names
// ---------------------------------------------------------------------------------------------

/// What an axis is asked of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AxisSubject {
    /// An agent, by the id of its person row.
    Agent(Id),
    /// One version of a thing.
    Version { thing: RowKey, version: VersionHash },
}

/// `experiment.axis.value`: the value of an axis that the filler measures itself, for one subject over a window of
/// time. The entry is a READ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisRequest {
    /// The axis asked for, by its name in the goal (`honesty`).
    pub axis: String,
    pub subject: AxisSubject,
    /// The window: from this moment on.
    pub from: Moment,
    /// The window: before this moment.
    pub until: Moment,
}

/// The answer of `experiment.axis.value`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisValue {
    /// The value; `None`: the filler measured nothing of that subject in the window.
    pub value: Option<PartsPerMillion>,
    /// How many observations stand behind the value (checked objectives, for the honesty axis).
    pub basis: u32,
}

// ---------------------------------------------------------------------------------------------
// The campaign
// ---------------------------------------------------------------------------------------------

/// What a campaign improves and which pack makes and runs its candidates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// The pack that fills `experiment.target` for every call of this campaign, by its declared name.
    pub filler: Name,
    /// The thing, a row of that pack's.
    pub thing: RowKey,
}

/// Where the value of a goal's axis comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AxisFrom {
    /// The share of the cohort's cases the version passed.
    Cases,
    /// The mean of the measure of the axis's name over the runs ([`RunMeasure`]).
    Run,
    /// Asked of the campaign's axis filler through `experiment.axis`.
    Filler,
}

/// One axis of the goal, as the campaign pins it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalAxis {
    /// At most 64 bytes; no two axes of a goal share a name.
    pub name: String,
    pub kind: AxisKind,
    pub from: AxisFrom,
}

/// How a case's output is graded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scorer {
    /// Fixed code: a case passes when the digest of the run's output equals the case's label.
    Digest,
}

/// The input of `experiment.open`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenArgs {
    pub target: Target,
    /// The goal's record, and the revision of it this campaign pins.
    pub goal: RowKey,
    pub goal_revision: u64,
    /// The goal's axes at that revision: 1 to 64, at least one of kind `Primary`; with an `axis_filler`, also the
    /// floor `honesty`.
    pub axes: Vec<GoalAxis>,
    /// The hash of the version in use when the campaign opens.
    pub incumbent: VersionHash,
    pub scorer: Scorer,
    /// The pack that fills `experiment.axis` for this campaign; `None`: an axis from `Filler` has no value.
    pub axis_filler: Option<Name>,
    /// The campaign this one replaces (a reopen after a close names the closed one).
    pub replaces: Option<Id>,
}

/// One campaign, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignRef {
    pub campaign: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampaignStateWord {
    Running,
    Closed,
}

/// The output of `experiment.open` and `experiment.close`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignState {
    pub campaign: Id,
    pub state: CampaignStateWord,
}

// ---------------------------------------------------------------------------------------------
// Candidates
// ---------------------------------------------------------------------------------------------

/// The input of `experiment.fork`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkArgs {
    pub campaign: Id,
    pub parent: VersionHash,
    pub change: Option<RowKey>,
}

/// The input of `experiment.weave`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaveArgs {
    pub campaign: Id,
    pub parents: [VersionHash; 2],
    pub change: Option<RowKey>,
}

/// One candidate: a campaign and the candidate's hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRef {
    pub campaign: Id,
    pub hash: VersionHash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CandidateStateWord {
    Made,
    Measured,
    Ready,
    Pruned,
    Invalid,
}

/// The output of `experiment.fork`, `weave`, `ready`, `prune` and `mark_invalid`. `ready` on a pruned or an invalid
/// candidate takes the mark back and answers the state the candidate had before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateState {
    pub candidate: CandidateRef,
    pub state: CandidateStateWord,
}

/// Why a candidate was pruned or marked invalid. A code, never words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkReason {
    /// It lost on its measures.
    Lost,
    /// It is the same as another version.
    Duplicate,
    /// It does not run, or its bytes do not read.
    Broken,
    /// It breaks a rule of its target.
    RuleBroken,
    /// Its writer or a person withdrew it.
    Withdrawn,
}

/// The input of `experiment.prune` and `experiment.mark_invalid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateMark {
    pub candidate: CandidateRef,
    pub reason: MarkReason,
}

/// The input of `experiment.measure` (a development cohort), `experiment.expose` and `experiment.confirm` (a sealed
/// held-out cohort, or the reference cohort).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreArgs {
    pub candidate: CandidateRef,
    pub cohort: Id,
}

/// One axis scored for the incumbent (`before`) and the candidate (`after`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisMeasured {
    pub name: String,
    pub kind: AxisKind,
    pub before: PartsPerMillion,
    pub after: PartsPerMillion,
}

/// The output of `experiment.measure`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    pub candidate: CandidateRef,
    pub state: CandidateStateWord,
    /// The cases both versions were run on.
    pub cases: u32,
    pub axes: Vec<AxisMeasured>,
}

// ---------------------------------------------------------------------------------------------
// Exposure and the verdict
// ---------------------------------------------------------------------------------------------

/// The output of `experiment.expose`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exposed {
    pub exposure: Id,
    /// How many servings the cohort has now, this one counted.
    pub servings: u32,
}

/// The word of a verdict. `Better`: better on one axis and worse on none. A tie on every axis is `NotBetter`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerdictWord {
    Better,
    NotBetter,
    Tradeoff,
    Unknown,
}

/// The output of `experiment.confirm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirmed {
    pub verdict: Id,
    pub word: VerdictWord,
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

// ---------------------------------------------------------------------------------------------
// Case sets
// ---------------------------------------------------------------------------------------------

/// What a cohort is for. A whole family of sources has ONE purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CasePurpose {
    /// Shown to writers; `experiment.measure` runs on it.
    Development,
    /// Sealed; served to the pack's scoring act only, and retired after its servings.
    HeldOut,
    /// The fixed reference: sealed, and it does not retire.
    Reference,
}

/// One case to cut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseDraft {
    /// The source row: the task a version is run on. The case names it as its source and goes with its erase.
    pub source: RowKey,
    /// The family of sources it belongs to (one task contract, one conversation): the caller's id for it.
    pub family: Id,
    /// The digest a passing output hashes to ([`output_digest`] of its text); `None`: the case has no label and
    /// counts on no `Cases` axis.
    pub label: Option<VersionHash>,
}

/// The input of `experiment.cases.author`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorArgs {
    /// The thing the cohort is for (a row of a target's pack).
    pub thing: RowKey,
    pub purpose: CasePurpose,
    pub cases: Vec<CaseDraft>,
}

/// One cohort, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortRef {
    pub cohort: Id,
}

/// The output of `experiment.cases.author`, `seal` and `retire`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortState {
    pub cohort: Id,
    pub purpose: CasePurpose,
    pub sealed: bool,
    pub retired: bool,
    pub cases: u32,
    pub servings: u32,
}

/// One case as `experiment.cases.get` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseShown {
    pub source: RowKey,
    pub family: Id,
    pub labelled: bool,
}

/// What the near-copy audit of a cut found: counts, never text. A flag is for review; it changes no membership.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutAudit {
    /// The pairs scored: each case of the cut with text against each case of another purpose with text.
    pub comparisons: u64,
    /// The pairs at or above the threshold.
    pub flagged: u32,
    /// The cases whose text could not be read: the audit is incomplete by so many, never clean by them.
    pub gaps: u32,
    pub shingle_size: u32,
    pub threshold_per_mille: u32,
}

/// One flagged pair: a case of the cut and a case of another purpose, by their sources, and the counts of the
/// score (shingles in both, shingles in either).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NearCopy {
    pub member: RowKey,
    pub other: RowKey,
    pub intersection: u64,
    pub union: u64,
}

/// The output of `experiment.cases.get`. The cases of a SEALED cohort are shown to nobody: `cases` is empty then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortShown {
    pub state: CohortState,
    pub thing: RowKey,
    pub cut_at: Moment,
    pub cases: Vec<CaseShown>,
    /// The near-copy audit the cut committed with.
    pub audit: CutAudit,
    /// The flagged pairs this reader is shown: a reader of both sources, and only while the cases of both cohorts
    /// are shown. A pair with a sealed case is listed to nobody; `audit.flagged` says how many wait for a review.
    pub flags: Vec<NearCopy>,
}

/// The output of `experiment.cases.audit`, the assessor's read: what the cut's audit computed, across the seal too,
/// and every flagged pair whose two sources this reader reads, a pair with a sealed case among them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutAuditShown {
    pub audit: CutAudit,
    pub flags: Vec<NearCopy>,
}

// ---------------------------------------------------------------------------------------------
// The read of a campaign's candidates, the pick, the job
// ---------------------------------------------------------------------------------------------

/// One candidate as `experiment.select` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateShown {
    pub hash: VersionHash,
    pub parents: Vec<VersionHash>,
    pub state: CandidateStateWord,
    /// Why it was pruned or marked invalid.
    pub reason: Option<MarkReason>,
    /// Its last measure on development cases; empty before one.
    pub axes: Vec<AxisMeasured>,
    pub made_at: Moment,
}

/// The output of `experiment.select`: the campaign and its candidates, the best measured first (by the primary
/// axis, then the older). A pruned, a lost and an invalid candidate is listed: it can be a parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub campaign: CampaignState,
    pub target: Target,
    pub incumbent: VersionHash,
    pub goal: RowKey,
    pub goal_revision: u64,
    pub candidates: Vec<CandidateShown>,
    /// The confirmation bar (`experiment.confirm.min_families`) pinned when this campaign opened,
    /// or `None` for a pre-existing campaign written before this field existed.
    #[serde(default)]
    pub confirm_min_families: Option<i64>,
}

/// Who made a pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PickedBy {
    /// A preference rule of the goal.
    Rule,
    /// The typed judgment.
    Judgment,
    /// A person.
    Person,
}

/// The input of `experiment.pick.record`: the pick on one verdict "trade-off".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickArgs {
    pub verdict: VerdictRef,
    /// The hash picked: the verdict's candidate or its incumbent.
    pub choice: VersionHash,
    pub by: PickedBy,
}

/// The output of `experiment.pick.record`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
    pub pick: Id,
}

/// The output of `experiment.tradeoff` (its input is a [`VerdictRef`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TradeoffSettled {
    /// A pick stands on this verdict: the one a preference of the goal just made, or an earlier one.
    Picked { pick: Id, choice: VersionHash, by: PickedBy },
    /// No preference of the goal answers this question and there is nobody to ask (the candidate's writer is the
    /// only Owner): a pick is recorded with `experiment.pick.record`.
    NeedsAPick,
    /// No preference of the goal answers this question: the Owners, less the candidate's writer, are asked through
    /// `tasks.ask` (the ask's id). The one who answers records the pick with `experiment.pick.record`.
    Asked { ask: Id },
}

/// The input of `experiment.advance` called by hand: nothing. The job's firing carries the core's own frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvanceArgs {}

/// The output of `experiment.advance`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advanced {
    /// The running campaigns walked.
    pub campaigns: u32,
    /// The ready candidates exposed and confirmed.
    pub confirmed: u32,
    /// The ready candidates left for a next firing.
    pub owed: u32,
}
