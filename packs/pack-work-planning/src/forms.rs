//! The pack's forms: the arguments and the output of each verb (postcard, fields in the order written here, inside
//! the core's frame `ActInput::args`; an enum's variants are numbered in the order written, from 0), the rows of
//! its own tables (the stored form by name: `Draft::in_form`, `Row::read_in_form`), and its copies of the forms of
//! the two verbs of other packs it calls. The core never reads them; their names in the declaration are [`names`].

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SHAPE_ARGS: Name = Name::new("plan.form.shape_args");
    pub const SHAPES: Name = Name::new("plan.form.shapes");
    pub const CUT_ARGS: Name = Name::new("plan.form.cut_args");
    pub const CUT: Name = Name::new("plan.form.cut");
    pub const PLAN_REF: Name = Name::new("plan.form.plan_ref");
    pub const WITHDRAWN: Name = Name::new("plan.form.withdrawn");
    pub const APPLIED: Name = Name::new("plan.form.applied");
    pub const PLAN_SEEN: Name = Name::new("plan.form.plan_seen");
    pub const FORECAST_ARGS: Name = Name::new("plan.form.forecast_args");
    pub const FORECAST_SEEN: Name = Name::new("plan.form.forecast_seen");
    pub const LAUNCH_ARGS: Name = Name::new("plan.form.launch_args");
    pub const LAUNCHED: Name = Name::new("plan.form.launched");
    pub const TEAM_START_ARGS: Name = Name::new("plan.form.team_start_args");
    pub const TEAM_STARTED: Name = Name::new("plan.form.team_started");
    pub const VOTE_ARGS: Name = Name::new("plan.form.vote_args");
    pub const SUBMIT_ARGS: Name = Name::new("plan.form.submit_args");
    pub const BALLOT_PUT: Name = Name::new("plan.form.ballot_put");
    pub const RECORD_ARGS: Name = Name::new("plan.form.record_args");
    pub const RECORDED: Name = Name::new("plan.form.recorded");
    pub const TEAM_REF: Name = Name::new("plan.form.team_ref");
    pub const TEAM_SEEN: Name = Name::new("plan.form.team_seen");
    pub const WORKFLOW_SAVE_ARGS: Name = Name::new("plan.form.workflow_save_args");
    pub const WORKFLOW_SAVED: Name = Name::new("plan.form.workflow_saved");
    pub const WORKFLOW_REF: Name = Name::new("plan.form.workflow_ref");
    pub const WORKFLOW_SEEN: Name = Name::new("plan.form.workflow_seen");
    pub const WORKFLOW_RUN_ARGS: Name = Name::new("plan.form.workflow_run_args");
}

// ---------------------------------------------------------------------------------------------
// The cut: `plan.cut`, `plan.withdraw`, `plan.apply`, `plan.get`
// ---------------------------------------------------------------------------------------------

/// One task of a cut, named by a key that is local to the cut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSpec {
    /// The task's key inside this cut: not blank, at most `ceilings::KEY_BYTES` bytes, one task per key.
    pub key: String,
    /// The one line of the task (at most the key `plan.cut.line_bytes_max`).
    pub line: String,
    /// What the task is to reach: the objective of its brief (at most the key `plan.cut.brief_bytes_max`).
    pub objective: String,
    /// What "done" means, line by line (counted into the same bound as the objective).
    pub done_means: Vec<String>,
    /// Handles of what to read first, never pasted text (at most the key `plan.cut.read_first_max`).
    pub read_first: Vec<String>,
    /// The keys of the tasks of this cut it waits on.
    pub waits_on: Vec<String>,
    /// Its type: an id of the pack `task-types`. Kept, and handed to `tasks.create`.
    pub type_ref: Option<Id>,
    /// Who is to do it: someone on the project's roster; `None` leaves the task open.
    pub assignee: Option<Id>,
    /// The agent definition a launch starts for this task (an id of `agent-definitions`); `None`: the task is
    /// made and no child is started for it.
    pub definition: Option<Id>,
}

