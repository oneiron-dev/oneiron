//! The cut and its tasks: `plan.cut`, `plan.withdraw`, `plan.apply`, `plan.get`. A plan is one record of
//! Memory's, written once; where it stands is read from the rows written from it (a mark, a launch).

use super::workflow::result_read;
use super::{Act, Nested, done, encode};
use crate::cut::{CutRefusal, order_of_a_cut};
use crate::forms::{
    self, Applied, ChildSeen, Cut, CutInput, LaunchRow, LaunchSeen, MarkRow, PlanRecord, PlanRef,
    PlanSeen, PlanState, Started, TaskChoice, TaskSpec, Withdrawn,
};
use crate::team_shape::{CoordinationPattern, TeamShape};
use crate::{ceilings, keys, kinds, leans_on, purposes, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, TABLE_ENTITY, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::{BTreeMap, BTreeSet};

/// The field of a plan's record that holds the cut in its form.
const FIELD_CUT: &str = "cut";
const FIELD_READ_PREVIOUS: &str = "read_previous";

fn cut_fields(record: &PlanRecord, read_previous: bool) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::from([(FIELD_CUT.to_owned(), hex::encode(&encode(record)))]);
    if read_previous {
        fields.insert(FIELD_READ_PREVIOUS.to_owned(), "true".to_owned());
    }
    fields
}

/// A plan as it was cut, with who cut it, when and where.
pub(crate) struct Loaded {
    pub plan: Id,
    pub key: RowKey,
    pub place: Place,
    pub by: Id,
    pub at: Moment,
    pub record: PlanRecord,
    read_previous: bool,
}

/// What a launch starts for one task of a plan.
pub(crate) struct Starts<'p> {
    /// The definition of each child: the task's own, or those of a team's members. Empty: it starts none.
    pub definitions: &'p [Id],
    /// The model the cut chose for them.
    pub model: Option<&'p str>,
    pub team: Option<TeamShape>,
}

impl Starts<'_> {
    /// Whether the cut chose more for the task than its definition.
    pub fn are_chosen(&self) -> bool {
        self.model.is_some() || self.team.is_some()
    }
}

/// The children a plan's launch has started so far, by their task and their definition.
pub(crate) struct Children(BTreeMap<(Id, Option<Id>), Started>);

impl Children {
    pub fn of(rows: &[(LaunchRow, Id, Moment)]) -> Children {
        let children = rows.iter().flat_map(|(row, _, _)| &row.children);
        Children(
            children
                .map(|child| ((child.task, child.definition), child.clone()))
                .collect(),
        )
    }

    /// The child of `definition` on `task`. A row from before the definition was kept holds the one child of a task.
    pub fn find(&self, task: Id, definition: Id) -> Option<Started> {
        let Children(children) = self;
        let stands = children
            .get(&(task, Some(definition)))
            .or_else(|| children.get(&(task, None)))?;
        Some(Started {
            definition: Some(definition),
            ..stands.clone()
        })
    }
}

/// A child by its two ids.
pub(crate) fn child_seen(child: &Started) -> ChildSeen {
    ChildSeen {
        task: child.task,
        child: child.child,
    }
}

impl Loaded {
    /// What a launch starts for each task of the plan, in the order of its specs.
    pub fn starts(&self) -> Vec<Starts<'_>> {
        let chosen: BTreeMap<&str, &TaskChoice> = self
            .record
            .chosen
            .iter()
            .map(|choice| (choice.task.as_str(), choice))
            .collect();
        let starts = self.record.specs.iter().map(|spec| {
            let choice = chosen.get(spec.key.as_str()).copied();
            let shape = choice.and_then(|choice| shape_of(choice.shape.as_deref()?));
            let team = shape.filter(|shape| shape.pattern.is_team());
            Starts {
                definitions: match choice {
                    Some(choice) if team.is_some() => &choice.members,
                    _ => spec.definition.as_slice(),
                },
                model: choice.and_then(|choice| choice.model.as_deref()),
                team,
            }
        });
        starts.collect()
    }

    fn brief(&self, spec: &TaskSpec, waits_on: &[Id]) -> forms::tasks::Brief {
        let read_first = match (self.read_previous, waits_on) {
            (true, [previous]) => vec![result_read(*previous)],
            _ => spec.read_first.clone(),
        };
        forms::tasks::Brief {
            objective: spec.objective.clone(),
            read_first,
            done_means: spec.done_means.clone(),
            ..forms::tasks::Brief::default()
        }
    }
}

