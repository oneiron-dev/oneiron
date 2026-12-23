//! The pack's forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`), the output bytes of
//! each verb, the request and the answer of the port `queue.check`, and the stored rows. Every form is encoded
//! with postcard, the fields in the order written here; an enum's variants are numbered in the order written.
//! A row is stored in the form by name (`Draft::in_form`), so a field with a default may be added later.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const ENTER_ARGS: Name = Name::new("queue.form.enter_args");
    pub const PROPOSAL_REF: Name = Name::new("queue.form.proposal_ref");
    pub const MOVED: Name = Name::new("queue.form.moved");
    pub const HOLD_ARGS: Name = Name::new("queue.form.hold_args");
    pub const HOLD_REF: Name = Name::new("queue.form.hold_ref");
    pub const HOLD_MOVED: Name = Name::new("queue.form.hold_moved");
    pub const STATUS_ARGS: Name = Name::new("queue.form.status_args");
    pub const STATUS: Name = Name::new("queue.form.status");
    pub const DRIVE_ARGS: Name = Name::new("queue.form.drive_args");
    pub const DRIVEN: Name = Name::new("queue.form.driven");
    pub const RECHECK_ARGS: Name = Name::new("queue.form.recheck_args");
    pub const RECHECKED: Name = Name::new("queue.form.rechecked");
    pub const RECORD_ARGS: Name = Name::new("queue.form.record_args");
    pub const RECORDED: Name = Name::new("queue.form.recorded");
    pub const REUSE_ARGS: Name = Name::new("queue.form.reuse_args");
    pub const REUSED: Name = Name::new("queue.form.reused");
    pub const CONTRACT_OUTPUT_ARGS: Name = Name::new("queue.form.contract_output_args");
    /// `Option<NamedOutput>`.
    pub const CONTRACT_OUTPUT: Name = Name::new("queue.form.contract_output");
    /// The entry of the pack's own work is handed the core's frame of the try and answers [`super::Driven`].
    pub const WORK_TRY: Name = Name::new("queue.form.work_try");
    /// The firing of the armed job `queue.hold.ends` is handed the core's frame of the hold's key and answers
    /// [`super::HoldMoved`].
    pub const ARMED: Name = Name::new("queue.form.armed");
    /// The entry that hears is handed the core's frame of heard changes and answers [`super::HoldMoved`].
    pub const HEARD: Name = Name::new("queue.form.heard");
}

// ---------------------------------------------------------------------------------------------------------------
// The values the forms share.

/// The two phases of checks. The fast ones gate the head, the slow ones the green pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CheckPhase {
    Fast,
    Slow,
}

/// How one check of one tree ended. Only `Pass` is a pass. `CouldNotRun` (the fence, the tool or the machine
/// failed) and `NoVerdict` (the check ran and could not decide, or hit its limit) are neither a pass nor a
/// failure: they land nothing and move no pointer, and they count against nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CheckOutcome {
    Pass,
    Fail,
    CouldNotRun,
    NoVerdict,
}

/// Behind which fence a check ran. `proved` is false where the machine could not prove the fence held.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fence {
    pub name: String,
    pub proved: bool,
}

/// One named output of a check that a contract compares between two trees (a declared command's output).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedOutput {
    /// The contract's name of this output, as the repository's plan declares it.
    pub name: String,
    /// The command's exit status.
    pub status: i32,
    pub bytes: Vec<u8>,
}

/// The state of a proposal. It moves by the queue's steps and by `queue.withdraw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ProposalState {
    /// It entered and waits for a batch.
    Queued,
    /// It is in a staged batch whose paths are being checked.
    Staged,
    /// The head names a commit that carries it.
    Landed,
    /// The green pointer names a commit that carries it.
    Green,
    /// It went back to its writer with a failing verdict ([`ProposalRow::returned_with`]).
    Returned,
    /// It waits for a person: a held review, a removed public name, a landing that did not go through.
    HeldForPerson,
    /// Its writer took it back before it landed.
    Withdrawn,
}