/// The choices a cut was made with: the shape of the team, how wide, which models.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Choices {
    /// The shape's token as `team_shape::TeamShape::token` writes it (`solo`, `vote:3`, ...); blank: solo.
    pub shape: String,
    /// The models chosen, in the order of the roles of the shape.
    pub models: Vec<String>,
    /// The width chosen (1 for solo).
    pub width: u32,
}

/// `plan.cut`: called AT THE PROJECT (the plan is written at the call's place). It stores the plan and nothing
/// else. A plan is written once: a changed cut is another plan, cut by another act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutArgs {
    /// The title of the plan.
    pub title: String,
    /// The task the plan cuts (the goal), when it cuts one: the plan is written from it and goes with its erase.
    pub goal: Option<Id>,
    /// The role the plan's tasks are made with, as the tasks pack nests them: a milestone under a goal, a task
    /// under a milestone or with no goal. The tasks pack judges it at the apply.
    pub role: tasks::Role,
    pub specs: Vec<TaskSpec>,
    pub choices: Choices,
    /// What the planner asks for the whole plan, in the forecast's unit: a field of the cut, read back with the
    /// plan. It stops nothing: the forecast is a quote and not a second cap, and a launch is stopped only by the
    /// cap of its line (the core's hold, the need G55). `None`: the cut asked nothing.
    pub budget_ask: Option<u64>,
    /// Other rows of Memory the cut was made from (what the planner's run was served): the plan goes with the
    /// erase of any of them. At most `ceilings::SOURCES`.
    pub written_from: Vec<RowKey>,
    /// The need each child of a launch is started for (a name of `agent-dispatch`'s, `SpawnArgs::need`), frozen
    /// with the cut: a launch starts children for this need and no other. `None`: the plan is not launched.
    pub need: Option<Name>,
}

/// What `plan.cut` answers. Never words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    pub plan: Id,
    pub tasks: u32,
}

/// The input of `plan.withdraw`, `plan.apply` and `plan.get`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRef {
    pub plan: Id,
}

/// What `plan.withdraw` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdrawn {
    pub plan: Id,
}

/// What `plan.apply` answers: the tasks of the plan in the order of its specs, and how many of them this act made
/// (the others stood already).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub plan: Id,
    pub tasks: Vec<Id>,
    pub made: u32,
}

/// Where a plan stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanState {
    Cut,
    Withdrawn,
    Applied,
    Launched,
}

/// One launch of a plan, as `plan.get` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchSeen {
    pub launch: Id,
    pub by: Id,
    pub at: Moment,
    /// The children in the order of the plan's specs: the task and the run started for it.
    pub children: Vec<ChildSeen>,
    /// The forecast the launch was made with.
    pub expected_units: u64,
    pub wide: bool,
}

/// One child of a launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildSeen {
    pub task: Id,
    pub child: Id,
}

/// What `plan.get` answers: the plan as it was cut, where it stands, its tasks once applied, its launches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSeen {
    pub plan: Id,
    pub place: Place,
    pub by: Id,
    pub at: Moment,
    pub state: PlanState,
    pub title: String,
    pub goal: Option<Id>,
    pub role: tasks::Role,
    pub specs: Vec<TaskSpec>,
    pub choices: Choices,
    pub budget_ask: Option<u64>,
    /// The tasks made for the specs, in their order; empty before an apply.
    pub tasks: Vec<Id>,
    /// The plan's one launch, once it was opened (at most one entry), with every child started so far.
    pub launches: Vec<LaunchSeen>,
    /// The need the cut froze for its children.
    pub need: Option<Name>,
}

// ---------------------------------------------------------------------------------------------
// The shapes and the forecast: `plan.shape`, `plan.forecast`
// ---------------------------------------------------------------------------------------------

/// `plan.shape`: the ranked shapes for a need, solo first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapeArgs {
    /// The need in words.
    pub need: String,
    /// The node of the task-type tree the need is of.
    pub type_node: String,
    /// The models the caller may use, at most the key `plan.shape.models_max`.
    pub models: Vec<String>,
    /// How many shapes to answer at most (0: all).
    pub count: u32,
}

