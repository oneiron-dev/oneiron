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

    #[test]
    fn only_an_enabled_active_agent_that_stands_there_and_is_no_humans_pen_may_host() {
        for (pen, eligible) in
            [(PenOf::Nobody, true), (PenOf::Model, true), (PenOf::Human, false), (PenOf::Unsettled, false)]
        {
            for (enabled, active) in [(true, true), (true, false), (false, true), (false, false)] {
                let agent = ActorKind::Agent { enabled, active, pen };
                assert_eq!(speaks_as_persona(agent), enabled && active);
                assert_eq!(may_host(agent, true), eligible && enabled && active);
                assert!(!may_host(agent, false));
            }
        }
        for kind in [ActorKind::Person, ActorKind::Upkeep, ActorKind::Gone] {
            assert!(!may_host(kind, true));
            assert_eq!(speaks_as_persona(kind), kind == ActorKind::Person);
        }
    }

    #[test]
    fn a_cycle_of_parents_ends_and_a_chain_past_the_ceiling_is_refused() {
        let may_host = BTreeSet::from(['y']);
        let walk = |projects: &BTreeMap<usize, ProjectSeats<char, usize>>| {
            room_host(&HostWalk {
                pin: None,
                may_host: &may_host,
                present: &['y'],
                home_project: Some(&1),
                projects,
            })
        };
        let cycle = BTreeMap::from([
            (1, ProjectSeats { leader: Some('a'), parents: vec![2] }),
            (2, ProjectSeats { leader: Some('b'), parents: vec![3, 1] }),
            (3, ProjectSeats { leader: Some('c'), parents: vec![] }),
        ]);
        assert_eq!(walk(&cycle).unwrap().host, None);
        let chain = (1..=PROJECTS_WALKED_CEILING + 1)
            .map(|p| (p, ProjectSeats { leader: None, parents: vec![p + 1] }))
            .collect();
        assert_eq!(walk(&chain), Err(HostWalkRefusal::ProjectsWalkedCeiling));
    }
}
