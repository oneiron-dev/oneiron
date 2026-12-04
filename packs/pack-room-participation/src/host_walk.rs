// PORTED FROM crates/oneiron/src/workspace_roster/rooms/hosting.rs @ fc850abbb26
//! Who hosts a room: the speaking duty, which gives no Scope, no role, no admission and no turn. Only an agent hosts:
//! an enabled, active agent that stands in the room and speaks as a persona. A person never hosts, nor does a human's
//! pen; a companion's pen (its person is model-backed) hosts as the agent it is; the Dreamer, the Coach and every
//! machine never host. A room with no agent has no host: it is a plain chatroom.
//! In order: the pin (`room.host`) while its agent may still host, present or not; else the nearest leader present,
//! outward through the rings of projects from the room's home project, the earliest arrival on a tie.

use std::collections::{BTreeMap, BTreeSet};

/// The most projects one walk visits; a longer chain is refused, naming this ceiling.
pub const PROJECTS_WALKED_CEILING: usize = 1 << 14;

/// The most present actors one walk reads; more is refused, naming this ceiling.
pub const PRESENT_CEILING: usize = 1 << 14;

/// What an actor is, as the caller read it now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorKind {
    /// A live person.
    Person,
    /// A live agent definition.
    Agent {
        enabled: bool,
        active: bool,
        pen: PenOf,
    },
    /// The Dreamer, the Coach, a machine: upkeep, with no persona.
    Upkeep,
    /// Archived, erased or unknown.
    Gone,
}

/// The person an agent writes for, when it is that person's pen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PenOf {
    /// No person: the agent acts as itself.
    Nobody,
    /// A person who is a human: the pen never hosts.
    Human,
    /// A model-backed person (a companion): the pen hosts as the agent it is.
    Model,
    /// A person whose substrate is unsettled or does not read: the pen never hosts.
    Unsettled,
}

/// Whether the actor speaks as a persona: a live person, or a live agent that is enabled and active; never upkeep.
pub const fn speaks_as_persona(kind: ActorKind) -> bool {
    match kind {
        ActorKind::Person => true,
        ActorKind::Agent {
            enabled, active, ..
        } => enabled && active,
        ActorKind::Upkeep | ActorKind::Gone => false,
    }
}

/// Whether the actor may hold a room's host duty, given whether it stands in the room now (roster or audience).
pub const fn may_host(kind: ActorKind, stands_in_room: bool) -> bool {
    stands_in_room
        && speaks_as_persona(kind)
        && matches!(
            kind,
            ActorKind::Agent {
                pen: PenOf::Nobody | PenOf::Model,
                ..
            }
        )
}

/// One project, as Project's read gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSeats<A, P> {
    pub leader: Option<A>,
    pub parents: Vec<P>,
}

/// What the walk reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostWalk<'a, A, P> {
    /// The value of `room.host`, if any.
    pub pin: Option<&'a A>,
    /// The agents that may host the room ([`may_host`]), present or not.
    pub may_host: &'a BTreeSet<A>,
    /// Who is present now, earliest arrival first (Scope's read).
    pub present: &'a [A],
    /// The project whose home room this is; `None` for any other room.
    pub home_project: Option<&'a P>,
    pub projects: &'a BTreeMap<P, ProjectSeats<A, P>>,
}

/// The room's host, and the other agents the walk found: the leaders of the nearest ring, or every present agent
/// that may host when no ring has a leader present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomHost<A> {
    pub host: Option<A>,
    pub pinned: bool,
    pub candidates: Vec<A>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostWalkRefusal {
    /// More projects than [`PROJECTS_WALKED_CEILING`].
    ProjectsWalkedCeiling,
    /// More present actors than [`PRESENT_CEILING`].
    PresentCeiling,
}