/// The state of a batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BatchState {
    /// Formed, not staged: it waits for the batch it follows, or for a step.
    Queued,
    /// Every path is staged; checks are owed.
    Staged,
    /// Every staged path has a passing fast verdict.
    Ready,
    /// The head was advanced to its full path.
    Landed,
    /// The green pointer was advanced to its landed commit.
    Green,
    /// A path failed; the bad change was found ([`BatchRow::quarantine`]).
    Quarantined,
    /// Its landed head was moved back to green after a failed slow check.
    RolledBack,
    /// It ended without landing (withdrawn whole, or the batch it follows ended).
    Ended,
}

// ---------------------------------------------------------------------------------------------------------------
// The port `queue.check`.

/// The request a filler's entry of `queue.check.run` is handed, as the `args` of its frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRequest {
    /// The repository: the id of its `code.repository` entity.
    pub repository: Id,
    /// The tree to check: the id of the staged `code.commit` that holds it.
    pub tree: Id,
    /// The commit the tree was staged on. The plan of checks is read from this commit, never from `tree`.
    pub base: Id,
    /// The commit the green pointer names; `None` while green names none.
    pub green: Option<Id>,
    /// The one canonical digest of the exact inputs of this check (`check_inputs::digest`). The answer names it again.
    pub inputs: Id,
    pub phase: CheckPhase,
    /// What follows the first `:` of the Setting's item that named the filler; empty when the item names none.
    pub check: String,
    /// The repository's whole fast list, as the Setting `queue.checks.fast` gives it.
    pub fast: Vec<String>,
    /// The repository's whole slow list, as the Setting `queue.checks.slow` gives it.
    pub slow: Vec<String>,
    /// The value in force of `queue.check.network`: `none`, or the name of the network a command may reach.
    pub network: Name,
    /// With `queue.review` = `review`: how many independent critics must accept (`queue.review.critics`); else 0.
    pub critics: u32,
    /// The most votes one review collects before it is judged (`queue.review.votes`); `u32::MAX` while nobody set it.
    pub votes: u32,
}

/// The answer a filler's entry gives back. A verdict is bound to its tree and inputs: an answer whose `tree` or
/// `inputs` differ from the request is kept as `CouldNotRun`, whatever its outcome says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckAnswer {
    /// The request's `tree`, again.
    pub tree: Id,
    /// The request's `inputs`, again.
    pub inputs: Id,
    pub outcome: CheckOutcome,
    /// The machine the check ran on; `None` when it ran nowhere.
    pub machine: Option<Id>,
    pub fence: Fence,
    /// The check's log. The queue keeps the log of an answer that decides as a record of Memory's, which the
    /// verdict's row names; the log of a "no verdict" answer is not kept.
    pub log: Vec<u8>,
    /// The outputs a contract compares between trees; empty when the check declares none.
    pub outputs: Vec<NamedOutput>,
    /// Why a person must see this change before it lands, one token for each reason; empty: no person is needed.
    /// A reason holds the change for a person; it turns no outcome into a pass.
    pub person_sees: Vec<String>,
    /// The votes a review counted: those that accept, then all of them; 0 and 0 for a check that is no review.
    pub accepts: u32,
    pub votes: u32,
}

// ---------------------------------------------------------------------------------------------------------------
// The verbs.

/// `queue.enter`: a change of `code-history` enters. Call it at the repository's project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnterArgs {
    pub repository: Id,
    /// The id of the `code.change`.
    pub change: Id,
    /// The commit the change was made on (the green tree it forked from).
    pub base: Id,
    /// The ids of the `code.file` entities the change touches.
    pub files: Vec<Id>,
    /// The ids of the `code.symbol` entities the change names.
    pub symbols: Vec<Id>,
    /// The try that made the change; `None` for a change no try made (a received push). It is the caller's word
    /// until `made_by_task` proves it.
    pub made_by_try: Option<Id>,
    /// The task of the pack `tasks` whose open try `made_by_try` is. The queue reads the task: the try is kept on
    /// the proposal only when the caller holds it; else the proposal names no try and no hold counts it as its own.
    pub made_by_task: Option<Id>,
}

