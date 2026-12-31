//! The pack's stored rows and their keys. A row holds ids, hashes, counts, states and moments; no word of a case,
//! of a candidate or of an output. A goal axis is kept by the fingerprint of its name ([`axis_id`]); its names
//! stand in ONE record of Memory's. The archive pins its own descriptor and cell labels. Every row is written in
//! the stored form by name, so a field can be added later.
//!
//! Keys: a campaign and a cohort sit at their own id. What goes with a campaign (candidates, verdicts, picks) and
//! with a cohort (cases, exposures) is keyed by that id's stored form, then a part that begins with `/`.

use crate::forms::{ArchiveDescriptor, MergeProposalState, OutputRef, Placement, Score};
use crate::forms::{AxisFrom, AxisKind, AxisMeasured, CampaignStateWord, CandidateStateWord, CasePurpose, GoalAxis, MarkReason, PartsPerMillion, PickedBy, Scorer, Target, VerdictWord, VersionHash};
use crate::kinds;
use core_pack_api::Pin;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

const PURPOSE_CAMPAIGN: Purpose = Purpose::new("experiment.campaign");
const PURPOSE_COHORT: Purpose = Purpose::new("experiment.cohort");
const PURPOSE_ROW_NAMED: Purpose = Purpose::new("experiment.row_named");
const PURPOSE_EXPOSURE: Purpose = Purpose::new("experiment.exposure");
const PURPOSE_VERDICT: Purpose = Purpose::new("experiment.verdict");
const PURPOSE_PICK: Purpose = Purpose::new("experiment.pick");
const PURPOSE_AXIS_NAMED: Purpose = Purpose::new("experiment.axis_named");

/// The fingerprint of an axis's name: all that a row of the pack's own keeps of it.
pub fn axis_id(name: &str) -> Id {
    Id::of(PURPOSE_AXIS_NAMED, &[name.as_bytes()])
}

/// One axis of the goal as the campaign pins it, in the goal's order; its name is the line of the same position in
/// the record of the goal's axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisPinned {
    pub axis: Id,
    pub kind: AxisKind,
    pub from: AxisFrom,
}

/// One axis scored for the incumbent (`before`) and the candidate (`after`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisScored {
    pub axis: Id,
    pub kind: AxisKind,
    pub before: PartsPerMillion,
    pub after: PartsPerMillion,
}

/// The scored axes as a row keeps them.
pub fn scored(axes: &[AxisMeasured]) -> Vec<AxisScored> {
    axes.iter().map(|axis| AxisScored { axis: axis_id(&axis.name), kind: axis.kind, before: axis.before, after: axis.after }).collect()
}

/// The scored axes as a reader of the campaign is shown them: each with the name the goal's axes give its id.
pub fn named(goal_axes: &[GoalAxis], scored: &[AxisScored]) -> Vec<AxisMeasured> {
    let name_of = |axis: Id| goal_axes.iter().find(|named| axis_id(&named.name) == axis).map(|named| named.name.clone());
    scored.iter().filter_map(|axis| name_of(axis.axis).map(|name| AxisMeasured { name, kind: axis.kind, before: axis.before, after: axis.after })).collect()
}

