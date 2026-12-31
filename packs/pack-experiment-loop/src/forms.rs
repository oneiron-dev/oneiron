//! The pack's published forms: the arguments and the output of each verb, and the requests and the answers of the
//! ports `experiment.target` and `experiment.axis`. Every one is encoded with postcard, fields in the order written
//! here. Those another pack speaks are written once, in the crate `forms-experiment-loop`: do not
//! change one; a field is added at the END of a form, a variant at the END of an enum.

use core_pack_api::Pin;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The forms of the port `experiment.target` and of `experiment.verdict.get`, which a filler and a reader name.
pub use forms_experiment_loop::{
    AxisKind, AxisMeasured, CandidateRef, CompareBytes, CompareRequest, Made, MakeRequest,
    PartsPerMillion, Ran, RunMeasure, RunRequest, Scorer, Target, VerdictAsk, VerdictRef,
    VerdictShown, VerdictWord, Verdicts, VersionHash,
};

pub use crate::output_archive::{
    ArchiveAxis, ArchiveCell, ArchiveDescriptor, OutputRef, Placement, Score,
};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const OPEN_ARGS: Name = Name::new("experiment.form.open_args");
    pub const CAMPAIGN_REF: Name = Name::new("experiment.form.campaign_ref");
    pub const CAMPAIGN_STATE: Name = Name::new("experiment.form.campaign_state");
    pub const BUDGET_SET_ARGS: Name = Name::new("experiment.form.budget_set_args");
    pub const BUDGET_STATE: Name = Name::new("experiment.form.budget_state");
    pub const BUDGET_SHOWN: Name = Name::new("experiment.form.budget_shown");
    pub const ARCHIVE_CONFIGURE_ARGS: Name = Name::new("experiment.form.archive_configure_args");
    pub const ARCHIVE_CONFIGURE_DONE: Name = Name::new("experiment.form.archive_configure_done");
    pub const ARCHIVE_RECORD_ARGS: Name = Name::new("experiment.form.archive_record_args");
    pub const ARCHIVE_RECORDED: Name = Name::new("experiment.form.archive_recorded");
    pub const ARCHIVE_VIEW: Name = Name::new("experiment.form.archive_view");
    pub const PREVIEW_PUT_ARGS: Name = Name::new("experiment.form.preview_put_args");
    pub const PREVIEW_READ: Name = Name::new("experiment.form.preview_read");
    pub const MERGE_PROPOSE_ARGS: Name = Name::new("experiment.form.merge_propose_args");
    pub const MERGE_DECIDE_ARGS: Name = Name::new("experiment.form.merge_decide_args");
    pub const MERGE_PROPOSAL_REF: Name = Name::new("experiment.form.merge_proposal_ref");
    pub const MERGE_PROPOSAL_SEEN: Name = Name::new("experiment.form.merge_proposal_seen");
    pub const MERGE_READ: Name = Name::new("experiment.form.merge_read");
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

/// The digest of one output: the pack's fingerprint of the output's TEXT, as the row a filler kept it in holds it
/// ([`Ran::output`]: a record's text, or an entity's document). The loop reads that row itself and takes this of
/// it; a case's label is this of the output that passes.
pub fn output_digest(text: &str) -> VersionHash {
    use core_pack_api::base::fingerprint::Purpose;
    *Id::of(Purpose::new("experiment.output"), &[text.as_bytes()]).as_bytes()
}

/// The top of [`PartsPerMillion`].
pub const MILLION: PartsPerMillion = 1_000_000;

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
    /// The pack that fills `experiment.axis`. If any axis uses `AxisFrom::Filler`, `None` causes
    /// `experiment.open` to refuse the whole campaign.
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