/// The key of a plan: its record's.
pub(crate) fn plan_key(plan: Id) -> RowKey {
    record_key(RecordId(plan))
}

/// The key of a row that hangs on a plan: the plan's stored id, `/`, the row's own part.
fn part_key(kind: &core_pack_api::base::register::Name, plan: Id, part: &[u8]) -> RowKey {
    RowKey::new(
        kind.clone(),
        [plan.to_stored().as_slice(), b"/", part].concat(),
    )
}

/// The key of a task of another pack: its entity's.
pub(crate) fn task_key(task: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, task)
}

fn refused(refusal: CutRefusal) -> Refusal {
    match refusal {
        CutRefusal::Empty => Refusal::new(words::INPUT_UNREADABLE, "a cut has at least one task"),
        CutRefusal::OverCeiling { what, ceiling } => Refusal::new(
            words::INPUT_TOO_LARGE,
            format!("{what} are over the ceiling of {ceiling}"),
        ),
        CutRefusal::BadKey(place) => Refusal::new(
            words::INPUT_UNREADABLE,
            format!(
                "task {place} of the cut has a blank key, or one over {} bytes",
                ceilings::KEY_BYTES
            ),
        ),
        CutRefusal::KeyTwice(key) => Refusal::new(
            words::UNKNOWN_KEY,
            format!("two tasks of the cut have the key {key:?}: a key names one task"),
        ),
        // A task that waits on itself is a ring of one.
        CutRefusal::WaitsOnItself(key) => {
            Refusal::new(words::CYCLE, format!("the task {key:?} waits on itself"))
        }
        CutRefusal::KeyRepeated { of, waits_on } => Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the task {of:?} names {waits_on:?} twice in what it waits on"),
        ),
        CutRefusal::UnknownKey { of, waits_on } => Refusal::new(
            words::UNKNOWN_KEY,
            format!("the task {of:?} waits on {waits_on:?}, and no task of the cut has that key"),
        ),
        CutRefusal::Ring(key) => Refusal::new(
            words::CYCLE,
            format!("the tasks of the cut wait on each other in a ring through {key:?}"),
        ),
    }
}

/// A shape from its token: `solo` or a blank one, or a team's pattern, `:` and its width.
fn shape_of(token: &str) -> Option<TeamShape> {
    if token.trim().is_empty() {
        return Some(TeamShape::SOLO);
    }
    let (pattern, width) = match token.split_once(':') {
        Some((pattern, width)) => (pattern, width.parse::<u32>().ok()?),
        None => (token, 1),
    };
    let pattern = CoordinationPattern::from_token(pattern)?;
    // A token reads back to itself: solo carries no width, a team always does.
    (TeamShape { pattern, width }.token() == token.trim().to_ascii_lowercase())
        .then_some(TeamShape { pattern, width })
}

fn order(specs: &[TaskSpec]) -> Result<Vec<usize>, Refusal> {
    let pairs: Vec<(&str, &[String])> = specs
        .iter()
        .map(|spec| (spec.key.as_str(), spec.waits_on.as_slice()))
        .collect();
    order_of_a_cut(&pairs).map_err(refused)
}