/// Where the record of a campaign's axes stands: keyed under the campaign, gone with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxesNamedRow {
    pub record: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignRow {
    pub target: Target,
    pub goal: RowKey,
    /// The revision of the goal as its caller names it: what a verdict is said for.
    pub goal_revision: u64,
    /// The version of the goal's own row as the opening act was shown it: the pin. A goal whose row is another row
    /// now has moved, whatever number a caller gives it.
    pub goal_version: Id,
    pub axes: Vec<AxisPinned>,
    pub incumbent: VersionHash,
    pub scorer: Scorer,
    pub axis_filler: Option<Name>,
    pub replaces: Option<Id>,
    pub state: CampaignStateWord,
    pub opened_at: Moment,
    /// The confirmation bar (`experiment.confirm.min_families`) pinned when this campaign opened.
    /// `None` only on a pre-existing row written before this field existed, which falls back to
    /// the live Setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_min_families: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetRow {
    pub max_units: u64,
    pub exploration_units: u64,
    pub total_spent: u64,
    pub exploration_spent: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveSpecRow {
    pub pin_version: String,
    pub descriptor: ArchiveDescriptor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArchiveEntryRow {
    pub placement: Placement,
    pub score: Score,
}

/// Keep the two original pins through every decision. The restore pair is derived, not supplied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeProposalRow {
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateRow {
    pub hash: VersionHash,
    pub parents: Vec<VersionHash>,
    /// The filler's own row of the candidate version.
    pub version: RowKey,
    /// The proved actor of the act that made it: it neither exposes nor confirms the candidate.
    pub writer: Id,
    pub state: CandidateStateWord,
    pub reason: Option<MarkReason>,
    /// The state a prune or an invalid mark was laid over: `experiment.ready` takes the mark back to it.
    pub marked_from: Option<CandidateStateWord>,
    /// The last measure on development cases.
    pub axes: Vec<AxisScored>,
    pub made_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortRow {
    pub thing: RowKey,
    pub purpose: CasePurpose,
    pub sealed: bool,
    pub retired: bool,
    /// The cases cut into it; a case whose source was erased is gone and still counted here.
    pub cases: u32,
    pub servings: u32,
    pub cut_at: Moment,
    /// The proved actor of the act that cut it: a cohort never serves a candidate its cutter wrote.
    pub cut_by: Id,
    /// The near-copy audit the cut committed with: counts and the method, no text and no shingle.
    pub audit: crate::forms::CutAudit,
    /// The FIRST retirement: its moment and the proved actor of the act that retired it (the confirm that settled
    /// its last outstanding scoring, or a retirement by hand). Written once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired_at: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired_by: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRow {
    pub source: RowKey,
    pub family: Id,
    pub label: Option<VersionHash>,
}

/// One pair the near-copy audit of a cut flagged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagRow {
    pub member: RowKey,
    pub other: RowKey,
    /// The cohort the other case is of: a pair is listed only while that cohort's cases are shown too.
    pub other_cohort: Id,
    pub intersection: u64,
    pub union: u64,
}

/// The one purpose of a family of sources for one thing, and the one cohort it was cut into: a family is cut once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyRow {
    pub purpose: CasePurpose,
    pub cohort: Id,
}

/// The family a source belongs to for one thing (old `eval_set.rs`, the family of a root): written from the thing
/// and from the source, so it goes with either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRow {
    pub family: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExposureRow {
    pub exposure: Id,
    pub campaign: Id,
    pub candidate: VersionHash,
    pub cohort: Id,
    /// The proved actor of the act that asked.
    pub by: Id,
    pub at: Moment,
    /// The scorer the cohort is served to: the campaign's, pinned at the serving.
    pub scorer: Scorer,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictRow {
    pub verdict: Id,
    pub candidate: VersionHash,
    pub incumbent: VersionHash,
    pub goal_revision: u64,
    pub word: VerdictWord,
    pub axes: Vec<AxisScored>,
    /// The cases and the families of sources the scoring act was shown and ran.
    pub scored: u32,
    pub families: u32,
    pub cohort: Id,
    pub exposure: Id,
    pub scorer: Scorer,
    pub at: Moment,
    pub voided: bool,
    /// The ask to the Owners that is open on this verdict "trade-off": said again, the trade-off is the same ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickRow {
    pub pick: Id,
    pub verdict: Id,
    pub choice: VersionHash,
    pub by: PickedBy,
    /// The proved actor of the act that recorded it.
    pub who: Id,
    pub at: Moment,
    /// The question the pick answers: the axes gained and the axes lost, each by the fingerprint of its name, and
    /// whether the candidate was picked. A person's pick answers the same question of the same goal again.
    pub gains: Vec<Id>,
    pub losses: Vec<Id>,
    pub approved: bool,
}

/// A step of the job that was held for a person's yes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitingStep {
    Expose,
    Confirm,
    Tradeoff,
}

/// The mark the job leaves when a nested step of its own was held or refused: while EVERY row the step bound stands
/// as it stood then, the job opens no second ask for a held step, and tries a refused one only with steps that
/// nothing else needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingRow {
    pub step: WaitingStep,
    /// Fingerprint of the row versions in `ActInput::binds` when the step was tried. Exposure binds the campaign
    /// and candidate; confirmation also binds the visible case rows. The cohort locates the serving mark but its
    /// row is not bound. A trade-off binds the campaign and verdict.
    pub about: Id,
    pub at: Moment,
    /// The held act, when the step was held: the hold this mark stands for. `None`: the step was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<Id>,
}

/// Where the last pass of the job stopped: the next one goes on after this campaign, so the campaigns late in key
/// order are reached. One row, at a key of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassRow {
    pub after: Id,
}

pub fn pass_key() -> RowKey {
    RowKey::new(kinds::WAITING, b"pass/after".to_vec())
}