/// One ranked shape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapeSeen {
    /// The shape's token (`solo`, `vote:3`, ...).
    pub shape: String,
    pub pattern: String,
    pub width: u32,
    /// The model the shape is quoted for.
    pub model: String,
    /// Per mille: the rate the vault expects of this shape on this type of task.
    pub score: u32,
    /// How many finished runs the rate stands on.
    pub runs: u32,
}

/// What `plan.shape` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shapes {
    pub shapes: Vec<ShapeSeen>,
    /// The rung of the planner's ladder that would answer this need: `cheap_classifier`, `small_thinking`, `strong`.
    pub rung: String,
}

/// `plan.forecast`: for a launch of this plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastArgs {
    pub plan: Id,
    /// The unit of the line the launch would draw from.
    pub unit: String,
    /// The line's cap and what is left of it, as the caller read them from Line; `None`: no cap.
    pub cap: Option<u64>,
    pub left: Option<u64>,
}

/// What `plan.forecast` answers: a quote, not a second cap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForecastSeen {
    pub plan: Id,
    pub runs: u64,
    pub tasks: u64,
    /// The expected spend in the line's unit, and how many of the runs it is a prior for (no receipt of like work).
    pub expected_units: u64,
    pub from_prior: u64,
    /// How many runs have no price.
    pub unpriced: u64,
    pub cap: Option<u64>,
    pub left: Option<u64>,
    /// True when the launch would be of more runs than the key `plan.wide_above`.
    pub wide: bool,
    /// True when the expected spend is more than what is left.
    pub short: bool,
}

// ---------------------------------------------------------------------------------------------
// The launch: `plan.launch`, `plan.workflow.run`
// ---------------------------------------------------------------------------------------------

/// `plan.launch`: called AT THE PLAN'S PLACE after its apply, by a holder of its power; once the launch is
/// opened, by the one who opened it. Its frame carries no money.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchArgs {
    pub plan: Id,
    /// The need each child is started for: the one the cut froze (`CutArgs::need`). Another one is refused
    /// (`plan.launch_not_as_reviewed`): a launch starts what was reviewed.
    pub need: Name,
}

/// What `plan.launch` and `plan.workflow.run` answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launched {
    /// The plan's one launch: its own row is written before any child starts.
    pub launch: Id,
    /// Every child started so far, in the order of the plan's specs.
    pub children: Vec<ChildSeen>,
    pub wide: bool,
    /// How many children are not started because a task theirs waits on has no result yet: `plan.launch` sent
    /// again starts each one whose waits are done.
    pub waiting: u32,
    /// How many children stand whose run's answer is withheld today: their ids are not told and not written.
    pub withheld: u32,
    /// The plan (a workflow's run cuts one): the id `plan.launch` takes to start the steps after the first.
    pub plan: Id,
}

// ---------------------------------------------------------------------------------------------
// A team at work: `plan.team.*`
// ---------------------------------------------------------------------------------------------

/// A market's referee, fixed at the team's start. The input names NO setter and NO time: the setter is the proved
/// caller of the start and the time is the act's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefereeTerms {
    /// The referee's kind (a name of the caller's choosing: a test suite, a judge's definition).
    pub kind: Name,
    /// The rule, as a reference (at most the key `plan.ref_bytes_max`).
    pub rule: String,
    /// The digest of the contract the scores are checked against (the same bound).
    pub digest: String,
    /// The referee's own identity: only a verdict it writes counts.
    pub referee: Id,
    /// The market's pool in the line's unit.
    pub pool: u64,
}

/// `plan.team.start`: called AT THE TASK'S PLACE by the team's lead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamStartArgs {
    pub task: Id,
    /// The shape's pattern, as `team_shape::CoordinationPattern::as_str` spells it.
    pub pattern: String,
    /// The lead's run. LEAVE IT `None`: no act proves the run it belongs to yet, and a run named here is refused
    /// (`plan.lead_run_not_proved`). The lead is the proved caller.
    pub lead_run: Option<Id>,
    pub members: Vec<Id>,
    /// For a market, and only for a market.
    pub referee: Option<RefereeTerms>,
}

