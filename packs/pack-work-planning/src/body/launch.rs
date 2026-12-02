//! The forecast and the launch: `plan.forecast`, `plan.launch`. The forecast is a quote and no second cap; the
//! launch starts one child for each task that names an agent definition, through `dispatch.spawn`, each under an
//! id made from the plan and the task's local key, so the same launch sent again starts nothing twice.

use super::plan::{Loaded, launch_key, task_key};
use super::{Act, Nested, done, refuse};
use crate::forecast::{AgentNode, CapView, Forecast, ForecastItem, LineTerms, state_forecast};
use crate::forms::{self, ChildSeen, ForecastArgs, ForecastSeen, LaunchArgs, LaunchRow, Launched};
use crate::spend::{ExpectedSpend, SpendBasis};
use crate::{keys, kinds, leans_on, purposes, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;

// NAMES[agent-dispatch]: the purpose of a child run's id, `Id::of(Purpose "dispatch.run.id", &[asker, id])`.
const PURPOSE_DISPATCH_RUN: Purpose = Purpose::new("dispatch.run.id");

impl Act<'_> {
    /// The forecast of a launch of this plan: one run for each task that names a definition, one task for each
    /// other. No receipt of like work is read yet, so every run is stated at the labelled prior.
    fn state(&self, plan: &Loaded, unit: &str, terms: &LineTerms) -> Result<Forecast, Refusal> {
        let items: Vec<ForecastItem> = plan
            .record
            .specs
            .iter()
            .map(|spec| match spec.definition {
                Some(definition) => ForecastItem::Agent { nodes: vec![AgentNode { definition_ref: definition.to_hex(), leaf: None, expected: ExpectedSpend::prior() }] },
                None => ForecastItem::Task { assignee: spec.assignee.map(|assignee| assignee.to_hex()) },
            })
            .collect();
        let wide_above = u64::try_from(self.setting(&keys::WIDE_ABOVE)).unwrap_or(0);
        state_forecast(&items, unit, terms, wide_above, self.cx.at.0).map_err(|_| refuse(words::INPUT_TOO_LARGE, format!("the forecast has more than {} parts", crate::forecast::FORECAST_PARTS_MAX)))
    }

    /// `plan.forecast`: the runs, the tasks, the expected spend, the part with no price, the cap and what is left
    /// as the caller read them from the line. A quote: it refuses nothing and holds nothing.
    pub fn forecast(&self, args: ForecastArgs) -> Result<Answer, Refusal> {
        let plan = self.load_plan(args.plan)?;
        self.fits("the unit's name", args.unit.len(), &keys::REF_BYTES_MAX)?;
        let cap = args.cap.map(|cap| CapView { cap_units: cap, available_units: args.left.unwrap_or(cap).min(cap), hard: true, carved: false });
        let stated = self.state(&plan, &args.unit, &LineTerms { cap, spendable: args.left })?;
        let from_prior = if stated.expected.basis == SpendBasis::Prior { stated.agent_count } else { 0 };
        done(
            &ForecastSeen {
                plan: plan.plan,
                runs: stated.agent_count,
                tasks: stated.task_count,
                expected_units: stated.expected.units,
                from_prior,
                unpriced: u64::try_from(stated.unpriced_parts.len()).unwrap_or(u64::MAX),
                cap: args.cap,
                left: args.left,
                wide: stated.width_check.is_some(),
                short: stated.over_available,
            },
            Batch::new(),
        )
    }

    /// `plan.launch`: the planner's own act at the plan's place, after the apply.
    pub fn launch(&self, args: LaunchArgs) -> Result<Answer, Refusal> {
        let plan = self.load_plan(args.plan)?;
        self.planner_at_the_plans_place(&plan)?;
        let tasks = self.applied(&plan).ok_or_else(|| refuse(words::PLAN_NOT_APPLIED, "the plan's tasks are not made yet: apply it first"))?;
        let stated = self.state(&plan, crate::forecast::UNIT_TOKENS, &LineTerms { cap: None, spendable: None })?;
        let mut children: Vec<ChildSeen> = Vec::new();
        for (spec, task) in plan.record.specs.iter().zip(&tasks) {
            let Some(definition) = spec.definition else { continue };
            let id = Id::of(purposes::CHILD, &[&plan.plan.to_stored(), spec.key.as_bytes()]);
            let prompt = task_key(*task);
            let spawn = forms::dispatch::SpawnArgs { definition, version: None, need: args.need.clone(), prompt: prompt.clone(), narrowing: None, id: Some(id) };
            // The request is made from the plan and the task: a held spawn names both rows.
            let child = match self.nested::<_, forms::dispatch::Spawned>(&leans_on::DISPATCH_SPAWN, &spawn, vec![plan.key.clone(), prompt])? {
                Nested::Done(spawned) => spawned.child,
                Nested::Held(held) => return Ok(Answer::waiting_on(held)),
                // The child stands and its answer is not at hand: its id is the published fingerprint of the asker and the id asked.
                Nested::DoneBefore => Id::of(PURPOSE_DISPATCH_RUN, &[&self.me().to_stored(), &id.to_stored()]),
            };
            children.push(ChildSeen { task: *task, child });
        }
        let launch = Id::of(purposes::LAUNCH, &[&plan.plan.to_stored(), &self.cx.act.to_stored()]);
        let wide = stated.width_check.is_some();
        let row = LaunchRow { plan: plan.plan, launch, children: children.clone(), expected_units: stated.expected.units, wide };
        let draft = self.draft(launch_key(plan.plan, launch), &kinds::LAUNCH, plan.place, &row)?;
        let batch = self.core.memory().put_table_row(self.view, self.kind(&kinds::LAUNCH), &self.writer(), draft, std::slice::from_ref(&plan.key))?;
        Ok(done(&Launched { launch, children, wide }, batch)?.ending_in(receipts::LAUNCHED))
    }
}