/// `queue.withdraw` and `queue.land_reviewed`: one proposal of one repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalRef {
    pub repository: Id,
    pub proposal: Id,
}

/// What `queue.enter`, `queue.withdraw` and `queue.land_reviewed` answer: the proposal and its state after the act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub proposal: Id,
    pub state: ProposalState,
}

/// `queue.hold.declare`: the symbols one try will touch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldArgs {
    pub repository: Id,
    /// The task of the pack `tasks` the try is of, at the repository's project.
    pub task: Id,
    /// That task's open try (`TaskSeen::attempt`), which the CALLER holds (`TaskSeen::holder`): the queue reads the
    /// task and refuses `queue.try_not_held` otherwise. One hold for each try and repository: declared again, it
    /// replaces the symbols.
    pub held_by_try: Id,
    pub symbols: Vec<Id>,
    /// The moment the hold ends: the caller hands it. `None` and the moment zero are refused
    /// `queue.hold_names_no_end` (there is no default); a moment that has passed is refused `queue.input_unreadable`.
    pub until: Option<Moment>,
}

/// `queue.hold.release`: the hold of one try.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRef {
    pub repository: Id,
    pub held_by_try: Id,
}

/// What the two hold verbs answer: how many symbols the try holds after the act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldMoved {
    pub symbols: u32,
}

/// `queue.status`: one repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusArgs {
    pub repository: Id,
}

/// What `queue.status` answers: the rows of the repository the caller's view gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The commit the repository's head names, read from `code-history` in this act; `None` where the caller is
    /// not shown the pointer.
    pub head: Option<Id>,
    /// The commit the green pointer names, read the same way: what a mirror may push.
    pub green: Option<Id>,
    pub proposals: Vec<ProposalRow>,
    pub batches: Vec<BatchRow>,
    pub verdicts: Vec<VerdictRow>,
    pub holds: Vec<HoldRow>,
}

/// `queue.drive`: one step of one repository, by hand. With `roll_back_to_green` the step moves the head back to
/// the commit green names and queues the landed changes again; no commit is deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveArgs {
    pub repository: Id,
    pub roll_back_to_green: bool,
}

/// What one step did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Step {
    /// Nothing is owed.
    Idle,
    /// A batch was formed from the queued proposals and staged.
    Staged,
    /// A check of a staged path was asked for, or its answer was recorded.
    Checked,
    /// The head was advanced.
    Landed,
    /// A decision of the halving was recorded, or the bad change was found.
    Diagnosed,
    /// The survivors of a quarantined batch were queued again.
    Requeued,
    /// The green pointer was advanced.
    Green,
    /// The head was moved back to green.
    RolledBack,
    /// The step waits: on a check, on a person, or on a pointer that moved.
    Waiting,
}

/// What `queue.drive` and the work's entry answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Driven {
    pub step: Step,
    pub batch: Option<Id>,
}

/// `queue.recheck`: asks for one check of one tree again, whatever was reused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecheckArgs {
    pub repository: Id,
    pub verdict: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rechecked {
    /// The verdict that no longer stands for its check.
    pub verdict: Id,
}

/// `queue.check.record`: a run records a check it ran in its own work area.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordArgs {
    pub repository: Id,
    /// The id of the `code.commit` whose tree the run checked.
    pub tree: Id,
    /// The check's item, as the repository's lists spell it.
    pub item: String,
    pub phase: CheckPhase,
    pub outcome: CheckOutcome,
    /// The try that ran it.
    pub ran_by_try: Id,
    pub machine: Option<Id>,
    pub fence: Fence,
    /// The NAMES of the environment the check ran with. No value is taken.
    pub environment_names: Vec<String>,
    /// One digest of the whole environment map, made by the caller. Data, not proof.
    pub environment_digest: [u8; 32],
    /// Whether the check read the live world (the network, a clock): such a verdict is reused only when
    /// `queue.reuse.world_checks` is on.
    pub reads_world: bool,
    pub log: Vec<u8>,
}