/// What `plan.team.start` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamStarted {
    pub team: Id,
    /// True when this lead's team on the task stood already on the same terms: the first record is kept. Other
    /// terms at the same lead's slot are refused (`plan.team_terms_changed`).
    pub already_stood: bool,
}

/// `plan.team.vote`: the caller, a member of a team of the shape vote or its lead, votes for one member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoteArgs {
    pub task: Id,
    pub team: Id,
    /// The member voted for.
    pub choice: Id,
}

/// `plan.team.submit`: the caller, a member of the team, hands in a result (and in a market its bid). A team of
/// peers takes none: each peer's result is the result of the task of the board it took.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitArgs {
    pub task: Id,
    pub team: Id,
    /// The result in words (at most the key `plan.cut.brief_bytes_max`). It is kept as a record of Memory's
    /// written from the task: when another member is picked it is archived, never destroyed, and still read.
    pub result: String,
    /// The harness and the model behind the submission (each at most the key `plan.ref_bytes_max`).
    pub harness: String,
    pub model: String,
    /// A market's bid in the line's unit.
    pub bid: Option<u64>,
}

/// What `plan.team.vote` and `plan.team.submit` answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BallotPut {
    pub ballot: Id,
}

/// `plan.team.record`: the pick, by the team's lead. In a market, by the referee: its verdict with the score and
/// the units of its own run that are charged to the member's share. A team of peers has no pick: its lead closes
/// the board's task in the tasks pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordArgs {
    pub task: Id,
    pub team: Id,
    /// The member picked; `None`: the count of the votes picks, once every member has voted (the most votes; a
    /// tie goes to the member whose id sorts first).
    pub pick: Option<Id>,
    /// A market's verdict: the score, per mille.
    pub score: Option<u32>,
    /// A market's verdict: the units the referee's run cost, charged to the picked member's share.
    pub charged: Option<u64>,
    /// A market's verdict: the digest of the contract the score was checked against. It counts only when it is
    /// the digest fixed at the team's start.
    pub digest: Option<String>,
    /// A market's verdict: the exact candidate it scored, the ballot id `plan.team.submit` answered for it. A
    /// verdict never attaches to another submission of the same member.
    pub candidate: Option<Id>,
    /// A market's verdict: the referee's sealed run that scored the candidate. The score and the charge are read
    /// from what that run proved, never from `score` and `charged` above.
    pub run: Option<Id>,
}

/// What `plan.team.record` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recorded {
    pub team: Id,
    /// The member the award follows after this record: the lead's pick, or in a market the member the referee
    /// scored best (`None` while the referee has scored nobody).
    pub pick: Option<Id>,
    /// How many votes the pick had.
    pub votes: u32,
    /// How many submissions of other members were archived.
    pub archived: u32,
    /// True when the team is finished by this record or was before it: the lead's pick stands, or the market is
    /// closed and its award settled. `pick` then never moves again.
    pub closed: bool,
}

/// The input of `plan.team.get`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRef {
    pub task: Id,
    pub team: Id,
}

/// The sort of a ballot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BallotSort {
    Vote,
    Submission,
    /// The pick: the lead's, or in a market the referee's verdict.
    Pick,
    /// An adopted submission that is not the referee's pick: logged beside it; the award does not move.
    Override,
    /// A market's close, written once by its lead: `member` is the winner when `record` names the winning
    /// submission's record; with no record nobody won (`member` then holds the lead who closed).
    Settled,
}

/// One ballot, as `plan.team.get` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BallotSeen {
    pub ballot: Id,
    pub sort: BallotSort,
    pub by: Id,
    pub at: Moment,
    /// A vote's, a pick's and an override's member; a submission's own member.
    pub member: Id,
    /// A submission's result, in words; `None` for a ballot that has none or whose record the reader is not shown.
    pub result: Option<String>,
    pub harness: String,
    pub model: String,
    pub bid: Option<u64>,
    pub score: Option<u32>,
    pub charged: Option<u64>,
    /// True for a submission that was archived when another member was picked: it is kept and still read.
    pub archived: bool,
}

