//! The forecast and the launch: `plan.forecast`, `plan.launch.open`, `plan.launch`. The forecast is a quote; the
//! launch holds no money (each child's paid call carries its own), writes its own row first, then starts one child for each task that names an agent
//! definition, or one for each member of the team a cut chose for a task, where the task waits on nothing without a
//! result, through `dispatch.spawn`, each under an id made from the plan and the task's local key, so the same launch
//! sent again starts nothing twice.

use super::plan::{
    Children, Loaded, Starts, child_seen, launch_children_key, launch_key, task_key,
};
use super::team::team_id;
use super::{Act, Nested, done};
use crate::forecast::{AgentNode, CapView, Forecast, ForecastItem, LineTerms, state_forecast};
use crate::forms::agentdef::{
    DefinitionSeen, Edit, Entry as Block, MadeAs, MadeSeen, Patch, VersionRef,
};
use crate::forms::dispatch::{ForkArgs, SpawnArgs, SpawnInput, Spawned};
use crate::forms::{
    ForecastArgs, ForecastSeen, LaunchArgs, LaunchRow, Launched, PlanRef, Started, TaskSpec,
    TeamStartArgs,
};
use crate::spend::{ExpectedSpend, SpendBasis};
use crate::team_shape::{CoordinationPattern, TeamShape};
use crate::{keys, kinds, leans_on, purposes, receipts, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, HeldAct};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

pub(super) fn launch_id(plan: Id) -> Id {
    Id::of(purposes::LAUNCH, &[&plan.to_stored()])
}

/// The refusal of a launch that would start other than what was reviewed.
fn not_as_reviewed(why: &str) -> Refusal {
    Refusal::new(
        words::LAUNCH_NOT_AS_REVIEWED,
        format!("the launch would not start what was reviewed: {why}"),
    )
}

/// The models a start of this definition can choose among: all it names where our own loop runs the child, and at any
/// other seat the first, which that seat runs whatever the start says.
fn models_of(seen: &DefinitionSeen) -> &[String] {
    let ours = |seat: &Name| *seat == leans_on::LOOP;
    match seen.fields.models.as_slice() {
        [first, ..] if !seen.fields.seat.as_ref().is_none_or(ours) => std::slice::from_ref(first),
        models => models,
    }
}

/// Whether a child of the task `key` can run on the model chosen for it.
fn can_run_on(key: &str, model: Option<&str>, seen: &DefinitionSeen) -> Result<(), Refusal> {
    let list = models_of(seen);
    match model {
        Some(model) if !list.iter().any(|own| own == model) => Err(not_as_reviewed(&format!(
            "the task {key:?} is to run on the model {model:?}, and a child of its definition {} ({:?}) can run on {list:?}",
            seen.made.definition.to_hex(),
            seen.fields.name
        ))),
        _ => Ok(()),
    }
}

/// The agent admitted from the version of a definition that was read, of all that were made from the definition: a
/// member of the team on the task `key`.
fn admitted_as(key: &str, seen: &DefinitionSeen, of: &[MadeSeen]) -> Result<Id, Refusal> {
    let DefinitionSeen { made, fields, .. } = seen;
    let admitted = of
        .iter()
        .find(|agent| agent.from == *made && agent.made_as == MadeAs::Resident);
    admitted.map(|agent| agent.made).ok_or_else(|| {
        not_as_reviewed(&format!(
            "the task {key:?} is for a team, and nobody admitted version {} of its member {} ({:?})",
            made.version,
            made.definition.to_hex(),
            fields.name
        ))
    })
}

/// The start of one child. With nothing chosen for its task it is the plain start of its definition. Else it starts from
/// exactly the version it names, with a change of this one start: the model takes the place of the definition's list, and
/// what the member of a team is told of it stands beside its instructions.
fn start_of(plain: SpawnArgs, model: Option<&str>, told: Option<String>) -> SpawnInput {
    if model.is_none() && told.is_none() {
        return SpawnInput::Legacy(plain);
    }
    let block = |text| {
        Edit::Add(Block {
            id: kinds::TEAM.to_string(),
            parent: None,
            key: kinds::TEAM.to_string(),
            labels: Vec::new(),
            text: Some(text),
        })
    };
    let change = Patch {
        pin: true,
        edits: told.map(block).into_iter().collect(),
        models: model.map(|model| vec![model.to_owned()]),
        ..Patch::default()
    };
    SpawnInput::Fork {
        anchor: Some((plain.definition, plain.version)),
        args: ForkArgs {
            kind: "solo".to_owned(),
            template: None,
            one_shot: Some(change),
            need: plain.need,
            prompt: plain.prompt,
            narrowing: plain.narrowing,
            id: plain.id,
        },
    }
}