const PURPOSE_BOUND: Purpose = Purpose::new("experiment.rows_bound");

/// The fingerprint of the versions of the rows a step bound, in their order: `None` in the place of a row that
/// does not stand.
pub fn bound(versions: &[Option<Id>]) -> Id {
    Id::of(PURPOSE_BOUND, &[&bytes_of(&versions)])
}

fn bytes_of<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The fingerprint of a row another pack named (a thing, a source): who named it and by what, never its content.
pub fn row_named(key: &RowKey) -> Id {
    Id::of(PURPOSE_ROW_NAMED, &[&bytes_of(key)])
}

/// One campaign for a thing, a goal's revision and the goal's row as it stands, an incumbent and the campaign it
/// replaces: the same rows give the same id, so an open said twice is one campaign, and an open on a goal that
/// moved is another.
pub fn campaign_id(target: &Target, goal: &RowKey, goal_revision: u64, goal_version: Id, incumbent: &VersionHash, replaces: Option<Id>) -> Id {
    Id::of(PURPOSE_CAMPAIGN, &[&bytes_of(target), &bytes_of(goal), &goal_revision.to_be_bytes(), &goal_version.to_stored(), incumbent, &bytes_of(&replaces)])
}

/// A cohort is cut by one act: a repeat of the act names the same cohort.
pub fn cohort_id(thing: &RowKey, purpose: CasePurpose, act: Id) -> Id {
    Id::of(PURPOSE_COHORT, &[&bytes_of(thing), &bytes_of(&purpose), &act.to_stored()])
}

pub fn exposure_id(campaign: Id, candidate: &VersionHash, cohort: Id) -> Id {
    Id::of(PURPOSE_EXPOSURE, &[&campaign.to_stored(), candidate, &cohort.to_stored()])
}

/// One verdict for one candidate on one cohort: a replay writes the same row.
pub fn verdict_id(campaign: Id, candidate: &VersionHash, cohort: Id) -> Id {
    Id::of(PURPOSE_VERDICT, &[&campaign.to_stored(), candidate, &cohort.to_stored()])
}

pub fn pick_id(verdict: Id, act: Id) -> Id {
    Id::of(PURPOSE_PICK, &[&verdict.to_stored(), &act.to_stored()])
}

fn under(table: Name, id: Id, parts: &[&[u8]]) -> RowKey {
    RowKey::new(table, prefix_under(id, parts))
}

/// The key bytes under an id: for a scan of what goes with it.
pub fn prefix_under(id: Id, parts: &[&[u8]]) -> Vec<u8> {
    let mut key = id.to_stored().to_vec();
    for part in parts {
        key.extend_from_slice(part);
    }
    key
}

pub fn campaign_key(campaign: Id) -> RowKey {
    RowKey::by_id(kinds::CAMPAIGN, campaign)
}

pub fn budget_key(campaign: Id) -> RowKey {
    under(kinds::BUDGET, campaign, &[b"/budget"])
}

pub fn archive_spec_key(campaign: Id) -> RowKey {
    under(kinds::ARCHIVE_SPEC, campaign, &[b"/archive_spec"])
}

pub const ARCHIVE_ENTRIES: &[u8] = b"/archive_entry/";

pub fn archive_entry_key(campaign: Id, output: &OutputRef) -> RowKey {
    let id = Id::of(Purpose::new("experiment.archive_output"), &[&bytes_of(output)]);
    under(kinds::ARCHIVE_ENTRY, campaign, &[ARCHIVE_ENTRIES, &id.to_stored()])
}

pub const CANDIDATES: &[u8] = b"/candidate/";
pub const VERDICTS: &[u8] = b"/verdict/";
pub const PICKS: &[u8] = b"/pick/";
pub const CASES: &[u8] = b"/case/";
pub const EXPOSURES: &[u8] = b"/exposure/";

pub fn candidate_key(campaign: Id, hash: &VersionHash) -> RowKey {
    under(kinds::CANDIDATE, campaign, &[CANDIDATES, hash])
}

pub fn preview_key(campaign: Id, hash: &VersionHash) -> RowKey {
    under(kinds::VISUAL_PREVIEW, campaign, &[b"/preview/", hash])
}

pub fn merge_proposal_key(proposal: Id) -> RowKey {
    RowKey::by_id(kinds::MERGE_PROPOSAL, proposal)
}

/// Keyed by the candidate's hash, then the cohort: the verdicts of one candidate are one stretch of the table.
pub fn verdict_key(campaign: Id, candidate: &VersionHash, cohort: Id) -> RowKey {
    under(kinds::VERDICT, campaign, &[VERDICTS, candidate, &cohort.to_stored()])
}

