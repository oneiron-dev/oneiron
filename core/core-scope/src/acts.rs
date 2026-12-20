//! Scope's signed acts as parts handed to the Gate (card T1): making a room, starting a private
//! thread, and each line of their change logs. [`RosterActs`] is Scope's rule in the one form of
//! `core_rows::act::FoldRule`: it reads an act's parts and names neither Vault nor a key.
//!
//! An act is judged again as the machine that wrote it judged it: the move is made anew on the
//! roster as the line knew it, by the mover as the Gate proved them, and it must give the very
//! line that came. So a line its mover had no power to write is refused on every machine, in
//! whatever order the acts arrive; a replay changes nothing (SC2: a repeated add moves no window).
// CHOICE[T1]: a roster's head and each line of its change log travel as the payload of one signed act each; the fold judges every move again from values the Gate hands in.

use crate::description::Description;
use crate::log::{Change, ChangeId, ChangeWhat};
use crate::room::{Changed, RoomRoster};
use crate::thread::PrivateThread;
use crate::{Actor, ActorKind, VaultStanding, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::act::{ActParts, FoldRule};
use serde::{Deserialize, Serialize};

/// The call the Gate's fold makes after it has counted Scope's acts: the roster rows as [`Rosters`] holds them.
pub use crate::roster_rows::{OwnerOpenAct, erasure_in, rewrite_rows};
use std::collections::{BTreeMap, BTreeSet};

/// A room is made: the checked roster head alone, or that head and its description.
/// Neither the head nor the room id depends on the description.
pub const ACT_ROOM_MADE: Name = Name::new("scope.room.made");
/// One line of a room's member list: the payload is [`line_payload`].
pub const ACT_ROOM_LINE: Name = Name::new("scope.room.line");
/// A private thread is started: the payload is the audience as [`PrivateThread::start_seeded`] gives
/// it, never the unchecked `start`; kind and payload come from [`Changed::as_act`].
pub const ACT_THREAD_STARTED: Name = Name::new("scope.thread.started");
/// One line of a private thread's audience: the payload is [`line_payload`].
pub const ACT_THREAD_LINE: Name = Name::new("scope.thread.line");
/// The vault Owner linked an extra room to a project, without changing either roster.
pub const ACT_ROOM_LINKED: Name = Name::new("scope.room.linked");
static ACT_KINDS: [Name; 5] = [
    ACT_ROOM_MADE,
    ACT_ROOM_LINE,
    ACT_THREAD_STARTED,
    ACT_THREAD_LINE,
    ACT_ROOM_LINKED,
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RoomProject {
    pub(crate) room: Id,
    pub(crate) project: Id,
}

/// A counted link carries ancestry but no membership line. Keep even superseded links so
/// later acts on another branch can still walk through them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    pair: RoomProject,
    after: Vec<Id>,
    superseded: bool,
}

/// The payload of a line's act: the roster it is a line of, and the line.
#[derive(Serialize, Deserialize)]
pub(crate) struct LineOfAct {
    pub(crate) roster: Id,
    pub(crate) line: Change,
}

/// The payload of the act that makes a room or starts a thread: the new roster, in the stored form.
pub fn head_payload<T: Serialize>(roster: &T) -> Vec<u8> {
    core_rows::form::encode(roster).expect("a roster holds ids, names, numbers and lists, which always encode")
}

/// The payload of the act that carries `line` of the roster `roster`, in the stored form.
pub fn line_payload(roster: Id, line: &Change) -> Vec<u8> {
    head_payload(&LineOfAct { roster, line: line.clone() })
}

/// Keep the original head bytes for a making that says nothing about the room.
pub fn room_made(roster: &RoomRoster, description: Option<&Description>) -> (Name, Vec<u8>) {
    let payload = match description {
        None => head_payload(roster),
        Some(description) => head_payload(&(roster, description)),
    };
    (ACT_ROOM_MADE, payload)
}

impl Changed<RoomRoster> {
    /// The kind and the payload of the signed act that carries this change: the one call a body
    /// makes after its move. A roster's first line (it knew no line) is carried by its making.
    pub fn as_act(&self) -> (Name, Vec<u8>) {
        match self.line.knew().is_empty() {
            true => room_made(&self.roster, None),
            false => (ACT_ROOM_LINE, line_payload(self.roster.room(), &self.line)),
        }
    }
}

impl Changed<PrivateThread> {
    /// As for a room: the start of the thread, or one line of its audience.
    pub fn as_act(&self) -> (Name, Vec<u8>) {
        match self.line.knew().is_empty() {
            true => (ACT_THREAD_STARTED, head_payload(&self.roster)),
            false => (ACT_THREAD_LINE, line_payload(self.roster.thread(), &self.line)),
        }
    }
}

/// What the Gate proved of the one an act's signer writes for, at that act (People, Grant and
/// Setting sit above Scope, so their answers are handed in as values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mover<'a> {
    /// The counted acts of Scope's kinds ([`Rosters::counted`]) this act was written after that
    /// its own parents do not name: the ones reached from its parents through acts that are not
    /// such (acts of other notions, and acts of Scope's kinds that did not count), as Vault proved
    /// the signed parents. The nearest suffice: the fold walks on from them and from the act's
    /// parents through Scope's acts of every roster. A line's own word of what it knew is checked
    /// against that walk.
    pub before: &'a [Id],
    pub who: Id,
    pub kind: ActorKind,
    pub standing: VaultStanding,
    /// The value of [`crate::room::SETTING_AGENT_JOINS_BY_ITSELF`] in force at the room.
    pub agent_joins_by_itself: bool,
    /// The person People's part says was erased from the vault by the act this one goes with, if
    /// any. A line that says someone was erased is taken only for that person.
    pub erased: Option<Id>,
    /// The person this act's line adds whom People let back in, as the act knew it, after the put-out that erased
    /// them (People's `erased_before` says no): an add of them that knew their erasure is taken. `None`: nobody; a
    /// person the roster's log holds erased stays refused. It reaches no other person and no other kind of line.
    pub let_back_in: Option<Id>,
}

