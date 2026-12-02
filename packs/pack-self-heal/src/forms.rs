//! The pack's input and output forms (postcard, the fields in the order written, inside the core's frame) and the
//! stored forms of its own rows (by name: `Draft::in_form`, read with `read_in_form`). The core never reads them; their
//! names in the declaration are [`names`]. Another pack pastes the forms it calls as they are.

use crate::diagnostic::{ActorClass, Criticality, Invariant, ReplayCoordinate, SourceKind};
use crate::issue::{IssueCategory, ProposedFix};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const OBSERVE_ARGS: Name = Name::new("heal.form.observe_args");
    pub const OBSERVED: Name = Name::new("heal.form.observed");
    pub const DIAGNOSTIC_REF: Name = Name::new("heal.form.diagnostic_ref");
    pub const DIAGNOSTIC_CLOSED: Name = Name::new("heal.form.diagnostic_closed");
    pub const REPORT_ARGS: Name = Name::new("heal.form.report_args");
    pub const BLOCKED_ARGS: Name = Name::new("heal.form.blocked_args");
    pub const REPORTED: Name = Name::new("heal.form.reported");
    pub const ISSUE_REF: Name = Name::new("heal.form.issue_ref");
    pub const ISSUE_MOVED: Name = Name::new("heal.form.issue_moved");
    pub const CASE_REF: Name = Name::new("heal.form.case_ref");
    pub const CASE_NOTE_ARGS: Name = Name::new("heal.form.case_note_args");
    pub const CASE_HAND_ARGS: Name = Name::new("heal.form.case_hand_args");
    pub const CASE_MOVED: Name = Name::new("heal.form.case_moved");
    pub const CASE_SEEN: Name = Name::new("heal.form.case_seen");
    pub const REPAIR_LINK_ARGS: Name = Name::new("heal.form.repair_link_args");
    pub const REPAIR_SETTLE_ARGS: Name = Name::new("heal.form.repair_settle_args");
    pub const REPAIR_MOVED: Name = Name::new("heal.form.repair_moved");
    pub const REVERT_ARGS: Name = Name::new("heal.form.revert_args");
    pub const REVERTED: Name = Name::new("heal.form.reverted");
    pub const LABEL_ARGS: Name = Name::new("heal.form.label_args");
    pub const LABELLED: Name = Name::new("heal.form.labelled");
    pub const DIAGNOSTICS_ARGS: Name = Name::new("heal.form.diagnostics_args");
    pub const DIAGNOSTICS: Name = Name::new("heal.form.diagnostics");
    pub const ISSUES_ARGS: Name = Name::new("heal.form.issues_args");
    pub const ISSUES: Name = Name::new("heal.form.issues");
    pub const RESIDUE_ARGS: Name = Name::new("heal.form.residue_args");
    pub const RESIDUE: Name = Name::new("heal.form.residue");
    pub const REVIEW_ARGS: Name = Name::new("heal.form.review_args");
    pub const FAILURE_GROUPS: Name = Name::new("heal.form.failure_groups");
    /// A job's verb takes nothing but its frame.
    pub const JOB_ARGS: Name = Name::new("heal.form.job_args");
    pub const JOB_DONE: Name = Name::new("heal.form.job_done");
    /// The entry that hears: the core's stretch of heard changes.
    pub const HEARD: Name = Name::new("heal.form.heard");
}

/// The tier of a finding: 1 the fixed rules (only the pack's own job writes it), 2 the typed question, 3 a model that
/// read traces. `heal.observe` writes 2 or 3 whatever its input says.
pub type Tier = u8;

/// A diagnostic's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticState {
    /// Filed by an agent (a model's finding): proposed until a person or a diagnoser closes it or labels it.
    Proposed,
    /// Filed by a person, a pack's own act or the pack's own rules.
    Open,
    /// "Valid to" is set: a later diagnostic stands beside it.
    Closed,
}

