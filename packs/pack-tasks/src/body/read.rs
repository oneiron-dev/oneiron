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

    /// `tasks.list`: the tasks at the call's place, in the order of their ids (the same rows give the same list).
    pub fn list(&self, args: ListArgs) -> Result<Answer, Refusal> {
        let (tasks, more_here, unreadable) = self.tasks_here();
        let states = Self::states(&tasks);
        let default = self.cx.settings.get(&keys::LIST_DEFAULT_COUNT).and_then(Value::as_int).unwrap_or(crate::declaration::defaults::LIST_DEFAULT_COUNT).clamp(1, ceilings::TASKS_READ as i64) as usize;
        let count = if args.count == 0 { default } else { (args.count as usize).min(ceilings::TASKS_READ) };
        let wanted = |task: &&Loaded| {
            // What is still open with a person: the open asks that name them, and the open tasks assigned to them.
            let open_with = |person: Id| match task.meta.role {
                Role::Ask => task.state == TaskState::Asked && task.meta.ask.as_ref().is_some_and(|spec| spec.who.contains(&person)),
                _ => !task.state.is_end() && task.standing.assignee == Some(person),
            };
            let asked = args.asked.is_none_or(open_with);
            asked && args.origin.is_none_or(|origin| task.meta.origin == Some(origin)) && args.role.is_none_or(|role| task.meta.role == role) && !(args.live_only && task.state.is_end())
        };
        let matched: Vec<&Loaded> = tasks.iter().filter(wanted).collect();
        let seen: Vec<(u32, TaskSeen)> = matched.iter().take(count).map(|task| (0, self.seen(task, false, &states))).collect();
        done(&TasksSeen { more: more_here || matched.len() > seen.len(), tasks: seen, unreadable }, Batch::new())
    }

    /// `tasks.tree`: a task and what hangs under it, depth first, each task after its parent.
    pub fn tree(&self, args: TreeArgs) -> Result<Answer, Refusal> {
        let (tasks, more, unreadable) = self.tasks_here();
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
        let mut stack: Vec<(u32, Id)> = match args.root {
            Some(root) => vec![(0, self.load(root)?.id)],
            None => children.get(&None).into_iter().flatten().rev().map(|id| (0, *id)).collect(),
        };
        while let Some((depth, id)) = stack.pop() {
            let Some(task) = by_id.get(&id) else { continue };
            out.push((depth, self.seen(task, false, &states)));
            if depth < depth_most && out.len() < ceilings::TASKS_READ {
                stack.extend(children.get(&Some(id)).into_iter().flatten().rev().map(|child| (depth + 1, *child)));
            }
        }
        done(&TasksSeen { tasks: out, more, unreadable }, Batch::new())
    }
}
