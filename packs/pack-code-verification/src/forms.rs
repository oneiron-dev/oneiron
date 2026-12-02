//! The forms of the pack: its verbs' inputs and outputs, the verdict file and the statement list (the adapters'
//! output), and the forms of other packs it calls, spelled again from their published names. Every form is
//! postcard, the fields in the order written; an enum's variants are numbered from 0 in the order written.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const LIST_ARGS: Name = Name::new("verification.form.list_args");
    pub const LISTING: Name = Name::new("verification.form.listing");
    pub const RAISE_ARGS: Name = Name::new("verification.form.raise_args");
    pub const FAULT_ARGS: Name = Name::new("verification.form.fault_args");
    pub const CAMPAIGN_ARGS: Name = Name::new("verification.form.campaign_args");
    pub const STARTED: Name = Name::new("verification.form.started");
    pub const KEEP_ARGS: Name = Name::new("verification.form.keep_args");
    pub const KEPT: Name = Name::new("verification.form.kept");
    /// `merge-queue`'s forms of the port `queue.check`.
    pub const CHECK_REQUEST: Name = Name::new("queue.form.check_request");
    pub const CHECK_ANSWER: Name = Name::new("queue.form.check_answer");
}

// ---------------------------------------------------------------------------------------------------------------
// The statement, as the adapters write it
// ---------------------------------------------------------------------------------------------------------------

/// Where a statement is, and the digest of its text. Its identity is `(file, symbol)`: a line moves freely. Two
/// statements of one bare name in two modules or two files are two statements.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct StatementRef {
    /// The path of its file in the tree, relative to the repository's root.
    pub file: String,
    pub line: u32,
    /// Its whole path inside the file: the modules it stands in, then the function, harness or theorem
    /// (`tests::roundtrip`); a fuzz target is named by its target.
    pub symbol: String,
    /// The core's one hash (BLAKE3) of the statement's text: everything that changes what it proves, the attributes
    /// above it and the `cfg` of what it stands in with its body.
    pub text_digest: [u8; 32],
}

/// The four rungs, lowest first. The order is the strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Rung {
    /// Rung 1: inputs someone chose.
    Test,
    /// Rung 2: inputs left free; a sample of them runs.
    Property,
    /// Rung 3: every input up to a stated bound.
    Specification,
    /// Rung 4: every input; a checker accepts a proof.
    Proof,
}

impl Rung {
    /// Its number on the ladder, 1 to 4.
    pub fn number(self) -> u8 {
        self as u8 + 1
    }
    /// The rung one step up; `None` from a proof.
    pub fn up(self) -> Option<Rung> {
        match self {
            Rung::Test => Some(Rung::Property),
            Rung::Property => Some(Rung::Specification),
            Rung::Specification => Some(Rung::Proof),
            Rung::Proof => None,
        }
    }
    /// The rung one step down; `None` from a test.
    pub fn down(self) -> Option<Rung> {
        match self {
            Rung::Test => None,
            Rung::Property => Some(Rung::Test),
            Rung::Specification => Some(Rung::Property),
            Rung::Proof => Some(Rung::Specification),
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Rung::Test => "test",
            Rung::Property => "property",
            Rung::Specification => "specification",
            Rung::Proof => "proof",
        }
    }
}

/// The class of a referee, smallest trusted part first (the design, part 4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RefereeClass {
    Kernel,
    Solver,
    BoundedSearch,
    Sampler,
    Runner,
}

/// The checker that decided: the tool, its version, its class. Its image digest is in the run's platform.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Referee {
    pub tool: String,
    pub version: String,
    pub class: RefereeClass,
}