/// `heal.observe`: one typed finding. No text field: the class and the detector are bounded words, the coordinates
/// are ids (fix 6), the values are typed. The place is the call's (the source's place).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ObserveArgs {
    /// The detector's id: 1 to 64 bytes of `a-z`, `0-9`, `_`, `.`.
    pub detector: String,
    /// A word of the pack's closed list of classes (`heal.diagnostic.class` words, NAMES.md).
    pub class: String,
    /// The agent-health signal: present exactly when the class is `agent_health`.
    pub signal: Option<String>,
    pub actor_class: ActorClass,
    pub actor: Option<Id>,
    pub source: SourceKind,
    pub criticality: Criticality,
    pub expected: Invariant,
    pub actual: Invariant,
    pub delta: Invariant,
    pub replay: ReplayCoordinate,
    pub evidence: Vec<Id>,
    /// When the fault began; `None`: the act's moment.
    pub valid_from: Option<Moment>,
    /// The caller's tier: a wish. 1 is written as 2, above 3 as 3.
    pub tier: Tier,
    /// The case this finding is about: the diagnostic is then kept under it and goes with its erase.
    pub case: Option<Id>,
}

/// What `heal.observe` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observed {
    pub diagnostic: Id,
    pub tier: Tier,
    pub state: DiagnosticState,
    /// True when the same finding stood: nothing was written.
    pub already_stood: bool,
}

/// `heal.diagnostic.close` and `heal.label`'s finding: one diagnostic, and the case it is kept under if any.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticRef {
    pub diagnostic: Id,
    pub case: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticClosed {
    pub diagnostic: Id,
    pub valid_to: Moment,
}

/// `heal.report`: a filed problem. Open to every role, a Guest too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportArgs {
    pub category: IssueCategory,
    /// A pack, a skill or a verb: one word of at most 256 bytes.
    pub subject: String,
    /// The note: text of any length, not blank, no control character but a line break or a tab (FIX 8746).
    pub note: String,
    pub fix: Option<ProposedFix>,
    /// References kept as they are, in order (FIX 8746): each one word of at most 256 bytes.
    pub refs: Vec<String>,
    /// An earlier issue of the same fault: the new one is linked to it.
    pub follows: Option<Id>,
}

/// `heal.report_blocked`: an agent in a live try names the try and what blocks it; the detail is the document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedArgs {
    pub category: IssueCategory,
    pub subject: String,
    pub task: Id,
    /// The try (`tasks` calls it the attempt).
    pub try_id: Id,
    pub detail: String,
    pub refs: Vec<String>,
}

/// What `heal.report` and `heal.report_blocked` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reported {
    pub issue: Id,
    pub state: IssueState,
    /// True when the same report by the same reporter stood open: nothing was written.
    pub already_stood: bool,
    /// The diagnostic a blocked report files beside its issue.
    pub diagnostic: Option<Id>,
}

/// An issue's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueState {
    Open,
    /// The reporter took it back.
    Withdrawn,
    /// A diagnoser closed it as no fault.
    NoFault,
}

/// `heal.issue.close` (the reporter withdraws it) and `heal.issue.dismiss` (a diagnoser closes it as no fault).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRef {
    pub issue: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueMoved {
    pub issue: Id,
    pub state: IssueState,
}

/// A case's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseState {
    Open,
    /// A diagnoser recorded the cause.
    Diagnosed,
    /// Handed to a person by `tasks.ask`.
    Handed,
    Closed,
}

/// `heal.case.get`, `.close`, `.reopen`: one case, by its id (made from the try's id).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRef {
    pub case: Id,
}

/// `heal.case.note`: the cause, as a word, and the refs behind it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseNoteArgs {
    pub case: Id,
    /// A bounded word: 1 to 64 bytes of `a-z`, `0-9`, `_`, `.`.
    pub cause: String,
    pub refs: Vec<Id>,
}

/// `heal.case.hand`: the person the case is asked of (by `tasks.ask` at the case's place).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseHandArgs {
    pub case: Id,
    pub to: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseMoved {
    pub case: Id,
    pub state: CaseState,
    /// The ask `heal.case.hand` made (`tasks.ask`'s handle), when it made one.
    pub ask: Option<Id>,
}

