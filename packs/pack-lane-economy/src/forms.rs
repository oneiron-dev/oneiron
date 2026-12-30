//! The pack's forms: the arguments inside the core's frame, the outputs, and the stored rows. Postcard, fields in
//! the order written. A stored row is written by name (`Draft::in_form`), so a later field joins with a default.

use crate::arm::{ArmState, HoldEnd, InvalidReason, LedgerRowRef, ReviewVerdict, RungState};
use crate::division::{PeriodDivision, SeatTerms};
use crate::forecast_score::ForecastScoreRow;
use crate::policy::{RuleRef, Track};
use crate::room::AllowanceHold;
use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// No arguments: the lane is the call's place. The input of a verb that takes nothing, as `hubs` publishes it.
pub use forms_hubs::Nothing;

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("lane.form.nothing");
    pub const LANE_SEEN: Name = Name::new("lane.form.lane_seen");
    pub const PERIOD_SEEN: Name = Name::new("lane.form.period_seen");
    pub const RUNS: Name = Name::new("lane.form.runs");
    /// The answer of the port: [`super::ShareUsed`], or nothing where no allowance is set.
    pub const SHARE_USED: Name = Name::new("lane.form.share_used");
    pub const ARM_LIST_ARGS: Name = Name::new("lane.form.arm_list_args");
    pub const ARMS: Name = Name::new("lane.form.arms");
    pub const SCORES: Name = Name::new("lane.form.scores");
    pub const SEAT_ARGS: Name = Name::new("lane.form.seat_args");
    pub const FAMILY_REF: Name = Name::new("lane.form.family_ref");
    pub const SEAT_OUTCOME: Name = Name::new("lane.form.seat_outcome");
    pub const PROPOSE_ARGS: Name = Name::new("lane.form.propose_args");
    pub const PROPOSED: Name = Name::new("lane.form.proposed");
    pub const ADMIT_ARGS: Name = Name::new("lane.form.admit_args");
    pub const FORECAST_ARGS: Name = Name::new("lane.form.forecast_args");
    pub const VERDICT_ARGS: Name = Name::new("lane.form.verdict_args");
    pub const INVALID_ARGS: Name = Name::new("lane.form.invalid_args");
    pub const REVIEW_ARGS: Name = Name::new("lane.form.review_args");
    pub const ARM_OUTCOME: Name = Name::new("lane.form.arm_outcome");
    /// The job's verb takes the core's frame (the armed row's key) and answers how many notices it wrote (`u32`).
    pub const CORE_FRAME: Name = Name::new("lane.form.core_frame");
    pub const COUNT: Name = Name::new("lane.form.count");
}

// ---- stored rows ----

/// `lane.period`: one period, made once at the first write inside it. It keeps the policy it ran under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodRow {
    pub start: Moment,
    pub end: Moment,
    /// The policy as it stood at the mint, the seats, the pools and each rule's table.
    pub division: PeriodDivision,
    /// The fingerprint of `division`: a replay of the same rows gives the same digest. It covers neither the seed
    /// nor its commit.
    pub digest: Id,
    /// A two-rule period only: the commit of the seed its arms take their places by, stored at the mint.
    pub cohort_seed_commit: Option<Id>,
    /// The seed itself. A read of this pack shows it only once the period has ended.
    pub cohort_seed: Option<[u8; 32]>,
}

/// `lane.seat`: a family's seat. One row for each lane and family; an unseat sets `terms.lapsed_from_period`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatRow {
    pub terms: SeatTerms,
    /// Who seated the family, by the act's proved actor.
    pub seated_by: Id,
    /// The seats this one replaced that took a late floor or a new-idea slot in a period: a period's late
    /// allocations stand by their ORIGINAL seat and source, whatever the family's seat is now (old
    /// `gpu_line/doors.rs`, a new seat `replaces` the last). Only those of the period of the replacement are kept.
    pub replaced: Vec<SeatTerms>,
}

impl SeatRow {
    /// Every seat whose late allocations the room of a period counts: this one and those it replaced.
    pub fn in_room(&self) -> impl Iterator<Item = SeatTerms> + '_ {
        std::iter::once(self.terms.clone()).chain(self.replaced.iter().cloned())
    }
}

/// `lane.proposal`: the proposed ceilings for one period (#10524).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalRow {
    pub period: u32,
    pub ceilings: Vec<(Id, u64)>,
    pub by: Id,
}

