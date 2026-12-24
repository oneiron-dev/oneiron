//! The **work-planning** pack (`plan`): the plan of a piece of work before it starts. A cut of a goal into tasks
//! with what each waits on, the shape of the team for each piece, what a launch is expected to cost, and the
//! launch itself. It keeps no approval and no count of money of its own: the forecast is a quote, the cap of the
//! line is the one hard bound, and a held launch is the Gate's held act.
//!
//! A host adds the pack with [`declaration`] (data) and [`body`] (the compiled body). The pure rules ported from
//! the old engine sit in modules of their own (`PORTED.md` beside `Cargo.toml` lists them); the body calls them.

mod body;
mod cut;
mod declaration;
pub mod forms;

pub mod compose;
pub mod estimate_rank;
pub mod forecast;
pub mod learned_rates;
pub mod market;
pub mod pattern_binding;
pub mod patterns;
pub mod payoff;
pub mod planner;
pub mod planner_question;
pub mod spawn_need;
pub mod solo_receipt;
pub mod spend;
pub mod stack;
pub mod team_observations;
pub mod team_shape;
pub mod width_outcomes;

#[cfg(test)]
mod tests;

pub use body::PlanBody;
pub use declaration::{VERSION, declaration, defaults};

/// Every form this pack's declaration names, once each, with its Rust type
/// (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("plan");

/// Its kinds of row. A table of the pack's own has its kind's name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One cut: a record of Memory's, written once from the goal it cuts.
    pub const PLAN: Name = Name::new("plan.plan");
    /// A launch of a plan: rows that are never changed and meet as a set. Keyed under its plan.
    pub const LAUNCH: Name = Name::new("plan.launch_row");
    /// A plan's state beside its record: applied, withdrawn. Ids and states only; keyed under its plan.
    pub const MARK: Name = Name::new("plan.mark");
    /// One team at work on one task, written once from the task.
    pub const TEAM: Name = Name::new("plan.team");
    /// One member's vote, bid or submission in one team, written from the task. Ids and states only.
    pub const BALLOT: Name = Name::new("plan.ballot");
    /// The result a member submitted, in words: a record of Memory's, written from the task.
    pub const SUBMISSION: Name = Name::new("plan.submission");
    /// A saved workflow: an entity of Memory's whose document is the ordered list of definitions.
    pub const WORKFLOW: Name = Name::new("plan.workflow");
    /// The forks a vault keeps of the brief composer's instruction (`COMPOSE.md`): a text document with a tree beside
    /// it, written by the pack `documents`.
    pub const TEXT: Name = Name::new("plan.text");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's own name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const SHAPE: Name = Name::new("plan.shape");
    pub const CUT: Name = Name::new("plan.cut");
    pub const WITHDRAW: Name = Name::new("plan.withdraw");
    pub const APPLY: Name = Name::new("plan.apply");
    pub const GET: Name = Name::new("plan.get");
    pub const FORECAST: Name = Name::new("plan.forecast");
    pub const LAUNCH: Name = Name::new("plan.launch");
    /// The first half of a launch, which `plan.launch` calls before it starts a child: the launch's own row.
    pub const LAUNCH_OPEN: Name = Name::new("plan.launch.open");
    pub const TEAM_START: Name = Name::new("plan.team.start");
    pub const TEAM_VOTE: Name = Name::new("plan.team.vote");
    pub const TEAM_SUBMIT: Name = Name::new("plan.team.submit");
    pub const TEAM_RECORD: Name = Name::new("plan.team.record");
    pub const TEAM_GET: Name = Name::new("plan.team.get");
    pub const WORKFLOW_SAVE: Name = Name::new("plan.workflow.save");
    pub const WORKFLOW_GET: Name = Name::new("plan.workflow.get");
    pub const WORKFLOW_RUN: Name = Name::new("plan.workflow.run");
    /// The verbs that write: the powers of a project's lead (the cut, the launch, the team), given by the Owner's
    /// Grant alone. The verbs that read: what the role presets give an admin and a member.
    pub const WRITES: &[Name] = &[CUT, WITHDRAW, APPLY, LAUNCH, LAUNCH_OPEN, TEAM_START, TEAM_VOTE, TEAM_SUBMIT, TEAM_RECORD, WORKFLOW_SAVE, WORKFLOW_RUN];
    pub const READS: &[Name] = &[SHAPE, GET, FORECAST, TEAM_GET, WORKFLOW_GET];
}

