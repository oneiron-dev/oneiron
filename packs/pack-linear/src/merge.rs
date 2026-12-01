// PORTED FROM crates/oneiron/src/linear_sync/engine.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/linear_sync/codec.rs @ fc850abbb26
//! The merge both ways: pure, values in and values out. A PORT of old `crates/oneiron/src/linear_sync/engine.rs`
//! (the field decision, the replay guard, the rebase, the push's barrier) and `codec.rs` (the hashes and digests,
//! now the core's fingerprint). Every rule of the old file is kept; the side table, the store and the clock are not.
//!
//! The link keeps, for each field, the hash of the value both sides last agreed on (`base`) and of the value Linear is
//! known to hold (`remote`); never a value only written here (ONE-1959).

use crate::forms::{ApplyHow, Direction, Field, FieldClash, Fields, IssueChange, IssueRef, LinkRow};
use crate::purposes;
use core_pack_api::base::fingerprint::Id;
use std::collections::{BTreeMap, BTreeSet};

impl Fields {
    /// One field's value as text (old `MirroredTaskFields::field_value`).
    pub fn value(&self, field: Field) -> Option<String> {
        match field {
            Field::Title => Some(self.title.clone()),
            Field::Description => self.description.clone(),
            Field::Priority => self.priority.map(|p| p.to_string()),
            Field::AssigneeRef => self.assignee_ref.clone(),
            Field::Status => Some(self.status.clone()),
        }
    }

    /// The hash of every field's value.
    pub fn hashes(&self) -> BTreeMap<Field, Id> {
        Field::ALL.iter().map(|f| (*f, field_hash(self.value(*f).as_deref()))).collect()
    }
}

/// The hash of one value; an absent value hashes apart from every text (old `field_hash`).
pub fn field_hash(value: Option<&str>) -> Id {
    match value {
        Some(text) => Id::of(purposes::FIELD, &[&[1], text.as_bytes()]),
        None => Id::of(purposes::FIELD, &[&[0]]),
    }
}

fn opt(value: Option<&str>) -> Vec<u8> {
    value.map_or_else(|| vec![0], |text| [&[1][..], &(text.len() as u64).to_le_bytes(), text.as_bytes()].concat())
}

/// The digest of one inbound change: the replay identity of a delivery or a pulled change (old
/// `linear_event_digest`). Never expires.
pub fn event_digest(issue_id: &str, event_id: &str) -> Id {
    Id::of(purposes::EVENT, &[&opt(Some(issue_id)), &opt(Some(event_id))])
}

/// The digest of what one inbound change says: its `updatedAt` and its fields. A delivery id is bound to one content
/// (old `linear_sync/webhook.rs`, `linear_webhook_replay`, OF-427 C4): the same id with another content is a reused
/// delivery, never a replay.
pub fn content_digest(change: &IssueChange) -> Id {
    let fields = postcard::to_allocvec(&change.fields).expect("fields encode");
    Id::of(purposes::EVENT, &[b"content", &change.updated_at_ms.to_le_bytes(), &fields])
}

/// The id of one operation (old `linear_operation_id`): outbound (task, task revision, issue), inbound (issue,
/// `updatedAt`, event id), the event id carried.
pub fn operation_id(direction: Direction, task: &Id, task_revision: u64, issue_id: Option<&str>, updated_at_ms: Option<u64>, event_id: Option<&str>) -> Id {
    let direction: &[u8] = match direction {
        Direction::TaskToIssue => b"task_to_issue",
        Direction::IssueToTask => b"issue_to_task",
    };
    let updated = updated_at_ms.map_or_else(|| vec![0], |ms| [&[1][..], &ms.to_le_bytes()].concat());
    Id::of(purposes::OPERATION, &[direction, &task.to_stored(), &task_revision.to_le_bytes(), &opt(issue_id), &updated, &opt(event_id)])
}

/// Which field each side moved against the base (old `decide_fields`): both moved to different values ⇒ a clash;
/// only the issue moved ⇒ the issue's value wins; only the task moved, or neither ⇒ the task's stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    pub clashes: Vec<FieldClash>,
    pub issue_wins: BTreeSet<Field>,
}

