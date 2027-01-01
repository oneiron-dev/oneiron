//! Open assignments for the before hook, which has a View but cannot call `tasks.by_origin`.
//! The task entity names its origin. Only rows of that task, at that place, count.

use super::id_of_key;
use crate::declaration::{TASK_FACT, TASK_REPORT, TASK_RESULT};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use forms_tasks::Outcome;
use std::collections::{BTreeMap, BTreeSet};

// NAMES[tasks]: the fields of FactRow.fact that affect the current assignment. The
// stored form names fields, so there is no need to read a report's or result's text.
#[derive(serde::Deserialize)]
enum Fact {
    Owner {
        owner: Id,
    },
    Assigned {
        to: Id,
        by: Id,
        replaces: Option<Id>,
        sets_aside: Option<Id>,
    },
    Given {
        to: Id,
        by: Id,
    },
    Accepted {
        by: Id,
        attempt: Id,
    },
    Cancelled {
        by: Id,
    },
    Reopened {
        by: Id,
        sets_aside: Id,
    },
    Closed {
        by: Id,
        result: Id,
    },
    Acked {},
    CheckedIn {},
    ConsultAssignee {},
    TryDisposed {},
    Paused {},
    Resumed {},
    PausedHandedIn {},
}

struct Assignment {
    to: Id,
    by: Id,
    replaces: Option<Id>,
    given: bool,
    at: Moment,
}

#[derive(Default)]
struct Task {
    owners: BTreeSet<Id>,
    assignments: BTreeMap<Id, Assignment>,
    attempts: BTreeMap<Id, (Id, Moment)>,
    aside: BTreeSet<Id>,
    closed: BTreeSet<Id>,
    reopened: Option<Moment>,
    cancelled: bool,
}

impl Task {
    fn add(&mut self, key: RowKey, row: Row) -> Option<()> {
        let id = id_of_key(&key)?;
        let writer = row.stamp.who;
        let at = row.stamp.when;
        match row.field_in_form::<Fact>("fact").ok()? {
            Fact::Owner { owner } if owner == writer => {
                self.owners.insert(owner);
            }
            Fact::Assigned {
                to,
                by,
                replaces,
                sets_aside,
            } if by == writer => {
                self.aside.extend(sets_aside);
                self.assignments.insert(
                    id,
                    Assignment {
                        to,
                        by,
                        replaces,
                        given: false,
                        at,
                    },
                );
            }
            Fact::Given { to, by } if by == writer => {
                self.assignments.insert(
                    id,
                    Assignment {
                        to,
                        by,
                        replaces: None,
                        given: true,
                        at,
                    },
                );
            }
            Fact::Accepted { by, attempt } if by == writer => {
                self.attempts.insert(attempt, (by, at));
            }
            Fact::Cancelled { by } if by == writer => self.cancelled = true,
            Fact::Reopened { by, sets_aside } if by == writer => {
                self.aside.insert(sets_aside);
                self.reopened = self.reopened.max(Some(at));
            }
            Fact::Closed { by, result } if by == writer => {
                self.closed.insert(result);
            }
            _ => {}
        }
        Some(())
    }

    // Follow replacements as a set, never in row arrival order. An owner assignment
    // beats a take in the same slot. A fork between assignees admits neither.
    fn assignee(&self, view: &dyn View, task: Id, owner: Id) -> Option<Id> {
        // Each assignment has one parent. Consume its successors once, depth by depth,
        // including every competing branch at the next slot.
        let mut successors = BTreeMap::<_, Vec<_>>::new();
        for (&id, assignment) in &self.assignments {
            if self.reopened.is_none_or(|at| assignment.at > at) {
                successors.entry(assignment.replaces).or_default().push((id, assignment));
            }
        }
        let live = std::cell::OnceCell::new();
        let mut slot = vec![None];
        let mut current = None;
        loop {
            let mut next = Vec::new();
            let mut managed = BTreeSet::new();
            let mut takes = BTreeSet::new();
            for parent in slot {
                for (id, a) in successors.remove(&parent).unwrap_or_default() {
                    if a.given || a.by == owner {
                        managed.insert(a.to);
                    } else if a.to == a.by {
                        takes.insert(a.to);
                    } else {
                        continue;
                    }
                    next.push(Some(id));
                }
            }
            if next.is_empty() {
                return current;
            }
            if managed.is_empty() {
                let eligible = live.get_or_init(|| self.live_takes(view, task)).as_ref()?;
                managed = takes.intersection(eligible).copied().collect();
            }
            current = managed.first().copied().filter(|_| managed.len() == 1);
            slot = next;
        }
    }

    // Giving back the last try spends a take, not an owner's assignment.
    fn live_takes(&self, view: &dyn View, task: Id) -> Option<BTreeSet<Id>> {
        let mut returned = BTreeSet::new();
        for (_, row) in view.scan(&TASK_REPORT, &task.to_stored()) {
            let kind: String = row.field_in_form("kind").ok()?;
            if matches!(kind.as_str(), "GivenBack" | "Refused") {
                returned.extend(row.field_in_form::<Option<Id>>("attempt").ok()?);
            }
        }
        let mut live = BTreeSet::new();
        for (attempt, (by, at)) in &self.attempts {
            if !returned.contains(attempt) && self.reopened.as_ref() < Some(at) {
                live.insert(*by);
            }
        }
        Some(live)
    }

    fn open_for(
        &self,
        view: &dyn View,
        task: Id,
        agent: Id,
        origin: &str,
        place: &Place,
    ) -> Option<bool> {
        if self.cancelled
            || self.owners.len() != 1
            || !self.assignments.values().any(|a| a.to == agent)
        {
            return None;
        }
        let row = view.get(&RowKey::by_id(TABLE_ENTITY, task))?;
        let entity: EntityBody = row.read()?;
        if row.kind != Name::new("tasks.task")
            || !row.place.is_inside(place)
            || entity.fields.get("origin")? != origin
            || entity.fields.contains_key("ask")
        {
            return None;
        }
        if self.assignee(view, task, *self.owners.first()?)? != agent {
            return None;
        }
        // A failed try leaves the task open. A result without a try (including
        // tasks.fail) closes it, as does a successful try, unless explicitly redone.
        for (key, result) in view.scan(&TASK_RESULT, &task.to_stored()) {
            let id = id_of_key(&RowKey::new(TASK_RESULT, key))?;
            if !self.aside.contains(&id)
                && (result
                    .field_in_form::<Option<Id>>("attempt")
                    .ok()?
                    .is_none()
                    || result.field_in_form::<Outcome>("outcome").ok()? == Outcome::Done)
            {
                return Some(false);
            }
        }
        Some(self.closed.is_subset(&self.aside))
    }
}

pub(super) fn holds(view: &dyn View, place: &Place, origin: Id, agent: Id) -> bool {
    let mut tasks = BTreeMap::<Id, Task>::new();
    for (key, row) in view.scan(&TASK_FACT, &[]) {
        if row.kind != TASK_FACT || !row.place.is_inside(place) {
            continue;
        }
        let Ok(task) = row.field_in_form::<Id>("task") else {
            continue;
        };
        let facts = tasks.entry(task).or_default();
        if facts.add(RowKey::new(TASK_FACT, key), row).is_none() {
            // An unreadable fact is no proof of an open assignment.
            facts.cancelled = true;
        }
    }
    let origin = origin.to_hex();
    tasks
        .into_iter()
        .any(|(id, facts)| facts.open_for(view, id, agent, &origin, place) == Some(true))
}