/// What `plan.team.get` answers: the team, its ballots, the count and the pick. A team of peers has no ballot, no
/// count and no pick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamSeen {
    pub team: Id,
    pub task: Id,
    pub pattern: String,
    pub lead: Id,
    pub lead_run: Option<Id>,
    pub members: Vec<Id>,
    pub referee: Option<RefereeTerms>,
    /// A market's shares, fixed at its start from the pool and the bounty share then in force: what each member
    /// may be charged, and the bounty no share was granted. 0 and 0 for a team that is no market.
    pub share: u64,
    pub bounty: u64,
    /// Who fixed the referee and when: the proved caller and the moment of the start.
    pub started_by: Id,
    pub started_at: Moment,
    pub ballots: Vec<BallotSeen>,
    /// The votes counted for each member voted for, by member id. `None`: the tally is unknown, because a member
    /// has not voted yet (never zero, never carried over).
    pub count: Option<Vec<(Id, u32)>>,
    /// The pick the award follows (in a market: the referee's).
    pub pick: Option<Id>,
    /// True when the team is finished: the lead's pick stands, or the market is closed and its award settled. A
    /// team of peers, which has no pick, is closed while its task reads as ended now, as `tasks.get` shows
    /// the task to the caller ([`tasks::is_end`]).
    pub closed: bool,
}

// ---------------------------------------------------------------------------------------------
// The saved workflow: `plan.workflow.*`
// ---------------------------------------------------------------------------------------------

/// `plan.workflow.save`: a new workflow (`workflow: None`), a fork of one (`workflow: None` and `forked_from`),
/// or the next revision of one (`workflow` and the revision the caller read).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSaveArgs {
    pub workflow: Option<Id>,
    /// The revision the caller read, for an edit: the edit is of exactly that revision (0 for a new workflow).
    pub expected_revision: u32,
    /// Not blank. For a fork a blank name keeps the source's.
    pub name: String,
    /// The agent definitions, in the order their steps run; at least one. A fork names none: it starts as its
    /// source stands.
    pub definitions: Vec<Id>,
    /// The workflow a NEW one is forked from. An edit names none: a workflow's fork lineage never changes.
    pub forked_from: Option<Id>,
}

/// What `plan.workflow.save` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSaved {
    pub workflow: Id,
    pub revision: u32,
}

/// The input of `plan.workflow.get`: the workflow and the revision asked (0: the newest).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRef {
    pub workflow: Id,
    pub revision: u32,
}

/// What `plan.workflow.get` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSeen {
    pub workflow: Id,
    pub revision: u32,
    pub newest: u32,
    pub name: String,
    pub definitions: Vec<Id>,
    pub forked_from: Option<Id>,
}

/// `plan.workflow.run`: launches the list as the shape "in order": one task for each definition, each waiting on
/// the one before it, then a launch of that plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRunArgs {
    pub workflow: Id,
    /// The revision to run, from 1. A run names its revision: 0 ("the newest") is refused.
    pub revision: u32,
    /// The one line of the work the workflow is run for.
    pub line: String,
    pub need: Name,
}

// ---------------------------------------------------------------------------------------------
// The rows of the pack's own tables (the stored form by name)
// ---------------------------------------------------------------------------------------------

/// The content of a `plan.plan` record: the cut as it was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRecord {
    pub title: String,
    pub goal: Option<Id>,
    pub role: tasks::Role,
    pub specs: Vec<TaskSpec>,
    pub choices: Choices,
    pub budget_ask: Option<u64>,
    pub need: Option<Name>,
}

/// A `plan.mark` row: where a plan stands. Written once for each state; the rows meet as a set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRow {
    pub plan: Id,
    pub state: PlanState,
    /// The tasks made by an apply, in the order of the specs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<Id>,
}

/// A `plan.launch_row` row. The rows of a plan's one launch meet as a set: the row that opens it (no child; the
/// forecast it was opened with), written before any child starts, and one row for each act that started children,
/// listing those it started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchRow {
    pub plan: Id,
    pub launch: Id,
    pub children: Vec<ChildSeen>,
    pub expected_units: u64,
    pub wide: bool,
}

