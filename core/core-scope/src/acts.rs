//! Scope's signed acts as parts handed to the Gate (card T1): making a room, starting a private
//! thread, and each line of their change logs. [`RosterActs`] is Scope's rule in the one form of
//! `core_rows::act::FoldRule`: it reads an act's parts and names neither Vault nor a key.
//!
//! An act is judged again as the machine that wrote it judged it: the move is made anew on the
//! roster as the line knew it, by the mover as the Gate proved them, and it must give the very
//! line that came. So a line its mover had no power to write is refused on every machine, in
//! whatever order the acts arrive; a replay changes nothing (SC2: a repeated add moves no window).
// CHOICE[T1]: a roster's head and each line of its change log travel as the payload of one signed act each; the fold judges every move again from values the Gate hands in.

use crate::log::{Change, ChangeWhat};
use crate::room::RoomRoster;
use crate::thread::PrivateThread;
use crate::{Actor, ActorKind, VaultStanding, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::act::{ActParts, FoldRule};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A room is made: the payload is the roster as [`RoomRoster::make`] gives it.
pub const ACT_ROOM_MADE: Name = Name::new("scope.room.made");
/// One line of a room's member list: the payload is [`line_payload`].
pub const ACT_ROOM_LINE: Name = Name::new("scope.room.line");
/// A private thread is started: the payload is the audience as [`PrivateThread::start`] gives it.
pub const ACT_THREAD_STARTED: Name = Name::new("scope.thread.started");
/// One line of a private thread's audience: the payload is [`line_payload`].
pub const ACT_THREAD_LINE: Name = Name::new("scope.thread.line");
static ACT_KINDS: [Name; 4] = [ACT_ROOM_MADE, ACT_ROOM_LINE, ACT_THREAD_STARTED, ACT_THREAD_LINE];

#[derive(Serialize, Deserialize)]
struct LineOfAct {
    roster: Id,
    line: Change,
}

/// The payload of the act that makes a room or starts a thread: the new roster, in the stored form.
pub fn head_payload<T: Serialize>(roster: &T) -> Vec<u8> {
    core_rows::form::encode(roster).expect("a roster holds ids, names, numbers and lists, which always encode")
}

/// The payload of the act that carries `line` of the roster `roster`, in the stored form.
pub fn line_payload(roster: Id, line: &Change) -> Vec<u8> {
    head_payload(&LineOfAct { roster, line: line.clone() })
}

/// What the Gate proved of the one an act's signer writes for, at that act (People, Grant and
/// Setting sit above Scope, so their answers are handed in as values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mover {
    pub who: Id,
    pub kind: ActorKind,
    pub standing: VaultStanding,
    /// The value of [`crate::room::SETTING_AGENT_JOINS_BY_ITSELF`] in force at the room.
    pub agent_joins_by_itself: bool,
    /// The person People's part says was erased from the vault by the act this one goes with, if
    /// any. A line that says someone was erased is taken only for that person.
    pub erased: Option<Id>,
}

/// What Scope's signed acts so far amount to: every room and every private thread, each with its
/// change log. Who is in is the fold of a log, never kept beside it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Rosters {
    pub rooms: BTreeMap<Id, RoomRoster>,
    pub threads: BTreeMap<Id, PrivateThread>,
}

/// Scope's fold rule. A refused act leaves the part as it was.
pub struct RosterActs;

fn unreadable(act: &ActParts, what: &str) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, format!("the payload of the act {} is no {what}", act.id))
}

fn never_made(roster: &Id) -> Refusal {
    Refusal::new(words::LOG_INCOMPLETE, format!("a line came for the roster {roster}, which no act this machine holds has made"))
}

fn not_as_made(act: &ActParts) -> Refusal {
    Refusal::new(words::LOG_LINE_ALTERED, format!("the roster in the act {} is not as its maker makes one", act.id))
}