/// The lease can change, but the campaign's spending never resets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetSetArgs {
    pub campaign: Id,
    pub max_units: u64,
    pub exploration_units: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetState {
    pub campaign: Id,
    pub max_units: u64,
    pub exploration_units: u64,
    pub total_spent: u64,
    pub exploration_spent: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetShown {
    pub campaign: Id,
    /// None until a lease is set. Such a campaign has no spending limit.
    pub budget: Option<BudgetState>,
}

// The descriptor and cell use internal tags. Postcard cannot read those tags (they
// need deserialize_any), so carry the named form of these fields in a byte string.
// At the JSON door the same types keep their ordinary tagged representation.
mod tagged {
    use core_pack_api::rows::form;
    use serde::de::DeserializeOwned;
    use serde::{Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(value: &T, to: S) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            return value.serialize(to);
        }
        let bytes = form::encode(value).map_err(serde::ser::Error::custom)?;
        to.serialize_bytes(&bytes)
    }

    pub fn deserialize<'de, T, D>(from: D) -> Result<T, D::Error>
    where
        T: Serialize + DeserializeOwned,
        D: Deserializer<'de>,
    {
        if from.is_human_readable() {
            return T::deserialize(from);
        }
        let bytes = form::bytes::deserialize(from)?;
        form::decode(&bytes).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveConfigureArgs {
    pub campaign: Id,
    pub pin_version: String,
    #[serde(with = "tagged")]
    pub descriptor: ArchiveDescriptor,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveConfigured {
    pub campaign: Id,
    pub pin_version: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveRecordArgs {
    pub campaign: Id,
    #[serde(with = "tagged")]
    pub placement: Placement,
    pub score: Score,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveRecorded {
    pub campaign: Id,
    #[serde(with = "tagged")]
    pub cell: ArchiveCell,
    pub occupied_cells: u32,
    pub outputs: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveWinner {
    #[serde(with = "tagged")]
    pub cell: ArchiveCell,
    pub output: OutputRef,
    pub quality: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveView {
    pub campaign: Id,
    pub pin_version: String,
    pub outputs: u32,
    pub occupied_cells: u32,
    pub needs_axes_reproposal: bool,
    pub best: Vec<ArchiveWinner>,
}

/// `experiment.preview.put` returns the CandidateRef that `experiment.preview.read` takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewPutArgs {
    pub campaign: Id,
    pub candidate: VersionHash,
    pub incumbent_artifact: RowKey,
    pub candidate_artifact: RowKey,
    pub media_type: String,
    pub summary: String,
}

/// The pair as a whole, or nothing: `experiment.preview.read` answers Option<VisualPreviewSeen>.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualPreviewSeen {
    pub campaign: Id,
    pub candidate: VersionHash,
    pub incumbent_artifact: RowKey,
    pub candidate_artifact: RowKey,
    pub media_type: String,
    pub summary: String,
    pub at: Moment,
}

/// The input of `experiment.merge.propose`. No pin here changes the installed pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeProposeArgs {
    pub parent_a: Pin,
    pub parent_b: Pin,
    pub merged_pin: Pin,
    pub intent: String,
    pub non_widening: bool,
    pub campaign: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeProposalState {
    Proposed,
    Admitted,
    RolledBack,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeDecision {
    Admit {
        verdict: Option<Id>,
        owner_approved: bool,
    },
    Rollback {
        reason: String,
    },
    Reject {
        reason: String,
    },
}

/// The input of `experiment.merge.decide`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeDecideArgs {
    pub proposal: Id,
    pub decision: MergeDecision,
}

/// The input of `experiment.merge.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeProposalRef {
    pub proposal: Id,
}

/// The proposal after a write, or as read at its place. Rollback retains the admission evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeProposalSeen {
    pub proposal: Id,
    pub parent_a: Pin,
    pub parent_b: Pin,
    pub merged_pin: Pin,
    pub intent: String,
    pub campaign: Option<Id>,
    pub widening_requires_owner: bool,
    pub state: MergeProposalState,
    pub verdict: Option<Id>,
    pub owner_approved: bool,
    pub reason: Option<String>,
    pub at: Moment,
    /// Both parents, in proposal order, on rejection or rollback only.
    pub restore_parents: Option<[Pin; 2]>,
}

/// These verbs publish their postcard layouts in the declaration itself, independently of the
/// host's walk of the older experiment forms.
pub(crate) fn preview_merge_forms() -> Vec<core_pack_api::FormDecl> {
    use core_pack_api::{FieldDecl, FormDecl, FormShape as S};
    let form = |name, shape| FormDecl { name, shape };
    let field = |name: &str, shape| FieldDecl {
        name: name.into(),
        shape,
    };
    let optional = |shape| S::Optional(Box::new(shape));
    let key = S::Record(vec![field("table", S::Text), field("key", S::Bytes)]);
    let mut pair = vec![
        field("campaign", S::Bytes),
        field("candidate", S::Tuple(vec![S::U8; 32])),
        field("incumbent_artifact", key.clone()),
        field("candidate_artifact", key),
        field("media_type", S::Text),
        field("summary", S::Text),
    ];
    let put = S::Record(pair.clone());
    pair.push(field("at", S::U64));

    let version = S::Record(vec![
        field("major", S::U32),
        field("minor", S::U32),
        field("patch", S::U32),
    ]);
    let pin = S::Record(vec![
        field("name", S::Text),
        field("version", version),
        field("hash", S::Bytes),
    ]);
    let terms = [
        field("parent_a", pin.clone()),
        field("parent_b", pin.clone()),
        field("merged_pin", pin.clone()),
        field("intent", S::Text),
    ];
    let campaign = field("campaign", optional(S::Bytes));
    let mut propose = terms.to_vec();
    propose.extend([field("non_widening", S::Bool), campaign.clone()]);
    let id = field("proposal", S::Bytes);
    let verdict = field("verdict", optional(S::Bytes));
    let approved = field("owner_approved", S::Bool);
    let reason = S::Record(vec![field("reason", S::Text)]);
    let decision = S::OneOf(vec![
        field("Admit", S::Record(vec![verdict.clone(), approved.clone()])),
        field("Rollback", reason.clone()),
        field("Reject", reason),
    ]);
    let state = S::OneOf(vec![
        field("Proposed", S::Nothing),
        field("Admitted", S::Nothing),
        field("RolledBack", S::Nothing),
        field("Rejected", S::Nothing),
    ]);
    let mut seen = vec![id.clone()];
    seen.extend(terms);
    seen.extend([
        campaign,
        field("widening_requires_owner", S::Bool),
        field("state", state),
        verdict,
        approved,
        field("reason", optional(S::Text)),
        field("at", S::U64),
        field("restore_parents", optional(S::Tuple(vec![pin; 2]))),
    ]);
    vec![
        form(names::PREVIEW_PUT_ARGS, put),
        form(names::PREVIEW_READ, optional(S::Record(pair))),
        form(names::MERGE_PROPOSE_ARGS, S::Record(propose)),
        form(
            names::MERGE_DECIDE_ARGS,
            S::Record(vec![id.clone(), field("decision", decision)]),
        ),
        form(names::MERGE_PROPOSAL_REF, S::Record(vec![id])),
        form(names::MERGE_PROPOSAL_SEEN, S::Record(seen)),
        form(
            names::MERGE_READ,
            optional(S::Form(names::MERGE_PROPOSAL_SEEN)),
        ),
    ]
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

/// The output of `experiment.confirm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirmed {
    pub verdict: Id,
    pub word: VerdictWord,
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
    /// `experiment.cases.get` keeps the audit method, sets `comparisons` and `gaps` to zero and sets `flagged`
    /// to `flags.len()`. Only `experiment.cases.audit` returns the committed cross-cohort totals.
    pub audit: CutAudit,
    /// The pairs this reader can see: both sources must be readable and both cohorts' cases shown.
    /// A pair with a sealed case is never listed here.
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

/// The output of `experiment.select`: measured candidates on the Pareto frontier first, ranked by
/// the branch's upper confidence bound. Pruned, lost and invalid candidates remain possible parents.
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
    /// No choice is available. If the candidate's writer is the sole Owner, no ask is created. An ask can also
    /// end without a choice. `experiment.pick.record` alone cannot settle either case: it requires an existing
    /// ask (`verdict.asked`) settled with a choice.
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