/// A `plan.team` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamRow {
    pub task: Id,
    pub team: Id,
    pub pattern: String,
    pub lead: Id,
    pub lead_run: Option<Id>,
    pub members: Vec<Id>,
    pub referee: Option<RefereeTerms>,
    /// A market's shares as they were cut at its start: a later change of the bounty key moves nothing.
    pub share: u64,
    pub bounty: u64,
}

/// A `plan.ballot` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BallotRow {
    pub task: Id,
    pub team: Id,
    pub ballot: Id,
    pub sort: BallotSort,
    pub member: Id,
    /// The record of a submission's result (a `plan.submission`); a verdict names the record it scored.
    pub record: Option<Id>,
    pub harness: String,
    pub model: String,
    pub bid: Option<u64>,
    pub score: Option<u32>,
    pub charged: Option<u64>,
}

/// The document of a `plan.workflow` entity: one revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowDoc {
    pub name: String,
    pub definitions: Vec<Id>,
    pub forked_from: Option<Id>,
}

// ---------------------------------------------------------------------------------------------
// Copies of the forms of the verbs of other packs this body calls
// ---------------------------------------------------------------------------------------------

/// NAMES[tasks]: the forms of `tasks.create`, copied from the names page of the pack `tasks` and compared byte for
/// byte in a test against that pack.
pub mod tasks {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    pub enum Role {
        Task,
        Goal,
        Milestone,
        Habit,
        Checkin,
        Ask,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
    pub struct Brief {
        pub objective: String,
        pub intent: String,
        pub limits: Vec<String>,
        pub read_first: Vec<String>,
        pub done_means: Vec<String>,
        pub ask_when: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct CreateArgs {
        pub line: String,
        pub role: Role,
        pub brief: Brief,
        pub parent: Option<Id>,
        pub waits_on: Vec<Id>,
        pub due: Option<Moment>,
        pub type_ref: Option<Id>,
        pub assignee: Option<Id>,
        pub open_to_take: Option<bool>,
        pub watch: bool,
        pub origin: Option<Id>,
        pub written_from: Vec<RowKey>,
        pub caller_key: Option<Vec<u8>>,
    }

    /// What `tasks.create` answers. The state is read as its number in the order of the names page (a variant
    /// with no field is written as that number); this pack reads the id and the mark.
    /// The input of `tasks.get`. This pack asks it whether a task stands at the call's place for the caller, and
    /// reads nothing of the answer.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TaskRef {
        pub task: Id,
    }

    /// The head of what `tasks.get` answers (`TaskSeen`, its fields in the published order up to the head of the
    /// result; what follows is not read). This pack reads whether a task is ready, the fields a cut gave it, and
    /// the words of its result.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TaskSeenHead {
        pub task: Id,
        pub line: String,
        pub role: Role,
        pub state: u32,
        /// Everything it waits on has a result.
        pub ready: bool,
        pub parent: Option<Id>,
        pub waits_on: Vec<Id>,
        pub due: Option<Moment>,
        pub type_ref: Option<Id>,
        pub owner: Option<Id>,
        pub assignee: Option<Id>,
        pub holder: Option<Id>,
        pub attempt: Option<Id>,
        pub partner: Option<Id>,
        pub open_to_take: bool,
        pub watch: bool,
        pub blocked_on: Vec<Id>,
        pub fork: Option<(Id, Id)>,
        pub brief: Option<Brief>,
        /// The head of the published `Option<ResultSeen>`: its outcome as its number, then its words.
        pub result: Option<(u32, String)>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Created {
        pub task: Id,
        pub state: u32,
        /// True when the create named a caller's key whose task stood already: nothing was made.
        pub already_stood: bool,
    }

    /// The state "done" as `tasks.get` answers it: the task has its result.
    pub const STATE_DONE: u32 = 5;
    /// The other states no move leaves but a redo, as `tasks.get` answers them (their numbers in the order of the
    /// names page): failed, cancelled, and an ask's settled and withdrawn.
    pub const STATE_FAILED: u32 = 6;
    pub const STATE_CANCELLED: u32 = 7;
    pub const STATE_SETTLED: u32 = 10;
    pub const STATE_WITHDRAWN: u32 = 11;

