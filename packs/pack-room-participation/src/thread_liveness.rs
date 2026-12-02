// PORTED FROM crates/oneiron/src/workspace_roster/rooms/liveness.rs @ fc850abbb26
// (with the rule of `offer_liveness.rs` of the same folder: a card ages out with its thread)
//! When a thread is live: active, waiting or quiet, read from the room's turns, its open tasks, their waits and the
//! time of the last message; nothing is stored. The moment and the freshness are arguments.

use std::collections::{BTreeMap, BTreeSet};

/// The most turns and task ids together one fold reads; more is refused, naming this ceiling.
pub const LIVENESS_FOLD_CEILING: usize = 1 << 16;

/// One turn of a room, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomTurnLinks<T, K> {
    pub turn: T,
    /// The trunk turn a thread hangs from; a reply in a thread carries the same anchor.
    pub thread_of: Option<T>,
    pub reply_to: Option<T>,
    /// Its moment, in seconds.
    pub at: u64,
    /// Held back from the reader (FIX 5658): it gives no activity; a held root still lists.
    pub held: bool,
    /// It only records a change of a private thread's audience (FIX 6544): as a reply it gives no activity.
    pub audience_change: bool,
    /// Its root was turned into a project: the thread is quiet in this room.
    pub converted: bool,
    /// The tasks stamped on it, bound to its thread's root.
    pub tasks: Vec<K>,
}

/// One task bound to a thread, as the caller read it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadTask<K, T> {
    pub task: K,
    pub thread: T,
    pub open: bool,
    /// The moment an open task's wait began (an ask, a hold, a person's task).
    pub wait_since: Option<u64>,
    /// The moment a closed task was completed; a completion seen folds the thread even when its result is withheld.
    pub completed_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThreadState {
    Active,
    Waiting,
    Quiet,
}

/// One thread's reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadLiveness {
    pub state: ThreadState,
    pub last_message_at: u64,
    pub open_tasks: usize,
    pub waits: usize,
}

/// Why a fold refused its input: each is a list that cannot be one room's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LivenessRefusal {
    /// More turns and task ids than [`LIVENESS_FOLD_CEILING`].
    FoldCeiling,
    DuplicateTurn,
    /// A thread root anchored on itself, or on a turn the list does not hold.
    RootAnchor,
    /// A reply to a turn the list does not hold.
    MissingParent,
    ReplyCycle,
    /// One task bound to two threads of the room.
    TaskInTwoThreads,
    DuplicateTaskFact,
    /// A task fact of a thread the turns hold no root of.
    UnknownThread,
    /// A wait on a closed task, or a completion of an open one.
    TaskStateConflict,
}

/// A root names a trunk anchor and replies to nothing or to that anchor; a reply in a thread carries the same anchor
/// but answers a turn inside the thread.
pub fn is_thread_root<T: PartialEq>(thread_of: Option<&T>, reply_to: Option<&T>) -> bool {
    thread_of.is_some_and(|anchor| reply_to.is_none_or(|parent| parent == anchor))
}

/// Each turn's thread root: a root is its own, a reply resolves to its parent's, a trunk turn has none. Each walk is
/// remembered, so the whole map costs one pass. Refuses a duplicate turn, a root anchored on itself, a reply to a turn
/// the list does not hold, and a cycle.
pub fn thread_roots<T: Ord + Clone, K>(
    turns: &[RoomTurnLinks<T, K>],
) -> Result<BTreeMap<T, T>, LivenessRefusal> {
    if turns.len() > LIVENESS_FOLD_CEILING {
        return Err(LivenessRefusal::FoldCeiling);
    }
    let mut by_id = BTreeMap::new();
    let mut roots = BTreeSet::new();
    for turn in turns {
        if by_id.insert(&turn.turn, turn).is_some() {
            return Err(LivenessRefusal::DuplicateTurn);
        }
        if is_thread_root(turn.thread_of.as_ref(), turn.reply_to.as_ref()) {
            if turn.thread_of.as_ref() == Some(&turn.turn) {
                return Err(LivenessRefusal::RootAnchor);
            }
            roots.insert(&turn.turn);
        }
    }
    let mut known: BTreeMap<&T, Option<&T>> = BTreeMap::new();
    let mut result = BTreeMap::new();
    for turn in turns {
        let mut cursor = &turn.turn;
        let mut path = Vec::new();
        let mut seen = BTreeSet::new();
        let found = loop {
            if roots.contains(cursor) {
                break Some(cursor);
            }
            if let Some(cached) = known.get(cursor) {
                break *cached;
            }
            if !seen.insert(cursor) {
                return Err(LivenessRefusal::ReplyCycle);
            }
            path.push(cursor);
            let links = by_id.get(cursor).ok_or(LivenessRefusal::MissingParent)?;
            match &links.reply_to {
                Some(parent) => cursor = parent,
                None => break None,
            }
        };
        for member in path {
            known.insert(member, found);
        }
        if let Some(root) = found {
            result.insert(turn.turn.clone(), root.clone());
        }
    }
    Ok(result)
}

