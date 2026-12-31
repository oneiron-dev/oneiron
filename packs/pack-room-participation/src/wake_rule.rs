// PORTED FROM crates/oneiron/src/workspace_roster/rooms/wake.rs @ fc850abbb26
//! Whom a new turn wakes (the design's part 4.1), read from the turn's stamped fields and never from its text
//! (ROOM-I1). (1) Each named agent; (2) under a human's answer to an agent's own turn, that agent; (3) each holder of
//! an open task of the thread. An unaddressed human thread reply also wakes prior participants.
//! (4) for a human's turn that names no agent and that rows 1 to 3 leave unwoken, by
//! `room.unnamed_wake`; (5) any unaddressed post also wakes the agents watching under `room.watch_unnamed`.
//! A room with no agent wakes nobody.
//! The speaker is never woken. Only an agent the caller found wakeable is woken: it takes part as an agent (a pen is
//! its person, no agent to wake), it stands there now, and it is in a private thread's audience. A wake is the
//! frame, never the claim, and gives no Scope and no power (ROOM-I4).

use std::collections::{BTreeMap, BTreeSet};

/// The limit on each set of names, thread participants, task holders or watchers read for one turn.
pub const WAKE_NAMES_CEILING: usize = 1 << 12;

/// The values of `room.unnamed_wake`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnnamedWake {
    Nobody,
    /// CHOICE[S3-Q1]: B, the default.
    #[default]
    HostThenCompanion,
    AlwaysSomeone,
}

impl UnnamedWake {
    pub fn from_setting(name: &str) -> Option<Self> {
        match name {
            "nobody" => Some(Self::Nobody),
            "host_then_companion" => Some(Self::HostThenCompanion),
            "always_someone" => Some(Self::AlwaysSomeone),
            _ => None,
        }
    }

    pub const fn setting(self) -> &'static str {
        match self {
            Self::Nobody => "nobody",
            Self::HostThenCompanion => "host_then_companion",
            Self::AlwaysSomeone => "always_someone",
        }
    }
}

/// Why an agent is woken: the row of part 4.1 that covers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WakeCause {
    Named,
    AnswerToItsTurn,
    ThreadParticipant,
    HoldsTask,
    RoomHost,
    WritersCompanion,
    RoomWatcher,
}

/// The new turn's stamped fields, as the caller read them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTurn<'a, A> {
    pub speaker: &'a A,
    pub speaker_is_human: bool,
    /// The agents among the turn's stamped names (a named human is the notifier's).
    pub named_agents: &'a [A],
    /// Includes addresses to humans and to people no longer on the roster.
    pub explicitly_addressed: bool,
    pub thread_participants: &'a BTreeSet<A>,
    /// Under a human's turn that answers an agent's own turn: that agent.
    pub answers_turn_of: Option<&'a A>,
    /// The holders of an open task of the turn's thread now (`tasks.list`).
    pub task_holders: &'a BTreeSet<A>,
}