pub fn decide(base: &BTreeMap<Field, Id>, task: &Fields, issue: &Fields) -> Decision {
    let mut decision = Decision::default();
    for field in Field::ALL {
        let task_hash = field_hash(task.value(field).as_deref());
        let issue_hash = field_hash(issue.value(field).as_deref());
        let base_hash = base.get(&field);
        let task_moved = base_hash != Some(&task_hash);
        let issue_moved = base_hash != Some(&issue_hash);
        if task_moved && issue_moved && task_hash != issue_hash {
            decision.clashes.push(FieldClash { field, task_hash, issue_hash });
        } else if issue_moved && issue_hash != task_hash {
            decision.issue_wins.insert(field);
        }
    }
    decision
}

/// The clashes that still block a push: the task's side still holds the value that clashed (old
/// `blocking_conflicts`). A field the task has moved off is a person's resolution and blocks nothing.
pub fn blocking(link: &LinkRow, task: &Fields) -> Vec<FieldClash> {
    link.clashes.iter().filter(|c| field_hash(task.value(c.field).as_deref()) == c.task_hash).copied().collect()
}

/// Clashed fields the task moved off while Linear still holds the clashed value: a resolution waiting for the
/// push, not a new clash (old `pending_resolution_fields`).
fn pending_resolution(link: &LinkRow, task: &Fields, issue: &Fields) -> BTreeSet<Field> {
    let remote = issue.hashes();
    link.clashes
        .iter()
        .filter(|c| {
            let ours = field_hash(task.value(c.field).as_deref());
            ours != c.task_hash && ours != field_hash(issue.value(c.field).as_deref()) && link.remote.get(&c.field) == remote.get(&c.field)
        })
        .map(|c| c.field)
        .collect()
}

/// The base after one inbound change: Linear's value for every field, but a clashed field keeps the base it had,
/// or none (old `rebased_fields`).
fn rebased(previous: &BTreeMap<Field, Id>, issue: &Fields, clashes: &[FieldClash]) -> BTreeMap<Field, Id> {
    let mut base = issue.hashes();
    for clash in clashes {
        match previous.get(&clash.field) {
            Some(hash) => base.insert(clash.field, *hash),
            None => base.remove(&clash.field),
        };
    }
    base
}

/// Linear's values for the fields it wins, the task's everywhere else (old `merge_fields`).
pub fn merged(task: &Fields, issue: &Fields, wins: &BTreeSet<Field>) -> Fields {
    let pick = |field: Field| wins.contains(&field);
    Fields {
        title: if pick(Field::Title) { issue.title.clone() } else { task.title.clone() },
        description: if pick(Field::Description) { issue.description.clone() } else { task.description.clone() },
        priority: if pick(Field::Priority) { issue.priority } else { task.priority },
        assignee_ref: if pick(Field::AssigneeRef) { issue.assignee_ref.clone() } else { task.assignee_ref.clone() },
        status: if pick(Field::Status) { issue.status.clone() } else { task.status.clone() },
    }
}

/// What one inbound change does to a linked task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inbound {
    pub how: ApplyHow,
    /// The fields Linear wins in this change (to apply to the task), empty when none.
    pub wins: BTreeSet<Field>,
    pub merged: Fields,
    /// The link after the change; `None` for a replay, which changes no row.
    pub link: Option<LinkRow>,
    pub operation: Id,
}

