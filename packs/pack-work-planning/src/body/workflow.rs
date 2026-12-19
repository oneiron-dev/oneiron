//! The saved workflow: `plan.workflow.save`, `plan.workflow.get`, `plan.workflow.run`. A workflow is an entity of
//! Memory's: its label is its name and its document holds every revision, one line each. A run is the planner's
//! three verbs in order: a cut whose tasks each wait on the one before, its apply, its launch.

use super::{Act, Nested, done, encode};
use crate::forms::{Applied, Choices, Cut, CutArgs, LaunchArgs, Launched, PlanRef, TaskSpec, WorkflowDoc, WorkflowRef, WorkflowRunArgs, WorkflowSaveArgs, WorkflowSaved, WorkflowSeen};
use crate::{ceilings, keys, kinds, purposes, receipts, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, EntityId, NewEntity, Source, TABLE_ENTITY, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::BTreeMap;

/// The field of a workflow's entity that holds what its id was made from.
const FIELD_ORIGIN: &str = "origin";

/// One workflow as it stands: what its id was made from, and its revisions, the first one first.
struct Saved {
    origin: Vec<u8>,
    revisions: Vec<WorkflowDoc>,
    /// Where the workflow stands: an edit is made there and nowhere else.
    place: core_pack_api::rows::scope::Place,
}

/// A step reads the closing result through the tasks pack, never through a copy.
pub(super) fn result_read(previous: Id) -> String {
    format!("tasks.get({}).result", previous.to_hex())
}

fn workflow_key(workflow: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, workflow)
}

/// The document: one line for each revision, the hex of its form.
fn document(revisions: &[WorkflowDoc]) -> String {
    revisions.iter().map(|revision| hex::encode(&encode(revision))).collect::<Vec<_>>().join("\n")
}

