//! Roster and project reads made inside the caller's act. A missing read proves neither
//! participation nor that the holder of a claim has left.

use super::inner_read;
use crate::host_walk::{HostWalk, PROJECTS_WALKED_CEILING, ProjectSeats, room_host};
use crate::leans_on;
use crate::speech_grounds::ActorClass;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::{CoreCalls, READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use forms_tasks::{ByOriginArgs, ByOriginSeen};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn read(core: &dyn CoreCalls, room: Id) -> Option<ScopeRoster> {
    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    let seen: Option<ScopeRoster> = inner_read(core, &READ_ROSTER, &query).ok()?;
    seen.filter(|roster| roster.of == room)
}

pub(super) fn standing_agents(roster: &ScopeRoster) -> BTreeSet<Id> {
    roster.members.iter().filter(|m| m.in_now && m.agent).map(|m| m.who).collect()
}

pub(super) fn class(roster: &ScopeRoster, who: Id) -> ActorClass {
    match roster.member(&who) {
        Some(m) if m.agent => ActorClass::Agent,
        Some(_) => ActorClass::Person,
        None => ActorClass::Neither,
    }
}

/// `None` means the read did not establish the task holders. In particular this is
/// not evidence for a takeover of a task holder's line.
pub(super) fn task_holders(core: &dyn CoreCalls, origins: &BTreeSet<Id>) -> Option<BTreeSet<Id>> {
    Some(assignments(core, origins, Vec::new())?.map(|(agent, _)| agent).collect())
}

pub(super) fn assignments(
    core: &dyn CoreCalls,
    origins: &BTreeSet<Id>,
    also: Vec<Place>,
) -> Option<impl Iterator<Item = (Id, Moment)>> {
    let seen: ByOriginSeen = inner_read(core, &leans_on::TASKS_BY_ORIGIN, &ByOriginArgs { also }).ok()?;
    if seen.unreadable != 0 {
        return None;
    }
    Some(seen.tasks.into_iter().filter(move |task| task.open && origins.contains(&task.origin))
        .filter_map(|task| task.with))
}

// Prefix of project.read's ProjectSeen through its status. A project place alone does
// not identify a home room, and Scope's room roles are not a host appointment.
#[derive(serde::Deserialize)]
struct Project {
    id: Id,
    _name: Option<String>,
    _goal: Option<(String, Option<String>)>,
    lead: Option<Id>,
    home_room: Id,
    status: u8,
}

fn project(core: &dyn CoreCalls, place: &Place, roster: &ScopeRoster) -> Option<Project> {
    let Axis::One(id) = place.project else {
        return None;
    };
    let read: Option<Project> = inner_read(core, &Name::new("project.read"), &id).ok()?;
    read.filter(|p| {
        !roster.private_thread && p.id == id && p.home_room == roster.of && p.status == 0
    })
}

pub(super) fn leader(core: &dyn CoreCalls, place: &Place, roster: &ScopeRoster) -> Option<Id> {
    project(core, place, roster)?.lead
}

/// Scope gives current standing, agent class and visible membership stretches. No host pin
/// is declared yet. Walk only a proved home project's seats, never the first member by id.
pub(super) fn host(core: &dyn CoreCalls, place: &Place, roster: &ScopeRoster) -> Option<Id> {
    let home = project(core, place, roster)?;
    let mut arrivals: Vec<_> = roster
        .members
        .iter()
        .filter(|m| m.in_now && m.agent)
        .map(|m| (m.stretches.last().and_then(|s| s.from), m.who))
        .collect();
    arrivals.sort_unstable();
    let present: Vec<_> = arrivals.into_iter().map(|(_, id)| id).collect();
    let may_host: BTreeSet<_> = present.iter().copied().collect();
    let mut projects = BTreeMap::new();
    let mut pending = BTreeSet::from([home.id]);
    while let Some(id) = pending.pop_first() {
        if projects.contains_key(&id) {
            continue;
        }
        if projects.len() == PROJECTS_WALKED_CEILING {
            return None;
        }
        // project.read_seats: lead, board, members and parents, in that order.
        type Seats = (Option<Id>, Vec<Id>, Vec<Id>, Vec<Id>);
        let seats: Option<Seats> = inner_read(core, &Name::new("project.read_seats"), &id).ok()?;
        let Some((leader, _, _, parents)) = seats else {
            continue;
        };
        pending.extend(parents.iter().copied());
        projects.insert(id, ProjectSeats { leader, parents });
    }
    room_host(&HostWalk {
        pin: None,
        may_host: &may_host,
        present: &present,
        home_project: Some(&home.id),
        projects: &projects,
    })
    .ok()?
    .host
}
