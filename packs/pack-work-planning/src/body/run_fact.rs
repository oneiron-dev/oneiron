//! A Plan fact is a private reference, not a copy of a plan. The core supplies
//! the source act. Together these name immutable rows without putting a raw
//! key, roster, model or other cut contents on the run-evidence boundary:
//!
//! * apply: plan_key(plan) and mark_key(plan, Applied), selected by task;
//! * team.start: team_key(task, team), including its exact members and pattern;
//! * launch: the apply keys plus launch_key(plan, launch_id(plan)) and
//!   launch_children_key(plan, launch_id(plan), act), selected by task.
//!
//! A choice is not a claim that a run executed it. Solo needs the pinned
//! choice AND a binding to that task. A roster does not bind a lead run or
//! supersede an incompatible choice. Missing or conflicting joins stay unknown.

use super::launch::launch_id;
use super::plan::{Loaded, task_key};
use super::{Act, CoreCalls, Id};
use crate::forecast::{Forecast, UNIT_TOKENS};
use crate::forms::{LaunchRow, Launched, TeamRow};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::run_evidence::{PlanFact, ProducerFact};

/// Only the act writing the applied mark speaks for it. The task ids are
/// the final, spec-ordered ids (including proved adoptions), not create calls.
pub(super) fn applied(core: &dyn CoreCalls, plan: &Loaded, tasks: &[Id]) {
    for &task in tasks {
        core.note_run_fact(ProducerFact::Plan(PlanFact {
            plan: plan.plan,
            task: Some(task),
            team: None,
            expected_spend: None,
        }));
    }
}

/// A team can start on a task outside any cut. Even a task written from a
/// plan need not be one of its applied tasks. Require both directions.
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
        .filter(|plan| plan.place == act.cx.place)
        .filter(|plan| act.applied(plan).is_some_and(|tasks| tasks.contains(&task)));
    let plan = plans.next()?;
    plans.next().is_none().then_some(plan.plan)
}

/// The team row pins the coordination pattern (committee, vote and market
/// plan redundant work; CEO, rotation and peer do not). Never borrow a
/// pattern from the cut. With no proved cut the team is its own source:
/// plan == team denotes a team-only reference, not an applied mark.
pub(super) fn started(act: &Act<'_>, row: &TeamRow) {
    act.core.note_run_fact(ProducerFact::Plan(PlanFact {
        plan: applied_plan(act, row.task).unwrap_or(row.team),
        task: Some(row.task),
        team: Some(row.team),
        expected_spend: None,
    }));
}

/// The launch quote is always in tokens. Count the entire reviewed work,
/// not just this act's ready children: even a non-agent task adds spend.
fn child_tokens(stated: &Forecast) -> Option<u64> {
    let complete = stated.unit == UNIT_TOKENS
        && stated.unpriced_parts.is_empty()
        && stated.expected.expected_usd_micros.is_some();
    let single = (stated.agent_count, stated.task_count, stated.consult_count) == (1, 1, 0);
    (complete && single).then_some(stated.expected.units)
}

/// Only a successful child-row write has the task -> returned child pairs.
/// The opening row, prior children, waits and withheld answers do not.
pub(super) fn launched(
    core: &dyn CoreCalls,
    plan: &Loaded,
    opened: &Launched,
    row: &LaunchRow,
    stated: &Forecast,
) {
    if opened.plan != plan.plan || opened.launch != launch_id(plan.plan) {
        return;
    }
    let expected_spend = child_tokens(stated);
    for child in &row.children {
        core.note_run_fact(ProducerFact::Plan(PlanFact {
            plan: row.plan,
            task: Some(child.task),
            team: None,
            expected_spend,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forecast::{AgentNode, ForecastItem, LineTerms, state_forecast};
    use crate::spend::{ExpectedSpend, UsdUnitPrice};

    #[test]
    fn only_a_complete_single_child_token_quote_is_attributable() {
        let quote = |items: &[ForecastItem], unit| {
            let line = LineTerms {
                cap: None,
                spendable: None,
            };
            child_tokens(&state_forecast(items, unit, &line, 2, 0).unwrap())
        };
        let agent = |expected| ForecastItem::Agent {
            nodes: vec![AgentNode {
                definition_ref: "test".into(),
                leaf: None,
                expected,
            }],
        };
        let prior = ExpectedSpend::prior();
        assert_eq!(quote(&[agent(prior)], UNIT_TOKENS), None);
        let priced = prior.priced(Some(UsdUnitPrice {
            usd_micros: 1,
            per_units: 10,
        }));
        assert_eq!(quote(&[agent(priced)], UNIT_TOKENS), Some(priced.units));
        assert_eq!(quote(&[agent(priced)], "seconds"), None);
        assert_eq!(quote(&[agent(priced), agent(priced)], UNIT_TOKENS), None);
        assert_eq!(
            quote(
                &[agent(priced), ForecastItem::Task { assignee: None }],
                UNIT_TOKENS
            ),
            None
        );
    }
}
