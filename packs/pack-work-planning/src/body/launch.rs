//! The forecast and the launch: `plan.forecast`, `plan.launch.open`, `plan.launch`. The forecast is a quote; the
//! launch holds no money (each child's paid call carries its own), writes its own row first, then starts one child for each task that names an agent
//! definition and waits on nothing without a result, through `dispatch.spawn`, each under an id made from the plan
//! and the task's local key, so the same launch sent again starts nothing twice.

use super::plan::{Loaded, launch_children_key, launch_key, task_key};
use super::{Act, Nested, done};
use crate::forecast::{AgentNode, CapView, Forecast, ForecastItem, LineTerms, state_forecast};
use crate::forms::{
    self, ChildSeen, ForecastArgs, ForecastSeen, LaunchArgs, LaunchRow, Launched, PlanRef,
};
use crate::spend::{ExpectedSpend, SpendBasis};
use crate::{keys, kinds, leans_on, purposes, receipts, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::Batch;

pub(super) fn launch_id(plan: Id) -> Id {
    Id::of(purposes::LAUNCH, &[&plan.to_stored()])
}

impl Act<'_> {
    /// The forecast of a launch of this plan: one run for each task that names a definition, one task for each
    /// other. No receipt of like work is read yet, so every run is stated at the labelled prior.
    /// The key `plan.wide_above` counts runs: a launch is wide when it would start more children than the key says.
    /// (The ported statement's own width mark counts every item of the work, a task that starts no child too.)
    fn wide(&self, stated: &Forecast) -> bool {
        stated.agent_count > u64::try_from(self.setting(&keys::WIDE_ABOVE)).unwrap_or(0)
    }

    fn state(&self, plan: &Loaded, unit: &str, terms: &LineTerms) -> Result<Forecast, Refusal> {
        let items: Vec<ForecastItem> = plan
            .record
            .specs
            .iter()
            .map(|spec| match spec.definition {
                Some(definition) => ForecastItem::Agent {
                    nodes: vec![AgentNode {
                        definition_ref: definition.to_hex(),
                        leaf: None,
                        expected: ExpectedSpend::prior(),
                    }],
                },
                None => ForecastItem::Task {
                    assignee: spec.assignee.map(|assignee| assignee.to_hex()),
                },
            })
            .collect();
        let wide_above = u64::try_from(self.setting(&keys::WIDE_ABOVE)).unwrap_or(0);
        state_forecast(&items, unit, terms, wide_above, self.cx.at.0).map_err(|_| {
            Refusal::new(
                words::INPUT_TOO_LARGE,
                format!(
                    "the forecast has more than {} parts",
                    crate::forecast::FORECAST_PARTS_MAX
                ),
            )
        })
    }

    /// `plan.forecast`: the runs, the tasks, the expected spend, the part with no price, the cap and what is left
    /// as the caller read them from the line. A quote: it refuses nothing and holds nothing.
    pub fn forecast(&self, args: ForecastArgs) -> Result<Answer, Refusal> {
        let plan = self.load_plan(args.plan)?;
        self.fits("the unit's name", args.unit.len(), &keys::REF_BYTES_MAX)?;
        let cap = args.cap.map(|cap| CapView {
            cap_units: cap,
            available_units: args.left.unwrap_or(cap).min(cap),
            hard: true,
            carved: false,
        });
        let stated = self.state(
            &plan,
            &args.unit,
            &LineTerms {
                cap,
                spendable: args.left,
            },
        )?;
        let from_prior = if stated.expected.basis == SpendBasis::Prior {
            stated.agent_count
        } else {
            0
        };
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
                wide: self.wide(&stated),
                short: stated.over_available,
            },
            Batch::new(),
        )
    }

    /// The launch starts what was reviewed, or nothing. A spawn carries a definition, a need and a prompt: a cut
    /// whose choices hold more (models, a team's shape and width) cannot be started as reviewed yet, and a cut
    /// that froze no need has none to start a child for. The forecast is a quote and stops nothing: what the cut
    /// asked for the whole plan (`budget_ask`) is no second cap, and nothing but the cap of its line stops a launch.
    fn as_reviewed<'p>(&self, plan: &'p Loaded) -> Result<(&'p Name, Forecast), Refusal> {
        let not = |why: &str| {
            Refusal::new(
                words::LAUNCH_NOT_AS_REVIEWED,
                format!("the launch would not start what was reviewed: {why}"),
            )
        };
        let choices = &plan.record.choices;
        if !(choices.shape.trim().is_empty() || choices.shape.trim().eq_ignore_ascii_case("solo"))
            || choices.width > 1
        {
            return Err(not(
                "the cut chose a team's shape, and a launch starts no team yet",
            ));
        }
        if !choices.models.is_empty() {
            return Err(not("the cut chose models, and a spawn carries none yet"));
        }
        let need = plan
            .record
            .need
            .as_ref()
            .ok_or_else(|| not("the cut froze no need for its children"))?;
        Ok((
            need,
            self.state(
                plan,
                crate::forecast::UNIT_TOKENS,
                &LineTerms {
                    cap: None,
                    spendable: None,
                },
            )?,
        ))
    }

    /// `plan.launch.open`: the first half of a launch, the launch's own row. `plan.launch` calls it before it
    /// starts a child, as an act of its own that lands by itself: no child stands before the row that says the
    /// plan was launched, by whom, when and at what forecast. A plan has one launch: opened again, it answers.
    /// Only `plan.launch` calls it (the one call of this verb in the pack's body, with the launch's own plan): a
    /// call no body of this pack made is refused, so the row never stands for a launch that did not run.
    pub fn launch_open(&self, args: PlanRef) -> Result<Answer, Refusal> {
        if self.core.calling_pack() != Some(crate::PACK) {
            return Err(Refusal::new(
                words::NOT_INSIDE_A_LAUNCH,
                "the launch's own row is written inside plan.launch: launch the plan",
            ));
        }
        let plan = self.load_plan(args.plan)?;
        self.launcher_at_the_plans_place(&plan)?;
        self.applied(&plan).ok_or_else(|| {
            Refusal::new(
                words::PLAN_NOT_APPLIED,
                "the plan's tasks are not made yet: apply it first",
            )
        })?;
        let launch = launch_id(plan.plan);
        let key = launch_key(plan.plan, launch);
        let opened = |wide: bool| Launched {
            launch,
            children: Vec::new(),
            wide,
            waiting: 0,
            withheld: 0,
            plan: plan.plan,
        };
        if let Some(stands) = self
            .view
            .get(&key)
            .and_then(|row| row.read_in_form::<LaunchRow>().ok())
        {
            return done(&opened(stands.wide), Batch::new());
        }
        let (_, stated) = self.as_reviewed(&plan)?;
        let wide = self.wide(&stated);
        let row = LaunchRow {
            plan: plan.plan,
            launch,
            children: Vec::new(),
            expected_units: stated.expected.units,
            wide,
        };
        let batch = self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::LAUNCH),
            &self.writer(),
            self.draft(key, &kinds::LAUNCH, plan.place, &row)?,
            std::slice::from_ref(&plan.key),
        )?;
        Ok(done(&opened(wide), batch)?.ending_in(receipts::LAUNCHED))
    }

    /// `plan.launch`: an act at the plan's place, after the apply, of whoever the Gate lets launch; once opened,
    /// of the one who opened it. It opens the launch (its own
    /// row first), then starts each child that is not started and whose task waits on nothing without a result;
    /// sent again, it starts the children whose waits are done since. A child that stands is not started again.
    pub fn launch(&self, args: LaunchArgs) -> Result<Answer, Refusal> {
        let plan = self.load_plan(args.plan)?;
        self.launcher_at_the_plans_place(&plan)?;
        let tasks = self.applied(&plan).ok_or_else(|| {
            Refusal::new(
                words::PLAN_NOT_APPLIED,
                "the plan's tasks are not made yet: apply it first",
            )
        })?;
        // The need is the one the cut froze: the caller's is compared with it, never taken in its place.
        let (need, stated) = self.as_reviewed(&plan)?;
        if need != &args.need {
            return Err(Refusal::new(
                words::LAUNCH_NOT_AS_REVIEWED,
                format!(
                    "the launch names the need {} and the cut froze {need}",
                    args.need
                ),
            ));
        }
        let opened = match self.nested::<_, Launched>(
            &verbs::LAUNCH_OPEN,
            &PlanRef { plan: plan.plan },
            vec![plan.key.clone()],
        )? {
            Nested::Done(opened) => opened,
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::DoneBefore => {
                return Err(Refusal::new(
                    words::TASK_NOT_AT_HAND,
                    "the launch was opened before and its answer is withheld",
                ));
            }
        };
        let started = self.started(&plan);
        let (mut children, mut new, mut waiting, mut withheld) =
            (Vec::new(), Vec::new(), 0u32, 0u32);
        for (spec, task) in plan.record.specs.iter().zip(&tasks) {
            let Some(definition) = spec.definition else {
                continue;
            };
            if let Some(child) = started.get(task) {
                children.push(ChildSeen {
                    task: *task,
                    child: *child,
                });
                continue;
            }
            // A step starts only when the steps it waits on are done: the tasks pack's own read says when.
            if !spec.waits_on.is_empty() {
                match self.task_seen(*task)? {
                    Nested::Done(seen) if seen.ready => {}
                    Nested::Held(held) => return Ok(Answer::waiting_on(held)),
                    _ => {
                        waiting += 1;
                        continue;
                    }
                }
            }
            let id = Id::of(
                purposes::CHILD,
                &[&plan.plan.to_stored(), spec.key.as_bytes()],
            );
            let prompt = task_key(*task);
            let spawn = forms::dispatch::SpawnArgs {
                definition,
                version: None,
                need: need.clone(),
                prompt: prompt.clone(),
                narrowing: None,
                id: Some(id),
            };
            // The request is made from the plan and the task: a held spawn names both rows.
            match self.nested::<_, forms::dispatch::Spawned>(
                &leans_on::DISPATCH_SPAWN,
                &spawn,
                vec![plan.key.clone(), prompt],
            )? {
                Nested::Done(spawned) => {
                    children.push(ChildSeen {
                        task: *task,
                        child: spawned.child,
                    });
                    new.push(ChildSeen {
                        task: *task,
                        child: spawned.child,
                    });
                }
                Nested::Held(held) => return Ok(Answer::waiting_on(held)),
                // The child stands and the Gate keeps its answer back: its id is neither told nor written into a
                // row the plan's readers see. The launch sent again asks for it anew.
                Nested::DoneBefore => withheld += 1,
            }
        }
        let batch = if new.is_empty() {
            Batch::new()
        } else {
            let row = LaunchRow {
                plan: plan.plan,
                launch: opened.launch,
                children: new,
                expected_units: 0,
                wide: opened.wide,
            };
            let draft = self.draft(
                launch_children_key(plan.plan, opened.launch, self.cx.act),
                &kinds::LAUNCH,
                plan.place,
                &row,
            )?;
            let batch = self.core.memory().put_table_row(
                self.view,
                self.kind(&kinds::LAUNCH),
                &self.writer(),
                draft,
                std::slice::from_ref(&plan.key),
            )?;
            super::run_fact::launched(self.core, &plan, &opened, &row, &stated);
            batch
        };
        Ok(done(
            &Launched {
                launch: opened.launch,
                children,
                wide: opened.wide,
                waiting,
                withheld,
                plan: plan.plan,
            },
            batch,
        )?
        .ending_in(receipts::LAUNCHED))
    }
}