/// Keyed under the goal's fingerprint, then the verdict: the picks of one goal are one stretch of the table.
pub fn pick_key(goal: &RowKey, verdict: Id, pick: Id) -> RowKey {
    under(kinds::PICK, row_named(goal), &[PICKS, &verdict.to_stored(), &pick.to_stored()])
}

pub fn cohort_key(cohort: Id) -> RowKey {
    RowKey::by_id(kinds::CASES, cohort)
}

pub fn case_key(cohort: Id, source: &RowKey) -> RowKey {
    under(kinds::CASE, cohort, &[CASES, &row_named(source).to_stored()])
}

pub const RUNS: &[u8] = b"/run/";

/// One kept run: of one version on one case of one cohort, keyed under its campaign and gone with it.
pub fn run_key(cohort: Id, campaign: Id, version: &VersionHash, case: &RowKey) -> RowKey {
    under(kinds::RUN, campaign, &[RUNS, &cohort.to_stored(), version, &row_named(case).to_stored()])
}

/// What a run of the target's filler came to, kept by the act that made it so that no later act asks the filler
/// for it again: the row the output stands in, and each measure by its axis's fingerprint. No word of the output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRow {
    pub output: RowKey,
    pub measures: Vec<(Id, PartsPerMillion)>,
    pub at: Moment,
    /// The fingerprint of the output's own row, read by the act that kept the run: a labelled case is graded from
    /// it, so a kept run whose output went since (an erase) still grades and blocks no cohort. None: the output
    /// was not shown to that act (or the row was kept before this fact), and the output's row is read at the
    /// grading. A fingerprint, no word of the output; it goes with the run's row. (Added at the end. Written also
    /// where there is none: `experiment.run.keep` answers this row, and an answer is read by position.)
    #[serde(default)]
    pub digest: Option<VersionHash>,
}

/// The input of `experiment.run.keep`: the cohort the case is of, and the request the filler is handed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunKeepArgs {
    pub cohort: Id,
    pub run: crate::forms::RunRequest,
}

pub const FLAGS: &[u8] = b"/flag/";

pub fn flag_key(cohort: Id, member: &RowKey, other: &RowKey) -> RowKey {
    under(kinds::FLAG, cohort, &[FLAGS, &row_named(member).to_stored(), &row_named(other).to_stored()])
}

pub fn exposure_key(cohort: Id, campaign: Id, candidate: &VersionHash) -> RowKey {
    under(kinds::EXPOSURE, cohort, &[EXPOSURES, &campaign.to_stored(), candidate])
}

/// The one row that says where the record of a campaign's axes stands.
pub fn axes_named_key(campaign: Id) -> RowKey {
    under(kinds::GOAL_AXES_AT, campaign, &[b"/axes"])
}

pub const WAITINGS: &[u8] = b"/waiting/";

/// The mark of a serving's step, under the cohort it serves.
pub fn waiting_serving_key(cohort: Id, campaign: Id, candidate: &VersionHash, step: WaitingStep) -> RowKey {
    under(kinds::WAITING, cohort, &[WAITINGS, &campaign.to_stored(), candidate, &bytes_of(&step)])
}

/// The mark of a trade-off's step, under the campaign of its verdict.
pub fn waiting_tradeoff_key(campaign: Id, verdict: Id) -> RowKey {
    under(kinds::WAITING, campaign, &[WAITINGS, &verdict.to_stored()])
}

pub fn family_key(thing: &RowKey, family: Id) -> RowKey {
    under(kinds::FAMILY, row_named(thing), &[b"/", &family.to_stored()])
}

pub fn source_key(thing: &RowKey, source: &RowKey) -> RowKey {
    under(kinds::SOURCE, row_named(thing), &[b"/", &row_named(source).to_stored()])
}

