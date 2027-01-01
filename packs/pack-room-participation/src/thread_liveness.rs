// PORTED FROM crates/oneiron/src/workspace_roster/rooms/liveness.rs @ fc850abbb26
// (with the rule of `offer_liveness.rs` of the same folder: a card ages out with its thread)
//! When a thread is live: active, waiting or quiet, read from the room's turns, its open tasks, their waits and the
//! time of the last message; nothing is stored. The moment and the freshness are arguments.

use serde::{Deserialize, Serialize};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
            .is_some_and(|anchor| !ids.contains(anchor))
        {
            return Err(LivenessRefusal::RootAnchor);
        }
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
        {
            let thread = threads.get_mut(root).expect("root already folded");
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

    fn turn(turn: u32, thread_of: Option<u32>, reply_to: Option<u32>, at: u64) -> RoomTurnLinks<u32, u16> {
        RoomTurnLinks {
            turn,
            thread_of,
            reply_to,
            at,
            held: false,
            audience_change: false,
            converted: false,
            tasks: vec![],
        }
    }

    fn room() -> Vec<RoomTurnLinks<u32, u16>> {
        vec![
            turn(1, None, None, 100),
            turn(2, Some(1), None, 110),
            turn(3, Some(1), Some(2), 120),
            turn(4, Some(1), Some(3), 130),
        ]
    }

    #[test]
    fn lists_that_cannot_be_one_rooms_are_refused() {
        use LivenessRefusal::*;
        let mut duplicate = room();
        duplicate.push(turn(4, None, None, 1));
        let orphan = turn(5, None, Some(6), 1);
        for (turns, error) in [
            (duplicate, DuplicateTurn),
            (vec![turn(5, Some(5), None, 1)], RootAnchor),
            (vec![orphan.clone()], MissingParent),
            (vec![orphan, turn(6, None, Some(5), 1)], ReplyCycle),
        ] {
            assert_eq!(thread_roots(&turns), Err(error));
        }
        assert_eq!(thread_liveness(&room()[1..], &[], 0, 60), Err(RootAnchor));
        let mut bound = room();
        bound.push(turn(5, Some(1), None, 140));
        for i in [1, 4] {
            bound[i].tasks.push(7);
        }
        assert_eq!(task_threads(&bound, &thread_roots(&bound).unwrap()), Err(TaskInTwoThreads));

        let task = ThreadTask { task: 7, thread: 2, open: true, wait_since: None, completed_at: None };
        for (facts, error) in [
            (vec![task.clone(); 2], DuplicateTaskFact),
            (vec![ThreadTask { thread: 9, ..task }], UnknownThread),
            (vec![ThreadTask { open: false, wait_since: Some(1), ..task }], TaskStateConflict),
            (vec![ThreadTask { completed_at: Some(1), ..task }], TaskStateConflict),
        ] {
            assert_eq!(thread_liveness(&room(), &facts, 0, 60), Err(error));
        }
    }

    #[test]
    fn a_long_reply_chain_resolves_in_one_pass_under_the_ceiling() {
        let trunk = turn(0, None, None, 0);
        let chain = (1..=20_000).map(|id| turn(id, Some(0), (id > 1).then_some(id - 1), u64::from(id)));
        let turns: Vec<_> = std::iter::once(trunk.clone()).chain(chain).collect();
        let roots = thread_roots(&turns).unwrap();
        assert_eq!(roots.len(), 20_000);
        assert!(roots.values().all(|root| *root == 1));
        let over = vec![trunk; LIVENESS_FOLD_CEILING + 1];
        assert_eq!(thread_roots(&over), Err(LivenessRefusal::FoldCeiling));
    }

    #[test]
    fn a_held_turn_gives_no_activity_and_a_held_root_still_lists() {
        let mut held = room();
        for turn in &mut held[1..] {
            turn.held = true;
        }
        for (now, state) in [(10, ThreadState::Active), (60, ThreadState::Active), (61, ThreadState::Quiet)] {
            let live = thread_liveness(&held, &[], now, 60).unwrap();
            assert_eq!((live[&2].last_message_at, live[&2].state), (0, state));
        }
    }

    #[test]
    fn a_change_of_the_audience_is_no_reply_and_no_message() {
        let mut changed = room();
        changed[3].audience_change = true;
        let live = thread_liveness(&changed, &[], 0, 60).unwrap();
        assert_eq!(live[&2].last_message_at, 120);
        let done = ThreadTask { task: 7, thread: 2, open: false, wait_since: None, completed_at: Some(125) };
        let live = thread_liveness(&changed, &[done], 126, 60).unwrap();
        assert_eq!(live[&2].state, ThreadState::Quiet);
    }
}
