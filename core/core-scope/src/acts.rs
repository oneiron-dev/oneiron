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
use core_base::register::{Name, Refusal, WORD_NO_SUCH_MOVE};
use core_rows::act::{ActParts, FoldRule};
use serde::{Deserialize, Serialize};

/// The call the Gate's fold makes after it has counted Scope's acts: the roster rows as [`Rosters`] holds them.
pub use crate::roster_rows::{OwnerOpenAct, OwnerOpenTarget, erasure_in, rewrite_rows};
use std::collections::{BTreeMap, BTreeSet};

/// A room is made: the checked roster head alone, or that head and its description.
/// Neither the head nor the room id depends on the description.
pub const ACT_ROOM_MADE: Name = Name::new("scope.room.made");
/// One line of a room's log, about a member or the room's status: the payload is [`line_payload`].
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
    /// The person this act's remove/leave/thread-start acts on who is an implicit member of the
    /// house room (a live admitted agent at the vault's default place). `None` for every ordinary
    /// room and for every non-agent or unadmitted person.
    pub implicit_member: Option<Id>,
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
            if PrivateThread::start_seeded_with_implicit(&room, *made.place(), &actor, mover.standing, mover.implicit_member == Some(actor.who), first.at(), made.seed())?.roster != made {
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
    if matches!(what, ChangeWhat::SetStatus { .. }) {
        return Refusal::new(
            WORD_NO_SUCH_MOVE,
            "a private thread is not archived, and a line came that sets its status",
        );
    }
    Refusal::new(words::UNKNOWN_ROLE, format!("a private thread has no roles, and a line came that sets one for {}", what.who()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::{Basis, History};
    use crate::roles::RoomRoles;
    use crate::test_values::{human, id, person};
    use crate::{Axis, Moment, Place};
    use crate::two_threads::{act, room_of_three};

    fn place(name: &str) -> Place {
        Place { relationship: Axis::One(id(name)), ..Place::whole_world(id("world")) }
    }

    #[test]
    fn t1_a_line_of_a_roster_is_a_signed_act_and_the_acts_fold_to_the_same_log_on_every_machine() {
        let (owner, member, guest) = (id("owner"), id("member"), id("guest"));
        let room_place = place("the room's place");
        let made = RoomRoster::make_at(room_place, RoomRoles::shipped(), &human(owner), Moment(1)).unwrap().roster;
        let room = made.room();
        let added = made.add(&human(owner), member, History::Full, None, Moment(2)).unwrap();
        let here = added.roster.remove(&human(owner), member, Moment(3)).unwrap();
        let there = added.roster.add(&human(member), guest, History::FromNow, None, Moment(4)).unwrap();
        let made_act = act(1, "owner", (ACT_ROOM_MADE, head_payload(&made)), &[]);
        let line_act = |n: u8, line: &Change, after: &[&ActParts]| act(n, "mover", (ACT_ROOM_LINE, line_payload(room, line)), after);
        let fold = |acts: &[(&ActParts, Id)]| {
            let mut part = Rosters::default();
            for &(a, by) in acts {
                RosterActs.fold_act(&mut part, a, &person(by)).unwrap();
            }
            part
        };
        let a2 = line_act(2, &added.line, &[&made_act]);
        let (a3, a4) = (line_act(3, &here.line, &[&a2]), line_act(4, &there.line, &[&a2]));
        let (made_by, added_by, removed_by, invited_by) = ((&made_act, owner), (&a2, owner), (&a3, owner), (&a4, member));
        let one = fold(&[made_by, added_by, removed_by, invited_by]);
        let other = fold(&[made_by, added_by, invited_by, removed_by, added_by, made_by]);
        assert_eq!(one, other, "the order of arrival and a replay change nothing");
        assert_eq!(one.rooms[&room], here.roster.merge(&there.roster).unwrap(), "the fold of the acts is the merge of the two machines' rosters");
        assert!(one.threads.is_empty() && RosterActs.kinds().contains(&ACT_ROOM_LINE));

        // Signed ancestry, including the Gate's proved predecessors, decides what a line knew.
        let mut after_the_removal = fold(&[made_by, added_by, removed_by]);
        let unchanged = after_the_removal.clone();
        let hides_the_removal = RosterActs.fold_act(&mut after_the_removal, &line_act(4, &there.line, &[&a3]), &person(member));
        assert_eq!(hides_the_removal.unwrap_err().word, words::LINE_KNEW_OTHERWISE);
        let knew_nothing = RosterActs.fold_act(&mut after_the_removal, &line_act(4, &there.line, &[]), &person(member));
        assert_eq!(knew_nothing.unwrap_err().word, words::LOG_INCOMPLETE);
        assert_eq!(after_the_removal, unchanged);
        RosterActs.fold_act(&mut after_the_removal, &line_act(4, &there.line, &[]), &Mover { before: &[a2.id], ..person(member) }).unwrap();
        assert_eq!(after_the_removal.rooms, one.rooms);

        let mut part = fold(&[made_by, added_by]);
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
        assert_eq!(refused(&act(2, "owner", (ACT_ROOM_LINE, line_payload(id("another room"), &added.line)), &[&made_act]), person(owner)), words::LOG_INCOMPLETE, "a line of a room nobody made");
        assert_eq!(refused(&act(2, "owner", (ACT_ROOM_LINE, b"no line".to_vec()), &[]), person(owner)), words::ROW_UNREADABLE);
        assert_eq!(refused(&act(1, "owner", (ACT_ROOM_MADE, head_payload(&added.roster)), &[]), person(owner)), words::LOG_LINE_ALTERED, "a room that comes with more than its maker");
        let made_again = RoomRoster::make(room, room_place, RoomRoles::shipped(), &human(guest), Moment(1)).unwrap().roster;
        assert_eq!(refused(&act(6, "guest", (ACT_ROOM_MADE, head_payload(&made_again)), &[]), person(guest)), words::LOG_LINE_ALTERED, "a room's id is the fingerprint of its making; a second maker makes another room, never this one");
        assert_eq!(refused(&act(6, "owner", (ACT_ROOM_MADE, head_payload(&made)), &[&a2]), person(owner)), words::OTHER_ROSTER, "a making written after the room's own acts makes nothing");
        assert_eq!(part, before);
        // The vault's Owner writes the same line from outside the room, and it stands.
        let owner_of_the_vault = Mover { standing: VaultStanding::Owner, ..person(guest) };
        RosterActs.fold_act(&mut part, &a5, &owner_of_the_vault).unwrap();
        assert_eq!(part.rooms[&room].state_of(&guest), crate::room::RoomState::In);

        // Even the vault owner must start a thread after a known room, at a separate place.
        let thread_place = place("the thread's place");
        let known = [&a5];
        let world = Place::whole_world(id("world"));
        for (signer, mover, at, after, expected) in [
            ("stranger", person(id("stranger")), thread_place, &known[..], words::NOT_A_MEMBER),
            ("owner", person(owner), thread_place, &[], words::LOG_INCOMPLETE),
            ("guest", owner_of_the_vault, thread_place, &[], words::LOG_INCOMPLETE),
            ("owner", person(owner), room_place, &known, words::THREAD_PLACE_IN_ROOM),
            ("owner", person(owner), world, &known, words::THREAD_PLACE_IN_ROOM),
        ] {
            let key = PrivateThread::id_of(&room, &at, &mover.who, Moment(7));
            let changed = PrivateThread::start(key, room, at, &human(mover.who), Moment(7)).unwrap();
            let start = act(7, signer, changed.as_act(), after);
            let rejected = RosterActs.fold_act(&mut part, &start, &mover);
            assert_eq!(rejected.unwrap_err().word, expected);
        }
        let thread = PrivateThread::start_in(&part.rooms[&room], thread_place, &human(owner), VaultStanding::Other, Moment(7)).unwrap().roster;
        let joined = thread.add_by(&human(owner), VaultStanding::Other, member, History::FromNow, Moment(8)).unwrap();
        let started = act(7, "owner", (ACT_THREAD_STARTED, head_payload(&thread)), &[&a5]);
        RosterActs.fold_act(&mut part, &started, &person(owner)).unwrap();
        RosterActs.fold_act(&mut part, &act(8, "owner", joined.as_act(), &[&started]), &person(owner)).unwrap();
        assert_eq!(part.threads[&thread.thread()], joined.roster);

        // A line that says someone was erased is taken only with People's erasure of that person.
        let erasure = line_act(9, &part.rooms[&room].erase(member, owner, Moment(9)).line, &[&a5]);
        assert_eq!(RosterActs.fold_act(&mut part, &erasure, &person(owner)).unwrap_err().word, words::ERASURE_UNPROVED);
        RosterActs.fold_act(&mut part, &erasure, &Mover { erased: Some(member), ..person(owner) }).unwrap();
        assert_eq!(part.rooms[&room].state_of(&member), crate::room::RoomState::NotIn);
    }

    #[test]
    fn two_makings_in_one_moment_are_two_rosters_when_their_calls_differ() {
        let owner = id("owner");
        let make = |call: &str| RoomRoster::make_seeded(place("the room's place"), RoomRoles::shipped(), &human(owner), Moment(1), Some(id(call))).unwrap();
        let (one, other) = (make("one call"), make("another call"));
        assert!(one.roster.room() != other.roster.room() && make("one call") == one);
        assert_eq!(RoomRoster::from_bytes(&one.roster.to_bytes()).unwrap(), one.roster);
        let start = |call: &str| PrivateThread::start_seeded(&one.roster, place("the threads' place"), &human(owner), VaultStanding::Other, Moment(2), Some(id(call))).unwrap();
        let (a, b) = (start("one call"), start("another call"));
        assert_ne!(a.roster.thread(), b.roster.thread());
        assert_eq!(PrivateThread::from_bytes(&a.roster.to_bytes()).unwrap(), a.roster);
        let r1 = act(1, "owner", one.as_act(), &[]);
        let r2 = act(2, "owner", other.as_act(), &[&r1]);
        let t1 = act(3, "owner", a.as_act(), &[&r2]);
        let t2 = act(4, "owner", b.as_act(), &[&t1]);
        let mut part = Rosters::default();
        for a in [&r1, &r2, &t1, &t2] {
            RosterActs.fold_act(&mut part, a, &person(owner)).unwrap();
        }
        assert_eq!((part.rooms.len(), part.threads.len()), (2, 2));
        // A head that carries a seeded id and not its seed is not as its maker makes one.
        let without_its_seed = RoomRoster::make(one.roster.room(), place("the room's place"), RoomRoles::shipped(), &human(owner), Moment(1)).unwrap().roster;
        let refused = RosterActs.fold_act(&mut part, &act(5, "owner", (ACT_ROOM_MADE, head_payload(&without_its_seed)), &[&t2]), &person(owner));
        assert_eq!(refused.unwrap_err().word, words::LOG_LINE_ALTERED);

        // A thread between a removal and a stale invitation cannot hide the removal.
        let member = id("member");
        let add = one.roster.add(&human(owner), member, History::Full, None, Moment(5)).unwrap();
        let remove = add.roster.remove(&human(owner), member, Moment(6)).unwrap();
        let invite = add.roster.add(&human(member), id("guest"), History::FromNow, None, Moment(8)).unwrap();
        let update = a.roster.add_by(&human(owner), VaultStanding::Other, id("other"), History::Full, Moment(7)).unwrap();
        let joined = act(5, "owner", add.as_act(), &[&t2]);
        let left = act(6, "owner", remove.as_act(), &[&joined]);
        let bridge = act(7, "owner", update.as_act(), &[&left]);
        for change in [&joined, &left, &bridge] {
            RosterActs.fold_act(&mut part, change, &person(owner)).unwrap();
        }
        let stale = act(1, "member", invite.as_act(), &[&bridge]);
        let refused = RosterActs.fold_act(&mut part, &stale, &person(member));
        assert_eq!(refused.unwrap_err().word, words::LINE_KNEW_OTHERWISE);
        assert_eq!(part.rooms[&one.roster.room()], remove.roster);
    }

    #[test]
    fn a_roster_is_one_making_in_every_order_of_arrival() {
        let owner = id("first");
        let (made, added, more) = room_of_three();
        let room = made.roster.room();
        let elsewhere = RoomRoster::make(room, place("another place"), RoomRoles::shipped(), &human(owner), Moment(1)).unwrap();
        let root = act(0, "root", (Name::new("test.another.notion"), vec![]), &[]);
        let first = act(1, "one", made.as_act(), &[&root]);
        let again = act(1, "two", made.as_act(), &[&root]);
        let line = act(2, "one", added.as_act(), &[&first]);
        let after_both = act(3, "one", more.as_act(), &[&again, &line]);
        let forged = act(1, "three", elsewhere.as_act(), &[&root]);
        let late = act(2, "two", made.as_act(), &[&again, &line]);

        // Parents arrive first. Concurrent makings with the same id count once.
        for order in [
            [&first, &again, &line, &after_both, &forged, &late],
            [&forged, &again, &first, &line, &late, &after_both],
        ] {
            let mut part = Rosters::default();
            for a in order {
                let result = RosterActs.fold_act(&mut part, a, &person(owner)).map_err(|e| e.word);
                let expected = match a.id {
                    id if id == forged.id => Err(words::LOG_LINE_ALTERED),
                    id if id == late.id => Err(words::OTHER_ROSTER),
                    _ => Ok(()),
                };
                assert_eq!(result, expected);
                assert_eq!(part.counted(&a.id), result.is_ok());
            }
            assert_eq!(part.rooms.len(), 1);
            assert_eq!(part.rooms[&room], more.roster);
            assert!(part.counted(&first.id) && part.counted(&again.id));
            assert!(!part.counted(&forged.id) && !part.counted(&late.id));
        }
    }

    #[test]
    fn a_thread_start_that_is_not_the_checked_making_of_its_id_is_refused() {
        let (made, added, _) = room_of_three();
        let room = made.roster.room();
        let at = place("the thread's place");
        let thread = PrivateThread::start_in(&added.roster, at, &human(id("first")), VaultStanding::Other, Moment(4)).unwrap();
        let first = act(1, "first", made.as_act(), &[]);
        let join = act(2, "first", added.as_act(), &[&first]);
        let start = act(3, "first", thread.as_act(), &[&join]);
        let mut part = Rosters::default();
        for a in [&first, &join, &start] {
            RosterActs.fold_act(&mut part, a, &person(id("first"))).unwrap();
        }
        let before = part.clone();
        let key = thread.roster.thread();
        for (by, area) in [("second", at), ("first", place("another place"))] {
            let other = PrivateThread::start(key, room, area, &human(id(by)), Moment(4)).unwrap();
            let forged = act(4, by, other.as_act(), &[&join]);
            let refused = RosterActs.fold_act(&mut part, &forged, &person(id(by)));
            assert_eq!(refused.unwrap_err().word, words::LOG_LINE_ALTERED);
            assert_eq!(part, before);
        }
        assert_eq!(part.threads[&key], thread.roster);
    }
}