/// The room around the turn, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeableRoom<'a, A> {
    /// The agents that may be woken there now; empty for a room with no agent.
    pub wakeable: &'a BTreeSet<A>,
    /// Non-silent agents opting in to unaddressed posts, including posts by other agents.
    pub watchers: &'a BTreeSet<A>,
    pub unnamed_wake: UnnamedWake,
    /// The room's host (`host_walk::room_host`) and whether its posture there is chime.
    pub host: Option<(&'a A, bool)>,
    /// The writer's own companion and whether its posture there is chime.
    pub writers_companion: Option<(&'a A, bool)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeRefusal {
    /// More names, thread participants, task holders or watchers than [`WAKE_NAMES_CEILING`].
    NamesCeiling,
}

/// The agent of `party` when its posture there is chime.
fn may_chime<A>(party: Option<(&A, bool)>) -> Option<&A> {
    party.filter(|(_, chimes)| *chimes).map(|(agent, _)| agent)
}

/// The agents the turn wakes, each once with the first row that covers it, in the order of the agents.
pub fn whom_a_turn_wakes<A: Ord + Clone>(
    turn: &NewTurn<'_, A>,
    room: &WakeableRoom<'_, A>,
) -> Result<BTreeMap<A, WakeCause>, WakeRefusal> {
    if turn.named_agents.len() > WAKE_NAMES_CEILING
        || turn.thread_participants.len() > WAKE_NAMES_CEILING
        || turn.task_holders.len() > WAKE_NAMES_CEILING
        || room.watchers.len() > WAKE_NAMES_CEILING
    {
        return Err(WakeRefusal::NamesCeiling);
    }
    let mut woken = BTreeMap::new();
    let wake = |woken: &mut BTreeMap<A, WakeCause>, agent: &A, cause| {
        if agent != turn.speaker && room.wakeable.contains(agent) {
            woken.entry(agent.clone()).or_insert(cause);
        }
    };
    for agent in turn.named_agents {
        wake(&mut woken, agent, WakeCause::Named);
    }
    if let Some(agent) = turn.answers_turn_of.filter(|_| turn.speaker_is_human) {
        wake(&mut woken, agent, WakeCause::AnswerToItsTurn);
    }
    let unaddressed = !turn.explicitly_addressed && turn.named_agents.is_empty();
    if turn.speaker_is_human && unaddressed {
        for agent in turn.thread_participants {
            wake(&mut woken, agent, WakeCause::ThreadParticipant);
        }
    }
    for agent in turn.task_holders {
        wake(&mut woken, agent, WakeCause::HoldsTask);
    }
    let unnamed = turn.named_agents.is_empty() && turn.answers_turn_of.is_none();
    if woken.is_empty() && unnamed && turn.speaker_is_human {
        // CHOICE[S3-Q1]: under B a host that may not chime is still the host and nobody is woken; the companion
        // answers only a room with no host. Under C the companion answers when the host may not chime either.
        let pick = match room.unnamed_wake {
            UnnamedWake::Nobody => None,
            UnnamedWake::HostThenCompanion => match room.host {
                Some(host) => may_chime(Some(host)).map(|agent| (agent, WakeCause::RoomHost)),
                None => may_chime(room.writers_companion)
                    .map(|agent| (agent, WakeCause::WritersCompanion)),
            },
            UnnamedWake::AlwaysSomeone => may_chime(room.host)
                .map(|agent| (agent, WakeCause::RoomHost))
                .or_else(|| {
                    may_chime(room.writers_companion)
                        .map(|agent| (agent, WakeCause::WritersCompanion))
                }),
        };
        if let Some((agent, cause)) = pick {
            wake(&mut woken, agent, cause);
        }
    }
    if unaddressed {
        for agent in room.watchers {
            wake(&mut woken, agent, WakeCause::RoomWatcher);
        }
    }
    Ok(woken)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUMAN: char = 'h';
    const HOST: char = 'o';
    const COMPANION: char = 'c';
    static NO_PARTICIPANTS: BTreeSet<char> = BTreeSet::new();

    fn wakes(turn: &NewTurn<'_, char>, room: &WakeableRoom<'_, char>) -> Vec<(char, WakeCause)> {
        whom_a_turn_wakes(turn, room)
            .expect("under the ceiling")
            .into_iter()
            .collect()
    }

    fn human_turn<'a>(named: &'a [char], tasks: &'a BTreeSet<char>) -> NewTurn<'a, char> {
        NewTurn {
            speaker: &HUMAN,
            speaker_is_human: true,
            named_agents: named,
            explicitly_addressed: !named.is_empty(),
            thread_participants: &NO_PARTICIPANTS,
            answers_turn_of: None,
            task_holders: tasks,
        }
    }

    fn room<'a>(
        wakeable: &'a BTreeSet<char>,
        unnamed_wake: UnnamedWake,
        host: Option<(&'a char, bool)>,
    ) -> WakeableRoom<'a, char> {
        WakeableRoom {
            wakeable,
            watchers: &NO_PARTICIPANTS,
            unnamed_wake,
            host,
            writers_companion: Some((&COMPANION, true)),
        }
    }

    proptest::proptest! {
        #[test]
        fn room_wake_a4_watchers_only_add_eligible_agents_without_replacing_a_cause(
            standing in proptest::collection::btree_set(proptest::char::range('a', 'p'), 0..=16),
            watchers in proptest::collection::btree_set(proptest::char::range('a', 'p'), 0..=16),
            human in proptest::bool::ANY,
            addressed in proptest::bool::ANY,
            answers in proptest::bool::ANY,
            participating in proptest::bool::ANY,
            assigned in proptest::bool::ANY,
        ) {
            let tasks = BTreeSet::from([HOST]);
            let prior = BTreeSet::from([COMPANION]);
            let mut turn = human_turn(&[], &NO_PARTICIPANTS);
            turn.speaker_is_human = human;
            turn.explicitly_addressed = addressed;
            turn.answers_turn_of = answers.then_some(&HOST);
            if participating {
                turn.thread_participants = &prior;
            }
            if assigned {
                turn.task_holders = &tasks;
            }
            let mut here = room(&standing, UnnamedWake::HostThenCompanion, Some((&HOST, true)));
            let mut expected = whom_a_turn_wakes(&turn, &here).unwrap();
            if !addressed {
                for &agent in watchers.intersection(&standing) {
                    if agent != *turn.speaker {
                        expected.entry(agent).or_insert(WakeCause::RoomWatcher);
                    }
                }
            }
            here.watchers = &watchers;
            proptest::prop_assert_eq!(whom_a_turn_wakes(&turn, &here), Ok(expected));
        }
    }

    #[test]
    fn room_wake_a4_watcher_ceiling_applies_before_roster_filtering() {
        let turn = human_turn(&[], &NO_PARTICIPANTS);
        let mut watchers: BTreeSet<_> = ('\0'..).take(WAKE_NAMES_CEILING).collect();
        let read = |watchers: &BTreeSet<char>| {
            let mut here = room(&NO_PARTICIPANTS, UnnamedWake::Nobody, None);
            here.watchers = watchers;
            whom_a_turn_wakes(&turn, &here)
        };
        assert_eq!(read(&watchers), Ok(BTreeMap::new()));
        watchers.insert(char::MAX);
        assert_eq!(read(&watchers), Err(WakeRefusal::NamesCeiling));
    }

    #[test]
    fn only_unaddressed_human_replies_wake_standing_thread_participants() {
        let all = BTreeSet::from([HOST, COMPANION, HUMAN]);
        let here = room(&all, UnnamedWake::Nobody, None);
        let prior = BTreeSet::from([COMPANION, HUMAN, 'x']);
        let mut turn = human_turn(&[], &NO_PARTICIPANTS);
        turn.thread_participants = &prior;
        assert_eq!(
            wakes(&turn, &here),
            [(COMPANION, WakeCause::ThreadParticipant)]
        );
        turn.explicitly_addressed = true;
        assert!(
            wakes(&turn, &here).is_empty(),
            "even a human address counts"
        );
        turn.explicitly_addressed = false;
        turn.speaker_is_human = false;
        assert!(wakes(&turn, &here).is_empty(), "no agent ping-pong");
    }

    #[test]
    fn participant_ceiling_applies_before_roster_filtering() {
        let here = room(&NO_PARTICIPANTS, UnnamedWake::Nobody, None);
        for count in [WAKE_NAMES_CEILING, WAKE_NAMES_CEILING + 1] {
            let prior = ('\0'..).take(count).collect();
            let mut turn = human_turn(&[], &NO_PARTICIPANTS);
            turn.thread_participants = &prior;
            let result = whom_a_turn_wakes(&turn, &here);
            if count == WAKE_NAMES_CEILING {
                assert_eq!(result, Ok(BTreeMap::new()));
            } else {
                assert_eq!(result, Err(WakeRefusal::NamesCeiling));
            }
        }
    }

    #[test]
    fn a_humans_unnamed_turn_wakes_at_most_one_agent_by_the_setting() {
        let all = BTreeSet::from([HOST, COMPANION]);
        let none = BTreeSet::new();
        let turn = human_turn(&[], &none);
        let chime = Some((&HOST, true));
        let held = Some((&HOST, false));
        assert_eq!(
            wakes(&turn, &room(&all, UnnamedWake::HostThenCompanion, chime)),
            vec![(HOST, WakeCause::RoomHost)]
        );
        assert!(
            wakes(&turn, &room(&all, UnnamedWake::HostThenCompanion, held)).is_empty(),
            "a host held back is still the host"
        );
        assert_eq!(
            wakes(&turn, &room(&all, UnnamedWake::HostThenCompanion, None)),
            vec![(COMPANION, WakeCause::WritersCompanion)]
        );
        assert!(wakes(&turn, &room(&all, UnnamedWake::Nobody, chime)).is_empty());
        assert_eq!(
            wakes(&turn, &room(&all, UnnamedWake::AlwaysSomeone, held)),
            vec![(COMPANION, WakeCause::WritersCompanion)]
        );
        let off_roster = BTreeSet::from([HOST]);
        assert!(
            wakes(
                &turn,
                &room(&off_roster, UnnamedWake::HostThenCompanion, None)
            )
            .is_empty(),
            "the companion is not on the roster"
        );
    }

    #[test]
    fn a_turn_that_names_an_agent_off_the_roster_falls_to_nobody_and_too_many_names_are_refused() {
        let all = BTreeSet::from([HOST]);
        let none = BTreeSet::new();
        assert!(
            wakes(
                &human_turn(&['x'], &none),
                &room(&all, UnnamedWake::default(), Some((&HOST, true)))
            )
            .is_empty()
        );
        let many = vec!['n'; WAKE_NAMES_CEILING + 1];
        let refused = whom_a_turn_wakes(
            &human_turn(&many, &none),
            &room(&all, UnnamedWake::default(), None),
        );
        assert_eq!(refused, Err(WakeRefusal::NamesCeiling));
        for value in [
            UnnamedWake::Nobody,
            UnnamedWake::HostThenCompanion,
            UnnamedWake::AlwaysSomeone,
        ] {
            assert_eq!(UnnamedWake::from_setting(value.setting()), Some(value));
        }
    }
}
