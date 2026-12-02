//! The saved workflow: `plan.workflow.save`, `plan.workflow.get`, `plan.workflow.run`. A workflow is an entity of
//! Memory's: its label is its name and its document holds every revision, one line each. A run is the planner's
//! three verbs in order: a cut whose tasks each wait on the one before, its apply, its launch.

use super::{Act, Nested, done, encode, refuse};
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

/// One workflow as it stands: its name, what its id was made from, and its revisions, the first one first.
struct Saved {
    name: String,
    origin: Vec<u8>,
    revisions: Vec<WorkflowDoc>,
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
        let none = || refuse(words::NO_SUCH_WORKFLOW, "no workflow with that id at this place");
        let unreadable = || refuse(words::ROW_UNREADABLE, "the workflow's rows do not read as its form");
        let row = self.view.get(&workflow_key(workflow)).filter(|row| row.kind == kinds::WORKFLOW && row.place.is_inside(&self.cx.place)).ok_or_else(none)?;
        let body = row.read::<EntityBody>().ok_or_else(unreadable)?;
        let origin = body.fields.get(FIELD_ORIGIN).and_then(|text| hex::decode_vec(text)).ok_or_else(unreadable)?;
        let text = self.core.memory().read_document(self.view, EntityId(workflow)).ok_or_else(unreadable)?;
        let revisions = text.lines().map(|line| hex::decode_vec(line).and_then(|bytes| postcard::from_bytes(&bytes).ok())).collect::<Option<Vec<WorkflowDoc>>>().ok_or_else(unreadable)?;
        Ok(Saved { name: body.label, origin, revisions })
    }

    /// `plan.workflow.save`: a new workflow, or the next revision of one that stands at this place.
    pub fn workflow_save(&self, args: WorkflowSaveArgs) -> Result<Answer, Refusal> {
        if args.name.trim().is_empty() || args.definitions.is_empty() {
            return Err(refuse(words::INPUT_UNREADABLE, "a workflow has a name and at least one definition"));
        }
        self.fits("the workflow's name", args.name.len(), &keys::LINE_BYTES_MAX)?;
        self.under("the definitions of one workflow", args.definitions.len(), ceilings::DEFINITIONS)?;
        let (origin, mut revisions) = match args.workflow {
            Some(workflow) => {
                let saved = self.load_workflow(workflow)?;
                (saved.origin, saved.revisions)
            }
            None => (Id::of(purposes::WORKFLOW, &[&self.me().to_stored(), &self.cx.act.to_stored()]).to_stored().to_vec(), Vec::new()),
        };
        revisions.push(WorkflowDoc { definitions: args.definitions, forked_from: args.forked_from });
        let revision = u32::try_from(revisions.len()).unwrap_or(u32::MAX);
        let writer = self.writer();
        let source = match writer.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        let new = NewEntity { fields: BTreeMap::from([(FIELD_ORIGIN.to_owned(), hex::encode(&origin))]), origin, place: self.cx.place, label: args.name, level: level::PRIVATE, document: Some(document(&revisions)), source, written_from: Vec::new() };
        let (EntityId(workflow), batch) = self.core.memory().put_entity(self.view, self.kind(&kinds::WORKFLOW), &writer, new)?;
        if args.workflow.is_some_and(|asked| asked != workflow) {
            return Err(refuse(words::ROW_UNREADABLE, "the workflow's origin does not name it"));
        }
        Ok(done(&WorkflowSaved { workflow, revision }, batch)?.ending_in(receipts::SAVED))
    }

    fn revision_of(&self, workflow: Id, asked: u32) -> Result<(Saved, u32), Refusal> {
        let saved = self.load_workflow(workflow)?;
        let newest = u32::try_from(saved.revisions.len()).unwrap_or(u32::MAX);
        let revision = if asked == 0 { newest } else { asked };
        if revision == 0 || revision > newest {
            return Err(refuse(words::NO_SUCH_WORKFLOW, format!("the workflow has no revision {revision}")));
        }
        Ok((saved, revision))
    }

    /// `plan.workflow.get`: one revision (0: the newest).
    pub fn workflow_get(&self, args: WorkflowRef) -> Result<Answer, Refusal> {
        let (saved, revision) = self.revision_of(args.workflow, args.revision)?;
        let newest = u32::try_from(saved.revisions.len()).unwrap_or(u32::MAX);
        let WorkflowDoc { definitions, forked_from } = saved.revisions[revision as usize - 1].clone();
        done(&WorkflowSeen { workflow: args.workflow, revision, newest, name: saved.name, definitions, forked_from }, Batch::new())
    }

    /// `plan.workflow.run`: the list as the shape "in order". Three acts of this pack's own verbs, nested: each
    /// lands by itself, and the run sent again goes on where it stopped.
    pub fn workflow_run(&self, args: WorkflowRunArgs) -> Result<Answer, Refusal> {
        if args.line.trim().is_empty() {
            return Err(refuse(words::INPUT_UNREADABLE, "a run of a workflow has the one line of its work"));
        }
        let (saved, revision) = self.revision_of(args.workflow, args.revision)?;
        let steps = &saved.revisions[revision as usize - 1].definitions;
        let key = |step: usize| format!("step-{:04}", step + 1);
        let specs = steps
            .iter()
            .enumerate()
            .map(|(step, definition)| TaskSpec {
                key: key(step),
                line: format!("{} ({} of {})", args.line, step + 1, steps.len()),
                objective: String::new(),
                done_means: Vec::new(),
                read_first: Vec::new(),
                // A step starts after the one before it ended.
                waits_on: if step == 0 { Vec::new() } else { vec![key(step - 1)] },
                type_ref: None,
                assignee: None,
                definition: Some(*definition),
            })
            .collect();
        let cut = CutArgs { title: format!("{}: {}", saved.name, args.line), goal: None, role: crate::forms::tasks::Role::Task, specs, choices: Choices { shape: "rotation".into(), models: Vec::new(), width: 1 }, budget_ask: None, written_from: vec![workflow_key(args.workflow)] };
        let binds = vec![workflow_key(args.workflow)];
        let plan = match self.nested::<_, Cut>(&verbs::CUT, &cut, binds.clone())? {
            Nested::Done(cut) => cut.plan,
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::DoneBefore => return Err(refuse(words::TASK_NOT_AT_HAND, "the run's plan was cut before and its answer is withheld")),
        };
        match self.nested::<_, Applied>(&verbs::APPLY, &PlanRef { plan }, binds.clone())? {
            Nested::Held(held) => return Ok(Answer::waiting_on(held)),
            Nested::Done(_) | Nested::DoneBefore => {}
        }
        match self.nested::<_, Launched>(&verbs::LAUNCH, &LaunchArgs { plan, need: args.need }, binds)? {
            Nested::Done(launched) => Ok(done(&launched, Batch::new())?.ending_in(receipts::LAUNCHED)),
            Nested::Held(held) => Ok(Answer::waiting_on(held)),
            Nested::DoneBefore => Err(refuse(words::TASK_NOT_AT_HAND, "the run was launched before and its answer is withheld")),
        }
    }
}
