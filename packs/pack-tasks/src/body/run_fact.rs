//! Observe the proposed standing, not the verb or the last row in the batch.
//! The Gate alone can make this observation and its sources stand together.

use super::rows::{Loaded, task_of_key, task_of_part_key};
use super::{Act, Reading};
use crate::facts::Holder;
use crate::state::TaskState;
use crate::{PACK, kinds};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::{Batch, Draft, Want};
use core_pack_api::run_evidence::{AttemptRef, ProducerFact, TaskFact};
use std::collections::BTreeMap;

/// Tasks writes entities and task-prefixed parts. Ignore Memory's other writes.
fn changed_task(draft: &Draft) -> Option<Id> {
    if draft.kind == kinds::TASK {
        return task_of_key(&draft.key);
    }
    if draft.key.table == draft.kind && draft.kind.is_under(&PACK) {
        return task_of_part_key(&draft.key.key);
    }
    None
}

fn attempt(holder: Holder) -> AttemptRef {
    AttemptRef {
        attempt: holder.attempt,
        generation: u64::from(holder.number),
        work: None,
    }
}

/// A closing result is the reference to the check as recorded: its Judged
/// names the brief revision, not necessarily the latest one. The task points
/// to the entity carrying type_ref. Neither text nor a claimed type proves a
/// Program run, and neither is a Run work id.
fn mark(task: Id, after: Option<&Loaded>) -> TaskFact {
    let mut fact = TaskFact {
        task,
        attempt: None,
        result: None,
    };
    let Some(after) = after else { return fact };
    match after.state {
        TaskState::Taken | TaskState::Blocked => {
            fact.attempt = after.standing.holder.map(attempt);
        }
        TaskState::Done => {
            if let Some((closing, _)) = after.closing() {
                fact.result = Some(closing.id);
                fact.attempt = after
                    .standing
                    .tries
                    .iter()
                    .find(|h| Some(h.attempt) == closing.attempt && h.by == closing.by)
                    .copied()
                    .map(attempt);
            }
        }
        _ => {}
    }
    fact
}

impl Act<'_> {
    pub(super) fn note_run_facts(&self, batch: &Batch) -> Reading<()> {
        let mut tasks: BTreeMap<Id, Vec<&Draft>> = BTreeMap::new();
        for want in &batch.wants {
            let Want::Put(draft) = want else { continue };
            if let Some(task) = changed_task(draft) {
                tasks.entry(task).or_default().push(draft);
            }
        }
        // Even a failed read must invalidate any previous standing, not skip
        // the task or turn the proposed move into a refusal.
        for (task, puts) in tasks {
            let after = self.load_after(task, &puts)?;
            self.core
                .note_run_fact(ProducerFact::Task(mark(task, after.as_ref())));
        }
        Ok(())
    }
}