/// One entry of the statement list: what the adapter's `list` prints for one statement. The list is a contract
/// output compared between green and a candidate ([`crate::direction`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedEntry {
    pub statement: StatementRef,
    pub rung: Rung,
    /// The stated bound of a specification (an unwinding bound, an input size), in the tool's own unit.
    pub bound: Option<u64>,
    /// The sample count of a property (cases of a property test, runs of a fuzz replay).
    pub samples: Option<u64>,
    /// Every thing taken for granted, as the tool's own audit names it ([`crate::audit`]).
    pub assumptions: Vec<String>,
    /// The checker's pin: its tool, version and image digest as the plan names it; empty when none is named.
    pub checker_pin: String,
}

/// The statement list of one tree: the adapters' `list` output, as a contract output (`NamedOutput::bytes`).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatementList {
    pub entries: Vec<ListedEntry>,
    /// The files the adapter could not read (their count of braces, strings or comments does not close): they list
    /// nothing, and every list that names one is held for a person (`tokens::FILE_NOT_READ`), never "equal".
    /// Always written: a list in the form before this field does not read, which is `CouldNotRun`, never a pass.
    pub unread_files: Vec<String>,
    /// The digest of every Cargo file of the tree (each `Cargo.toml`, each file under `.cargo/`), by path. The
    /// reader does not read them, and they decide which tests build and how many cases a property runs: a candidate
    /// in which one differs from green's (changed, added or gone) is held for a person
    /// (`tokens::CARGO_FILE_CHANGED`), never "equal". Always written, as `unread_files` is.
    pub cargo_files: Vec<(String, [u8; 32])>,
}

// ---------------------------------------------------------------------------------------------------------------
// The verdict file: one row per statement, written by the adapter from the tree and the tool's own output
// ---------------------------------------------------------------------------------------------------------------

/// What the checker decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Verdict {
    Holds,
    Violated,
    /// The checker ran and could not decide (its limit, an unwinding bound too small, a proof with a gap).
    NoVerdict,
    /// The tool could not run. Never a red, never a pass.
    Error,
}

/// How much a `holds` stands for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Strength {
    OneInput,
    /// N inputs, and the seed that picked them.
    Sample { inputs: u64, seed: u64 },
    /// Every input up to the bound, in the tool's own unit.
    UpToBound { bound: u64 },
    EveryInput,
    /// Every input up to a bound the harness does not state: the command's or the package's own, outside the
    /// statement's text. Never printed as "every input".
    UpToTheCommandsBound,
}

/// What the statement was checked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Subject {
    Binary,
    Source,
    /// A hand-written model of the code: its first assumption is "the model matches the code".
    Model,
}

/// The input a statement failed on, and the plain test that replays it. An empty `test_path`: the plain test is
/// owed (`replay` has not written it); the failure is a failure all the same.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Counterexample {
    pub input_digest: [u8; 32],
    pub test_path: String,
}

/// How many seeded faults the statement caught, of how many tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Bites {
    pub caught: u32,
    pub tried: u32,
}

/// The one step open from where the statement stands (the design, part 3.3). Offered, never asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Next {
    /// Raise to the rung above.
    RaiseTo(Rung),
    /// Kani's autoharness: a rung 3 result with no statement written (Rust only; `verification.offer.autoharness`).
    Autoharness,
    /// The plain test is written: fix the code or correct the statement.
    FixOrCorrect,
    /// No verdict: split the statement, raise the limit, or step down to look for a counterexample at this rung.
    StepDownTo(Rung),
    /// The tool could not run: mend the checker's set-up.
    MendTheChecker,
    /// The statement caught no seeded fault: say more beside it.
    SayMore,
    /// A proof holds: nothing, or remove an assumption.
    RemoveAnAssumption,
    /// No check ran on this tree.
    RunTheCheck,
}

/// One row of the verdict file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictRow {
    pub statement: StatementRef,
    /// A link to the sentence of intent it puts into code; the writer's, once.
    pub promise: Option<String>,
    pub rung: Rung,
    pub verdict: Verdict,
    pub strength: Strength,
    pub subject: Subject,
    pub entry_points: Vec<String>,
    pub assumptions: Vec<String>,
    pub referee: Referee,
    pub counterexample: Option<Counterexample>,
    pub bites: Option<Bites>,
    pub next: Next,
}