/// What `queue.check.record` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recorded {
    pub verdict: Id,
    /// The digest of the inputs the PACK read for this check (not the caller's).
    pub inputs: Id,
}

/// `queue.check.reuse`: a run takes a peer's pass on identical inputs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReuseArgs {
    pub repository: Id,
    pub tree: Id,
    pub item: String,
    pub phase: CheckPhase,
    /// The try that asks: the reuse is its own.
    pub asked_by_try: Id,
}

/// What `queue.check.reuse` answers. `source` is `None` when no peer's pass stands on identical inputs here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reused {
    /// The new verdict of the asking try.
    pub verdict: Option<Id>,
    /// The verdict it was taken from.
    pub source: Option<Id>,
    /// The try that ran the source.
    pub source_try: Option<Id>,
}

/// `queue.contract.output`: one named output that the last check of `tree` left under `name`. It answers
/// `Option<NamedOutput>`: `None` where the queue holds none, and where the caller is not shown the repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractOutputArgs {
    pub repository: Id,
    /// The id of the `code.commit` whose tree was checked.
    pub tree: Id,
    /// The output's name, as the check's answer named it ([`NamedOutput::name`]).
    pub name: String,
}

// ---------------------------------------------------------------------------------------------------------------
// The stored rows. No word of content: ids, states, moments, counts. A verdict's log is a record of Memory's.

/// A row of `queue.proposal`, keyed by the proposal's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalRow {
    pub proposal: Id,
    pub repository: Id,
    pub change: Id,
    pub base: Id,
    pub files: Vec<Id>,
    pub symbols: Vec<Id>,
    pub made_by_try: Option<Id>,
    /// Who entered it.
    pub entered_by: Id,
    pub entered_at: Moment,
    pub state: ProposalState,
    /// The batch that lists it now; a proposal a batch ever listed is not queued again by `queue.enter`.
    pub batch: Option<Id>,
    /// The failing verdict it was returned with.
    pub returned_with: Option<Id>,
    /// Why it waits for a person, one token for each reason.
    pub held_for: Vec<String>,
}

/// One staged path of a batch: the proposals of `mask`, composed on the batch's base.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StagedPath {
    /// Bit `i` set: the batch's proposal `i` is in this path.
    pub mask: u64,
    /// The id of the staged `code.commit`.
    pub tree: Id,
}

/// One decision of the halving, in the order it was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub parent_mask: u64,
    pub checked_mask: u64,
    pub tree: Id,
    pub verdict: Id,
}

/// The bad change of a red batch: the proposals of the smallest failing group and its failing verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quarantine {
    pub proposals: Vec<Id>,
    pub failing_mask: u64,
    pub verdict: Id,
}

/// A row of `queue.batch`, keyed by the batch's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchRow {
    pub batch: Id,
    pub repository: Id,
    /// The head the batch was staged on, and the head its landing expects.
    pub base: Id,
    pub proposals: Vec<Id>,
    pub paths: Vec<StagedPath>,
    pub state: BatchState,
    /// The batch this one follows: it stages only on the head that batch reached.
    pub follows: Option<Id>,
    /// The commit its landing advanced the head to.
    pub landed: Option<Id>,
    /// How many of its proposals, in order, the head carries. A landing moves the head through one prefix at a
    /// time; a move that was held or refused leaves the head on the prefix before it, and this count says which.
    pub landed_through: u32,
    pub decisions: Vec<Decision>,
    pub quarantine: Option<Quarantine>,
    /// The batch its survivors were queued in again; a quarantined batch has at most one.
    pub survivors: Option<Id>,
    pub formed_at: Moment,
    /// What the batch owes, pinned when it was staged. (The row is also part of what `queue.status` answers, a
    /// form of fields in order: the field is always written, and a stored row from before it reads the default.)
    #[serde(default)]
    pub owes: Owes,
    /// THE INTENT of a guarded move the queue's own work asked for and that has not ended: the commit the pointer
    /// moves to. Written with the enqueue of that move's work and cleared by the try that ends it (done or
    /// refused). It is no ask and no outcome: while it stands, `queue.recheck` takes away nothing the move was
    /// judged on. (Always written, like `owes`: the row is part of the form `queue.status` answers.)
    #[serde(default)]
    pub moving: Option<Id>,
}