impl Act<'_> {
    /// The forecast of a launch of this plan: one run for each task that names a definition, one for each member of a
    /// team, one task for each other. No receipt of like work is read yet, so every run is stated at the labelled prior.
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
            .zip(plan.starts())
            .map(|(spec, starts)| match starts.definitions {
                [] => ForecastItem::Task {
                    assignee: spec.assignee.map(|assignee| assignee.to_hex()),
                },
                definitions => ForecastItem::Agent {
                    nodes: definitions
                        .iter()
                        .map(|definition| AgentNode {
                            definition_ref: definition.to_hex(),
                            leaf: None,
                            expected: ExpectedSpend::prior(),
                        })
                        .collect(),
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

    /// The launch starts what was reviewed, or nothing. A spawn carries a definition, a need, a prompt and the model
    /// chosen for its task, and a team starts for the task it was chosen for: a cut that chose models or a team for
    /// the plan as a whole says neither which task nor which members, one that chose a market names no referee, and a
    /// cut that froze no need has none to start a child for. The forecast is a quote and stops nothing: what the cut
    /// asked for the whole plan (`budget_ask`) is no second cap, and nothing but the cap of its line stops a launch.
    fn as_reviewed<'p>(&self, plan: &'p Loaded) -> Result<(&'p Name, Forecast), Refusal> {
        let choices = &plan.record.choices;
        if !(choices.shape.trim().is_empty() || choices.shape.trim().eq_ignore_ascii_case("solo"))
            || choices.width > 1
        {
            return Err(not_as_reviewed(
                "the cut chose a team's shape for the plan as a whole: a team is chosen for a task, with its members",
            ));
        }
        if !choices.models.is_empty() {
            return Err(not_as_reviewed(
                "the cut chose models for the plan as a whole: a model is chosen for a task",
            ));
        }
        let market = |starts: &Starts| {
            let team = starts.team.map(|team| team.pattern);
            team == Some(CoordinationPattern::Market)
        };
        if plan.starts().iter().any(market) {
            return Err(not_as_reviewed(
                "the cut chose a market for a task and names no referee: start it with plan.team.start",
            ));
        }
        let need = plan
            .record
            .need
            .as_ref()
            .ok_or_else(|| not_as_reviewed("the cut froze no need for its children"))?;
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

    /// What the cut chose for single tasks, made ready before any child starts: each definition is read once and can run
    /// on the model chosen of it, and each team stands on its task. Answers the versions that were read, which the
    /// children start from, and the rows of the teams.
    fn chosen_stands(
        &self,
        plan: &Loaded,
        tasks: &[Id],
    ) -> Result<Nested<(Vec<VersionRef>, Batch)>, Refusal> {
        let mut read: BTreeMap<Id, DefinitionSeen> = BTreeMap::new();
        let mut teams = Batch::new();
        let each = plan.record.specs.iter().zip(plan.starts()).zip(tasks);
        for ((spec, starts), task) in each.filter(|((_, starts), _)| starts.are_chosen()) {
            for &definition in starts.definitions {
                let seen = match read.entry(definition) {
                    Entry::Occupied(seen) => seen.into_mut(),
                    Entry::Vacant(open) => match self.definition_seen(definition)? {
                        Nested::Done(seen) => open.insert(seen),
                        other => return Ok(other.unanswered()),
                    },
                };
                can_run_on(&spec.key, starts.model, seen)?;
            }
            match self.team_stands(&spec.key, *task, &starts, &read)? {
                Nested::Done(rows) => teams = teams.and(rows),
                other => return Ok(other.unanswered()),
            }
        }
        let versions = read.into_values().map(|seen| seen.made).collect();
        Ok(Nested::Done((versions, teams)))
    }

    /// The rows of a task's team, as `plan.team.start` writes them: the launcher leads it, and its members are the agents
    /// admitted from the versions that were read. A task of one child has none. No call of that verb is made (the pack's
    /// own Grant does not name it): the power to launch covers the teams a cut chose.
    fn team_stands(
        &self,
        key: &str,
        task: Id,
        starts: &Starts<'_>,
        read: &BTreeMap<Id, DefinitionSeen>,
    ) -> Result<Nested<Batch>, Refusal> {
        let Some(team) = starts.team else {
            return Ok(Nested::Done(Batch::new()));
        };
        let mut members = Vec::new();
        for seen in starts.definitions.iter().filter_map(|id| read.get(id)) {
            match self.made_from(seen.made.definition)? {
                Nested::Done(of) => members.push(admitted_as(key, seen, &of)?),
                other => return Ok(other.unanswered()),
            }
        }
        let started = self.team_start(TeamStartArgs {
            task,
            pattern: team.pattern.as_str().to_owned(),
            lead_run: None,
            members,
            referee: None,
        })?;
        Ok(match started.waits_on {
            Some(held) => Nested::Held(held),
            None => Nested::Done(started.batch),
        })
    }

    /// `plan.launch.open`: the first half of a launch, the launch's own row. `plan.launch` calls it before it
    /// starts a child, as an act of its own that lands by itself: no child stands before the row that says the
    /// plan was launched, by whom, when and at what forecast. The teams of the cut's tasks stand beside it, and it keeps
    /// the versions that the children of a chosen model or team start from. A plan has one launch: opened again, it answers.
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
        let tasks = self.applied(&plan).ok_or_else(|| {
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
            started: Vec::new(),
        };
        if let Some(stands) = self
            .view
            .get(&key)
            .and_then(|row| row.read_in_form::<LaunchRow>().ok())
        {
            return done(&opened(stands.wide), Batch::new());
        }
        let (_, stated) = self.as_reviewed(&plan)?;
        let (versions, teams) = match self.chosen_stands(&plan, &tasks)? {
            Nested::Done(stands) => stands,
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::DoneBefore => {
                return Err(Refusal::new(
                    words::TASK_NOT_AT_HAND,
                    "a definition or a task that the launch is opened from was read and its answer is withheld",
                ));
            }
        };
        let wide = self.wide(&stated);
        let row = LaunchRow {
            plan: plan.plan,
            launch,
            children: Vec::new(),
            expected_units: stated.expected.units,
            wide,
            versions,
        };
        let batch = self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::LAUNCH),
            &self.writer(),
            self.draft(key, &kinds::LAUNCH, plan.place, &row)?,
            std::slice::from_ref(&plan.key),
        )?;
        Ok(done(&opened(wide), batch.and(teams))?.ending_in(receipts::LAUNCHED))
    }

    /// Starts one child of a task through `dispatch.spawn`, from this version of a definition (`None`: the newest), alone
    /// or as a member of the task's team.
    fn start_child(
        &self,
        plan: &Loaded,
        need: &Name,
        (spec, task): (&TaskSpec, Id),
        starts: &Starts<'_>,
        (definition, version): (Id, Option<u32>),
    ) -> Result<Nested<Started>, Refusal> {
        let shape = starts.team.unwrap_or(TeamShape::SOLO).token();
        let team = starts.team.map(|_| team_id(task, self.me()));
        let (of, member) = (plan.plan.to_stored(), definition.to_stored());
        let mut id = vec![of.as_slice(), spec.key.as_bytes()];
        id.extend(team.map(|_| member.as_slice()));
        let prompt = task_key(task);
        let plain = SpawnArgs {
            definition,
            version,
            need: need.clone(),
            prompt: prompt.clone(),
            narrowing: None,
            id: Some(Id::of(purposes::CHILD, &id)),
        };
        let told = team.map(|team| {
            format!(
                "You are a member of the team {} on the task {}, in the shape {shape}: plan.team.* take both ids.",
                team.to_hex(),
                task.to_hex()
            )
        });
        // The request is made from the plan and the task: a held spawn names both rows.
        let spawned: Nested<Spawned> = self.nested(
            &leans_on::DISPATCH_SPAWN,
            &start_of(plain, starts.model, told),
            vec![plan.key.clone(), prompt],
        )?;
        Ok(match spawned {
            Nested::Done(spawned) => Nested::Done(Started {
                task,
                child: spawned.child,
                definition: Some(definition),
                version,
                model: starts.model.map(str::to_owned),
                shape,
                team,
            }),
            other => other.unanswered(),
        })
    }

    /// Tells the version of each child that this act started plainly: such a start names none and takes the newest. That
    /// one is read once every start is made: an inner act is known by its place among the calls of its act, and the
    /// starts keep the places they always had. `Some`: a read is held and the act waits on it.
    fn tell_versions(&self, children: &mut [(Started, bool)]) -> Option<HeldAct> {
        let mut newest: BTreeMap<Id, Option<u32>> = BTreeMap::new();
        for (child, new) in children {
            let (true, None, Some(definition)) = (*new, child.version, child.definition) else {
                continue;
            };
            child.version = match newest.entry(definition) {
                Entry::Occupied(version) => *version.get(),
                Entry::Vacant(open) => *open.insert(match self.definition_seen(definition) {
                    Ok(Nested::Done(seen)) => Some(seen.made.version),
                    Ok(Nested::Held(held)) => return Some(held),
                    Ok(Nested::DoneBefore) | Err(_) => None,
                }),
            };
        }
        None
    }

    /// `plan.launch`: an act at the plan's place, after the apply, of whoever the Gate lets launch; once opened,
    /// of the one who opened it. It opens the launch (its own
    /// row first), then starts each child that is not started and whose task waits on nothing without a result;
    /// sent again, it starts the children whose waits are done since. A child that stands is not started again.
    /// A task the cut chose a team for has a child for each member. Its answer says what each child is.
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
        // The launch's own row is made from the plan, and the row of each team from its task.
        let starts = plan.starts();
        let teams = tasks.iter().zip(&starts);
        let teams = teams.filter(|(_, starts)| starts.team.is_some());
        let teams = teams.map(|(task, _)| task_key(*task));
        let binds: Vec<RowKey> = std::iter::once(plan.key.clone()).chain(teams).collect();
        let opened = match self.nested::<_, Launched>(
            &verbs::LAUNCH_OPEN,
            &PlanRef { plan: plan.plan },
            binds,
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
        let rows = self.launches(&plan);
        let stands = Children::of(&rows);
        let fixed = rows.iter().flat_map(|(row, _, _)| &row.versions);
        let fixed: BTreeMap<Id, u32> = fixed.map(|made| (made.definition, made.version)).collect();
        // Every child in the order of the plan's specs, and whether this act started it.
        let mut children: Vec<(Started, bool)> = Vec::new();
        let (mut waiting, mut withheld) = (0u32, 0u32);
        for ((spec, task), starts) in plan.record.specs.iter().zip(&tasks).zip(&starts) {
            let find = |definition: &Id| stands.find(*task, *definition);
            let before: Vec<Option<Started>> = starts.definitions.iter().map(find).collect();
            // A step starts only when the steps it waits on are done: the tasks pack's own read says when.
            let ready = spec.waits_on.is_empty()
                || before.iter().all(Option::is_some)
                || match self.task_seen(*task)? {
                    Nested::Done(seen) => seen.ready,
                    Nested::Held(held) => return Ok(Answer::waiting_on(held)),
                    Nested::DoneBefore => false,
                };
            for (&definition, before) in starts.definitions.iter().zip(before) {
                if let Some(child) = before {
                    children.push((child, false));
                    continue;
                }
                if !ready {
                    waiting += 1;
                    continue;
                }
                let version = fixed.get(&definition).copied();
                let from = (definition, version.filter(|_| starts.are_chosen()));
                match self.start_child(&plan, need, (spec, *task), starts, from)? {
                    Nested::Done(child) => children.push((child, true)),
                    Nested::Held(held) => return Ok(Answer::waiting_on(held)),
                    // The child stands and the Gate keeps its answer back: its id is neither told nor written into
                    // a row the plan's readers see. The launch sent again asks for it anew.
                    Nested::DoneBefore => withheld += 1,
                }
            }
        }
        if let Some(held) = self.tell_versions(&mut children) {
            return Ok(Answer::waiting_on(held));
        }
        let new = children.iter().filter(|(_, new)| *new);
        let new: Vec<Started> = new.map(|(child, _)| child.clone()).collect();
        let started: Vec<Started> = children.into_iter().map(|(child, _)| child).collect();
        let batch = if new.is_empty() {
            Batch::new()
        } else {
            let row = LaunchRow {
                plan: plan.plan,
                launch: opened.launch,
                children: new,
                expected_units: 0,
                wide: opened.wide,
                versions: Vec::new(),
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
            super::run_fact::launched(self.core, &opened, &row, &stated);
            batch
        };
        Ok(done(
            &Launched {
                launch: opened.launch,
                children: started.iter().map(child_seen).collect(),
                wide: opened.wide,
                waiting,
                withheld,
                plan: plan.plan,
                started,
            },
            batch,
        )?
        .ending_in(receipts::LAUNCHED))
    }
}