/// What the part keeps of one act that counted: the line it carried, and the counted acts of
/// Scope's kinds it was written after (those of its parents, and what the Gate handed in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    pub roster: Id,
    pub line: ChangeId,
    pub after: Vec<Id>,
}

/// What Scope's signed acts so far amount to: every room and every private thread, each with its
/// change log. Who is in is the fold of a log, never kept beside it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Rosters {
    pub rooms: BTreeMap<Id, RoomRoster>,
    pub(crate) descriptions: BTreeMap<Id, Description>,
    pub threads: BTreeMap<Id, PrivateThread>,
    /// Links by act id, separate from the acts that carry lines.
    links: BTreeMap<Id, Link>,
    /// By the id of each act carrying a line. A later act's parents name acts; this is how the fold
    /// knows which lines of a roster that act was written after, whichever roster the acts
    /// between belong to.
    pub carried: BTreeMap<Id, Carried>,
}

impl Rosters {
    /// True when `act` is an act of Scope's kinds that counted here. The Gate stops its walk of an
    /// act's signed ancestry at such an act ([`Mover::before`]) and walks on through every other.
    pub fn counted(&self, act: &Id) -> bool {
        self.carried.contains_key(act) || self.links.contains_key(act)
    }

    /// The counted acts `act` was written after: those of its parents, and those handed in. An
    /// act handed in that this part does not hold is one this machine lacks.
    fn written_after(&self, act: &ActParts, mover: &Mover<'_>) -> Result<Vec<Id>, Refusal> {
        if let Some(lacking) = mover.before.iter().find(|a| !self.counted(a)) {
            return Err(Refusal::new(words::LOG_INCOMPLETE, format!("the act {} was written after the act {lacking} of Scope, which this machine has not counted", act.id)));
        }
        let mut after: Vec<Id> = act.parents.iter().map(|p| p.0).filter(|p| self.counted(p)).chain(mover.before.iter().copied()).collect();
        after.sort();
        after.dedup();
        Ok(after)
    }

