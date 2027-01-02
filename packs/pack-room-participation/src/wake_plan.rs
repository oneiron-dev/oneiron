//! The wakes of one stretch of heard turns (the design's parts 4.1 and 4.5), from plain values: each turn's stamped
//! fields and what the roster's read said of its room. One turn is read once however often the feed tells it; each
//! turn wakes whom [`whom_a_turn_wakes`] says; and a burst of human turns that name nobody wakes its one agent once,
//! for the newest turn of the burst. The body asks `dispatch.wake` for each wake, whose id is the fingerprint of the
//! agent, its facet and the cause: a turn heard again in a later stretch gives no second wake.

use crate::facet_wake::facet_wakes;
use crate::wake_rule::{
    NewTurn, UnnamedWake, WakeCause, WakeRefusal, WakeableRoom, whom_a_turn_wakes,
};
use std::collections::{BTreeMap, BTreeSet};

/// What the roster's read gives for one turn, as plain values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomValues<A> {
    /// The agents that may be woken there now: on the room's roster as agents, and in a private thread's audience.
    pub wakeable: BTreeSet<A>,
    /// Agents watching unaddressed posts whose posture is not silent.
    pub watchers: BTreeSet<A>,
    pub speaker_is_human: bool,
    /// The agents among the people the turn addresses.
    pub named_agents: Vec<A>,
    /// The facets the turn names of the people it addresses (`@mira:lab`); nothing of who is named with none.
    pub named_facets: BTreeMap<A, BTreeSet<String>>,
    pub explicitly_addressed: bool,
    pub thread_participants: BTreeSet<A>,
    /// Under a human's turn that answers an agent's own turn: that agent.
    pub answers_turn_of: Option<A>,
    /// The holders of an open task of the turn's thread.
    pub task_holders: BTreeSet<A>,
    pub unnamed_wake: UnnamedWake,
    /// The room's host and whether its posture there is chime.
    pub host: Option<(A, bool)>,
    /// The writer's own companion and whether its posture there is chime.
    pub writers_companion: Option<(A, bool)>,
}

/// One heard turn: its id, where it stands (the room and the thread, as one value), who wrote it, and its room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeardTurn<T, W, A> {
    pub turn: T,
    pub stands_in: W,
    pub speaker: A,
    pub room: RoomValues<A>,
}

/// One wake to ask of `dispatch.wake`: the agent, the facet it is woken as, and the turn that is its cause.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WakeAsked<T, A> {
    pub turn: T,
    pub agent: A,
    /// `None`: the turn names no facet of it.
    pub facet_id: Option<String>,
    pub cause: WakeCause,
}

/// The wakes of a stretch, in the order of its turns, then of the agents.
pub fn wakes_of_a_stretch<T: Ord + Clone, W: Ord + Clone, A: Ord + Clone>(stretch: &[HeardTurn<T, W, A>]) -> Result<Vec<WakeAsked<T, A>>, WakeRefusal> {
    let mut read = BTreeSet::new();
    let mut wakes = Vec::new();
    // The newest unnamed wake of each agent and facet in each room and thread: the earlier ones of the burst are dropped.
    let mut newest_unnamed: BTreeMap<(W, A, Option<String>), usize> = BTreeMap::new();
    for heard in stretch {
        if !read.insert(heard.turn.clone()) {
            continue;
        }
        let room = &heard.room;
        let turn = NewTurn {
            speaker: &heard.speaker,
            speaker_is_human: room.speaker_is_human,
            named_agents: &room.named_agents,
            explicitly_addressed: room.explicitly_addressed,
            thread_participants: &room.thread_participants,
            answers_turn_of: room.answers_turn_of.as_ref(),
            task_holders: &room.task_holders,
        };
        let around = WakeableRoom {
            wakeable: &room.wakeable,
            watchers: &room.watchers,
            unnamed_wake: room.unnamed_wake,
            host: room.host.as_ref().map(|(agent, chimes)| (agent, *chimes)),
            writers_companion: room.writers_companion.as_ref().map(|(agent, chimes)| (agent, *chimes)),
        };
        for wake in facet_wakes(&whom_a_turn_wakes(&turn, &around)?, &room.named_facets) {
            let (agent, facet_id, cause) = (wake.agent, wake.facet_id, wake.cause);
            if matches!(cause, WakeCause::RoomHost | WakeCause::WritersCompanion)
                && let Some(earlier) = newest_unnamed.insert(
                    (heard.stands_in.clone(), agent.clone(), facet_id.clone()),
                    wakes.len(),
                )
            {
                wakes[earlier] = None;
            }
            wakes.push(Some(WakeAsked {
                turn: heard.turn.clone(),
                agent,
                facet_id,
                cause,
            }));
        }
    }
    Ok(wakes.into_iter().flatten().collect())
}