impl FoldRule for RosterActs {
    type Part = Rosters;
    type Handed<'a> = Mover;
    fn kinds(&self) -> &[Name] {
        &ACT_KINDS
    }
    fn fold_act(&self, part: &mut Rosters, act: &ActParts, mover: &Mover) -> Result<(), Refusal> {
        let actor = Actor { who: mover.who, kind: mover.kind };
        if act.kind == ACT_ROOM_MADE {
            let made: RoomRoster = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "room"))?;
            let first = made.log().lines().next().ok_or_else(|| not_as_made(act))?;
            if RoomRoster::make(made.room(), *made.place(), made.roles().clone(), &actor, first.at())?.roster != made {
                return Err(not_as_made(act));
            }
            let room = match part.rooms.get(&made.room()) {
                Some(have) => have.merge(&made)?,
                None => made,
            };
            part.rooms.insert(room.room(), room);
        } else if act.kind == ACT_THREAD_STARTED {
            let made: PrivateThread = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "private thread"))?;
            let first = made.log().lines().next().ok_or_else(|| not_as_made(act))?;
            if PrivateThread::start(made.thread(), made.room(), *made.place(), &actor, first.at())?.roster != made {
                return Err(not_as_made(act));
            }
            let thread = match part.threads.get(&made.thread()) {
                Some(have) => have.merge(&made)?,
                None => made,
            };
            part.threads.insert(thread.thread(), thread);
        } else {
            let LineOfAct { roster, line } = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "line of a roster"))?;
            if line.by() != mover.who {
                return Err(Refusal::new(words::LINE_BY_ANOTHER, format!("the line in the act {} names a mover the act's signer does not write for", act.id)));
            }
            if act.kind == ACT_ROOM_LINE {
                let room = part.rooms.get(&roster).ok_or_else(|| never_made(&roster))?.take_line(&line, mover)?;
                part.rooms.insert(roster, room);
            } else if act.kind == ACT_THREAD_LINE {
                let thread = part.threads.get(&roster).ok_or_else(|| never_made(&roster))?.take_line(&line, mover)?;
                part.threads.insert(roster, thread);
            } else {
                return Err(Refusal::new(words::ROW_UNREADABLE, format!("the act {} is of the kind {}, which Scope does not read", act.id, act.kind)));
            }
        }
        Ok(())
    }
}

/// The line the move gives must be the line that came.
pub(crate) fn same_line(again: &Change, came: &Change) -> Result<(), Refusal> {
    match again == came {
        true => Ok(()),
        false => Err(Refusal::new(words::LOG_LINE_ALTERED, "a line that came is not the line its move gives on the roster it knew")),
    }
}

/// An erasure is People's judgement: the line is taken only for the person handed in as erased.
pub(crate) fn erasure_proved(mover: &Mover, who: &Id) -> Result<(), Refusal> {
    match mover.erased == Some(*who) {
        true => Ok(()),
        false => Err(Refusal::new(words::ERASURE_UNPROVED, format!("a line says {who} was erased from the vault, and no erasure of them came with the act"))),
    }
}