/// Applies one inbound change to a link (old `apply_issue_change`). `seen`: an event row with this change's digest
/// exists. The replay guard is the old one whole: the event's identity, the watermark (strictly behind), and the last
/// operation. A change with a blank event id is refused by the caller before it reads a row.
pub fn inbound(link: &LinkRow, task: &Id, task_fields: &Fields, task_revision: u64, change: &IssueChange, seen: bool) -> Inbound {
    let operation = operation_id(Direction::IssueToTask, task, task_revision, Some(&change.issue.issue_id), Some(change.updated_at_ms), Some(&change.event_id));
    if seen || change.updated_at_ms < link.issue_updated_at_ms || link.last_operation == Some(operation) {
        let how = if blocking(link, task_fields).is_empty() { ApplyHow::NoopEcho } else { ApplyHow::ClashKept };
        return Inbound { how, wins: BTreeSet::new(), merged: task_fields.clone(), link: None, operation };
    }
    let mut decision = decide(&link.base, task_fields, &change.fields);
    let pending = pending_resolution(link, task_fields, &change.fields);
    decision.clashes.retain(|c| !pending.contains(&c.field));
    decision.issue_wins.retain(|f| !pending.contains(f));
    let mut held = decision.clashes.clone();
    held.extend(link.clashes.iter().filter(|c| pending.contains(&c.field)).copied());
    let merged = merged(task_fields, &change.fields, &decision.issue_wins);
    let how = if !decision.clashes.is_empty() {
        ApplyHow::ClashKept
    } else if !decision.issue_wins.is_empty() {
        ApplyHow::Applied
    } else {
        ApplyHow::NoopEcho
    };
    let updated = LinkRow {
        issue: Some(change.issue.clone()),
        task_revision,
        issue_updated_at_ms: change.updated_at_ms.max(link.issue_updated_at_ms),
        base: rebased(&link.base, &change.fields, &held),
        remote: change.fields.hashes(),
        clashes: held,
        last_operation: Some(operation),
        last_direction: Some(Direction::IssueToTask),
        link_revision: link.link_revision.saturating_add(1),
        ..link.clone()
    };
    Inbound { how, wins: decision.issue_wins, merged, link: Some(updated), operation }
}

/// What a push of a task should do (old `push_task`, `create_linked_issue`, `push_linked_issue`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushPlan {
    /// The task's side still holds a clashed value: sending would overwrite Linear's newer value. Reported, never
    /// rounded down to a no-op.
    Blocked(Vec<FieldClash>),
    /// Nothing to send: unchanged against the base, a stale snapshot, or a repeat of the last operation.
    Unchanged,
    /// Create the issue.
    Create { operation: Id },
    /// Update the linked issue.
    Update { operation: Id, issue: IssueRef },
}

pub fn plan_push(link: &LinkRow, task: &Id, task_fields: &Fields, task_revision: u64) -> PushPlan {
    let Some(issue) = &link.issue else {
        let operation = operation_id(Direction::TaskToIssue, task, task_revision, None, None, None);
        // A create already journalled for this revision waits for its outcome: it is not sent twice.
        return if link.last_operation == Some(operation) { PushPlan::Unchanged } else { PushPlan::Create { operation } };
    };
    let operation = operation_id(Direction::TaskToIssue, task, task_revision, Some(&issue.issue_id), None, None);
    let blocked = blocking(link, task_fields);
    if !blocked.is_empty() {
        return PushPlan::Blocked(blocked);
    }
    let stale = task_revision < link.task_revision;
    let resolving = link.clashes.iter().any(|c| field_hash(task_fields.value(c.field).as_deref()) != c.task_hash);
    let unchanged = !resolving && task_fields.hashes() == link.base;
    if stale || unchanged || link.last_operation == Some(operation) {
        return PushPlan::Unchanged;
    }
    PushPlan::Update { operation, issue: issue.clone() }
}

/// The link after Linear answered a push with the issue as it now stands: both watermarks move, the base and the
/// remote are what Linear holds, and every clash is settled (the push republished every field).
pub fn settled_push(link: &LinkRow, answered: &IssueChange, operation: Id, task_revision: u64) -> LinkRow {
    LinkRow {
        issue: Some(answered.issue.clone()),
        task_revision,
        issue_updated_at_ms: answered.updated_at_ms.max(link.issue_updated_at_ms),
        base: answered.fields.hashes(),
        remote: answered.fields.hashes(),
        clashes: Vec::new(),
        last_operation: Some(operation),
        last_direction: Some(Direction::TaskToIssue),
        link_revision: link.link_revision.saturating_add(1),
        // A change told while the push was out stays owed.
        owed: link.owed,
        pushed_in: None,
        ..link.clone()
    }
}
