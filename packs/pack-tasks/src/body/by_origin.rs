//! `tasks.by_origin`: what a thread's state needs of the tasks made from it (`CreateArgs::origin`): whether each is
//! open, since when it waits, who it is with and when it was done. Ids and moments, no word of a task.

use super::newest::made;
use super::rows::{Loaded, ceilings};
use super::{Act, done};
use crate::forms::{ByOriginArgs, ByOriginSeen, OriginTask};
use crate::state::{ReportKind, TaskState};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Batch;
use core_pack_api::{ActContext, Answer};
use std::collections::BTreeMap;

impl Act<'_> {
    /// The call's place and each further one, one after the other and each to its last task. The view gives a reader the
    /// rows it may read wherever they stand, so a place it may not read has no task for it.
    pub(super) fn by_origin(&self, args: ByOriginArgs) -> Result<Answer, Refusal> {
        let (mut tasks, mut unreadable) = (BTreeMap::new(), 0);
        for place in std::iter::once(self.cx.place).chain(args.also) {
            let cx = ActContext {
                place,
                ..self.cx.clone()
            };
            let there = Act {
                body: self.body,
                cx: &cx,
                view: self.view,
                core: self.core,
                everywhere: false,
            };
            let mut from = None;
            loop {
                let walked = ready!(there.walk_where(
                    from,
                    ceilings::TASKS_READ,
                    |meta| meta.origin.is_some(),
                    |task| Ok(task.meta.origin.is_some()),
                ));
                unreadable += walked.unreadable;
                tasks.extend(
                    walked
                        .tasks
                        .iter()
                        .filter_map(|task| Some((task.id, told(task)?))),
                );
                match walked.next {
                    Some(next) => from = Some(next),
                    None => break,
                }
            }
        }
        done(
            &ByOriginSeen {
                tasks: tasks.into_values().collect(),
                unreadable,
            },
            Batch::new(),
        )
    }
}

fn told(task: &Loaded) -> Option<OriginTask> {
    let origin = task.meta.origin?;
    let open = !task.state.is_end();
    let assigned_at = task
        .standing
        .assignment
        .and_then(|fact| task.facts.iter().find(|seen| seen.id == fact));
    Some(OriginTask {
        task: task.id,
        place: task.place,
        origin,
        open,
        wait_since: waits_since(task).filter(|_| open),
        with: task
            .standing
            .assignee
            .zip(assigned_at.map(|seen| seen.at))
            .filter(|_| open),
        completed_at: task
            .closing()
            .filter(|_| task.state == TaskState::Done)
            .map(|(seen, _)| seen.at),
    })
}

/// Since when the task waits, by the newest word that says so: a block told again after a reply waits from then on.
fn waits_since(task: &Loaded) -> Option<Moment> {
    let open_try = task.standing.holder.map(|holder| holder.attempt);
    match task.state {
        TaskState::Asked => made(task).map(|seen| seen.at),
        TaskState::Blocked => {
            let waits = [
                ReportKind::Blocked,
                ReportKind::InReview,
                ReportKind::ReviewHandedOn,
            ];
            let of_the_try = task
                .reports
                .iter()
                .map(|(seen, _)| seen)
                .filter(|seen| seen.attempt == open_try);
            of_the_try
                .filter(|seen| waits.contains(&seen.kind))
                .map(|seen| seen.at)
                .max()
        }
        _ => {
            let held = task
                .pauses
                .history
                .iter()
                .filter(|pause| task.pauses.active.contains(&pause.id));
            held.map(|pause| pause.at).max()
        }
    }
}