/// What a batch owes, written with its staging and read from there by every later step: the repository's fast
/// list, its slow list and the window's width as the Settings gave them at that moment. A list or a width changed
/// since changes nothing for a staged batch. A stored batch that pins nothing (width 0) is never a pass.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Owes {
    pub fast: Vec<String>,
    pub slow: Vec<String>,
    pub width: u32,
}

impl Owes {
    pub fn is_unpinned(&self) -> bool {
        self.width == 0
    }
}

/// A row of `queue.verdict`, keyed by the verdict's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictRow {
    pub verdict: Id,
    pub repository: Id,
    pub tree: Id,
    /// The check's item, as the repository's list spells it (`<filler>` or `<filler>:<check>`).
    pub item: String,
    pub phase: CheckPhase,
    /// The digest of the exact inputs.
    pub inputs: Id,
    pub outcome: CheckOutcome,
    pub machine: Option<Id>,
    pub fence: Fence,
    /// The try that ran it; `None` for a check the queue's own step ran.
    pub ran_by_try: Option<Id>,
    /// The verdict this one was reused from, and the try that ran that one.
    pub reused_from: Option<Id>,
    pub reused_from_try: Option<Id>,
    /// The names of the environment and one digest of the whole map. No value.
    pub environment_names: Vec<String>,
    pub environment_digest: [u8; 32],
    pub reads_world: bool,
    pub person_sees: Vec<String>,
    pub accepts: u32,
    pub votes: u32,
    /// The length of the log as the check gave it.
    pub log_bytes: u64,
    /// The record of `queue.verdict_log` that holds the log's words; `None` for an empty log.
    pub log_record: Option<Id>,
    /// False once `queue.recheck` asked for the check again: the verdict stays readable and stands for nothing.
    pub stands: bool,
    pub at: Moment,
}

/// The row of `queue.pace`, one for each repository: the moment its next step is due. While that moment is still
/// to come, the job `queue.step.due` is armed for this row and no second step is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaceRow {
    pub repository: Id,
    pub due_at: Moment,
}

/// A row of `queue.hold`, keyed by the repository and the try.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldRow {
    pub repository: Id,
    pub held_by_try: Id,
    pub symbols: Vec<Id>,
    /// When it was declared: an earlier hold orders a later proposal behind its try's own.
    pub declared_at: Moment,
    /// The moment it ends: the one its declarer named, or the moment the queue heard that its try ended.
    pub ends_at: Moment,
    /// False once it ended: the row keeps the declared symbols and orders nobody. Declared again, it holds again.
    pub held: bool,
    /// The task of the pack `tasks` whose open try held it when it was declared.
    #[serde(default)]
    pub task: Option<Id>,
}

/// A row of `queue.contract`: one named output of a check of one tree, keyed by the repository, then the tree and
/// the name. The output's bytes are large bytes of this row; a later check of the same tree that names the same
/// output replaces it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractOutputRow {
    pub repository: Id,
    pub tree: Id,
    pub name: String,
    /// The command's exit status.
    pub status: i32,
    /// The verdict of the check that left it.
    pub verdict: Id,
    /// The hash and the length of the output's bytes.
    pub hash: [u8; 32],
    pub bytes: u64,
    pub at: Moment,
}