/// Who hosts the room. The pin wins while its agent may host, present or not; it is passed over, never removed,
/// when it may not. Else the present agents that may host, earliest arrival first, are met with the leaders of the
/// rings of projects, the room's home project first, then each ring of parents; the nearest ring with a leader
/// present gives the host. A project's leader counts as present in its own project's home room also while it sleeps
/// (the design's part 4.1). With no leader present nobody hosts: the first agent that arrived is no host.
pub fn room_host<A: Ord + Clone, P: Ord + Clone>(
    walk: &HostWalk<'_, A, P>,
) -> Result<RoomHost<A>, HostWalkRefusal> {
    if walk.present.len() > PRESENT_CEILING {
        return Err(HostWalkRefusal::PresentCeiling);
    }
    let mut arrived = BTreeSet::new();
    let mut pool: Vec<A> = walk
        .present
        .iter()
        .filter(|agent| walk.may_host.contains(*agent) && arrived.insert(*agent))
        .cloned()
        .collect();
    let home_leader = walk
        .home_project
        .and_then(|home| walk.projects.get(home))
        .and_then(|seats| seats.leader.as_ref());
    if let Some(leader) =
        home_leader.filter(|leader| walk.may_host.contains(*leader) && !arrived.contains(*leader))
    {
        pool.push(leader.clone());
    }
    let mut seen: BTreeSet<&P> = walk.home_project.into_iter().collect();
    let mut ring: Vec<&P> = seen.iter().copied().collect();
    let mut leaders_found = None;
    while !ring.is_empty() && leaders_found.is_none() {
        let mut leaders = BTreeSet::new();
        let mut next = Vec::new();
        for project in ring {
            let Some(seats) = walk.projects.get(project) else {
                continue;
            };
            leaders.extend(
                seats
                    .leader
                    .as_ref()
                    .filter(|leader| pool.contains(*leader)),
            );
            for parent in &seats.parents {
                if seen.insert(parent) {
                    if seen.len() > PROJECTS_WALKED_CEILING {
                        return Err(HostWalkRefusal::ProjectsWalkedCeiling);
                    }
                    next.push(parent);
                }
            }
        }
        leaders_found = (!leaders.is_empty()).then_some(leaders);
        ring = next;
    }
    if let Some(leaders) = &leaders_found {
        pool.retain(|agent| leaders.contains(agent));
    }
    let pin = walk.pin.filter(|pin| walk.may_host.contains(*pin)).cloned();
    // CHOICE[ROOM-6]: the first agent that arrived is not a host; the old code fell back to it.
    let host = pin
        .clone()
        .or_else(|| leaders_found.as_ref().and(pool.first().cloned()));
    Ok(RoomHost {
        candidates: pool
            .into_iter()
            .filter(|agent| Some(agent) != host.as_ref())
            .collect(),
        pinned: pin.is_some(),
        host,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: ActorKind = ActorKind::Agent {
        enabled: true,
        active: true,
        pen: PenOf::Nobody,
    };

    #[test]
    fn only_an_enabled_active_agent_that_stands_there_and_is_no_humans_pen_may_host() {
        assert!(may_host(FREE, true));
        assert!(!may_host(FREE, false));
        assert!(
            may_host(
                ActorKind::Agent {
                    pen: PenOf::Model,
                    enabled: true,
                    active: true
                },
                true
            ),
            "a companion's pen"
        );
        for pen in [PenOf::Human, PenOf::Unsettled] {
            assert!(!may_host(
                ActorKind::Agent {
                    pen,
                    enabled: true,
                    active: true
                },
                true
            ));
        }
        assert!(!may_host(
            ActorKind::Agent {
                pen: PenOf::Nobody,
                enabled: false,
                active: true
            },
            true
        ));
        assert!(!may_host(
            ActorKind::Agent {
                pen: PenOf::Nobody,
                enabled: true,
                active: false
            },
            true
        ));
        for kind in [ActorKind::Person, ActorKind::Upkeep, ActorKind::Gone] {
            assert!(!may_host(kind, true));
        }
        assert!(speaks_as_persona(ActorKind::Person));
        assert!(!speaks_as_persona(ActorKind::Upkeep));
    }

    /// Project 1 (leader 'a') is the home project; its parent 2 (leader 'b'); 2's parent 3 (leader 'c').
    fn rings() -> BTreeMap<u8, ProjectSeats<char, u8>> {
        BTreeMap::from([
            (
                1,
                ProjectSeats {
                    leader: Some('a'),
                    parents: vec![2],
                },
            ),
            (
                2,
                ProjectSeats {
                    leader: Some('b'),
                    parents: vec![3, 1],
                },
            ),
            (
                3,
                ProjectSeats {
                    leader: Some('c'),
                    parents: vec![],
                },
            ),
        ])
    }

    fn walk<'a>(
        pin: Option<&'a char>,
        may: &'a BTreeSet<char>,
        present: &'a [char],
        home: Option<&'a u8>,
        projects: &'a BTreeMap<u8, ProjectSeats<char, u8>>,
    ) -> RoomHost<char> {
        room_host(&HostWalk {
            pin,
            may_host: may,
            present,
            home_project: home,
            projects,
        })
        .expect("under the ceiling")
    }

    #[test]
    fn the_nearest_ring_with_a_leader_present_gives_the_host() {
        let projects = rings();
        let may = BTreeSet::from(['b', 'c', 'x']);
        let hosting = walk(None, &may, &['x', 'c', 'b'], Some(&3), &projects);
        assert_eq!(hosting.host, Some('c'), "the home project's own leader");
        let hosting = walk(None, &may, &['x', 'c', 'b'], Some(&1), &projects);
        assert_eq!(
            (hosting.host, hosting.candidates),
            (Some('b'), vec![]),
            "'a' may not host: ring 2 gives 'b'"
        );
    }

    #[test]
    fn a_pin_wins_while_its_agent_may_host_present_or_not() {
        let projects = rings();
        let may = BTreeSet::from(['b', 'p']);
        let hosting = walk(Some(&'p'), &may, &['b'], Some(&1), &projects);
        assert_eq!(
            (hosting.host, hosting.pinned, hosting.candidates),
            (Some('p'), true, vec!['b'])
        );
        let hosting = walk(Some(&'q'), &may, &['b'], Some(&1), &projects);
        assert_eq!(
            (hosting.host, hosting.pinned),
            (Some('b'), false),
            "a pin that may not host is passed over"
        );
    }

    #[test]
    fn the_home_leader_counts_as_present_while_it_sleeps_and_a_room_with_no_agent_has_no_host() {
        let projects = rings();
        let may = BTreeSet::from(['a', 'z']);
        assert_eq!(
            walk(None, &may, &['z'], Some(&1), &projects).host,
            Some('a')
        );
        let nobody = BTreeSet::new();
        assert_eq!(
            walk(None, &nobody, &[], Some(&1), &projects),
            RoomHost {
                host: None,
                pinned: false,
                candidates: vec![]
            }
        );
    }

    #[test]
    fn with_no_leader_present_the_first_arrival_is_no_host() {
        let projects = rings();
        let may = BTreeSet::from(['y', 'z']);
        let hosting = walk(None, &may, &['z', 'y', 'z'], Some(&1), &projects);
        assert_eq!(
            (hosting.host, hosting.candidates),
            (None, vec!['z', 'y']),
            "arrival order, each once"
        );
        assert_eq!(
            walk(None, &may, &['z'], None, &projects).host,
            None,
            "not a home room: no ring to walk"
        );
    }

    #[test]
    fn a_cycle_of_parents_ends_and_a_chain_past_the_ceiling_is_refused() {
        let projects = rings();
        let may = BTreeSet::from(['y']);
        assert_eq!(
            walk(None, &may, &['y'], Some(&1), &projects).host,
            None,
            "1 -> 2 -> 1 is walked once"
        );
        let chain: BTreeMap<u32, ProjectSeats<char, u32>> = (0..=PROJECTS_WALKED_CEILING as u32)
            .map(|project| {
                (
                    project,
                    ProjectSeats {
                        leader: None,
                        parents: vec![project + 1],
                    },
                )
            })
            .collect();
        let refused = room_host(&HostWalk {
            pin: None,
            may_host: &may,
            present: &['y'],
            home_project: Some(&0),
            projects: &chain,
        });
        assert_eq!(refused, Err(HostWalkRefusal::ProjectsWalkedCeiling));
    }
}