/// A line of a kind the roster does not have.
pub(crate) fn no_such_line(what: &ChangeWhat) -> Refusal {
    Refusal::new(words::UNKNOWN_ROLE, format!("a private thread has no roles, and a line came that sets one for {}", what.who()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::History;
    use crate::roles::RoomRoles;
    use crate::test_values::id;
    use crate::{Axis, Moment, Place};
    use core_rows::act::VaultRef;

    fn act(kind: Name, n: u8, payload: Vec<u8>) -> ActParts {
        ActParts { id: Id::of(core_base::fingerprint::Purpose::new("test.scope.acts"), &[&[n], &payload]), vault: Some(VaultRef(id("vault"))), kind, signer: id("a key of the mover"), seq: u64::from(n), parents: Vec::new(), at: Moment(u64::from(n)), payload }
    }
    fn person(who: Id) -> Mover {
        Mover { who, kind: ActorKind::Human, standing: VaultStanding::Other, agent_joins_by_itself: false, erased: None }
    }

    /// Card T1 for Scope: a room, a thread and each line of their logs are signed acts; the acts
    /// fold to the same rosters on every machine; and the fold judges each move again.
    #[test]
    fn t1_a_line_of_a_roster_is_a_signed_act_and_the_acts_fold_to_the_same_log_on_every_machine() {
        let (room, owner, member, guest) = (id("room"), id("owner"), id("member"), id("guest"));
        let human = |who| Actor { who, kind: ActorKind::Human };
        let place = Place { relationship: Axis::One(room), ..Place::whole_world(id("world")) };
        let made = RoomRoster::make(room, place, RoomRoles::shipped(), &human(owner), Moment(1)).unwrap().roster;
        let added = made.add(&human(owner), member, History::Full, None, Moment(2)).unwrap();
        // Two machines go on from the same roster without knowing of each other.
        let here = added.roster.remove(&human(owner), member, Moment(3)).unwrap();
        let there = added.roster.add(&human(member), guest, History::FromNow, None, Moment(4)).unwrap();
        let made_act = act(ACT_ROOM_MADE, 1, head_payload(&made));
        let line_act = |n: u8, line: &Change| act(ACT_ROOM_LINE, n, line_payload(room, line));
        let fold = |acts: &[&ActParts]| {
            let mut part = Rosters::default();
            for a in acts {
                let by = if a.kind == ACT_ROOM_MADE { owner } else { core_rows::form::decode::<LineOfAct>(&a.payload).unwrap().line.by() };
                RosterActs.fold_act(&mut part, a, &person(by)).unwrap();
            }
            part
        };
        let (a2, a3, a4) = (line_act(2, &added.line), line_act(3, &here.line), line_act(4, &there.line));
        let one = fold(&[&made_act, &a2, &a3, &a4]);
        let other = fold(&[&made_act, &a2, &a4, &a3, &a2, &made_act]);
        assert_eq!(one, other, "the order of arrival and a replay change nothing");
        assert_eq!(one.rooms[&room], here.roster.merge(&there.roster).unwrap(), "the fold of the acts is the merge of the two machines' rosters");
        assert!(one.threads.is_empty() && RosterActs.kinds().contains(&ACT_ROOM_LINE));

        // A refused act leaves the part as it was.
        let mut part = fold(&[&made_act, &a2]);
        let before = part.clone();
        let mut refused = |act: &ActParts, mover: Mover| RosterActs.fold_act(&mut part, act, &mover).unwrap_err().word;
        // The move is judged again: the guest was never added here, and a member removes nobody.
        let (_, by_an_outsider) = added.roster.log().write(Moment(5), guest, ChangeWhat::Add { who: guest, history: History::Full, role: Some(crate::roles::MEMBER) });
        assert_eq!(refused(&line_act(5, &by_an_outsider), person(guest)), words::NOT_A_MEMBER, "a line its mover had no standing to write");
        let (_, beyond_the_role) = added.roster.log().write(Moment(5), member, ChangeWhat::Remove { who: owner });
        assert_eq!(refused(&line_act(5, &beyond_the_role), person(member)), words::ROLE_LACKS_POWER, "a line its mover's role does not allow");
        assert_eq!(refused(&line_act(4, &there.line), person(owner)), words::LINE_BY_ANOTHER, "a line that names another mover than the signer's");
        let after_more = here.roster.add(&human(owner), guest, History::Full, None, Moment(6)).unwrap();
        assert_eq!(refused(&line_act(6, &after_more.line), person(owner)), words::LOG_INCOMPLETE, "a line that knew a line this machine lacks");
        assert_eq!(refused(&act(ACT_ROOM_LINE, 2, line_payload(id("another room"), &added.line)), person(owner)), words::LOG_INCOMPLETE, "a line of a room nobody made");
        assert_eq!(refused(&act(ACT_ROOM_LINE, 2, b"no line".to_vec()), person(owner)), words::ROW_UNREADABLE);
        assert_eq!(refused(&act(ACT_ROOM_MADE, 1, head_payload(&added.roster)), person(owner)), words::LOG_LINE_ALTERED, "a room that comes with more than its maker");
        assert_eq!(part, before);
        // The vault's Owner writes the same line from outside the room, and it stands.
        let owner_of_the_vault = Mover { standing: VaultStanding::Owner, ..person(guest) };
        RosterActs.fold_act(&mut part, &line_act(5, &by_an_outsider), &owner_of_the_vault).unwrap();
        assert_eq!(part.rooms[&room].state_of(&guest), crate::room::RoomState::In);

        // A line that says someone was erased is taken only with People's erasure of that person.
        let erasure = line_act(9, &part.rooms[&room].erase(member, owner, Moment(9)).line);
        assert_eq!(RosterActs.fold_act(&mut part, &erasure, &person(owner)).unwrap_err().word, words::ERASURE_UNPROVED);
        RosterActs.fold_act(&mut part, &erasure, &Mover { erased: Some(member), ..person(owner) }).unwrap();
        assert_eq!(part.rooms[&room].state_of(&member), crate::room::RoomState::NotIn);

        // A private thread is started and changed by acts of its own kinds.
        let thread = PrivateThread::start(id("thread"), room, place, &human(owner), Moment(7)).unwrap().roster;
        let joined = thread.add_by(&human(owner), VaultStanding::Other, member, History::FromNow, Moment(8)).unwrap();
        RosterActs.fold_act(&mut part, &act(ACT_THREAD_STARTED, 7, head_payload(&thread)), &person(owner)).unwrap();
        RosterActs.fold_act(&mut part, &act(ACT_THREAD_LINE, 8, line_payload(id("thread"), &joined.line)), &person(owner)).unwrap();
        assert_eq!(part.threads[&id("thread")], joined.roster);
    }
}