    /// Whether a state `tasks.get` answers is an end, as the tasks pack reads its own (`TaskState::is_end`): done,
    /// failed, cancelled, settled or withdrawn. A fork is no end: its owner resolves it.
    pub const fn is_end(state: u32) -> bool {
        matches!(
            state,
            STATE_DONE | STATE_FAILED | STATE_CANCELLED | STATE_SETTLED | STATE_WITHDRAWN
        )
    }

    /// `tasks.finish`: the result of the caller's open try (`judged` stands for the published `Option<Judged>`;
    /// this pack sends none).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct FinishArgs {
        pub task: Id,
        pub attempt: Option<Id>,
        pub result: String,
        pub behind: Option<Id>,
        pub judged: Option<(u32, Id)>,
    }

    /// What a move of the tasks pack answers.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Moved {
        pub task: Id,
        pub state: u32,
        pub attempt: Option<Id>,
    }
}

/// NAMES[agent-definitions]: the input of `agentdef.get`, copied from the names page of the pack `agent-definitions`
/// and compared byte for byte in a test against that pack. This pack asks whether a definition stands at the call's
/// place for the caller, and reads nothing of the answer.
pub mod agentdef {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct GetArgs {
        pub definition: Id,
        /// `None`: the newest version the reader is shown.
        pub version: Option<u32>,
    }
}

/// NAMES[agent-dispatch]: the forms of `dispatch.spawn`, copied from the names page of the pack `agent-dispatch`.
pub mod dispatch {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Narrowing {
        pub verbs: Vec<Name>,
        pub places: Vec<Place>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SpawnArgs {
        pub definition: Id,
        pub version: Option<u32>,
        pub need: Name,
        pub prompt: RowKey,
        pub narrowing: Option<Narrowing>,
        pub id: Option<Id>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Spawned {
        pub child: Id,
    }
}

/// Walks every form the declaration names, once each, with the Rust type
/// its bytes are (the FormWalker seam, `core_pack_api::forms`): an input
/// is the `args` inside the core's frame, an output the answer's bytes.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<ShapeArgs>(names::SHAPE_ARGS);
    w.form::<Shapes>(names::SHAPES);
    w.form::<CutArgs>(names::CUT_ARGS);
    w.form::<Cut>(names::CUT);
    w.form::<PlanRef>(names::PLAN_REF);
    w.form::<Withdrawn>(names::WITHDRAWN);
    w.form::<Applied>(names::APPLIED);
    w.form::<PlanSeen>(names::PLAN_SEEN);
    w.form::<ForecastArgs>(names::FORECAST_ARGS);
    w.form::<ForecastSeen>(names::FORECAST_SEEN);
    w.form::<LaunchArgs>(names::LAUNCH_ARGS);
    w.form::<Launched>(names::LAUNCHED);
    w.form::<TeamStartArgs>(names::TEAM_START_ARGS);
    w.form::<TeamStarted>(names::TEAM_STARTED);
    w.form::<VoteArgs>(names::VOTE_ARGS);
    w.form::<SubmitArgs>(names::SUBMIT_ARGS);
    w.form::<BallotPut>(names::BALLOT_PUT);
    w.form::<RecordArgs>(names::RECORD_ARGS);
    w.form::<Recorded>(names::RECORDED);
    w.form::<TeamRef>(names::TEAM_REF);
    w.form::<TeamSeen>(names::TEAM_SEEN);
    w.form::<WorkflowSaveArgs>(names::WORKFLOW_SAVE_ARGS);
    w.form::<WorkflowSaved>(names::WORKFLOW_SAVED);
    w.form::<WorkflowRef>(names::WORKFLOW_REF);
    w.form::<WorkflowSeen>(names::WORKFLOW_SEEN);
    w.form::<WorkflowRunArgs>(names::WORKFLOW_RUN_ARGS);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb's arguments as text through the form its
    /// declaration names: every form the declaration names is walked,
    /// none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let against = walked.against(&crate::declaration());
        assert!(against.is_ok(), "{against:?}");
        println!("forms walked: {}", against.unwrap());
    }
}