/// The campaign a key of the verdict table sits under.
pub fn campaign_of(key: &RowKey) -> Option<Id> {
    core_pack_api::rows::store::subject_of_key(&key.key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CampaignState, CandidateShown, Selection};
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::{Draft, Stamp};

    #[derive(Serialize)]
    struct LegacyCampaignRow {
        target: Target,
        goal: RowKey,
        goal_revision: u64,
        goal_version: Id,
        axes: Vec<AxisPinned>,
        incumbent: VersionHash,
        scorer: Scorer,
        axis_filler: Option<Name>,
        replaces: Option<Id>,
        state: CampaignStateWord,
        opened_at: Moment,
    }

    #[derive(Serialize)]
    struct LegacySelection {
        campaign: CampaignState,
        target: Target,
        incumbent: VersionHash,
        goal: RowKey,
        goal_revision: u64,
        candidates: Vec<CandidateShown>,
    }

    fn test_id(tag: &[u8]) -> Id {
        Id::of(Purpose::new("experiment.rows_test"), &[tag])
    }

    fn test_stamp() -> Stamp {
        Stamp {
            who: test_id(b"who"),
            when: Moment(42),
            basis: test_id(b"basis"),
            machine: test_id(b"machine"),
        }
    }

    #[test]
    fn legacy_campaign_row_decodes_without_confirm_min_families_and_new_row_round_trips() {
        let target = Target {
            filler: Name::new("bench.target"),
            thing: RowKey::by_id(Name::new("bench.thing"), test_id(b"thing")),
        };
        let goal = RowKey::by_id(Name::new("bench.goal"), test_id(b"goal"));
        let goal_version = test_id(b"goal_version");
        let axes = vec![AxisPinned {
            axis: axis_id("quality"),
            kind: AxisKind::Primary,
            from: AxisFrom::Cases,
        }];
        let incumbent = [7u8; 32];
        let opened_at = Moment(1_000);
        let legacy = LegacyCampaignRow {
            target: target.clone(),
            goal: goal.clone(),
            goal_revision: 3,
            goal_version,
            axes: axes.clone(),
            incumbent,
            scorer: Scorer::Digest,
            axis_filler: None,
            replaces: None,
            state: CampaignStateWord::Running,
            opened_at,
        };
        let key = campaign_key(test_id(b"campaign"));
        let place = Place::whole_world(test_id(b"world"));
        let stamp = test_stamp();
        let legacy_draft =
            Draft::in_form(key.clone(), kinds::CAMPAIGN, place, &legacy).expect("legacy encodes");
        let legacy_bytes = legacy_draft.body.clone();
        let (_, legacy_row) = legacy_draft.stamped(&stamp);
        let decoded: CampaignRow =
            legacy_row.read_in_form().expect("legacy campaign row decodes cleanly");
        let expected_legacy = CampaignRow {
            target: target.clone(),
            goal: goal.clone(),
            goal_revision: 3,
            goal_version,
            axes,
            incumbent,
            scorer: Scorer::Digest,
            axis_filler: None,
            replaces: None,
            state: CampaignStateWord::Running,
            opened_at,
            confirm_min_families: None,
        };
        assert_eq!(decoded, expected_legacy);
        let reencoded = Draft::in_form(key.clone(), kinds::CAMPAIGN, place, &decoded)
            .expect("none re-encodes");
        assert_eq!(reencoded.body, legacy_bytes);

        let pinned = CampaignRow { confirm_min_families: Some(7), ..expected_legacy };
        let (_, pinned_row) = Draft::in_form(key, kinds::CAMPAIGN, place, &pinned)
            .expect("pinned encodes")
            .stamped(&stamp);
        let decoded_pinned: CampaignRow =
            pinned_row.read_in_form().expect("pinned campaign row decodes cleanly");
        assert_eq!(decoded_pinned, pinned);
    }

    #[test]
    fn selection_keeps_postcard_prefix_and_round_trips_confirm_min_families() {
        let campaign = CampaignState {
            campaign: test_id(b"campaign"),
            state: CampaignStateWord::Running,
        };
        let target = Target {
            filler: Name::new("bench.target"),
            thing: RowKey::by_id(Name::new("bench.thing"), test_id(b"thing")),
        };
        let incumbent = [3u8; 32];
        let goal = RowKey::by_id(Name::new("bench.goal"), test_id(b"goal"));
        let prefix = postcard::to_allocvec(&LegacySelection {
            campaign: campaign.clone(),
            target: target.clone(),
            incumbent,
            goal: goal.clone(),
            goal_revision: 1,
            candidates: Vec::new(),
        })
        .expect("prefix encodes");
        for bar in [Some(10), Some(2), None] {
            let selection = Selection {
                campaign: campaign.clone(),
                target: target.clone(),
                incumbent,
                goal: goal.clone(),
                goal_revision: 1,
                candidates: Vec::new(),
                confirm_min_families: bar,
            };
            let encoded = postcard::to_allocvec(&selection).expect("selection encodes");
            assert!(encoded.starts_with(&prefix));
            let decoded: Selection =
                postcard::from_bytes(&encoded).expect("selection decodes cleanly");
            assert_eq!(decoded, selection);
        }
    }
}