/// The verbs of other packs the body calls and the one seat it knows, spelt as their names pages publish them.
pub mod leans_on {
    use core_pack_api::base::register::Name;
    // NAMES[tasks]
    pub const TASKS_CREATE: Name = Name::new("tasks.create");
    pub const TASKS_GET: Name = Name::new("tasks.get");
    pub const TASKS_FINISH: Name = Name::new("tasks.finish");
    // NAMES[agent-dispatch]
    pub const DISPATCH_SPAWN: Name = Name::new("dispatch.spawn");
    // NAMES[agent-definitions]
    pub const AGENTDEF_GET: Name = Name::new("agentdef.get");
    /// Under the power of `agentdef.get`.
    pub const AGENTDEF_MADE_FROM: Name = Name::new("agentdef.made_from");
    // NAMES[agent-loop]
    /// The seat inside the vault. It runs a child on the models of its start; any other runs its agent on the first
    /// that the definition names.
    pub const LOOP: Name = Name::new("loop");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// A launch of more runs than this is marked wide. RISKY: it guards the one check before money leaves.
    pub const WIDE_ABOVE: Name = Name::new("plan.wide_above");
    /// Per mille: below this measured rate a solo answer is not enough and the ladder's next rung answers.
    pub const SOLO_FLOOR: Name = Name::new("plan.solo_floor");
    /// Per mille: how far a team's rate must stand above solo's to be chosen.
    pub const SOLO_MARGIN: Name = Name::new("plan.solo_margin");
    /// The width from which a plan is a big plan.
    pub const BIG_PLAN_WIDTH: Name = Name::new("plan.big_plan_width");
    /// The weight of a pattern skill's "works well for" line, in runs.
    pub const SHAPE_PRIOR_RUNS: Name = Name::new("plan.shape.prior_runs");
    /// Per mille: the mean that line stands for.
    pub const SHAPE_PRIOR_MEAN: Name = Name::new("plan.shape.prior_mean");
    /// The most models one ask of `plan.shape` names. Not set by default, as the four bounds below: any number.
    pub const SHAPE_MODELS_MAX: Name = Name::new("plan.shape.models_max");
    /// Per mille: the part of a market's pool kept for the bounty.
    pub const MARKET_BOUNTY_SHARE: Name = Name::new("plan.market.bounty_share");
    /// The longest reference or revision name in a team's rows, in bytes.
    pub const REF_BYTES_MAX: Name = Name::new("plan.ref_bytes_max");
    /// The longest one line a cut takes for a task, in bytes (the old composer's bound of a one-line ask).
    pub const LINE_BYTES_MAX: Name = Name::new("plan.cut.line_bytes_max");
    /// The longest brief text a cut takes for one task, in bytes (the old composer's bound of a written brief).
    pub const BRIEF_BYTES_MAX: Name = Name::new("plan.cut.brief_bytes_max");
    /// The most references one task of a cut names to read first (the old composer's bound of lens references).
    pub const READ_FIRST_MAX: Name = Name::new("plan.cut.read_first_max");
}

/// The one effect its writes reach: the pack's rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("plan.rows");

/// The purposes of the ids the pack makes.
pub mod purposes {
    use super::Purpose;
    /// A plan's origin: who cut it, at which place, and the digest of the cut's form.
    pub const PLAN: Purpose = Purpose::new("plan.plan");
    /// A plan's one launch: the plan.
    pub const LAUNCH: Purpose = Purpose::new("plan.launch");
    /// A child of a launch: the plan and the task's local key; for a member of a team its definition too.
    pub const CHILD: Purpose = Purpose::new("plan.child");
    /// A team: the task and its proved lead. One lead has one team on a task.
    pub const TEAM: Purpose = Purpose::new("plan.team");
    /// A ballot: the team, the member and the ballot's sort.
    pub const BALLOT: Purpose = Purpose::new("plan.ballot");
    /// A submission's record: the team, the member and the act that handed it in.
    pub const SUBMISSION: Purpose = Purpose::new("plan.submission");
    /// A workflow's origin: who saved it first and by which act.
    pub const WORKFLOW: Purpose = Purpose::new("plan.workflow");
    /// The digest of a long candidate of the planner.
    pub const SHAPE: Purpose = Purpose::new("plan.shape");
    pub const ALL: &[Purpose] = &[PLAN, LAUNCH, CHILD, TEAM, BALLOT, SUBMISSION, WORKFLOW, SHAPE];
}

