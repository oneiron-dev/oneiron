//! The private sources of a Plan fact are foreign keys, not copies of the cut or roster.
//! `plan` names the plan record (pinned Choices) and its `/applied` mark; `task` selects
//! the applied task. Only a positive solo choice for that task can support Solo, never
//! `team: None`. An actual team points to `task/team` for its pattern and member ids.
//! For a launch the core supplies the source act: `plan/launch_id(plan)/act`, selected
//! by task, names the dispatched child. Neither a roster nor a choice proves who ran:
//! an absent or conflicting execution binding must stay unknown.

use super::Act;
use super::launch::launch_id;
use super::plan::task_key;
use crate::forecast::{Forecast, UNIT_TOKENS};
use crate::forms::{LaunchRow, Launched, TeamRow};
use core_pack_api::CoreCalls;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::run_evidence::{PlanFact, ProducerFact};

fn note(core: &dyn CoreCalls, plan: Id, task: Id, team: Option<Id>, expected_spend: Option<u64>) {
    core.note_run_fact(ProducerFact::Plan(PlanFact {
        plan,
        task: Some(task),
        team,
        expected_spend,
    }));
}

pub(super) fn applied(core: &dyn CoreCalls, plan: Id, tasks: &[Id]) {
    for &task in tasks {
        note(core, plan, task, None, None);
    }
}

/// A team can start on an ordinary task too. Follow only this task's own sources,
/// and require a unique plan that actually marked it applied. Never guess a plan
/// from a goal, matching shape, or the lead's identity.
fn applied_plan(act: &Act<'_>, task: Id) -> Option<Id> {
    let sources = act.core.memory().sources_of(act.view, &task_key(task))?;
    if sources.not_shown != 0 {
        return None;
    }
    let mut plans = sources
        .shown
        .iter()
        .filter(|key| key.table == TABLE_RECORD)
        .filter_map(|key| Id::from_stored(&key.key))
        .filter_map(|id| act.load_plan(id).ok())
        .filter(|plan| act.applied(plan).is_some_and(|tasks| tasks.contains(&task)));
    let plan = plans.next()?;
    plans.next().is_none().then_some(plan.plan)
}

pub(super) fn team_started(act: &Act<'_>, team: &TeamRow) {
    if let Some(plan) = applied_plan(act, team.task) {
        note(act.core, plan, team.task, Some(team.team), None);
    }
}

/// The launch quote is in tokens. Its total is attributable only if the entire
/// forecast, not just this batch of ready children, is one priced agent.
pub(super) fn single_child_tokens(stated: &Forecast) -> Option<u64> {
    (stated.unit == UNIT_TOKENS
        && stated.task_count == 1
        && stated.agent_count == 1
        && stated.consult_count == 0
        && stated.unpriced_parts.is_empty()
        && stated.expected.expected_usd_micros.is_some())
    .then_some(stated.expected.units)
}

pub(super) fn launched(
    core: &dyn CoreCalls,
    opened: &Launched,
    row: &LaunchRow,
    stated: &Forecast,
) {
    if opened.plan != row.plan || row.launch != launch_id(row.plan) {
        return;
    }
    // One fact for a task: the members of a team stand side by side, and the start of the team named it.
    let mut tasks: Vec<Id> = row.children.iter().map(|child| child.task).collect();
    tasks.dedup();
    let tokens = match tasks.as_slice() {
        [_] => single_child_tokens(stated),
        _ => None,
    };
    for task in tasks {
        note(core, row.plan, task, None, tokens);
    }
}