    /// Follow counted ancestry, stopping each branch at its first match. A membership
    /// change looks through links, and a link looks through membership changes.
    fn nearest<T>(&self, from: &[Id], pick: impl Fn(&Id) -> Option<T>) -> Vec<T> {
        let (mut todo, mut seen, mut found) = (from.to_vec(), BTreeSet::new(), Vec::new());
        while let Some(act) = todo.pop() {
            if !seen.insert(act) {
                continue;
            }
            if let Some(hit) = pick(&act) {
                found.push(hit);
            } else if let Some(link) = self.links.get(&act) {
                todo.extend(&link.after);
            } else {
                todo.extend(&self.carried[&act].after);
            }
        }
        found
    }

    fn after(&self, from: &[Id], roster: &Id) -> Vec<ChangeId> {
        self.nearest(from, |id| {
            let carried = self.carried.get(id)?;
            (carried.roster == *roster).then_some(carried.line)
        })
    }

    fn make_room(
        &mut self,
        act: &ActParts,
        actor: &Actor,
        from: &[Id],
    ) -> Result<(Id, ChangeId), Refusal> {
        use core_rows::form::decode;
        let (made, description) = decode::<RoomRoster>(&act.payload)
            .map(|head| (head, None))
            .or_else(|_| {
                decode::<(RoomRoster, Description)>(&act.payload).map(|(r, d)| (r, Some(d)))
            })
            .map_err(|_| unreadable(act, "room"))?;
        let first = made.log().lines().next().ok_or_else(|| not_as_made(act))?;
        let checked = RoomRoster::make_seeded(
            *made.place(),
            made.roles().clone(),
            actor,
            first.at(),
            made.seed(),
        )?;
        if checked.roster != made {
            return Err(not_as_made(act));
        }
        let room = made.room();
        self.not_made_before(act, from, &room)?;
        // A replay must agree with the original making, including a legacy absence.
        if self.rooms.contains_key(&room) && self.descriptions.get(&room) != description.as_ref() {
            return Err(not_as_made(act));
        }
        self.rooms.entry(room).or_insert(made);
        if let Some(description) = description {
            self.descriptions.insert(room, description);
        }
        Ok((room, checked.line.id()))
    }

    fn link_room(
        &mut self,
        act: &ActParts,
        mover: &Mover<'_>,
        after: Vec<Id>,
    ) -> Result<(), Refusal> {
        if mover.standing != VaultStanding::Owner || mover.kind != ActorKind::Human {
            return Err(Refusal::new(words::NOT_THE_OWNER, "only the vault Owner links a room"));
        }
        let pair: RoomProject = core_rows::form::decode(&act.payload)
            .map_err(|_| unreadable(act, "room and project"))?;
        if !self.rooms.contains_key(&pair.room) || self.after(&after, &pair.room).is_empty() {
            return Err(never_made(&pair.room));
        }

        // Links behind these nearest ones were already superseded. Concurrent links survive,
        // even if one would lose the tie today: tomorrow its rival may move.
        let prior = self.nearest(&after, |id| {
            (self.links.get(id)?.pair.room == pair.room).then_some(*id)
        });
        for id in prior {
            self.links.get_mut(&id).expect("a counted link").superseded = true;
        }
        self.links.entry(act.id).or_insert(Link { pair, after, superseded: false });
        Ok(())
    }

    /// Visit the causal maxima in act id order: the greatest id for each room wins.
    pub(crate) fn room_projects(&self) -> BTreeMap<Id, Id> {
        let mut winners = BTreeMap::new();
        for link in self.links.values().filter(|link| !link.superseded) {
            winners.insert(link.pair.room, link.pair.project);
        }
        winners
    }