/// The diagnosis a diagnoser recorded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnosis {
    pub cause: String,
    pub refs: Vec<Id>,
    pub by: Id,
    pub at: Moment,
}

/// What `heal.case.get` answers: the case with its evidence refs in the recorded order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseSeen {
    pub case: Id,
    pub task: Id,
    pub try_id: Id,
    /// The result row of `tasks` that ended the try.
    pub result: Id,
    pub class: String,
    pub evidence: Vec<Id>,
    /// The tasks this one blocks (`tasks`' waits-on), as read when the case was opened.
    pub blocks: Vec<Id>,
    /// The checkpoint before the failure: an id, never prose.
    pub checkpoint: Option<String>,
    /// How many transient failures came before (Run takes a try again; G15).
    pub transient_before: u32,
    pub diagnosis: Option<Diagnosis>,
    pub state: CaseState,
    pub opened_at: Moment,
    /// Who `heal.case.route` named and was woken: the agent's id, or none.
    pub woken: Option<Id>,
    /// Whose try it was: the task's assignee when the try ended, as `tasks.get` gave it.
    pub assignee: Option<Id>,
}

/// What a repair mends.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Mended {
    Case(Id),
    Issue(Id),
    /// A diagnostic, and the case it is kept under if any.
    Diagnostic { diagnostic: Id, case: Option<Id> },
}

/// The act or proposal that mends: always a verb of the pack that owns the mended thing (design choice 1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MendedBy {
    /// An act that ran (its id as the Gate gave it).
    Act(Id),
    /// A proposal not yet acted on (a row of the proposer's pack).
    Proposal(Id),
}

/// A repair's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepairState {
    Proposed,
    Applied,
    Proved,
    Reverted,
    Declined,
}

/// `heal.repair.link`: the diagnoser records that its act or proposal mends a case, an issue or a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairLinkArgs {
    pub mends: Mended,
    pub by: MendedBy,
}

/// How a repair is settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settle {
    Applied,
    Declined,
    /// Taken back after it was applied.
    Reverted,
}

/// `heal.repair.settle`: not by the proposer (nor its lineage: G76).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairSettleArgs {
    pub mends: Mended,
    pub repair: Id,
    pub to: Settle,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairMoved {
    pub repair: Id,
    pub state: RepairState,
}

/// `heal.revert_run`: the run whose acts are taken back, all or a chosen part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevertArgs {
    pub run: Id,
    /// Empty: every act of the run.
    pub acts: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reverted {
    pub undone: Vec<Id>,
    /// Each act that stayed, and the word why.
    pub stayed: Vec<(Id, Name)>,
}

/// `heal.label`: a person's word on one finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelArgs {
    pub finding: DiagnosticRef,
    /// True: a real fault; false: not one.
    pub real: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Labelled {
    pub diagnostic: Id,
    pub real: bool,
}

/// `heal.diagnostics.list`: the diagnostics at the call's place this machine holds; every filter optional.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiagnosticsArgs {
    pub class: Option<String>,
    pub actor: Option<Id>,
    pub case: Option<Id>,
    /// Only those valid from this moment on.
    pub since: Option<Moment>,
    pub open_only: bool,
}

/// One diagnostic as a read gives it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticSeen {
    pub diagnostic: Id,
    pub detector: String,
    pub class: String,
    pub signal: Option<String>,
    pub tier: Tier,
    pub actor_class: ActorClass,
    pub actor: Option<Id>,
    pub source: SourceKind,
    pub criticality: Criticality,
    pub expected: Invariant,
    pub actual: Invariant,
    pub delta: Invariant,
    pub replay: ReplayCoordinate,
    pub evidence: Vec<Id>,
    pub valid_from: Moment,
    pub valid_to: Option<Moment>,
    pub state: DiagnosticState,
    pub case: Option<Id>,
    /// The proved writer of the act that filed it.
    pub writer: Id,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diagnostics {
    pub diagnostics: Vec<DiagnosticSeen>,
}

/// `heal.issues.list`: the issues at the call's place the caller may read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct IssuesArgs {
    pub subject: Option<String>,
    pub state: Option<IssueState>,
}

