//! One thread of a room as the one rule reads it ([`thread_liveness`]). The rule hangs on a thread's root, on its newest
//! reply and on its own tasks, so a room is read thread by thread, however many turns it holds: no room meets
//! [`LIVENESS_FOLD_CEILING`]. Nothing here says a state: the rule does.

use crate::thread_liveness::{
    LIVENESS_FOLD_CEILING, RoomTurnLinks, ThreadLiveness, ThreadTask, thread_liveness,
};
use std::cmp::Reverse;

/// The moments of a thread, on the clock and in the unit of the `now` and the freshness it is read with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadMoments {
    /// `None`: the reader is not shown the root.
    pub root_at: Option<u64>,
    pub last_reply_at: Option<u64>,
    /// It was turned into a project.
    pub converted: bool,
}

/// A task made from the thread, as it stands now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskNow {
    /// `wait_since`: when its wait began, for one that waits.
    Open { wait_since: Option<u64> },
    /// `done_at`: when it was done, for one that did not end otherwise.
    Ended { done_at: Option<u64> },
}

/// The turns the rule is handed: the trunk the thread hangs from, its root and its newest reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    Trunk,
    Root,
    LastReply,
}

/// The reading of one thread. The rule asks for the newest end of the thread's tasks alone, so one ended task stands for
/// all. A thread of more OPEN tasks than one fold reads is read by as many as fit, those at work first and then the
/// newest waits: its state is that of the whole, its two counts stop there.
pub fn one_thread(
    thread: ThreadMoments,
    tasks: &[TaskNow],
    now: u64,
    fresh_for: u64,
) -> ThreadLiveness {
    let turn = |turn, thread_of, reply_to, at: Option<u64>| RoomTurnLinks {
        turn,
        thread_of,
        reply_to,
        at: at.unwrap_or(0),
        held: at.is_none(),
        audience_change: false,
        converted: thread.converted,
        tasks: Vec::new(),
    };
    let trunk = Some(Turn::Trunk);
    let turns = [
        turn(Turn::Trunk, None, None, None),
        turn(Turn::Root, trunk, None, thread.root_at),
        turn(
            Turn::LastReply,
            trunk,
            Some(Turn::Root),
            thread.last_reply_at,
        ),
    ];
    let mut waits = Vec::new();
    let mut done_at = None;
    for task in tasks {
        match *task {
            TaskNow::Open { wait_since } => waits.push(wait_since),
            TaskNow::Ended { done_at: at } => done_at = at.max(done_at),
        }
    }
    waits.sort_unstable_by_key(|since| (since.is_some(), Reverse(*since)));
    waits.truncate(LIVENESS_FOLD_CEILING - turns.len() - 1);
    let fact = |task, open, wait_since, completed_at| ThreadTask {
        task,
        thread: Turn::Root,
        open,
        wait_since,
        completed_at,
    };
    let open = waits
        .iter()
        .zip(1..)
        .map(|(since, n)| fact(n, true, *since, None));
    let tasks: Vec<ThreadTask<usize, Turn>> = open.chain([fact(0, false, None, done_at)]).collect();
    thread_liveness(&turns, &tasks, now, fresh_for)
        .expect("one thread's own turns and tasks, each once, under the ceiling")[&Turn::Root]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thread_liveness::ThreadState;
    use proptest::prelude::*;

    fn a_task() -> impl Strategy<Value = TaskNow> {
        let moment = || prop::option::of(0u64..60);
        prop_oneof![
            moment().prop_map(|wait_since| TaskNow::Open { wait_since }),
            moment().prop_map(|done_at| TaskNow::Ended { done_at }),
        ]
    }

    type AThread = (Option<u64>, Vec<(u64, bool)>, bool, Vec<TaskNow>);

    /// Its root's moment, its replies (each one's moment, and whether it answers the reply before it), whether it became
    /// a project, and its tasks.
    fn a_thread() -> impl Strategy<Value = AThread> {
        (
            prop::option::of(0u64..60),
            prop::collection::vec((0u64..60, any::<bool>()), 0..6),
            any::<bool>(),
            prop::collection::vec(a_task(), 0..5),
        )
    }

    proptest! {
        /// Every thread of a room, read by itself from its newest reply, reads as in the fold of all the room's turns
        /// and tasks together.
        #[test]
        fn a_room_read_thread_by_thread_reads_as_its_whole_fold(
            room in prop::collection::vec(a_thread(), 1..6),
            now in 0u64..90,
            fresh_for in 0u64..40,
        ) {
            let (mut turns, mut tasks) = (Vec::new(), Vec::new());
            for (n, (root_at, replies, converted, own)) in (0u32..).zip(&room) {
                let trunk = n * 100;
                let turn = |turn, thread_of, reply_to, at: Option<u64>| RoomTurnLinks {
                    turn,
                    thread_of,
                    reply_to,
                    at: at.unwrap_or(0),
                    held: at.is_none(),
                    audience_change: false,
                    converted: *converted,
                    tasks: Vec::new(),
                };
                turns.push(turn(trunk, None, None, Some(0)));
                turns.push(turn(trunk + 1, Some(trunk), None, *root_at));
                for (id, (at, answers_the_last)) in (trunk + 2..).zip(replies) {
                    let to = if *answers_the_last { id - 1 } else { trunk + 1 };
                    turns.push(turn(id, Some(trunk), Some(to), Some(*at)));
                }
                for task in own {
                    let (open, wait_since, completed_at) = match *task {
                        TaskNow::Open { wait_since } => (true, wait_since, None),
                        TaskNow::Ended { done_at } => (false, None, done_at),
                    };
                    let (task, thread) = (tasks.len(), trunk + 1);
                    tasks.push(ThreadTask { task, thread, open, wait_since, completed_at });
                }
            }
            let whole = thread_liveness(&turns, &tasks, now, fresh_for).expect("one room's turns");
            prop_assert_eq!(whole.len(), room.len());
            for (n, (root_at, replies, converted, own)) in (0u32..).zip(&room) {
                let moments = ThreadMoments {
                    root_at: *root_at,
                    last_reply_at: replies.iter().map(|(at, _)| *at).max(),
                    converted: *converted,
                };
                prop_assert_eq!(one_thread(moments, own, now, fresh_for), whole[&(n * 100 + 1)]);
            }
        }
    }

    /// One thread with more tasks than one fold reads is read all the same: a task at work keeps it active though every
    /// task before it waits, and with none at work it waits.
    #[test]
    fn a_thread_of_more_tasks_than_the_ceiling_is_read() {
        let quiet = ThreadMoments {
            root_at: Some(1),
            last_reply_at: Some(2),
            converted: false,
        };
        let waiting = TaskNow::Open {
            wait_since: Some(3),
        };
        let mut tasks = vec![waiting; LIVENESS_FOLD_CEILING];
        tasks.push(TaskNow::Ended { done_at: Some(4) });
        let state = |tasks: &[TaskNow]| one_thread(quiet, tasks, 100, 1).state;
        assert_eq!(state(&tasks), ThreadState::Waiting);
        tasks.push(TaskNow::Open { wait_since: None });
        assert_eq!(state(&tasks), ThreadState::Active);
    }
}