impl Act<'_> {
    fn load_workflow(&self, workflow: Id) -> Result<Saved, Refusal> {
        let none = || Refusal::new(words::NO_SUCH_WORKFLOW, "no workflow with that id at this place");
        let unreadable = || Refusal::new(words::ROW_UNREADABLE, "the workflow's rows do not read as its form");
        let row = self.view.get(&workflow_key(workflow)).filter(|row| row.kind == kinds::WORKFLOW && row.place.is_inside(&self.cx.place)).ok_or_else(none)?;
        let body = row.read::<EntityBody>().ok_or_else(unreadable)?;
        let origin = body.fields.get(FIELD_ORIGIN).and_then(|text| hex::decode_vec(text)).ok_or_else(unreadable)?;
        let text = self.core.memory().read_document(self.view, EntityId(workflow)).ok_or_else(unreadable)?;
        let revisions = text.lines().map(|line| hex::decode_vec(line).and_then(|bytes| postcard::from_bytes(&bytes).ok())).collect::<Option<Vec<WorkflowDoc>>>().ok_or_else(unreadable)?;
        Ok(Saved { origin, revisions, place: row.place })
    }

    /// `plan.workflow.save`. The old rules of a saved composition are kept: a name and at least one step; an edit
    /// is of exactly the revision the caller read and gets the next number; fork lineage is set once, at the
    /// fork, and a fork starts as its source stands.
    pub fn workflow_save(&self, args: WorkflowSaveArgs) -> Result<Answer, Refusal> {
        self.fits("the workflow's name", args.name.len(), &keys::LINE_BYTES_MAX)?;
        self.under("the definitions of one workflow", args.definitions.len(), ceilings::DEFINITIONS)?;
        let unreadable = |why: &str| Refusal::new(words::INPUT_UNREADABLE, why);
        let (origin, mut revisions, next) = match (args.workflow, args.forked_from) {
            (Some(workflow), None) => {
                let saved = self.load_workflow(workflow)?;
                // An edit writes the workflow's row again at the call's place: one found from a place around it
                // would be moved there, so the edit is called at the workflow's own place.
                if saved.place != self.cx.place {
                    return Err(Refusal::new(words::NOT_AT_THE_WORKFLOWS_PLACE, "the workflow stands at a place inside this one: edit it at its own place"));
                }
                let newest = u32::try_from(saved.revisions.len()).unwrap_or(u32::MAX);
                if args.expected_revision != newest {
                    return Err(Refusal::new(words::WORKFLOW_REVISION_CHANGED, format!("the workflow stands at revision {newest}, and the edit is of revision {}", args.expected_revision)));
                }
                let forked_from = saved.revisions.first().and_then(|first| first.forked_from);
                (saved.origin, saved.revisions, WorkflowDoc { name: args.name, definitions: args.definitions, forked_from })
            }
            (Some(_), Some(_)) => return Err(unreadable("a workflow's fork lineage is set at its fork and never changes: an edit names none")),
            (None, forked_from) => {
                let next = match forked_from {
                    Some(source) => {
                        if !args.definitions.is_empty() {
                            return Err(unreadable("a fork starts as its source stands: it names no definitions"));
                        }
                        let mut source_stands = self.load_workflow(source)?;
                        let newest = source_stands.revisions.pop().ok_or_else(|| Refusal::new(words::NO_SUCH_WORKFLOW, "the source has no revision"))?;
                        WorkflowDoc { name: if args.name.trim().is_empty() { newest.name } else { args.name }, definitions: newest.definitions, forked_from }
                    }
                    None => WorkflowDoc { name: args.name, definitions: args.definitions, forked_from: None },
                };
                (Id::of(purposes::WORKFLOW, &[&self.me().to_stored(), &self.cx.act.to_stored()]).to_stored().to_vec(), Vec::new(), next)
            }
        };
        if next.name.trim().is_empty() || next.definitions.is_empty() {
            return Err(unreadable("a workflow has a name and at least one definition"));
        }
        // The old rule of a saved composition: every step is an agent definition that stands. Each is asked of
        // the pack that owns it, once.
        let mut asked = next.definitions.clone();
        asked.sort();
        asked.dedup();
        for definition in asked {
            if let Some(held) = self.definition_stands(definition)? {
                return Ok(Answer::waiting_on(held));
            }
        }
        let name = next.name.clone();
        revisions.push(next);
        let revision = u32::try_from(revisions.len()).unwrap_or(u32::MAX);
        let writer = self.writer();
        let source = match writer.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let new = NewEntity { fields: BTreeMap::from([(FIELD_ORIGIN.to_owned(), hex::encode(&origin))]), origin, place: self.cx.place, label: name, level: level::PRIVATE, document: Some(document(&revisions)), source, written_from: Vec::new() };
        let (EntityId(workflow), batch) = self.core.memory().put_entity(self.view, self.kind(&kinds::WORKFLOW), &writer, new)?;
        if args.workflow.is_some_and(|asked| asked != workflow) {
            return Err(Refusal::new(words::ROW_UNREADABLE, "the workflow's origin does not name it"));
        }
        Ok(done(&WorkflowSaved { workflow, revision }, batch)?.ending_in(receipts::SAVED))
    }

    fn revision_of(&self, workflow: Id, asked: u32) -> Result<(Saved, u32), Refusal> {
        let saved = self.load_workflow(workflow)?;
        let newest = u32::try_from(saved.revisions.len()).unwrap_or(u32::MAX);
        let revision = if asked == 0 { newest } else { asked };
        if revision == 0 || revision > newest {
            return Err(Refusal::new(words::NO_SUCH_WORKFLOW, format!("the workflow has no revision {revision}")));
        }
        Ok((saved, revision))
    }

    /// `plan.workflow.get`: one revision (0: the newest).
    pub fn workflow_get(&self, args: WorkflowRef) -> Result<Answer, Refusal> {
        let (saved, revision) = self.revision_of(args.workflow, args.revision)?;
        let newest = u32::try_from(saved.revisions.len()).unwrap_or(u32::MAX);
        let WorkflowDoc { name, definitions, forked_from } = saved.revisions[revision as usize - 1].clone();
        done(&WorkflowSeen { workflow: args.workflow, revision, newest, name, definitions, forked_from }, Batch::new())
    }

    /// `plan.workflow.run`: the list as the shape "in order". Three acts of this pack's own verbs, nested: each
    /// lands by itself. The launch starts the first step alone; `plan.launch` of the plan the answer names starts
    /// each later step once the step before it has its result (a step with no result starts nothing after it).
    pub fn workflow_run(&self, args: WorkflowRunArgs) -> Result<Answer, Refusal> {
        if args.line.trim().is_empty() {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a run of a workflow has the one line of its work"));
        }
        // A run names the revision it runs. "The newest" would be resolved again when a held run goes on, and a
        // revision saved in between would hand other steps to tasks already made.
        if args.revision == 0 {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a run names the revision it runs: read the workflow and name the revision"));
        }
        let (saved, revision) = self.revision_of(args.workflow, args.revision)?;
        let WorkflowDoc { name, definitions: steps, .. } = &saved.revisions[revision as usize - 1];
        let key = |step: usize| format!("step-{:04}", step + 1);
        let specs = steps
            .iter()
            .enumerate()
            .map(|(step, definition)| TaskSpec {
                key: key(step),
                line: format!("{} ({} of {})", args.line, step + 1, steps.len()),
                objective: String::new(),
                done_means: Vec::new(),
                // Apply fills the read once tasks.create has named the previous task.
                read_first: Vec::new(),
                // A step starts after the one before it ended.
                waits_on: if step == 0 { Vec::new() } else { vec![key(step - 1)] },
                type_ref: None,
                assignee: None,
                definition: Some(*definition),
            })
            .collect();
        let cut = CutArgs { title: format!("{name}: {}", args.line), goal: None, role: crate::forms::tasks::Role::Task, specs, choices: Choices { shape: "solo".into(), models: Vec::new(), width: 1 }, budget_ask: None, written_from: vec![workflow_key(args.workflow)], need: Some(args.need.clone()) };
        let binds = vec![workflow_key(args.workflow)];
        let plan = match self.nested::<_, Cut>(&verbs::CUT, &cut, binds.clone())? {
            Nested::Done(cut) => cut.plan,
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::DoneBefore => return Err(Refusal::new(words::TASK_NOT_AT_HAND, "the run's plan was cut before and its answer is withheld")),
        };
        match self.nested::<_, Applied>(&verbs::APPLY, &PlanRef { plan }, binds.clone())? {
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::Done(_) | Nested::DoneBefore => {}
        }
        match self.nested::<_, Launched>(&verbs::LAUNCH, &LaunchArgs { plan, need: args.need }, binds)? {
            Nested::Done(launched) => Ok(done(&launched, Batch::new())?.ending_in(receipts::LAUNCHED)),
            Nested::Held(held) => Ok(Answer::waiting_on(held)),
            Nested::DoneBefore => Err(Refusal::new(words::TASK_NOT_AT_HAND, "the run was launched before and its answer is withheld")),
        }
    }
}