/// One rung of an arm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RungRow {
    pub state: RungState,
    /// Holds used at this rung (`lane.arm.hold` keeps it open once).
    pub holds: u8,
    /// The rung's one forecast: the chance per mille that it passes, and when it was written. Its AUTHOR is the
    /// arm's own runner (`ArmRow::runner`, `runner_model`): no ask names another.
    pub forecast: Option<(u16, Moment)>,
    /// Who wrote the forecast down (the lead, by the act's proved actor).
    pub forecast_written_by: Option<Id>,
    /// The scored outcome and its moment, once the rung closed scored.
    pub scored: Option<(bool, Moment)>,
    /// The verdict's author and moment (the lead's last verdict on this rung).
    pub verdict_by: Option<Id>,
    pub verdict_at: Option<Moment>,
    /// How many verdicts this rung has taken: a review names the revision it read.
    pub verdict_revision: u32,
    /// The moment from which a promote's review counts as overdue: the verdict's moment and `lane.review.overdue_after`
    /// as it stood at the promote. The job reads this row, not the key again.
    pub review_due: Option<Moment>,
    /// The lead's last verdict on this rung as written: its units, result, numbers, text and evidence.
    pub verdict: Option<VerdictArgs>,
}

/// `lane.arm`: one experiment. The contract and the runner are fixed at the admit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmRow {
    pub family: Id,
    pub title: String,
    pub contract_path: String,
    pub contract_sha256: String,
    pub runner_model: String,
    pub ledger_rows: Vec<LedgerRowRef>,
    pub card_digest: Option<String>,
    pub supersedes: Option<Id>,
    /// The rule the arm was drawn into when the period has two.
    pub cohort: Option<RuleRef>,
    /// The first allowance the arm holds from its admit: one rung-1 cap and the pools it sits in (a re-run holds none).
    pub first_allowance: Option<AllowanceHold>,
    /// How the first allowance ended by a write (its first rung left open), if it has.
    pub first_allowance_ended: Option<HoldEnd>,
    pub admitted_by: Id,
    pub admitted_at: Moment,
    /// The period the arm was admitted in.
    pub period: u32,
    /// The seat's track at admission, even if the family moves. Absent on legacy rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) admitted_track: Option<Track>,
    /// The declared runner: the author of the arm's forecasts, and one of those who do not review its rungs.
    pub runner: Id,
    pub state: ArmState,
    /// `rungs[0]` is rung 1; the last is the current rung.
    pub rungs: Vec<RungRow>,
}

/// `lane.claim`: one claim. No verb of this build writes it (need G57); the forecast's late rule and the tallies
/// read it. `binding` is the result binding a claim may name (#10653).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRow {
    pub arm: Id,
    pub family: Id,
    pub rung: u8,
    pub period: u32,
    /// The order the claim placed (`gpu.order.place`).
    pub order: Option<Id>,
    /// The seconds charged, once the hold settled, and the moment of the end.
    pub charged: Option<(u64, Moment)>,
    // CHOICE[lane-10653]: the artifact the outputs of the claim's order come back to as its next version; landing it is the artifact's pack's call.
    // Always written: a stored form is positional, and a field left out would make the row unreadable.
    pub binding: Option<Id>,
}

/// `lane.review`: an independent check of one rung.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewRow {
    pub arm: Id,
    pub rung: u8,
    pub verdict: ReviewVerdict,
    /// The verdict revision of the rung the reviewer read.
    pub verdict_revision: u32,
    /// The SHA-256 of the reviewer's evidence, in hex: the evidence itself is kept where the reviewer wrote it.
    pub evidence_sha256: String,
    pub by: Id,
    pub at: Moment,
}

/// What a notice is about (#10468).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticeAbout {
    OrderEnded,
    EndUnknown,
    ReviewOverdue,
    MachineReturned,
    NoLead,
}

/// `lane.notice`: one thing a lead or an Owner should learn. Ids and a moment, no word.
// CHOICE[lane-notice]: how a notice reaches a lead's inbox is not designed; a board or an inbox shows the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeRow {
    pub about: NoticeAbout,
    pub arm: Option<Id>,
    pub rung: Option<u8>,
    pub at: Moment,
}

// ---- reads ----

/// One period as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodSeen {
    pub index: u32,
    pub row: PeriodRow,
    /// `false`: `lane.preview` computed it and nothing was written.
    pub minted: bool,
}

/// `lane.get`: the lane at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneSeen {
    pub lane: Id,
    /// The newest minted period, if any. A read mints none.
    pub period: Option<PeriodSeen>,
    pub seats: Vec<SeatRow>,
    pub proposals: Vec<ProposalRow>,
    pub notices: Vec<NoticeRow>,
}

/// The request of `lane.share_used`: the place it asks for, and when work ran in the project there, each run from its
/// start to its end. This pack keeps no run while the claim is not built, so the pack that keeps them says when they were.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runs {
    /// The call's own place, or one inside it: a project or a part of one.
    pub at: Place,
    pub runs: Vec<(Moment, Moment)>,
}

/// Its answer where an allowance is set: how much of the running period those runs took, and what the period allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareUsed {
    pub used_ms: u64,
    pub allowance_secs: u64,
}

/// `lane.arm.list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmListArgs {
    pub family: Option<Id>,
    pub open_only: bool,
}