/// The thread each stamped task binds to: the root of the turn that names it. A task cannot belong to two threads
/// of one room.
pub fn task_threads<T: Ord + Clone, K: Ord + Clone>(
    turns: &[RoomTurnLinks<T, K>],
    roots: &BTreeMap<T, T>,
) -> Result<BTreeMap<K, T>, LivenessRefusal> {
    let mut bindings = BTreeMap::new();
    for turn in turns {
        let Some(root) = roots.get(&turn.turn) else {
            continue;
        };
        for task in &turn.tasks {
            if bindings
                .insert(task.clone(), root.clone())
                .is_some_and(|prior| prior != *root)
            {
                return Err(LivenessRefusal::TaskInTwoThreads);
            }
        }
    }
    Ok(bindings)
}

/// The freshness a reading uses: talk's Setting, narrowed by the caller's own wish, never widened by it.
pub fn narrowed_freshness(setting: u64, asked: Option<u64>) -> u64 {
    asked.map_or(setting, |asked| asked.min(setting))
}

/// Every thread of the room, active, waiting or quiet at `now`, with `fresh_for` seconds of freshness after the
/// last message (talk's Setting; the caller's narrower wish may lower it, never raise it). In order: a thread whose
/// tasks completed with no reply since, no open task and no wait is quiet; a thread turned into a project is quiet;
/// a thread with more open tasks than waits is active, and so is a fresh one with no wait or with a reply newer
/// than its last wait and completion; else one with a wait is waiting; else quiet.
pub fn thread_liveness<T: Ord + Clone, K: Ord + Clone>(
    turns: &[RoomTurnLinks<T, K>],
    tasks: &[ThreadTask<K, T>],
    now: u64,
    fresh_for: u64,
) -> Result<BTreeMap<T, ThreadLiveness>, LivenessRefusal> {
    let read = turns.iter().fold(tasks.len(), |count, turn| {
        count.saturating_add(1 + turn.tasks.len())
    });
    if read > LIVENESS_FOLD_CEILING {
        return Err(LivenessRefusal::FoldCeiling);
    }
    let root_of = thread_roots(turns)?;
    let ids: BTreeSet<&T> = turns.iter().map(|turn| &turn.turn).collect();
    struct Fold {
        last_message_at: u64,
        last_reply: Option<u64>,
        open_tasks: usize,
        wait_since: Vec<u64>,
        completed: Option<u64>,
        converted: bool,
    }
    let mut threads = BTreeMap::new();
    for turn in turns
        .iter()
        .filter(|turn| root_of.get(&turn.turn) == Some(&turn.turn))
    {
        if turn
            .thread_of
            .as_ref()
            .is_none_or(|anchor| !ids.contains(anchor))
        {
            return Err(LivenessRefusal::RootAnchor);
        }
        // FIX 5658: a held root gives no activity; it still lists.
        let fold = Fold {
            last_message_at: if turn.held { 0 } else { turn.at },
            last_reply: None,
            open_tasks: 0,
            wait_since: Vec::new(),
            completed: None,
            converted: turn.converted,
        };
        threads.insert(turn.turn.clone(), fold);
    }
    for turn in turns
        .iter()
        .filter(|turn| !turn.held && !turn.audience_change)
    {
        let Some(root) = root_of.get(&turn.turn).filter(|root| **root != turn.turn) else {
            continue;
        };
        if let Some(thread) = threads.get_mut(root) {
            thread.last_message_at = thread.last_message_at.max(turn.at);
            thread.last_reply = Some(thread.last_reply.map_or(turn.at, |at| at.max(turn.at)));
        }
    }
    let mut seen_tasks = BTreeSet::new();
    for fact in tasks {
        if !seen_tasks.insert(&fact.task) {
            return Err(LivenessRefusal::DuplicateTaskFact);
        }
        let thread = threads
            .get_mut(&fact.thread)
            .ok_or(LivenessRefusal::UnknownThread)?;
        if fact.open {
            if fact.completed_at.is_some() {
                return Err(LivenessRefusal::TaskStateConflict);
            }
            thread.open_tasks += 1;
            thread.wait_since.extend(fact.wait_since);
        } else if fact.wait_since.is_some() {
            return Err(LivenessRefusal::TaskStateConflict);
        }
        if let Some(at) = fact.completed_at {
            thread.completed = Some(thread.completed.map_or(at, |prior| prior.max(at)));
        }
    }
    Ok(threads
        .into_iter()
        .map(|(id, thread)| {
            let waits = thread.wait_since.len();
            let quiet_after_completion = thread.completed.is_some_and(|completed| {
                thread.last_reply.is_none_or(|reply| reply <= completed)
                    && thread.open_tasks == 0
                    && waits == 0
            });
            let fresh = thread.last_message_at.saturating_add(fresh_for) >= now;
            let replied_since_waits = thread.last_reply.is_some_and(|reply| {
                let since = thread.wait_since.iter().copied().max().unwrap_or(0);
                reply > since.max(thread.completed.unwrap_or(0))
            });
            let (state, open_tasks, waits) = if quiet_after_completion {
                (ThreadState::Quiet, thread.open_tasks, waits)
            } else if thread.converted {
                // The tasks live on in the new project; their work does not reopen the thread here.
                (ThreadState::Quiet, 0, 0)
            } else if thread.open_tasks > waits || (fresh && (waits == 0 || replied_since_waits)) {
                (ThreadState::Active, thread.open_tasks, waits)
            } else if waits > 0 {
                (ThreadState::Waiting, thread.open_tasks, waits)
            } else {
                (ThreadState::Quiet, thread.open_tasks, waits)
            };
            (
                id,
                ThreadLiveness {
                    state,
                    last_message_at: thread.last_message_at,
                    open_tasks,
                    waits,
                },
            )
        })
        .collect())
}

