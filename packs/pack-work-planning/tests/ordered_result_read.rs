//! A workflow hands the next step a read of the previous result, not a copy of its words.

#[path = "plan/dispatch_fixture.rs"]
mod dispatch_fixture;
#[path = "plan/harness.rs"]
mod harness;

use core_pack_api::base::fingerprint::Id;
use harness::{Plans, need};
use pack_work_planning::forms::{WorkflowRunArgs, WorkflowSaveArgs, WorkflowSaved};
use pack_work_planning::verbs;

fn workflow(plans: &mut Plans, definitions: &[Id]) -> WorkflowRunArgs {
    let saved: WorkflowSaved = plans.done(
        None,
        verbs::WORKFLOW_SAVE,
        &WorkflowSaveArgs {
            workflow: None,
            expected_revision: 0,
            name: "Guide".into(),
            definitions: definitions.to_vec(),
            forked_from: None,
        },
    );
    WorkflowRunArgs {
        workflow: saved.workflow,
        revision: saved.revision,
        line: "edit the guide".into(),
        need: need(),
    }
}