/// The verdict file of one run: one row per statement. A declared output of the run, kept by its digest.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VerdictFile {
    pub rows: Vec<VerdictRow>,
}

// ---------------------------------------------------------------------------------------------------------------
// The verbs' forms
// ---------------------------------------------------------------------------------------------------------------

/// `verification.list`, called at the repository's project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub repository: Id,
    /// The tree (a `code.commit` id); `None`: the tree green names.
    pub tree: Option<Id>,
}

/// One statement as `verification.list` gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedStatement {
    pub statement: StatementRef,
    pub rung: Rung,
    pub bound: Option<u64>,
    pub assumptions: Vec<String>,
    /// The last result on this tree; `None`: "not checked on this tree".
    pub verdict: Option<Verdict>,
    /// The result as one sentence ([`crate::sentence`]).
    pub sentence: String,
    /// The six lines of what it does not say; empty unless it holds.
    pub not_said: Vec<String>,
    pub bites: Option<Bites>,
    pub next: Next,
}

/// What `verification.list` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub repository: Id,
    pub tree: Option<Id>,
    pub statements: Vec<ListedStatement>,
}

/// `verification.raise`: one statement one rung up. Called at the repository's project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaiseArgs {
    pub repository: Id,
    pub statement: StatementRef,
    /// Where the statement stands now (from `verification.list`).
    pub from: Rung,
    /// The cap the caller states, carried on the task as one of its limits; no step or try count of ours.
    pub cap: String,
}

/// `verification.try_faults`: a statement tried against the parents of fixing commits and seeded faults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultArgs {
    pub repository: Id,
    pub statement: StatementRef,
    pub rung: Rung,
    /// The commits that fixed a bug under the statement; their parents are always tried.
    pub fixing_commits: Vec<Id>,
}

/// `verification.campaign`: a fuzz campaign with fresh seeds, under the caller's budget, off the merge path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignArgs {
    pub repository: Id,
    pub statement: StatementRef,
    /// The caller's budget, carried on the task as one of its limits.
    pub budget: String,
}

/// What the three verbs that start a task answer: the task's id as `tasks.create` gave it. `None`: the act ran again
/// and found its task started before, with the answer of `tasks.create` not at hand; the task exists, once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub task: Option<Id>,
    /// The state of the finding's task that already stood and has not ended (the act ends in
    /// `verification.finding_already_worked`, answering it); `None`: a task was started. Always written (an answer,
    /// not a stored form), at the end, so that a reader's copy that ends at `task` still reads.
    pub stood: Option<TaskState>,
}

/// `verification.keep_counterexample`: the plain test `replay` wrote, entered as a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepArgs {
    pub repository: Id,
    /// The tree the input was found on: the test counts only when it fails there.
    pub found_on: Id,
    pub counterexample: Counterexample,
}

/// What `verification.keep_counterexample` answers: the change and the queue's proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// `None`: the act ran again and the answer of the step done before is not at hand; the step is done, once.
    pub change: Option<Id>,
    pub proposal: Option<Id>,
}

