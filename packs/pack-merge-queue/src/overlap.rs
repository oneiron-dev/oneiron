//! A real overlap becomes a task (the old `merge_queue/driver_resolution.rs` and `task_verb/reconciliation.rs`):
//! which changes of a path that would not commit overlap, and the ONE task the queue hands them off with. Pure:
//! the step calls `tasks.create` with what this module answers and writes the task's id on the held changes, so
//! an overlap is found again by its changes and never handed off twice.

use crate::body::order::share_one;
use crate::forms::ProposalRow;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
// The forms of `tasks.create`, from the crate the pack `tasks` publishes them in.
pub use forms_tasks::{Brief, CreateArgs, Created, Role, TaskState};

/// The token of `ProposalRow::held_for` of a change that overlaps another change of its batch.
pub const HELD_OVERLAP: &str = "overlap";
/// The start of the token that names the overlap's one task: `overlap_task:` and the task's id in hex. It is
/// missing when the task's id was not at hand: the task was made by an act that ran again, or its making waits
/// for a person's yes.
pub const HELD_OVERLAP_TASK: &str = "overlap_task:";

/// The changes of `path` (the changes of one path `code-history` would not commit, in the batch's order) that
/// overlap: each names a file that another change of the path names too. Empty when no two of them share a file:
/// the refusal is then no overlap. A change's files are stored sorted, with no file twice.
pub fn overlapping(path: &[ProposalRow]) -> Vec<Id> {
    path.iter().filter(|proposal| path.iter().any(|other| other.proposal != proposal.proposal && share_one(&proposal.files, &other.files))).map(|proposal| proposal.proposal).collect()
}

/// The tokens a change held for an overlap carries: that it overlaps, and the task when its id is at hand.
pub fn held_for(task: Option<Id>) -> Vec<String> {
    std::iter::once(HELD_OVERLAP.to_owned()).chain(task.map(|task| format!("{HELD_OVERLAP_TASK}{}", task.to_hex()))).collect()
}

/// The request of the one task of one overlap. The task holds NO COPIED FACT: the pack `tasks` writes a brief
/// with no source, so an erase of the repository would not reach a word copied into it. The line and the brief
/// are fixed sentences, the same for every overlap; `read_first` names the repository and the overlapping changes
/// by the KEYS of the queue's rows and nothing else: no path, no symbol, no count, no word of a change or of the
/// repository. Whoever takes the task reads the overlap with `queue.status` under their own sight. And the task is
/// written from the repository's row (`written_from`), so an erase of the repository takes the task too.
// CHOICE[MQ-10]: the queue makes the task as itself (the Gate judges `tasks.create` under the queue's own Grant,
// or under the Grant of the person who drives by hand) and assigns it to the one who entered the last of the
// overlapping changes: the task is held for that creator, who accepts or declines it.
pub fn task_for(repository: Id, overlapping: &[ProposalRow]) -> CreateArgs {
    let handles = std::iter::once(format!("code.repository:{}", repository.to_hex())).chain(overlapping.iter().map(|proposal| format!("queue.proposal:{}", proposal.proposal.to_hex())));
    CreateArgs {
        line: "Reconcile changes that overlap in the merge queue".to_owned(),
        role: Role::Task,
        brief: Brief {
            objective: "The changes whose keys are named below overlap and do not commit together on the queue's head. Read them with queue.status at the repository's project, and make one change that carries what they all mean.".to_owned(),
            intent: "The merge queue rebases nothing by itself: a real overlap is reconciled by its writer.".to_owned(),
            limits: vec!["The queue lands none of the overlapping changes as they stand.".to_owned()],
            read_first: handles.collect(),
            done_means: vec!["A change that carries the reconciled result is entered with queue.enter and lands; the changes it stands for are withdrawn.".to_owned()],
            ask_when: Vec::new(),
        },
        parent: None,
        waits_on: Vec::new(),
        due: None,
        type_ref: None,
        assignee: overlapping.last().map(|proposal| proposal.entered_by),
        open_to_take: None,
        watch: false,
        origin: None,
        // The task is made FROM the repository's row: an erase of the repository takes the task with it.
        written_from: vec![RowKey::by_id(TABLE_ENTITY, repository)],
        caller_key: None,
    }
}
