//! Scope's signed acts as parts handed to the Gate (card T1): making a room, starting a private
//! thread, and each line of their change logs. [`RosterActs`] is Scope's rule in the one form of
//! `core_rows::act::FoldRule`: it reads an act's parts and names neither Vault nor a key.
//!
//! An act is judged again as the machine that wrote it judged it: the move is made anew on the
//! roster as the line knew it, by the mover as the Gate proved them, and it must give the very
//! line that came. So a line its mover had no power to write is refused on every machine, in
//! whatever order the acts arrive; a replay changes nothing (SC2: a repeated add moves no window).
// CHOICE[T1]: a roster's head and each line of its change log travel as the payload of one signed act each; the fold judges every move again from values the Gate hands in.

use crate::log::{Change, ChangeId, ChangeWhat};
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
pub struct Mover<'a> {
    /// The acts of Scope's kinds this act was written after that its own parents do not name: the
    /// ones reached from its parents through acts of other notions, as Vault proved the signed
    /// parents. The nearest suffice (what a line knew is in the log). The fold reads an act's
    /// parents itself; a line's own word of what it knew is checked against both.
    pub before: &'a [Id],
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
    /// The line each folded act carried, by the act's id: `(roster, line)`. A later act's parents
    /// name acts; this is how the fold knows which lines of a roster that act was written after.
    pub carried: BTreeMap<Id, (Id, ChangeId)>,
}

impl Rosters {
    /// The lines of `roster` carried by the acts `act` was written after.
    fn after(&self, act: &ActParts, mover: &Mover<'_>, roster: &Id) -> Vec<ChangeId> {
        let acts = act.parents.iter().map(|p| &p.0).chain(mover.before);
        acts.filter_map(|a| self.carried.get(a)).filter(|(of, _)| of == roster).map(|(_, line)| *line).collect()
    }
}

/// Scope's fold rule. A refused act leaves the part as it was.
pub struct RosterActs;

fn unreadable(act: &ActParts, what: &str) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, format!("the payload of the act {} is no {what}", act.id))
}

fn never_made(roster: &Id) -> Refusal {
    Refusal::new(words::LOG_INCOMPLETE, format!("a line came for the roster {roster}, which no act this machine holds has made"))
}

/// A roster is made by one act: a second making of it, by another or at another moment, is refused
/// (a replay of the first changes nothing).
fn made_once(act: &ActParts, log: &crate::log::ChangeLog, first: ChangeId) -> Result<(), Refusal> {
    match log.lines().any(|line| line.id() == first) {
        true => Ok(()),
        false => Err(Refusal::new(words::OTHER_ROSTER, format!("the act {} makes the roster {} again, which another act made", act.id, log.of()))),
    }
}

fn not_as_made(act: &ActParts) -> Refusal {
    Refusal::new(words::LOG_LINE_ALTERED, format!("the roster in the act {} is not as its maker makes one", act.id))
}