    /// A roster is made by an act written after no act of it: a making written after the roster
    /// was made counts for nothing, in whatever order the acts arrive.
    fn not_made_before(&self, act: &ActParts, from: &[Id], roster: &Id) -> Result<(), Refusal> {
        match self.after(from, roster).is_empty() {
            true => Ok(()),
            false => Err(Refusal::new(words::OTHER_ROSTER, format!("the act {} makes the roster {roster} again, and was written after an act of it", act.id))),
        }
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
        let from = part.written_after(act, mover)?;
        if act.kind == ACT_ROOM_LINKED {
            return part.link_room(act, mover, from);
        }
        let (roster, line) = if act.kind == ACT_ROOM_MADE {
            part.make_room(act, &actor, &from)?
        } else if act.kind == ACT_THREAD_STARTED {
            let made: PrivateThread = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "private thread"))?;
            let first = made.log().lines().next().ok_or_else(|| not_as_made(act))?.clone();
            // The room the thread hangs in, as this act was proved to know it: for every starter
            // the room is among the acts the start was written after.
            let room = part.rooms.get(&made.room()).ok_or_else(|| never_made(&made.room()))?.as_known_by(&part.after(&from, &made.room()));
            if PrivateThread::start_seeded(&room, *made.place(), &actor, mover.standing, first.at(), made.seed())?.roster != made {
                return Err(not_as_made(act));
            }
            let thread = made.thread();
            part.not_made_before(act, &from, &thread)?;
            part.threads.entry(thread).or_insert(made);
            (thread, first.id())
        } else {
            let LineOfAct { roster, line } = core_rows::form::decode(&act.payload).map_err(|_| unreadable(act, "line of a roster"))?;
            if line.by() != mover.who {
                return Err(Refusal::new(words::LINE_BY_ANOTHER, format!("the line in the act {} names a mover the act's signer does not write for", act.id)));
            }
            let after = part.after(&from, &roster);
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
        part.carried.insert(act.id, Carried { roster, line, after: from });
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
    use crate::test_values::{human, id, person};
    use crate::{Axis, Moment, Place};
    use core_rows::act::{ParentRef, VaultRef};

    fn act(kind: Name, n: u8, payload: Vec<u8>, parents: &[&ActParts]) -> ActParts {
        let id = Id::of(core_base::fingerprint::Purpose::new("test.scope.acts"), &[&[n], &payload]);
        ActParts { id, vault: Some(VaultRef(self::id("vault"))), kind, signer: self::id("a key of the mover"), seq: u64::from(n), parents: parents.iter().map(|p| ParentRef(p.id)).collect(), at: Moment(u64::from(n)), payload }
    }

    /// Card T1 for Scope, the fold alone (the acts are made here, not signed and not handed on by
    /// the Gate): a room, a thread and each line of their logs are acts; the acts fold to the same
    /// rosters on every machine; the fold judges each move again; and what a line knew is what
    /// the act that carries it was written after, never the line's own word.
    #[test]
    fn t1_a_line_of_a_roster_is_a_signed_act_and_the_acts_fold_to_the_same_log_on_every_machine() {
        let (owner, member, guest) = (id("owner"), id("member"), id("guest"));
        let place = Place { relationship: Axis::One(id("the room's place")), ..Place::whole_world(id("world")) };
        let made = RoomRoster::make_at(place, RoomRoles::shipped(), &human(owner), Moment(1)).unwrap().roster;
        let room = made.room();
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
        assert_eq!(refused(&act(ACT_ROOM_MADE, 6, head_payload(&made_again), &[]), person(guest)), words::LOG_LINE_ALTERED, "a room's id is the fingerprint of its making; a second maker makes another room, never this one");
        assert_eq!(refused(&act(ACT_ROOM_MADE, 6, head_payload(&made), &[&a2]), person(owner)), words::OTHER_ROSTER, "a making written after the room's own acts makes nothing");
        assert_eq!(part, before);
        // The vault's Owner writes the same line from outside the room, and it stands.
        let owner_of_the_vault = Mover { standing: VaultStanding::Owner, ..person(guest) };
        RosterActs.fold_act(&mut part, &a5, &owner_of_the_vault).unwrap();
        assert_eq!(part.rooms[&room].state_of(&guest), crate::room::RoomState::In);

        // A private thread is started and changed by acts of its own kinds. It is started by
        // someone who is in its room as the act knew the room, at a place made for the thread;
        // and the room is among what the start was written after, for the vault's Owner too.
        let thread_place = Place { relationship: Axis::One(id("the thread's place")), ..Place::whole_world(id("world")) };
        let start = |starter: Id, at: Place| head_payload(&PrivateThread::start(PrivateThread::id_of(&room, &at, &starter, Moment(7)), room, at, &human(starter), Moment(7)).unwrap().roster);
        let mut refused = |act: &ActParts, mover: Mover| RosterActs.fold_act(&mut part, act, &mover).unwrap_err().word;
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(id("stranger"), thread_place), &[&a5]), person(id("stranger"))), words::NOT_A_MEMBER);
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(owner, thread_place), &[]), person(owner)), words::LOG_INCOMPLETE, "the act knew nothing of the room");
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(guest, thread_place), &[]), owner_of_the_vault), words::LOG_INCOMPLETE, "nor does the start of the vault's Owner count before the room is proved");
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(owner, place), &[&a5]), person(owner)), words::THREAD_PLACE_IN_ROOM);
        assert_eq!(refused(&act(ACT_THREAD_STARTED, 7, start(owner, Place::whole_world(id("world"))), &[&a5]), person(owner)), words::THREAD_PLACE_IN_ROOM, "a place that covers the room's");
        let thread = PrivateThread::start_in(&part.rooms[&room], thread_place, &human(owner), VaultStanding::Other, Moment(7)).unwrap().roster;
        let joined = thread.add_by(&human(owner), VaultStanding::Other, member, History::FromNow, Moment(8)).unwrap();
        let started = act(ACT_THREAD_STARTED, 7, head_payload(&thread), &[&a5]);
        RosterActs.fold_act(&mut part, &started, &person(owner)).unwrap();
        RosterActs.fold_act(&mut part, &act(ACT_THREAD_LINE, 8, line_payload(thread.thread(), &joined.line), &[&started]), &person(owner)).unwrap();
        assert_eq!(part.threads[&thread.thread()], joined.roster);

        // A line that says someone was erased is taken only with People's erasure of that person.
        let erasure = line_act(9, &part.rooms[&room].erase(member, owner, Moment(9)).line, &[&a5]);
        assert_eq!(RosterActs.fold_act(&mut part, &erasure, &person(owner)).unwrap_err().word, words::ERASURE_UNPROVED);
        RosterActs.fold_act(&mut part, &erasure, &Mover { erased: Some(member), ..person(owner) }).unwrap();
        assert_eq!(part.rooms[&room].state_of(&member), crate::room::RoomState::NotIn);
    }

    /// What a line knew comes from its act's whole signed ancestry, whichever roster the acts
    /// between belong to: a removal in a room, then an act of a thread written after it, then a
    /// move in the room by an act that names the thread's act. The removal is found.
    #[test]
    fn what_a_line_knew_is_found_through_the_acts_of_another_roster() {
        let (owner, member, guest) = (id("owner"), id("member"), id("guest"));
        let place = |name: &str| Place { relationship: Axis::One(id(name)), ..Place::whole_world(id("world")) };
        let making = RoomRoster::make_at(place("the room's place"), RoomRoles::shipped(), &human(owner), Moment(1)).unwrap();
        let (made, room) = (making.roster.clone(), making.roster.room());
        let added = made.add(&human(owner), member, History::Full, None, Moment(2)).unwrap();
        let removed = added.roster.remove(&human(owner), member, Moment(3)).unwrap();
        let start = PrivateThread::start_in(&added.roster, place("the thread's place"), &human(owner), VaultStanding::Other, Moment(4)).unwrap();
        let thread = start.roster.clone();
        let in_thread = thread.add_by(&human(owner), VaultStanding::Other, guest, History::FromNow, Moment(5)).unwrap();
        // A body's one call after its move gives the act that carries the change.
        assert_eq!((making.as_act(), added.as_act()), ((ACT_ROOM_MADE, head_payload(&made)), (ACT_ROOM_LINE, line_payload(room, &added.line))));
        assert_eq!((start.as_act(), in_thread.as_act()), ((ACT_THREAD_STARTED, head_payload(&thread)), (ACT_THREAD_LINE, line_payload(thread.thread(), &in_thread.line))));
        let a1 = act(ACT_ROOM_MADE, 1, head_payload(&made), &[]);
        let a2 = act(ACT_ROOM_LINE, 2, line_payload(room, &added.line), &[&a1]);
        let a3 = act(ACT_ROOM_LINE, 3, line_payload(room, &removed.line), &[&a2]);
        let a4 = act(ACT_THREAD_STARTED, 4, head_payload(&thread), &[&a2]);
        let a5 = act(ACT_THREAD_LINE, 5, line_payload(thread.thread(), &in_thread.line), &[&a4, &a3]);
        let mut part = Rosters::default();
        for a in [&a1, &a2, &a3, &a4, &a5] {
            RosterActs.fold_act(&mut part, a, &person(owner)).unwrap();
        }
        // The removed member writes on the room as it was before the removal, in an act that
        // names the thread's act (written after the removal) and the add.
        let hides_the_removal = added.roster.add(&human(member), guest, History::FromNow, None, Moment(6)).unwrap();
        let a6 = act(ACT_ROOM_LINE, 6, line_payload(room, &hides_the_removal.line), &[&a5, &a2]);
        assert_eq!(RosterActs.fold_act(&mut part, &a6, &person(member)).unwrap_err().word, words::LINE_KNEW_OTHERWISE);
        // A move made after the removal, in an act that names only the thread's act, counts.
        let after_the_removal = removed.roster.add(&human(owner), guest, History::Full, None, Moment(7)).unwrap();
        RosterActs.fold_act(&mut part, &act(ACT_ROOM_LINE, 7, line_payload(room, &after_the_removal.line), &[&a5]), &person(owner)).unwrap();
        assert_eq!(part.rooms[&room], after_the_removal.roster);
        // An act handed in as written after an act of Scope's that this machine has not counted is refused.
        let lacking = Mover { before: &[a6.id], ..person(owner) };
        assert_eq!(RosterActs.fold_act(&mut part, &a3, &lacking).unwrap_err().word, words::LOG_INCOMPLETE);
    }

    /// Two makings by one maker at one place with one role table in one moment are two rooms when
    /// the calls that made them differ, and one room when the call is the same: the id of the
    /// call is a seed of the room's id, and the fold makes each roster anew with its seed. The
    /// same for two threads started in one room in one moment.
    #[test]
    fn two_makings_in_one_moment_are_two_rosters_when_their_calls_differ() {
        let owner = id("owner");
        let place = |name: &str| Place { relationship: Axis::One(id(name)), ..Place::whole_world(id("world")) };
        let make = |call: &str| RoomRoster::make_seeded(place("the room's place"), RoomRoles::shipped(), &human(owner), Moment(1), Some(id(call))).unwrap();
        let (one, other) = (make("one call"), make("another call"));
        assert!(one.roster.room() != other.roster.room() && make("one call") == one);
        assert_eq!(RoomRoster::from_bytes(&one.roster.to_bytes()).unwrap(), one.roster);
        let start = |call: &str| PrivateThread::start_seeded(&one.roster, place("the threads' place"), &human(owner), VaultStanding::Other, Moment(2), Some(id(call))).unwrap();
        let (a, b) = (start("one call"), start("another call"));
        assert_ne!(a.roster.thread(), b.roster.thread());
        assert_eq!(PrivateThread::from_bytes(&a.roster.to_bytes()).unwrap(), a.roster);
        let r1 = act(ACT_ROOM_MADE, 1, head_payload(&one.roster), &[]);
        let r2 = act(ACT_ROOM_MADE, 2, head_payload(&other.roster), &[&r1]);
        let t1 = act(ACT_THREAD_STARTED, 3, head_payload(&a.roster), &[&r2]);
        let t2 = act(ACT_THREAD_STARTED, 4, head_payload(&b.roster), &[&t1]);
        let mut part = Rosters::default();
        for a in [&r1, &r2, &t1, &t2] {
            RosterActs.fold_act(&mut part, a, &person(owner)).unwrap();
        }
        assert_eq!((part.rooms.len(), part.threads.len()), (2, 2));
        // A head that carries a seeded id and not its seed is not as its maker makes one.
        let without_its_seed = RoomRoster::make(one.roster.room(), place("the room's place"), RoomRoles::shipped(), &human(owner), Moment(1)).unwrap().roster;
        let refused = RosterActs.fold_act(&mut part, &act(ACT_ROOM_MADE, 5, head_payload(&without_its_seed), &[&t2]), &person(owner));
        assert_eq!(refused.unwrap_err().word, words::LOG_LINE_ALTERED);
    }

    proptest::proptest! {
        /// A roster is one making: its id is the fingerprint of its making, so two acts that make
        /// one id carry one roster and the first to arrive chooses nothing; a making that names
        /// the id with another place, or one written after the roster's own acts, counts for
        /// nothing. The same in every order of arrival.
        #[test]
        fn a_roster_is_one_making_in_every_order_of_arrival(order in proptest::strategy::Strategy::prop_shuffle(proptest::strategy::Just((0..6usize).collect::<Vec<usize>>()))) {
            let (owner, member, guest) = (id("owner"), id("member"), id("guest"));
            let place = |name: &str| Place { relationship: Axis::One(id(name)), ..Place::whole_world(id("world")) };
            let made = RoomRoster::make_at(place("the room's place"), RoomRoles::shipped(), &human(owner), Moment(1)).unwrap().roster;
            let room = made.room();
            let added = made.add(&human(owner), member, History::Full, None, Moment(2)).unwrap();
            let more = added.roster.add(&human(owner), guest, History::Full, None, Moment(3)).unwrap();
            let elsewhere = RoomRoster::make(room, place("another place"), RoomRoles::shipped(), &human(owner), Moment(1)).unwrap().roster;
            // The graph has the shape a vault's log takes: every act is written after an act of
            // the log (here an act of another notion, `root`), and the numbers of one key rise by
            // one along its own ancestry, so the acts written without knowing of each other are
            // by three keys of the one mover.
            let by_key = |key: &str, seq: u64, a: ActParts| ActParts { signer: id(key), seq, ..a };
            let root = act(Name::new("test.another.notion"), 0, Vec::new(), &[]);
            let first = by_key("one key", 1, act(ACT_ROOM_MADE, 1, head_payload(&made), &[&root]));
            let again = by_key("another key", 1, act(ACT_ROOM_MADE, 2, head_payload(&made), &[&root]));
            let line = by_key("one key", 2, act(ACT_ROOM_LINE, 3, line_payload(room, &added.line), &[&first]));
            let after_both = by_key("one key", 3, act(ACT_ROOM_LINE, 4, line_payload(room, &more.line), &[&again, &line]));
            let at_another_place = by_key("a third key", 1, act(ACT_ROOM_MADE, 5, head_payload(&elsewhere), &[&root]));
            let made_after_its_line = by_key("another key", 2, act(ACT_ROOM_MADE, 6, head_payload(&made), &[&again, &line]));
            let acts = [&first, &again, &line, &after_both, &at_another_place, &made_after_its_line];
            // An act arrives after the acts it names: Vault proves an act's signed parents first.
            let (mut part, mut arrived) = (Rosters::default(), vec![root.id]);
            while arrived.len() <= acts.len() {
                for a in order.iter().map(|n| acts[*n]) {
                    if !arrived.contains(&a.id) && a.parents.iter().all(|p| arrived.contains(&p.0)) {
                        let _ = RosterActs.fold_act(&mut part, a, &person(owner));
                        arrived.push(a.id);
                    }
                }
            }
            proptest::prop_assert_eq!(part.rooms.len(), 1);
            proptest::prop_assert_eq!(&part.rooms[&room], &more.roster, "the room is its one making and the lines after it");
            proptest::prop_assert!(part.counted(&first.id) && part.counted(&again.id), "two acts that carry one making are one making");
            proptest::prop_assert!(!part.counted(&at_another_place.id) && !part.counted(&made_after_its_line.id));
        }
    }
}