/// Of `threads`, those the reading lists quiet: an open card in such a thread ages out with it. A thread the reading
/// does not hold ends nothing.
pub fn ended_threads<T: Ord + Clone>(
    reading: &BTreeMap<T, ThreadLiveness>,
    threads: &BTreeSet<T>,
) -> BTreeSet<T> {
    threads
        .iter()
        .filter(|thread| {
            reading
                .get(*thread)
                .is_some_and(|live| live.state == ThreadState::Quiet)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(
        id: u8,
        thread_of: Option<u8>,
        reply_to: Option<u8>,
        at: u64,
    ) -> RoomTurnLinks<u8, u16> {
        RoomTurnLinks {
            turn: id,
            thread_of,
            reply_to,
            at,
            held: false,
            audience_change: false,
            converted: false,
            tasks: Vec::new(),
        }
    }

    fn task(id: u16, thread: u8, open: bool) -> ThreadTask<u16, u8> {
        ThreadTask {
            task: id,
            thread,
            open,
            wait_since: None,
            completed_at: None,
        }
    }

    /// Trunk 1; thread 2 hangs from it; 3 replies to 2, 4 to 3.
    fn room() -> Vec<RoomTurnLinks<u8, u16>> {
        vec![
            turn(1, None, None, 100),
            turn(2, Some(1), None, 110),
            turn(3, Some(1), Some(2), 120),
            turn(4, Some(1), Some(3), 130),
        ]
    }

    fn state(
        turns: &[RoomTurnLinks<u8, u16>],
        tasks: &[ThreadTask<u16, u8>],
        now: u64,
    ) -> ThreadState {
        thread_liveness(turns, tasks, now, 60).expect("one room's turns")[&2].state
    }

    #[test]
    fn every_reply_resolves_to_its_root_and_a_trunk_turn_to_none() {
        let roots = thread_roots(&room()).expect("one room's turns");
        assert_eq!(roots, BTreeMap::from([(2, 2), (3, 2), (4, 2)]));
        assert!(
            is_thread_root(Some(&1), Some(&1)),
            "a root may reply to its own anchor"
        );
        assert!(!is_thread_root::<u8>(None, None));
    }

    #[test]
    fn lists_that_cannot_be_one_rooms_are_refused() {
        let mut twice = room();
        twice.push(turn(4, None, None, 1));
        assert_eq!(thread_roots(&twice), Err(LivenessRefusal::DuplicateTurn));
        assert_eq!(
            thread_roots(&[turn(5, Some(5), None, 1)]),
            Err(LivenessRefusal::RootAnchor)
        );
        assert_eq!(
            thread_roots(&[turn(5, None, Some(6), 1)]),
            Err(LivenessRefusal::MissingParent)
        );
        assert_eq!(
            thread_roots(&[turn(5, None, Some(6), 1), turn(6, None, Some(5), 1)]),
            Err(LivenessRefusal::ReplyCycle)
        );
        let mut orphan = room();
        orphan.remove(0);
        assert_eq!(
            thread_liveness(&orphan, &[], 0, 60),
            Err(LivenessRefusal::RootAnchor),
            "the anchor is not held"
        );
        let mut bound = room();
        bound[1].tasks.push(7);
        bound.push(turn(5, Some(1), None, 140));
        bound[4].tasks.push(7);
        let roots = thread_roots(&bound).expect("one room's turns");
        assert_eq!(
            task_threads(&bound, &roots),
            Err(LivenessRefusal::TaskInTwoThreads)
        );
        assert_eq!(
            thread_liveness(&room(), &[task(7, 2, true), task(7, 2, true)], 0, 60),
            Err(LivenessRefusal::DuplicateTaskFact)
        );
        assert_eq!(
            thread_liveness(&room(), &[task(7, 9, true)], 0, 60),
            Err(LivenessRefusal::UnknownThread)
        );
        let closed_waiting = ThreadTask {
            wait_since: Some(1),
            ..task(7, 2, false)
        };
        assert_eq!(
            thread_liveness(&room(), &[closed_waiting], 0, 60),
            Err(LivenessRefusal::TaskStateConflict)
        );
        let open_completed = ThreadTask {
            completed_at: Some(1),
            ..task(7, 2, true)
        };
        assert_eq!(
            thread_liveness(&room(), &[open_completed], 0, 60),
            Err(LivenessRefusal::TaskStateConflict)
        );
    }

    #[test]
    fn a_long_reply_chain_resolves_in_one_pass_under_the_ceiling() {
        let trunk = RoomTurnLinks {
            turn: 0u32,
            thread_of: None,
            reply_to: None,
            at: 0,
            held: false,
            audience_change: false,
            converted: false,
            tasks: Vec::<u16>::new(),
        };
        let chain = (1..=20_000u32).map(|id| RoomTurnLinks {
            turn: id,
            thread_of: Some(0),
            reply_to: (id > 1).then(|| id - 1),
            at: u64::from(id),
            ..trunk.clone()
        });
        let turns: Vec<_> = std::iter::once(trunk.clone()).chain(chain).collect();
        let roots = thread_roots(&turns).expect("under the ceiling");
        assert_eq!(roots.len(), 20_000);
        assert!(roots.values().all(|root| *root == 1));
        let over = vec![trunk; LIVENESS_FOLD_CEILING + 1];
        assert_eq!(thread_roots(&over), Err(LivenessRefusal::FoldCeiling));
    }

    #[test]
    fn fresh_messages_or_more_open_tasks_than_waits_keep_a_thread_active() {
        assert_eq!(
            state(&room(), &[], 190),
            ThreadState::Active,
            "130 + 60 >= 190"
        );
        assert_eq!(state(&room(), &[], 191), ThreadState::Quiet);
        assert_eq!(
            state(&room(), &[task(7, 2, true)], 10_000),
            ThreadState::Active,
            "an open task with no wait"
        );
        let waiting = ThreadTask {
            wait_since: Some(125),
            ..task(7, 2, true)
        };
        assert_eq!(
            state(&room(), std::slice::from_ref(&waiting), 10_000),
            ThreadState::Waiting
        );
        assert_eq!(
            state(&room(), &[waiting], 150),
            ThreadState::Active,
            "fresh, and the reply at 130 is newer than the wait"
        );
        let later_wait = ThreadTask {
            wait_since: Some(135),
            ..task(7, 2, true)
        };
        assert_eq!(
            state(&room(), &[later_wait], 150),
            ThreadState::Waiting,
            "fresh, but no reply since the wait"
        );
    }

    #[test]
    fn a_completed_thread_is_quiet_until_a_later_reply_and_a_converted_one_stays_quiet() {
        let done = ThreadTask {
            completed_at: Some(130),
            ..task(7, 2, false)
        };
        assert_eq!(
            state(&room(), std::slice::from_ref(&done), 131),
            ThreadState::Quiet,
            "no reply after the completion"
        );
        let mut replied = room();
        replied.push(turn(5, Some(1), Some(4), 140));
        assert_eq!(
            state(&replied, &[done], 150),
            ThreadState::Active,
            "a later reply lists it again"
        );
        let mut converted = room();
        converted[1].converted = true;
        let reading =
            thread_liveness(&converted, &[task(7, 2, true)], 130, 60).expect("one room's turns");
        assert_eq!(
            reading[&2],
            ThreadLiveness {
                state: ThreadState::Quiet,
                last_message_at: 130,
                open_tasks: 0,
                waits: 0
            }
        );
    }

    #[test]
    fn a_held_turn_gives_no_activity_and_a_held_root_still_lists() {
        // FIX 5658.
        let mut held = room();
        for turn in &mut held[1..] {
            turn.held = true;
        }
        let reading = thread_liveness(&held, &[], 10, 60).expect("one room's turns");
        assert_eq!(reading[&2].last_message_at, 0);
        assert_eq!(
            reading[&2].state,
            ThreadState::Active,
            "0 + 60 >= 10: its zero time still reads fresh early on"
        );
        assert_eq!(
            thread_liveness(&held, &[], 61, 60).expect("one room's turns")[&2].state,
            ThreadState::Quiet
        );
    }

    #[test]
    fn a_change_of_the_audience_is_no_reply_and_no_message() {
        // FIX 6544.
        let mut changed = room();
        changed[3].audience_change = true;
        let reading = thread_liveness(&changed, &[], 0, 60).expect("one room's turns");
        assert_eq!(reading[&2].last_message_at, 120);
        let done = ThreadTask {
            completed_at: Some(125),
            ..task(7, 2, false)
        };
        let reading = thread_liveness(&changed, &[done], 126, 60).expect("one room's turns");
        assert_eq!(
            reading[&2].state,
            ThreadState::Quiet,
            "the change at 130 relists nothing"
        );
    }

    #[test]
    fn a_callers_freshness_only_narrows_the_setting() {
        assert_eq!(narrowed_freshness(600, None), 600);
        assert_eq!(narrowed_freshness(600, Some(60)), 60);
        assert_eq!(narrowed_freshness(600, Some(6_000)), 600);
    }

    #[test]
    fn a_card_ages_out_only_with_a_quiet_thread_the_reading_holds() {
        let reading = thread_liveness(&room(), &[], 1_000, 60).expect("one room's turns");
        assert_eq!(
            ended_threads(&reading, &BTreeSet::from([2, 9])),
            BTreeSet::from([2])
        );
        let live = thread_liveness(&room(), &[], 150, 60).expect("one room's turns");
        assert!(ended_threads(&live, &BTreeSet::from([2])).is_empty());
    }
}