/// One issue as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueSeen {
    pub issue: Id,
    pub category: IssueCategory,
    pub subject: String,
    pub note: String,
    pub fix: Option<ProposedFix>,
    pub refs: Vec<String>,
    pub reporter: Id,
    pub state: IssueState,
    pub follows: Option<Id>,
    /// A blocked report's task and try.
    pub task: Option<Id>,
    pub try_id: Option<Id>,
    pub filed_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issues {
    pub issues: Vec<IssueSeen>,
}

/// `heal.residue`: no filter; the open repairs at the call's place, ranked by the work they block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ResidueArgs {}

/// One ranked source of residue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResidueSeen {
    /// `case`, `issue` or `repair`.
    pub source: Mended,
    pub since: Moment,
    /// The tasks it blocks, the unfinished dependents among them, and whether a chain is parked or stuck.
    pub chain: u32,
    pub dependents: u32,
    pub parked_or_stuck: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Residue {
    pub items: Vec<ResidueSeen>,
}

/// `heal.failures.review`: ended failures by class; `agent`: only the cases of tries that agent held.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ReviewArgs {
    pub agent: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureGroup {
    pub class: String,
    pub count: u32,
    pub cases: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureGroups {
    pub groups: Vec<FailureGroup>,
}

/// What a job's verb and the entry that hears answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JobDone {
    pub written: u32,
    pub already_stood: u32,
}

// ---------------------------------------------------------------------------------------------
// The stored forms of the pack's own rows (by name). None holds a word of the vault but the issue's fields and the
// case's (Entities of Memory's: an erase reaches them).
// ---------------------------------------------------------------------------------------------

/// A row of `heal.diagnostic`: the canonical draft's postcard bytes (its id is made over them), and what is not in the
/// id: the tier, the state, the case it is kept under, the close and the writer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticRow {
    pub draft: Vec<u8>,
    pub tier: Tier,
    pub state: DiagnosticState,
    pub case: Option<Id>,
    pub valid_to: Option<Moment>,
    pub writer: Id,
}

/// A row of `heal.repair`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairRow {
    pub mends: Mended,
    pub by: MendedBy,
    pub proposer: Id,
    pub state: RepairState,
    pub at: Moment,
}

/// A record of `heal.label`: one person's word, written once; a later word of theirs stands beside it and over it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelRow {
    pub diagnostic: Id,
    pub real: bool,
    pub by: Id,
    #[serde(default)]
    pub at: Moment,
}

/// The close of a diagnostic: a later record of `heal.diagnostic` beside the finding it closes (field `closed`),
/// written from that finding. The finding's own record is never written again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticClose {
    /// The record of the finding it closes.
    pub finding: Id,
    pub valid_to: Moment,
    pub by: Id,
}

/// The settle of a repair: a later entity of `heal.repair` beside the link (field `settle`), written from it. The
/// link's own entity is never written again; the repair's state is the latest settle's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleRow {
    pub to: RepairState,
    pub by: Id,
    pub at: Moment,
}

/// The field `case` of a `heal.case` entity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRow {
    pub task: Id,
    pub try_id: Id,
    pub result: Id,
    pub class: String,
    pub evidence: Vec<Id>,
    pub blocks: Vec<Id>,
    pub checkpoint: Option<String>,
    pub transient_before: u32,
    pub diagnosis: Option<Diagnosis>,
    pub state: CaseState,
    pub opened_at: Moment,
    pub woken: Option<Id>,
    pub assignee: Option<Id>,
}

/// The field `issue` of a `heal.issue` entity; its note is the entity's document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRow {
    pub category: IssueCategory,
    pub subject: String,
    pub fix: Option<ProposedFix>,
    pub refs: Vec<String>,
    pub reporter: Id,
    pub state: IssueState,
    pub follows: Option<Id>,
    pub task: Option<Id>,
    pub try_id: Option<Id>,
    pub filed_at: Moment,
    /// What the entity was made from: it is written again in place from the same origin.
    pub origin: Vec<u8>,
}