/// The words a done act's receipt ends in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const CUT: Name = Name::new("plan.cut_made");
    pub const WITHDRAWN: Name = Name::new("plan.withdrawn");
    pub const APPLIED: Name = Name::new("plan.applied");
    pub const LAUNCHED: Name = Name::new("plan.launched");
    pub const TEAM_STARTED: Name = Name::new("plan.team_started");
    pub const VOTED: Name = Name::new("plan.voted");
    pub const SUBMITTED: Name = Name::new("plan.submitted");
    pub const FINISHED: Name = Name::new("plan.finished");
    pub const SAVED: Name = Name::new("plan.workflow_saved");
    /// A market's verdict was recorded; the market stays open, and the award may still move.
    pub const VERDICT_RECORDED: Name = Name::new("plan.verdict_recorded");
    /// An override was logged beside the referee's result; the award did not move.
    pub const OVERRIDE_LOGGED: Name = Name::new("plan.override_logged");
    pub const ALL: &[Name] = &[CUT, WITHDRAWN, APPLIED, LAUNCHED, TEAM_STARTED, VOTED, SUBMITTED, FINISHED, SAVED, VERDICT_RECORDED, OVERRIDE_LOGGED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The cut's tasks wait on each other in a ring; the refusal names one key of the ring.
    pub const CYCLE: Name = Name::new("plan.cycle");
    /// A task of the cut waits on a key no task of the cut has, or the cut chooses for such a key, or two tasks have
    /// one key.
    pub const UNKNOWN_KEY: Name = Name::new("plan.unknown_key");
    /// A member's share of a market's pool cannot pay the referee's verdict: nothing is written.
    pub const MARKET_SHARE_SPENT: Name = Name::new("plan.market_share_spent");
    /// No plan with that id at the call's place (also a plan the caller is not shown).
    pub const NO_SUCH_PLAN: Name = Name::new("plan.no_such_plan");
    /// No team with that id on that task at the call's place (also one the caller is not shown).
    pub const NO_SUCH_TEAM: Name = Name::new("plan.no_such_team");
    /// No workflow with that id at the call's place, or no such revision of it.
    pub const NO_SUCH_WORKFLOW: Name = Name::new("plan.no_such_workflow");
    /// The plan was withdrawn: it is neither applied nor launched.
    pub const PLAN_WITHDRAWN: Name = Name::new("plan.plan_withdrawn");
    /// The plan was applied: it is not withdrawn any more (cancel its tasks with `tasks.cancel`).
    pub const PLAN_APPLIED: Name = Name::new("plan.plan_applied");
    /// The plan is launched only after it was applied: its children are started for its tasks.
    pub const PLAN_NOT_APPLIED: Name = Name::new("plan.plan_not_applied");
    /// A team's shape and its width, its members or its referee do not go together; the refusal says which.
    pub const TEAM_MALFORMED: Name = Name::new("plan.team_malformed");
    /// A team stands at this lead's slot on the task with other terms: one lead has one team on a task.
    pub const TEAM_TERMS_CHANGED: Name = Name::new("plan.team_terms_changed");
    /// The start names a lead's run and nothing proves that the caller is that run: it is not written.
    pub const LEAD_RUN_NOT_PROVED: Name = Name::new("plan.lead_run_not_proved");
    /// A market's verdict whose score and charge no sealed run of the referee proves: the caller's numbers are
    /// never taken, and nothing is written.
    pub const VERDICT_NOT_PROVED: Name = Name::new("plan.verdict_not_proved");
    /// A submission states a harness or a model: they are read from the seat's own rows, never stated.
    pub const PROVENANCE_NOT_PROVED: Name = Name::new("plan.provenance_not_proved");
    /// An edit of a workflow is called at the workflow's own place: one found from a place around it is not moved.
    pub const NOT_AT_THE_WORKFLOWS_PLACE: Name = Name::new("plan.not_at_the_workflows_place");
    /// A task stands under the key of one of the plan's tasks and is not the one the cut describes: the apply stops.
    pub const TASK_NOT_THE_PLANS: Name = Name::new("plan.task_not_the_plans");
    /// The launch would not start what was reviewed: the cut froze another need or none, or it chose what a spawn cannot
    /// carry: models or a team for the plan as a whole, a market (a cut names no referee), a model that the task's
    /// definition may not use, a member nobody admitted.
    pub const LAUNCH_NOT_AS_REVIEWED: Name = Name::new("plan.launch_not_as_reviewed");
    /// A team is started at its task's own place: its rows stand where the task stands.
    pub const NOT_AT_THE_TASKS_PLACE: Name = Name::new("plan.not_at_the_tasks_place");
    /// The caller is not a member of the team (a vote, a submission), or not its lead (the record).
    pub const NOT_OF_THE_TEAM: Name = Name::new("plan.not_of_the_team");
    /// The team has its pick: no vote and no submission is taken after it.
    pub const TEAM_FINISHED: Name = Name::new("plan.team_finished");
    /// The team has no ballot a pick could be read from.
    pub const NOTHING_TO_PICK: Name = Name::new("plan.nothing_to_pick");
    /// A text or a list in the input is over its bound; the refusal names the key or the ceiling.
    pub const INPUT_TOO_LARGE: Name = Name::new("plan.input_too_large");
    /// The input's arguments do not decode as the verb's input form, or a field of it is blank.
    pub const INPUT_UNREADABLE: Name = Name::new("plan.input_unreadable");
    /// A stored row of the pack does not read as its form.
    pub const ROW_UNREADABLE: Name = Name::new("plan.row_unreadable");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("plan.no_such_entry");
    /// An edit of a workflow names another revision than the newest: someone saved since the caller read.
    pub const WORKFLOW_REVISION_CHANGED: Name = Name::new("plan.workflow_revision_changed");
    /// The caller did not cut the plan: only the one who cut it applies it.
    pub const NOT_THE_PLANNER: Name = Name::new("plan.not_the_planner");
    /// The plan's launch was opened by someone else: its children are started by the one who opened it.
    pub const NOT_THE_LAUNCHER: Name = Name::new("plan.not_the_launcher");
    /// The plan stands at a place inside the call's: apply and launch it at its own place.
    pub const NOT_AT_THE_PLANS_PLACE: Name = Name::new("plan.not_at_the_plans_place");
    /// A task of the plan was made before and its answer is withheld today.
    pub const TASK_NOT_AT_HAND: Name = Name::new("plan.task_not_at_hand");
    /// The launch's own row is written inside `plan.launch` of the plan and by no call of its own.
    pub const NOT_INSIDE_A_LAUNCH: Name = Name::new("plan.not_inside_a_launch");
    /// The task is done and its result does not name this pick's submission: the pick is not written.
    pub const PICK_NOT_THE_TASKS_RESULT: Name = Name::new("plan.pick_not_the_tasks_result");

    pub const ALL: &[Name] = &[
        CYCLE, UNKNOWN_KEY, MARKET_SHARE_SPENT, NO_SUCH_PLAN, NO_SUCH_TEAM, NO_SUCH_WORKFLOW, PLAN_WITHDRAWN, PLAN_APPLIED, PLAN_NOT_APPLIED, TEAM_MALFORMED, NOT_OF_THE_TEAM, TEAM_FINISHED,
        NOTHING_TO_PICK, INPUT_TOO_LARGE, INPUT_UNREADABLE, ROW_UNREADABLE, NO_SUCH_ENTRY, WORKFLOW_REVISION_CHANGED, NOT_THE_PLANNER, NOT_AT_THE_PLANS_PLACE, TASK_NOT_AT_HAND,
        TEAM_TERMS_CHANGED, LEAD_RUN_NOT_PROVED, VERDICT_NOT_PROVED, PROVENANCE_NOT_PROVED, NOT_AT_THE_WORKFLOWS_PLACE, TASK_NOT_THE_PLANS, LAUNCH_NOT_AS_REVIEWED, NOT_AT_THE_TASKS_PLACE,
        NOT_INSIDE_A_LAUNCH, NOT_THE_LAUNCHER, PICK_NOT_THE_TASKS_RESULT,
    ];
}

