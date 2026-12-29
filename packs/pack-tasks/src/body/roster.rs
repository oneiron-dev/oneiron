//! Task admission and the board both read live rosters through the Gate.

use super::{Act, Reading, Stop, refuse};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::{Axis, Place, Window};
use core_pack_api::{ActInput, HeldAct, InnerCall, READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use std::collections::{BTreeMap, BTreeSet};

const READ_SEATS: Name = Name::new("project.read_seats");
const READ_PEOPLE: Name = Name::new("people.read");
const READ_ROOMS: Name = Name::new("scope.read_rooms");

/// The wire form inside `project.read_seats`'s `Option`. Parents confer no seats here.
#[derive(serde::Deserialize)]
struct Seats {
    lead: Option<Id>,
    board: Vec<Id>,
    members: Vec<Id>,
    _parents: Vec<Id>,
}

pub(super) enum Roster<T> {
    Ready(T),
    Held(HeldAct),
}

impl Act<'_> {
    fn roster<T>(
        &self,
        verb: Name,
        query: &impl serde::Serialize,
        decode: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Result<Roster<T>, Refusal> {
        let input = ActInput {
            args: postcard::to_allocvec(query).expect("a roster query encodes"),
            ..ActInput::default()
        };
        let unreadable = || {
            refuse(
                words::ROW_UNREADABLE,
                format!("no readable roster from {verb}"),
            )
        };
        match self.core.call_verb(&verb, &input.encode()) {
            InnerCall::Done(output) => decode(&output).map(Roster::Ready).ok_or_else(unreadable),
            InnerCall::Held(held) => Ok(Roster::Held(held)),
            InnerCall::Refused(refusal) => Err(refusal),
            InnerCall::DoneNotAtHand(_) => Err(unreadable()),
        }
    }

    fn project_seats(&self, project: Id) -> Result<Roster<Option<Seats>>, Refusal> {
        self.roster(READ_SEATS, &project, |bytes| {
            let (seats, []) = postcard::take_from_bytes::<Option<Seats>>(bytes).ok()? else {
                return None;
            };
            Some(seats)
        })
    }

    /// A room's board may not show vault-root people rows to its audience. Use the
    /// live room roster and the proved writer there, with no labels or faces.
    pub(super) fn people(&self) -> Result<Roster<BTreeMap<Id, PersonKind>>, Refusal> {
        let rooms = self.roster(READ_ROOMS, &(), |bytes| {
            postcard::from_bytes::<Vec<(Id, Place, bool)>>(bytes).ok()
        })?;
        let rooms = match rooms {
            Roster::Ready(rooms) => rooms,
            Roster::Held(held) => return Ok(Roster::Held(held)),
        };
        if let Some((room, _, _)) = rooms
            .into_iter()
            .find(|(_, place, _)| *place == self.cx.place)
        {
            let mut roster = self.room_people(room)?;
            if let Roster::Ready(people) = &mut roster
                && let Some(writer) = self.core.memory().writer()
            {
                match writer.class {
                    WriterClass::Human => {
                        people.insert(writer.id, PersonKind::Human);
                    }
                    WriterClass::Agent => {
                        people.insert(writer.id, PersonKind::Agent);
                    }
                    _ => {}
                }
            }
            return Ok(roster);
        }
        // Outside a room, people.read starts with the active ids and kinds.
        self.roster(READ_PEOPLE, &(), |bytes| {
            let (people, _) = postcard::take_from_bytes::<Vec<(Id, PersonKind)>>(bytes).ok()?;
            Some(people.into_iter().collect())
        })
    }

    /// A project can be named on a wider board. Ask for the group's own seats,
    /// not the board's project. Rooms and private threads use Scope's roster.
    pub(super) fn group(&self, group: Id) -> Result<Roster<BTreeSet<Id>>, Refusal> {
        match self.project_seats(group)? {
            Roster::Ready(Some(seats)) => {
                let people = seats
                    .lead
                    .into_iter()
                    .chain(seats.board)
                    .chain(seats.members);
                Ok(Roster::Ready(people.collect()))
            }
            Roster::Ready(None) => match self.room_people(group)? {
                Roster::Ready(people) => Ok(Roster::Ready(people.into_keys().collect())),
                Roster::Held(held) => Ok(Roster::Held(held)),
            },
            Roster::Held(held) => Ok(Roster::Held(held)),
        }
    }

    fn room_people(&self, group: Id) -> Result<Roster<BTreeMap<Id, PersonKind>>, Refusal> {
        let query = ScopeRosterQuery {
            of: group,
            within: Window::ALWAYS,
            labels: false,
        };
        self.roster(READ_ROSTER, &query, |bytes| {
            let roster = postcard::from_bytes::<Option<ScopeRoster>>(bytes).ok()??;
            let members = roster.members.into_iter().filter(|m| m.in_now);
            let kinds = members.map(|m| {
                let kind = if m.agent {
                    PersonKind::Agent
                } else {
                    PersonKind::Human
                };
                (m.who, kind)
            });
            (roster.of == group).then(|| kinds.collect())
        })
    }

    /// Only a lead proved by the task's own project can act beside its owner.
    pub(super) fn project_lead(&self, place: Place) -> Result<Roster<Option<Id>>, Refusal> {
        let Axis::One(project) = place.project else {
            return Ok(Roster::Ready(None));
        };
        match self.project_seats(project)? {
            Roster::Ready(seats) => Ok(Roster::Ready(seats.and_then(|s| s.lead))),
            Roster::Held(held) => Ok(Roster::Held(held)),
        }
    }

    pub(super) fn read_lead(&self, place: Place) -> Reading<Option<Id>> {
        match self.project_lead(place).map_err(Stop::Seats)? {
            Roster::Ready(lead) => Ok(lead),
            Roster::Held(held) => Err(Stop::Held(held)),
        }
    }

    /// A held read suspends the whole move, including any earlier drafts in a dispatch.
    pub(super) fn check_roster(&self, place: Place, who: Id) -> Result<Option<HeldAct>, Refusal> {
        match self.eligible(place, who)? {
            Roster::Ready(_) => Ok(None),
            Roster::Held(held) => Ok(Some(held)),
        }
    }

    /// Keep the lead from the same seats that proved the assignee eligible for a redo.
    pub(super) fn eligible(&self, place: Place, who: Id) -> Result<Roster<Option<Id>>, Refusal> {
        let Axis::One(project) = place.project else {
            return Ok(Roster::Ready(None));
        };
        let seats = match self.project_seats(project)? {
            Roster::Ready(Some(seats)) => seats,
            Roster::Ready(None) => {
                return Err(refuse(
                    words::ROW_UNREADABLE,
                    "the project's roster does not read",
                ));
            }
            Roster::Held(held) => return Ok(Roster::Held(held)),
        };
        if seats.lead == Some(who) || seats.board.contains(&who) || seats.members.contains(&who) {
            return Ok(Roster::Ready(seats.lead));
        }
        Err(refuse(
            words::NOT_ON_ROSTER,
            "the person is not on the project's roster",
        ))
    }
}