// ---------------------------------------------------------------------------------------------------------------
// `merge-queue`'s port `queue.check` (shared/names/merge-queue.md, section 1), spelled again
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckPhase {
    Fast,
    Slow,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRequest {
    pub repository: Id,
    pub tree: Id,
    pub base: Id,
    pub green: Option<Id>,
    pub inputs: Id,
    pub phase: CheckPhase,
    pub check: String,
    pub fast: Vec<String>,
    pub slow: Vec<String>,
    pub network: core_pack_api::base::register::Name,
    pub critics: u32,
    pub votes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckOutcome {
    Pass,
    Fail,
    CouldNotRun,
    NoVerdict,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Fence {
    pub name: String,
    pub proved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedOutput {
    pub name: String,
    pub status: i32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckAnswer {
    pub tree: Id,
    pub inputs: Id,
    pub outcome: CheckOutcome,
    pub machine: Option<Id>,
    pub fence: Fence,
    pub log: Vec<u8>,
    pub outputs: Vec<NamedOutput>,
    pub person_sees: Vec<String>,
    pub accepts: u32,
    pub votes: u32,
}

// ---------------------------------------------------------------------------------------------------------------
// Other packs' verbs this pack calls, spelled again
// ---------------------------------------------------------------------------------------------------------------

/// `tasks`' `Brief` (shared/names/tasks.md, section 3).
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TaskBrief {
    pub objective: String,
    pub intent: String,
    pub limits: Vec<String>,
    pub read_first: Vec<String>,
    pub done_means: Vec<String>,
    pub ask_when: Vec<String>,
}

/// `tasks`' `Role`: this pack makes only `Task`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskRole {
    Task,
    Goal,
    Milestone,
    Habit,
    Checkin,
    Ask,
}

/// `tasks.create`'s `CreateArgs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskCreateArgs {
    pub line: String,
    pub role: TaskRole,
    pub brief: TaskBrief,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<Moment>,
    pub type_ref: Option<Id>,
    pub assignee: Option<Id>,
    pub open_to_take: Option<bool>,
    pub watch: bool,
    pub origin: Option<Id>,
    /// Always written, so that the field after it reads in its own place.
    #[serde(default)]
    pub written_from: Vec<RowKey>,
    /// Left out when none: this pack sends none yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller_key: Option<Vec<u8>>,
}

/// `tasks`' `TaskState`, every variant, so that `Created` decodes whatever state it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    Open,
    Assigned,
    Taken,
    Blocked,
    Unconfirmed,
    Done,
    Failed,
    Cancelled,
    Forked,
    Asked,
    Settled,
    Withdrawn,
}

impl TaskState {
    /// `tasks`' `TaskState::is_end`: a state no move leaves but a redo (done, failed, cancelled, settled, withdrawn).
    pub fn ended(self) -> bool {
        matches!(self, TaskState::Done | TaskState::Failed | TaskState::Cancelled | TaskState::Settled | TaskState::Withdrawn)
    }
}

/// `tasks.create`'s answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskCreated {
    pub task: Id,
    pub state: TaskState,
    /// True when a caller's key named a task that stood; read with a default, so an answer without it reads.
    #[serde(default)]
    pub already_stood: bool,
}

/// `merge-queue`'s `EnterArgs` (section 2; `made_by_task` at its end since its section 0, point 2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueEnterArgs {
    pub repository: Id,
    pub change: Id,
    pub base: Id,
    pub files: Vec<Id>,
    pub symbols: Vec<Id>,
    pub made_by_try: Option<Id>,
    /// The task whose open try made the change; `None`: the proposal names no try.
    pub made_by_task: Option<Id>,
}

/// `merge-queue`'s `ProposalState` and `Moved`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalState {
    Queued,
    Staged,
    Landed,
    Green,
    Returned,
    HeldForPerson,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueMoved {
    pub proposal: Id,
    pub state: ProposalState,
}

// NAMES[code-history]: `code.change.open` is not published; its brief says only "forks from the green tree under one
// id". These two forms are this pack's reading, to be replaced by the published ones.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeOpenArgs {
    pub repository: Id,
    /// The intent of the change, one line.
    pub intent: String,
    /// The paths of the files the change brings (the plain test).
    pub paths: Vec<String>,
    /// For a kept counterexample: where its input was found, as fields a program reads (asked of `code-history`).
    pub counterexample: Option<CounterexampleOrigin>,
}

/// Where a kept counterexample's input was found: the plain test counts only when it fails on `found_on`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterexampleOrigin {
    pub found_on: Id,
    pub input_digest: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeOpened {
    pub change: Id,
    pub base: Id,
}

/// Encodes a form; every form here is plain data.
pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form is plain data")
}