impl FoldRule for RosterActs {
    type Part = Rosters;
    type Handed<'a> = Mover<'a>;
    fn kinds(&self) -> &[Name] {
        &ACT_KINDS
    }
    fn fold_act(&self, part: &mut Rosters, act: &ActParts, mover: &Mover<'_>) -> Result<(), Refusal> {
        let actor = Actor { who: mover.who, kind: mover.kind };
        let (roster, line) = if act.kind == ACT_ROOM_MADE {
            let made: RoomRoster = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "room"))?;
            let first = made.log().lines().next().ok_or_else(|| not_as_made(act))?.clone();
            if RoomRoster::make(made.room(), *made.place(), made.roles().clone(), &actor, first.at())?.roster != made {
                return Err(not_as_made(act));
            }
            match part.rooms.get(&made.room()) {
                Some(have) => made_once(act, have.log(), first.id())?,
                None => drop(part.rooms.insert(made.room(), made.clone())),
            }
            (made.room(), first.id())
        } else if act.kind == ACT_THREAD_STARTED {
            let made: PrivateThread = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "private thread"))?;
            let first = made.log().lines().next().ok_or_else(|| not_as_made(act))?.clone();
            // The room the thread hangs in, as this act was proved to know it: the starter is in it there.
            let room = part.rooms.get(&made.room()).ok_or_else(|| never_made(&made.room()))?.as_known_by(&part.after(act, mover, &made.room()));
            if PrivateThread::start_in(&room, made.thread(), *made.place(), &actor, mover.standing, first.at())?.roster != made {
                return Err(not_as_made(act));
            }
            match part.threads.get(&made.thread()) {
                Some(have) => made_once(act, have.log(), first.id())?,
                None => drop(part.threads.insert(made.thread(), made.clone())),
            }
            (made.thread(), first.id())
        } else {
            let LineOfAct { roster, line } = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "line of a roster"))?;
            if line.by() != mover.who {
                return Err(Refusal::new(words::LINE_BY_ANOTHER, format!("the line in the act {} names a mover the act's signer does not write for", act.id)));
            }
            let after = part.after(act, mover, &roster);
            if act.kind == ACT_ROOM_LINE {
                let room = part.rooms.get(&roster).ok_or_else(|| never_made(&roster))?.take_line(&line, &after, mover)?;
                part.rooms.insert(roster, room);
            } else if act.kind == ACT_THREAD_LINE {
                let thread = part.threads.get(&roster).ok_or_else(|| never_made(&roster))?.take_line(&line, &after, mover)?;
                part.threads.insert(roster, thread);
            } else {
                return Err(Refusal::new(words::ROW_UNREADABLE, format!("the act {} is of the kind {}, which Scope does not read", act.id, act.kind)));
            }
            (roster, line.id())
        };
        part.carried.insert(act.id, (roster, line));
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
pub(crate) fn erasure_proved(mover: &Mover<'_>, who: &Id) -> Result<(), Refusal> {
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
    use crate::log::{Basis, History};
    use crate::roles::RoomRoles;
    use crate::test_values::id;
    use crate::{Axis, Moment, Place};
    use core_rows::act::{ParentRef, VaultRef};

    fn act(kind: Name, n: u8, payload: Vec<u8>, parents: &[&ActParts]) -> ActParts {
        let id = Id::of(core_base::fingerprint::Purpose::new("test.scope.acts"), &[&[n], &payload]);
        ActParts { id, vault: Some(VaultRef(self::id("vault"))), kind, signer: self::id("a key of the mover"), seq: u64::from(n), parents: parents.iter().map(|p| ParentRef(p.id)).collect(), at: Moment(u64::from(n)), payload }
    }
    fn person(who: Id) -> Mover<'static> {
        Mover { before: &[], who, kind: ActorKind::Human, standing: VaultStanding::Other, agent_joins_by_itself: false, erased: None }
    }

    /// Card T1 for Scope, the fold alone (the acts are made here, not signed and not handed on by
    /// the Gate): a room, a thread and each line of their logs are acts; the acts fold to the same
    /// rosters on every machine; the fold judges each move again; and what a line knew is what
    /// the act that carries it was written after, never the line's own word.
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
        let made_act = act(ACT_ROOM_MADE, 1, head_payload(&made), &[]);
        let line_act = |n: u8, line: &Change, after: &[&ActParts]| act(ACT_ROOM_LINE, n, line_payload(room, line), after);
        let fold = |acts: &[&ActParts]| {
            let mut part = Rosters::default();
            for a in acts {
                let by = if a.kind == ACT_ROOM_MADE { owner } else { core_rows::form::decode::<LineOfAct>(&a.payload).unwrap().line.by() };
                RosterActs.fold_act(&mut part, a, &person(by)).unwrap();
            }
            part
        };
        let a2 = line_act(2, &added.line, &[&made_act]);
        let (a3, a4) = (line_act(3, &here.line, &[&a2]), line_act(4, &there.line, &[&a2]));
        let one = fold(&[&made_act, &a2, &a3, &a4]);
        let other = fold(&[&made_act, &a2, &a4, &a3, &a2, &made_act]);
        assert_eq!(one, other, "the order of arrival and a replay change nothing");
        assert_eq!(one.rooms[&room], here.roster.merge(&there.roster).unwrap(), "the fold of the acts is the merge of the two machines' rosters");
        assert!(one.threads.is_empty() && RosterActs.kinds().contains(&ACT_ROOM_LINE));

        // A line's own word of what it knew is not taken for it. The removed member's line says it
        // knew only of the add; carried by an act written after the removal it is refused, and so
        // is a line in an act written after nothing of the room. What the Gate hands in as the
        // acts before (reached through acts of other notions) counts as the act's own parents do.
        let mut after_the_removal = fold(&[&made_act, &a2, &a3]);
        let unchanged = after_the_removal.clone();
        let hides_the_removal = RosterActs.fold_act(&mut after_the_removal, &line_act(4, &there.line, &[&a3]), &person(member));
        assert_eq!(hides_the_removal.unwrap_err().word, words::LINE_KNEW_OTHERWISE);
        let knew_nothing = RosterActs.fold_act(&mut after_the_removal, &line_act(4, &there.line, &[]), &person(member));
        assert_eq!(knew_nothing.unwrap_err().word, words::LOG_INCOMPLETE);
        assert_eq!(after_the_removal, unchanged);
        RosterActs.fold_act(&mut after_the_removal, &line_act(4, &there.line, &[]), &Mover { before: &[a2.id], ..person(member) }).unwrap();
        assert_eq!(after_the_removal.rooms, one.rooms);

        // A refused act leaves the part as it was.
        let mut part = fold(&[&made_act, &a2]);
        let before = part.clone();
        let mut refused = |act: &ActParts, mover: Mover| RosterActs.fold_act(&mut part, act, &mover).unwrap_err().word;
        // The move is judged again: the guest was never added here, and a member removes nobody.
        let (_, by_an_outsider) = added.roster.log().write(Moment(5), guest, Basis::Outside, ChangeWhat::Add { who: guest, history: History::Full, role: Some(crate::roles::MEMBER) });
        let a5 = line_act(5, &by_an_outsider, &[&a2]);
        assert_eq!(refused(&a5, person(guest)), words::NOT_A_MEMBER, "a line its mover had no standing to write");
        let (_, beyond_the_role) = added.roster.log().write(Moment(5), member, Basis::Roster, ChangeWhat::Remove { who: owner });
        assert_eq!(refused(&line_act(5, &beyond_the_role, &[&a2]), person(member)), words::ROLE_LACKS_POWER, "a line its mover's role does not allow");
        assert_eq!(refused(&a4, person(owner)), words::LINE_BY_ANOTHER, "a line that names another mover than the signer's");
        let after_more = here.roster.add(&human(owner), guest, History::Full, None, Moment(6)).unwrap();
        assert_eq!(refused(&line_act(6, &after_more.line, &[&a3]), person(owner)), words::LOG_INCOMPLETE, "a line that knew a line this machine lacks");
        assert_eq!(refused(&act(ACT_ROOM_LINE, 2, line_payload(id("another room"), &added.line), &[&made_act]), person(owner)), words::LOG_INCOMPLETE, "a line of a room nobody made");
        assert_eq!(refused(&act(ACT_ROOM_LINE, 2, b"no line".to_vec(), &[]), person(owner)), words::ROW_UNREADABLE);
        assert_eq!(refused(&act(ACT_ROOM_MADE, 1, head_payload(&added.roster), &[]), person(owner)), words::LOG_LINE_ALTERED, "a room that comes with more than its maker");
        let made_again = RoomRoster::make(room, place, RoomRoles::shipped(), &human(guest), Moment(1)).unwrap().roster;
        assert_eq!(refused(&act(ACT_ROOM_MADE, 6, head_payload(&made_again), &[]), person(guest)), words::OTHER_ROSTER, "a room is made by one act; a second maker is not merged in");
        assert_eq!(part, before);
        // The vault's Owner writes the same line from outside the room, and it stands.
        let owner_of_the_vault = Mover { standing: VaultStanding::Owner, ..person(guest) };
        RosterActs.fold_act(&mut part, &a5, &owner_of_the_vault).unwrap();
        assert_eq!(part.rooms[&room].state_of(&guest), crate::room::RoomState::In);

        // A private thread is started and changed by acts of its own kinds. It is started by
        // someone who is in its room as the act knew the room, at a place that is not the room's.
        let thread_place = Place { relationship: Axis::One(id("thread")), ..Place::whole_world(id("world")) };
        let start = |starter: Id, at: Place| head_payload(&PrivateThread::start(id("thread"), room, at, &human(starter), Moment(7)).unwrap().roster);
        let mut refused = |act: &ActParts, mover: Mover| RosterActs.fold_act(&mut part, act, &mover).unwrap_err().word;
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(id("stranger"), thread_place), &[&a5]), person(id("stranger"))), words::NOT_A_MEMBER);
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(owner, thread_place), &[]), person(owner)), words::NOT_A_MEMBER, "the act knew nothing of the room");
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(owner, place), &[&a5]), person(owner)), words::THREAD_PLACE_IN_ROOM);
        let thread = PrivateThread::start(id("thread"), room, thread_place, &human(owner), Moment(7)).unwrap().roster;
        let joined = thread.add_by(&human(owner), VaultStanding::Other, member, History::FromNow, Moment(8)).unwrap();
        let started = act(ACT_THREAD_STARTED, 7, head_payload(&thread), &[&a5]);
        RosterActs.fold_act(&mut part, &started, &person(owner)).unwrap();
        RosterActs.fold_act(&mut part, &act(ACT_THREAD_LINE, 8, line_payload(id("thread"), &joined.line), &[&started]), &person(owner)).unwrap();
        assert_eq!(part.threads[&id("thread")], joined.roster);

        // A line that says someone was erased is taken only with People's erasure of that person.
        let erasure = line_act(9, &part.rooms[&room].erase(member, owner, Moment(9)).line, &[&a5]);
        assert_eq!(RosterActs.fold_act(&mut part, &erasure, &person(owner)).unwrap_err().word, words::ERASURE_UNPROVED);
        RosterActs.fold_act(&mut part, &erasure, &Mover { erased: Some(member), ..person(owner) }).unwrap();
        assert_eq!(part.rooms[&room].state_of(&member), crate::room::RoomState::NotIn);
    }
}