/// What a cut chose for single tasks holds together: each choice is for one task of the cut, once; a team has a shape it
/// can run and as many members as the shape is wide, each another definition, in place of the task's own; a model has a
/// child to run on it. Whether a definition may use the model is asked at the launch, of the version that is started.
fn check_chosen(specs: &[TaskSpec], chosen: &[TaskChoice]) -> Result<(), Refusal> {
    let mut open: BTreeMap<&str, &TaskSpec> =
        specs.iter().map(|spec| (spec.key.as_str(), spec)).collect();
    for choice in chosen {
        let task = &choice.task;
        let spec = open.remove(task.as_str()).ok_or_else(|| {
            Refusal::new(
                words::UNKNOWN_KEY,
                format!("the cut chooses for {task:?}, and no task of it has that key, or it chose for that task before"),
            )
        })?;
        let malformed =
            |why: String| Refusal::new(words::TEAM_MALFORMED, format!("the task {task:?}: {why}"));
        let token = choice.shape.as_deref().unwrap_or_default();
        let shape = shape_of(token)
            .filter(|shape| shape.pattern.admits_width(shape.width))
            .ok_or_else(|| malformed(format!("{token:?} is no shape a team can run")))?;
        let members = choice.members.iter().collect::<BTreeSet<_>>().len();
        if shape.pattern.is_team() {
            if u32::try_from(members) != Ok(shape.width) || members != choice.members.len() {
                return Err(malformed(format!(
                    "the shape {token:?} takes {} members, each another definition, and the cut names {}",
                    shape.width,
                    choice.members.len()
                )));
            }
            if spec.definition.is_some() {
                return Err(malformed(
                    "a team runs it in place of a definition's child, and it names a definition too".into(),
                ));
            }
        } else if members > 0 {
            return Err(malformed("it names members and no team's shape".into()));
        } else if choice.model.is_some() && spec.definition.is_none() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "the cut chooses a model for the task {task:?}, which names no definition to run on it"
                ),
            ));
        }
    }
    Ok(())
}