// `lane.arm.list` is positional. Keep the admission track in the named stored row only.
#[derive(Serialize, Deserialize)]
#[serde(remote = "ArmRow")]
struct ListedArm {
    family: Id,
    title: String,
    contract_path: String,
    contract_sha256: String,
    runner_model: String,
    ledger_rows: Vec<LedgerRowRef>,
    card_digest: Option<String>,
    supersedes: Option<Id>,
    cohort: Option<RuleRef>,
    first_allowance: Option<AllowanceHold>,
    first_allowance_ended: Option<HoldEnd>,
    admitted_by: Id,
    admitted_at: Moment,
    period: u32,
    #[serde(skip)]
    admitted_track: Option<Track>,
    runner: Id,
    state: ArmState,
    rungs: Vec<RungRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmSeen {
    pub arm: Id,
    #[serde(with = "ListedArm")]
    pub row: ArmRow,
    pub reviews: Vec<ReviewRow>,
}

// ---- writes ----

/// `lane.family.seat`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatArgs {
    pub family: Id,
    pub track: Track,
}

/// `lane.family.unseat`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyRef {
    pub family: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOutcome {
    pub seat: Id,
    /// The first period whose division lists the seat (seat), or the first that no longer does (unseat).
    pub from_period: u32,
}

/// `lane.plan.propose`: the ceilings of the families for the NEXT period.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposeArgs {
    pub ceilings: Vec<(Id, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposed {
    pub period: u32,
}

/// `lane.arm.admit`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmitArgs {
    pub family: Id,
    pub title: String,
    pub contract_path: String,
    pub contract_sha256: String,
    pub runner_model: String,
    pub ledger_rows: Vec<LedgerRowRef>,
    pub card_digest: Option<String>,
    pub supersedes: Option<Id>,
    /// The declared runner; `None`: the caller.
    pub runner: Option<Id>,
}

/// `lane.arm.forecast`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastArgs {
    pub arm: Id,
    pub rung: u8,
    pub pass_per_mille: u16,
    pub contract_sha256: String,
}

/// `lane.arm.kill`, `lane.arm.hold`, `lane.arm.promote`: the lead's verdict on the arm's current rung. `numbers`
/// counts the measured numbers the verdict cites; `text` is checked against its bound and is NOT stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictArgs {
    pub arm: Id,
    pub rung: u8,
    /// The arm's fixed contract as the verdict read it: a verdict against another contract is refused.
    pub contract_sha256: String,
    /// The claims of this arm and rung the verdict rests on: each must be one (old `ArmVerdict::units`).
    pub units: Vec<Id>,
    /// Required for promote and kill: the output digest of `units` (old `ArmVerdict::result`).
    pub result: Option<OutputDigest>,
    /// Named whole numbers, at most `arm::VERDICT_NUMBERS_MAX`.
    pub numbers: Vec<(String, i64)>,
    pub text: String,
    /// What else the verdict rests on, at most `arm::VERDICT_EVIDENCE_MAX`.
    pub evidence: Vec<OutputDigest>,
}

/// The digest of one output a verdict cites: its name, its sha256 in lower-case hex, its size, and its rows when it
/// has rows (old `ArmEvidenceDigest`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputDigest {
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
    pub rows: Option<u64>,
}

/// `lane.arm.invalid`: a verdict with its reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvalidArgs {
    pub verdict: VerdictArgs,
    pub reason: InvalidReason,
}

/// `lane.review.settle`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewArgs {
    pub arm: Id,
    pub rung: u8,
    pub verdict: ReviewVerdict,
    pub verdict_revision: u32,
    pub evidence_sha256: String,
}

/// What a write on an arm answers: ids and states.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmOutcome {
    pub arm: Id,
    pub rung: u8,
    pub rung_state: RungState,
    pub arm_state: ArmState,
}

/// Walk each declared form once, even when several verbs share it.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<Nothing>(names::NOTHING);
    w.form::<LaneSeen>(names::LANE_SEEN);
    w.form::<PeriodSeen>(names::PERIOD_SEEN);
    w.form::<ArmListArgs>(names::ARM_LIST_ARGS);
    w.form::<Vec<ArmSeen>>(names::ARMS);
    w.form::<Vec<ForecastScoreRow>>(names::SCORES);
    w.form::<Runs>(names::RUNS);
    w.form::<Option<ShareUsed>>(names::SHARE_USED);
    w.form::<SeatArgs>(names::SEAT_ARGS);
    w.form::<FamilyRef>(names::FAMILY_REF);
    w.form::<SeatOutcome>(names::SEAT_OUTCOME);
    w.form::<ProposeArgs>(names::PROPOSE_ARGS);
    w.form::<Proposed>(names::PROPOSED);
    w.form::<AdmitArgs>(names::ADMIT_ARGS);
    w.form::<ForecastArgs>(names::FORECAST_ARGS);
    w.form::<VerdictArgs>(names::VERDICT_ARGS);
    w.form::<InvalidArgs>(names::INVALID_ARGS);
    w.form::<ReviewArgs>(names::REVIEW_ARGS);
    w.form::<ArmOutcome>(names::ARM_OUTCOME);
    w.form::<RowKey>(names::CORE_FRAME);
    w.form::<u32>(names::COUNT);
}