/// The ceilings in code: each keeps the process alive over a size the caller chose; none is a policy. A refusal
/// names the ceiling it met.
pub mod ceilings {
    /// The most tasks one cut holds.
    pub const SPECS: usize = 4_096;
    /// The most keys one task of a cut waits on.
    pub const WAITS_ON: usize = 256;
    /// The longest local key of a task in a cut, in bytes.
    pub const KEY_BYTES: usize = 128;
    /// The most members one team has.
    pub const MEMBERS: usize = 1_024;
    /// The most overrides one overrider logs on one market: every vote and record reads the market's ballots.
    pub const OVERRIDES: usize = 1_024;
    /// The most definitions one workflow lists.
    pub const DEFINITIONS: usize = 1_024;
    /// The most rows of Memory one cut names as its sources.
    pub const SOURCES: usize = 64;
}

/// The key a task of a plan is made under (`tasks.create`, `caller_key`): the plan's stored id, `/`, the task's
/// local key. The tasks pack makes the task's id from it, the place and the maker, so the same plan applied
/// again by the same maker meets the task that stands.
pub fn caller_key_of_a_task(plan: core_pack_api::base::fingerprint::Id, key: &str) -> Vec<u8> {
    [plan.to_stored().as_slice(), b"/", key.as_bytes()].concat()
}

/// The words of the result a team's pick gives its task through `tasks.finish`: they NAME the picked submission
/// (its ballot's id) and its member, and copy none of the submission's words. A record reads them back: a task
/// that is done takes only the pick its result names.
pub fn result_of_a_pick(submission: core_pack_api::base::fingerprint::Id, member: core_pack_api::base::fingerprint::Id) -> String {
    format!("the team's pick: the submission {} of the member {} (its words: plan.team.get)", submission.to_hex(), member.to_hex())
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> PlanBody {
    PlanBody::new()
}