impl Act<'_> {
    fn check_spec(&self, spec: &TaskSpec, read_previous: bool) -> Result<(), Refusal> {
        if spec.line.trim().is_empty() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the task {:?} has no line", spec.key),
            ));
        }
        self.fits("a task's line", spec.line.len(), &keys::LINE_BYTES_MAX)?;
        let brief_bytes =
            spec.objective.len() + spec.done_means.iter().map(String::len).sum::<usize>();
        self.fits("a task's brief", brief_bytes, &keys::BRIEF_BYTES_MAX)?;
        let (reads, read_bytes) = match (read_previous, spec.waits_on.as_slice()) {
            // All Ids have the same hex length. Measure only; no task id is known at cut.
            (true, [_]) => (1, result_read(self.cx.act).len()),
            _ => (
                spec.read_first.len(),
                spec.read_first.iter().map(String::len).sum(),
            ),
        };
        self.fits("a task's list to read first", reads, &keys::READ_FIRST_MAX)?;
        self.fits(
            "a task's references to read first",
            read_bytes,
            &keys::BRIEF_BYTES_MAX,
        )
    }

    /// `plan.cut`: checks the cut and stores it as one record at the call's place. Nothing else is written.
    pub fn cut(&self, args: CutInput) -> Result<Answer, Refusal> {
        if args.title.trim().is_empty() {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a plan has a title"));
        }
        self.fits("the plan's title", args.title.len(), &keys::LINE_BYTES_MAX)?;
        self.under(
            "the rows a cut is written from",
            args.written_from.len(),
            ceilings::SOURCES,
        )?;
        order(&args.specs)?;
        check_chosen(&args.specs, &args.chosen)?;
        // The choices the cut was made with hold together: a shape that reads back, at a width it admits.
        self.fits(
            "the models of a plan's choices",
            args.choices.models.len(),
            &keys::SHAPE_MODELS_MAX,
        )?;
        let shape = shape_of(&args.choices.shape);
        if !shape.is_some_and(|shape| {
            shape.width == args.choices.width.max(1) && shape.pattern.admits_width(shape.width)
        }) {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "the shape {:?} at the width {} is no shape a team can run",
                    args.choices.shape, args.choices.width
                ),
            ));
        }
        // Only workflow.run nests a cut. Keep its rule on the plan so a retried apply
        // gets the same briefs even when called directly. A chain alone is not a workflow.
        let read_previous = self.core.calling_pack() == Some(crate::PACK);
        for spec in &args.specs {
            self.check_spec(spec, read_previous)?;
        }
        // The goal is a task the caller is shown at this place; the plan is written from it and goes with it.
        let mut written_from = args.written_from.clone();
        if let Some(goal) = args.goal {
            if let Some(held) = self.task_stands(goal)? {
                return Ok(Answer::waiting_on(held));
            }
            written_from.insert(0, task_key(goal));
        }
        // A plan cut at a project is written from the project's own row too: it goes with the project's erase.
        if let Axis::One(project) = self.cx.place.project {
            let key = RowKey::by_id(TABLE_ENTITY, project);
            if self.view.get(&key).is_some() {
                written_from.push(key);
            }
        }
        written_from.sort();
        written_from.dedup();
        let writer = self.writer();
        let source = match writer.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let tasks = u32::try_from(args.specs.len()).unwrap_or(u32::MAX);
        let record = PlanRecord {
            title: args.title,
            goal: args.goal,
            role: args.role,
            specs: args.specs,
            choices: args.choices,
            budget_ask: args.budget_ask,
            need: args.need,
            chosen: args.chosen,
        };
        // The text a person reads; the form the pack reads back is beside it, in the same record.
        let text = std::iter::once(record.title.clone())
            .chain(
                record
                    .specs
                    .iter()
                    .map(|spec| format!("- {}: {}", spec.key, spec.line)),
            )
            .collect::<Vec<_>>()
            .join("\n");
        let new = NewRecord {
            place: self.cx.place,
            text,
            fields: cut_fields(&record, read_previous),
            source,
            level: level::PRIVATE,
            written_from,
            // One plan for each act: the plan's id is made from who cut it and by which act, never from its words.
            origin: Id::of(
                purposes::PLAN,
                &[&self.me().to_stored(), &self.cx.act.to_stored()],
            )
            .to_stored()
            .to_vec(),
            occurred: None,
        };
        let (RecordId(plan), batch) =
            self.core
                .memory()
                .put_record(self.view, self.kind(&kinds::PLAN), &writer, new)?;
        Ok(done(&Cut { plan, tasks }, batch)?.ending_in(receipts::CUT))
    }

    /// Reads one plan inside the call's place. A plan that is not there, is outside the place or is not shown to
    /// this act's reader answers as one that does not exist.
    pub(crate) fn load_plan(&self, plan: Id) -> Result<Loaded, Refusal> {
        let key = plan_key(plan);
        let row = self
            .core
            .memory()
            .read_row(self.view, &key)
            .filter(|row| row.kind == kinds::PLAN && row.place.is_inside(&self.cx.place))
            .ok_or_else(|| {
                Refusal::new(words::NO_SUCH_PLAN, "no plan with that id at this place")
            })?;
        let unreadable = || {
            Refusal::new(
                words::ROW_UNREADABLE,
                "the plan's record does not read as a cut",
            )
        };
        let body = row.read::<RecordBody>().ok_or_else(unreadable)?;
        let bytes = body
            .fields
            .get(FIELD_CUT)
            .and_then(|text| hex::decode_vec(text))
            .ok_or_else(unreadable)?;
        let record: PlanRecord = postcard::from_bytes(&bytes).map_err(|_| unreadable())?;
        let read_previous = body.fields.contains_key(FIELD_READ_PREVIOUS);
        Ok(Loaded {
            plan,
            key,
            place: row.place,
            by: row.stamp.who,
            at: row.stamp.when,
            record,
            read_previous,
        })
    }

    /// The mark of one state of a plan, when it stands.
    fn mark(&self, plan: &Loaded, state: PlanState) -> Option<MarkRow> {
        let row = self.view.get(&mark_key(plan.plan, state))?;
        row.read_in_form::<MarkRow>()
            .ok()
            .filter(|mark| row.kind == kinds::MARK && mark.plan == plan.plan && mark.state == state)
    }

    /// The tasks an apply made, when the plan was applied.
    pub(crate) fn applied(&self, plan: &Loaded) -> Option<Vec<Id>> {
        self.mark(plan, PlanState::Applied).map(|mark| mark.tasks)
    }

    /// The rows of a plan's launch, in the order of their keys: the row that opened it first, then one row for
    /// each act that started children.
    pub(crate) fn launches(&self, plan: &Loaded) -> Vec<(LaunchRow, Id, Moment)> {
        let prefix = [plan.plan.to_stored().as_slice(), b"/"].concat();
        let mut rows: Vec<_> = self
            .view
            .scan(&kinds::LAUNCH, &prefix)
            .into_iter()
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows.into_iter()
            .filter_map(|(_, row)| {
                let launch = row.read_in_form::<LaunchRow>().ok()?;
                (row.kind == kinds::LAUNCH && launch.plan == plan.plan).then_some((
                    launch,
                    row.stamp.who,
                    row.stamp.when,
                ))
            })
            .collect()
    }

    /// A plan is applied, launched and withdrawn at its own place. WHO may is the Gate's to judge: the verb's
    /// power at that place, never the cut's author as such.
    pub(crate) fn at_the_plans_place(&self, plan: &Loaded) -> Result<(), Refusal> {
        if plan.place != self.cx.place {
            return Err(Refusal::new(
                words::NOT_AT_THE_PLANS_PLACE,
                "the plan stands at a place inside this one: call at the plan's own place, where its tasks are made",
            ));
        }
        Ok(())
    }

    /// Only the one who cut a plan applies it: the tasks' ids are made from the plan's key and their MAKER, so a
    /// second maker would make every task a second time.
    fn planner_at_the_plans_place(&self, plan: &Loaded) -> Result<(), Refusal> {
        if plan.by != self.me() {
            return Err(Refusal::new(
                words::NOT_THE_PLANNER,
                "the plan was cut by someone else: its tasks are made by the one who cut it",
            ));
        }
        self.at_the_plans_place(plan)
    }

    /// A launch stays with the one who opened it: a child's id is made from its asker, so a second launcher would
    /// start every child a second time. A plan nobody launched is launched by whoever the Gate lets.
    pub(crate) fn launcher_at_the_plans_place(&self, plan: &Loaded) -> Result<(), Refusal> {
        if self
            .launches(plan)
            .iter()
            .any(|(_, opened_by, _)| *opened_by != self.me())
        {
            return Err(Refusal::new(
                words::NOT_THE_LAUNCHER,
                "the plan's launch was opened by someone else: its children are started by the one who opened it",
            ));
        }
        self.at_the_plans_place(plan)
    }

    /// `plan.withdraw`: closes a plan that was not applied. A second withdraw writes nothing.
    pub fn withdraw(&self, args: PlanRef) -> Result<Answer, Refusal> {
        let plan = self.load_plan(args.plan)?;
        self.at_the_plans_place(&plan)?;
        if self.applied(&plan).is_some() {
            return Err(Refusal::new(
                words::PLAN_APPLIED,
                "the plan was applied: cancel its tasks with tasks.cancel",
            ));
        }
        let batch = if self.mark(&plan, PlanState::Withdrawn).is_some() {
            Batch::new()
        } else {
            self.put_mark(&plan, PlanState::Withdrawn, Vec::new())?
        };
        Ok(done(&Withdrawn { plan: plan.plan }, batch)?.ending_in(receipts::WITHDRAWN))
    }

    fn put_mark(&self, plan: &Loaded, state: PlanState, tasks: Vec<Id>) -> Result<Batch, Refusal> {
        let draft = self.draft(
            mark_key(plan.plan, state),
            &kinds::MARK,
            plan.place,
            &MarkRow {
                plan: plan.plan,
                state,
                tasks,
            },
        )?;
        self.core.memory().put_table_row(
            self.view,
            self.kind(&kinds::MARK),
            &self.writer(),
            draft,
            std::slice::from_ref(&plan.key),
        )
    }

    /// `plan.apply`: makes the plan's tasks through `tasks.create`, a task after every task it waits on, each
    /// under a key made from the plan and its local key: sent again, it makes exactly the tasks that are missing.
    pub fn apply(&self, args: PlanRef) -> Result<Answer, Refusal> {
        let plan = self.load_plan(args.plan)?;
        self.planner_at_the_plans_place(&plan)?;
        if let Some(tasks) = self.applied(&plan) {
            return Ok(done(
                &Applied {
                    plan: plan.plan,
                    tasks,
                    made: 0,
                },
                Batch::new(),
            )?
            .ending_in(receipts::APPLIED));
        }
        if self.mark(&plan, PlanState::Withdrawn).is_some() {
            return Err(Refusal::new(
                words::PLAN_WITHDRAWN,
                "the plan was withdrawn: cut it again",
            ));
        }
        let specs = &plan.record.specs;
        let place_of: BTreeMap<&str, usize> = specs
            .iter()
            .enumerate()
            .map(|(place, spec)| (spec.key.as_str(), place))
            .collect();
        let mut tasks: Vec<Option<Id>> = vec![None; specs.len()];
        let mut made = 0u32;
        for place in order(specs)? {
            let spec = &specs[place];
            let waits_on: Vec<Id> = spec
                .waits_on
                .iter()
                .filter_map(|key| place_of.get(key.as_str()).and_then(|on| tasks[*on]))
                .collect();
            let create = forms::tasks::CreateArgs {
                line: spec.line.clone(),
                role: plan.record.role,
                brief: plan.brief(spec, &waits_on),
                parent: plan.record.goal,
                waits_on,
                due: None,
                type_ref: spec.type_ref,
                assignee: spec.assignee,
                open_to_take: None,
                watch: false,
                origin: None,
                // The task's words come from the plan: it is written from the plan and goes with the plan's erase.
                written_from: vec![plan.key.clone()],
                caller_key: Some(crate::caller_key_of_a_task(plan.plan, &spec.key)),
            };
            match self.nested::<_, forms::tasks::Created>(
                &leans_on::TASKS_CREATE,
                &create,
                vec![plan.key.clone()],
            )? {
                Nested::Done(created) => {
                    // Adoption checks the same resolved brief that we sent to tasks.create.
                    if created.already_stood
                        && let Some(held) =
                            self.the_plans_own_task(&plan, &create, created.task, &spec.key)?
                    {
                        return Ok(Answer::waiting_on(held));
                    }
                    made += u32::from(!created.already_stood);
                    tasks[place] = Some(created.task);
                }
                Nested::Held(held) => return Ok(Answer::waiting_on(held)),
                Nested::DoneBefore => {
                    return Err(Refusal::new(
                        words::TASK_NOT_AT_HAND,
                        format!(
                            "the task {:?} was made before and its answer is withheld: a row it was made from is gone",
                            spec.key
                        ),
                    ));
                }
            }
        }
        let tasks: Vec<Id> = tasks.into_iter().flatten().collect();
        let batch = self.put_mark(&plan, PlanState::Applied, tasks.clone())?;
        super::run_fact::applied(self.core, plan.plan, &tasks);
        Ok(done(
            &Applied {
                plan: plan.plan,
                tasks,
                made,
            },
            batch,
        )?
        .ending_in(receipts::APPLIED))
    }

    /// The tasks pack answers a create under a key that stands with the task that stands, whatever it holds. The
    /// apply adopts it only when it is written from this plan and reads with the fields the cut intends (its
    /// line, role, parent, what it waits on, its type and its brief); else the apply stops, and names the key.
    /// `Some`: the read of the task is held and the act waits on it.
    fn the_plans_own_task(
        &self,
        plan: &Loaded,
        intended: &forms::tasks::CreateArgs,
        task: Id,
        key: &str,
    ) -> Result<Option<core_pack_api::HeldAct>, Refusal> {
        let seen = match self.task_seen(task)? {
            Nested::Done(seen) => Some(seen),
            Nested::Held(held) => return Ok(Some(held)),
            Nested::DoneBefore => None,
        };
        let sorted = |ids: &[Id]| {
            let mut ids = ids.to_vec();
            ids.sort();
            ids
        };
        let the_cuts = seen.is_some_and(|seen| {
            let brief = seen.brief.unwrap_or_default();
            (seen.line == intended.line
                && seen.role == intended.role
                && seen.parent == intended.parent
                && seen.type_ref == intended.type_ref
                && sorted(&seen.waits_on) == sorted(&intended.waits_on))
                && (brief.objective, brief.read_first, brief.done_means)
                    == (
                        intended.brief.objective.clone(),
                        intended.brief.read_first.clone(),
                        intended.brief.done_means.clone(),
                    )
        });
        let from_the_plan = self
            .core
            .memory()
            .sources_of(self.view, &task_key(task))
            .is_some_and(|sources| sources.shown.contains(&plan.key));
        match (the_cuts, from_the_plan) {
            (true, true) => Ok(None),
            (false, _) => Err(Refusal::new(
                words::TASK_NOT_THE_PLANS,
                format!(
                    "a task stands under the plan's key for {key:?} and its fields are not the ones the cut describes: the apply stops"
                ),
            )),
            (true, false) => Err(Refusal::new(
                words::TASK_NOT_THE_PLANS,
                format!(
                    "a task stands under the plan's key for {key:?} and is not written from the plan: the apply stops"
                ),
            )),
        }
    }

    /// `plan.get`: the plan as it was cut, where it stands, its tasks once applied, its launches.
    pub fn get(&self, args: PlanRef) -> Result<Answer, Refusal> {
        let plan = self.load_plan(args.plan)?;
        let tasks = self.applied(&plan);
        // The plan's one launch, read from its rows: who opened it and when, and every child started so far, in
        // the order of the plan's tasks.
        let rows = self.launches(&plan);
        let started = &Children::of(&rows);
        let children = |tasks: &[Id]| {
            let each = tasks.iter().zip(plan.starts());
            each.flat_map(|(task, starts)| {
                let of = starts.definitions.iter();
                of.filter_map(move |definition| started.find(*task, *definition))
            })
            .map(|child| child_seen(&child))
            .collect()
        };
        let launches: Vec<LaunchSeen> = rows
            .first()
            .map(|(row, by, at)| LaunchSeen {
                launch: row.launch,
                by: *by,
                at: *at,
                children: children(tasks.as_deref().unwrap_or_default()),
                expected_units: row.expected_units,
                wide: row.wide,
            })
            .into_iter()
            .collect();
        // The rows meet as a set: a launch says more than an apply, an apply more than a withdrawal.
        let state = match (
            launches.is_empty(),
            tasks.is_some(),
            self.mark(&plan, PlanState::Withdrawn).is_some(),
        ) {
            (false, _, _) => PlanState::Launched,
            (true, true, _) => PlanState::Applied,
            (true, false, true) => PlanState::Withdrawn,
            (true, false, false) => PlanState::Cut,
        };
        let PlanRecord {
            title,
            goal,
            role,
            specs,
            choices,
            budget_ask,
            need,
            chosen,
        } = plan.record;
        done(
            &PlanSeen {
                plan: plan.plan,
                place: plan.place,
                by: plan.by,
                at: plan.at,
                state,
                title,
                goal,
                role,
                specs,
                choices,
                budget_ask,
                tasks: tasks.unwrap_or_default(),
                launches,
                need,
                chosen,
            },
            Batch::new(),
        )
    }
}

fn mark_key(plan: Id, state: PlanState) -> RowKey {
    part_key(
        &kinds::MARK,
        plan,
        match state {
            PlanState::Withdrawn => b"withdrawn",
            _ => b"applied",
        },
    )
}

/// The key of the row that opens a plan's launch.
pub(crate) fn launch_key(plan: Id, launch: Id) -> RowKey {
    part_key(&kinds::LAUNCH, plan, &launch.to_stored())
}

/// The key of the row of the children one act of the launch started: under the opening row's key.
pub(crate) fn launch_children_key(plan: Id, launch: Id, act: Id) -> RowKey {
    part_key(
        &kinds::LAUNCH,
        plan,
        &[
            launch.to_stored().as_slice(),
            b"/",
            act.to_stored().as_slice(),
        ]
        .concat(),
    )
}
