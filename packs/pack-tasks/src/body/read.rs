//! The reads: `tasks.get`, `tasks.list`, `tasks.tree`. "Ready" and the state are worked out here, from the rows
//! this act's view gives; a task the reader is not shown is no task.

use super::rows::{Loaded, ceilings};
use super::{Act, done};
use crate::forms::{ListArgs, TaskRef, TaskSeen, TasksSeen, TreeArgs};
use crate::keys;
use crate::state::TaskState;
use crate::tree::Role;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::Batch;
use std::collections::BTreeMap;

impl Act<'_> {
    pub fn get(&self, args: TaskRef) -> Result<Answer, Refusal> {
        let task = self.load(args.task)?;
        done(&self.seen(&task, true, &BTreeMap::new()), Batch::new())
    }

    fn states(tasks: &[Loaded]) -> BTreeMap<Id, TaskState> {
        tasks.iter().map(|task| (task.id, task.state)).collect()
    }

    /// `tasks.list`: the tasks at the call's place, in the order of their ids (the same rows give the same list),
    /// from the row after `after`. One call loads at most the ceiling of tasks; `more` with `next` says where the
    /// next call goes on, so a live task is never hidden behind ended ones.
    pub fn list(&self, args: ListArgs) -> Result<Answer, Refusal> {
        let default = self.cx.settings.get(&keys::LIST_DEFAULT_COUNT).and_then(Value::as_int).unwrap_or(crate::declaration::defaults::LIST_DEFAULT_COUNT).clamp(1, ceilings::TASKS_READ as i64) as usize;
        let count = if args.count == 0 { default } else { (args.count as usize).min(ceilings::TASKS_READ) };
        let wanted = |task: &Loaded| {
            // What is still open with a person: the open asks that name them, and the open tasks assigned to them.
            let open_with = |person: Id| match task.meta.role {
                Role::Ask => task.state == TaskState::Asked && task.meta.ask.as_ref().is_some_and(|spec| spec.who.contains(&person)),
                _ => !task.state.is_end() && task.standing.assignee == Some(person),
            };
            let asked = args.asked.is_none_or(open_with);
            asked && args.origin.is_none_or(|origin| task.meta.origin == Some(origin)) && args.role.is_none_or(|role| task.meta.role == role) && !(args.live_only && task.state.is_end())
        };
        let walked = self.walk(args.after, ceilings::TASKS_READ, wanted);
        let states = Self::states(&walked.tasks);
        let seen: Vec<(u32, TaskSeen)> = walked.tasks.iter().take(count).map(|task| (0, self.seen(task, false, &states))).collect();
        // Cut at the count: the next call goes on after the last task given; else after the last row walked.
        let next = if walked.tasks.len() > seen.len() { seen.last().map(|(_, last)| last.task) } else { walked.next };
        done(&TasksSeen { more: next.is_some(), tasks: seen, unreadable: walked.unreadable, next }, Batch::new())
    }

    /// `tasks.tree`: a task and what hangs under it, depth first, each task after its parent, from the row after
    /// `after`. A part of a ROOTED tree that does not hold the root (a later part) gives the part's tasks under that
    /// root, each at its depth under the root.
    pub fn tree(&self, args: TreeArgs) -> Result<Answer, Refusal> {
        let walked = self.walk(args.after, ceilings::TASKS_WALKED, |_| true);
        let (tasks, next, unreadable) = (walked.tasks, walked.next, walked.unreadable);
        let states = Self::states(&tasks);
        let depth_most = if args.depth == 0 { ceilings::TREE_DEPTH } else { args.depth.min(ceilings::TREE_DEPTH) };
        let by_id: BTreeMap<Id, &Loaded> = tasks.iter().map(|task| (task.id, task)).collect();
        let mut children: BTreeMap<Option<Id>, Vec<Id>> = BTreeMap::new();
        for task in &tasks {
            // A task whose parent is not among the tasks here hangs at the top: its parent is not shown or not here.
            children.entry(task.meta.parent.filter(|parent| by_id.contains_key(parent))).or_default().push(task.id);
        }
        let mut out = Vec::new();
        // An explicit stack: a chain of parents a caller made cannot overflow the call stack, and a cycle ends at the depth.
        // How deep under the root a task of this part hangs: its parents are climbed, one outside the part read once
        // through this act's view, as far as the depth asked. `None`: it does not hang under the root.
        let mut parents: BTreeMap<Id, Option<Id>> = BTreeMap::new();
        let mut depth_under = |root: Id, mut at: Id| -> Option<u32> {
            for depth in 1..=depth_most {
                at = match by_id.get(&at) {
                    Some(task) => task.meta.parent,
                    None => *parents.entry(at).or_insert_with(|| self.try_load(at).and_then(|task| task.meta.parent)),
                }?;
                if at == root {
                    return Some(depth);
                }
            }
            None
        };
        let mut stack: Vec<(u32, Id)> = match args.root {
            // The root, where this part holds it, and every task of the part that hangs under the root by a parent
            // the part does not hold (the root or a task between them was in another part).
            Some(root) => {
                let root = self.load(root)?.id;
                children.get(&None).into_iter().flatten().rev().filter(|top| **top != root).filter_map(|top| Some((depth_under(root, *top)?, *top))).chain([(0, root)]).collect()
            }
            None => children.get(&None).into_iter().flatten().rev().map(|id| (0, *id)).collect(),
        };
        while let Some((depth, id)) = stack.pop() {
            let Some(task) = by_id.get(&id) else { continue };
            out.push((depth, self.seen(task, false, &states)));
            if depth < depth_most && out.len() < ceilings::TASKS_WALKED {
                stack.extend(children.get(&Some(id)).into_iter().flatten().rev().map(|child| (depth + 1, *child)));
            }
        }
        // Cut at the ceiling of one walk: `next` is where the next call goes on (its `after`); with no root, a task
        // whose parent was in an earlier part hangs at the top of its own part.
        done(&TasksSeen { tasks: out, more: next.is_some(), unreadable, next }, Batch::new())
    }
}
