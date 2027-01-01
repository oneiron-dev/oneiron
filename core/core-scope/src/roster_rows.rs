//! The rows of rooms and private threads as the fold of Scope's signed acts says they are. In a
//! rooted vault a roster's row is never a body's word: the Gate's fold counts the acts into
//! [`Rosters`] and writes the rows from it with [`rewrite_rows`]. In a vault with no root nothing is
//! signed, and [`Rosters::from_rows`] reads the rosters back from the rows a body wrote.

use crate::acts::{ACT_ROOM_LINE, ACT_ROOM_LINKED, ACT_THREAD_LINE, ACT_THREAD_STARTED, LineOfAct, RoomProject, Rosters};
use crate::description::TABLE_DESCRIPTION;
use crate::log::ChangeWhat;
use crate::room::RoomRoster;
use crate::thread::PrivateThread;
use crate::{KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, Place, TABLE_ROOM, TABLE_THREAD, words};
use crate::{KIND_ROOM_PROJECT, TABLE_ROOM_PROJECT};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::act::ActParts;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use std::collections::BTreeMap;

/// Project the signed fold in row-key order. Every change pins the observed version
/// so a projection computed on an old view cannot replace a newer row.
pub fn rewrite_rows(view: &dyn View, rosters: &Rosters) -> Batch {
    let rooms = rosters.rooms.iter().map(|(&id, room)| (id, *room.place(), room.to_bytes()));
    let threads = rosters.threads.iter().map(|(&id, t)| (id, *t.place(), t.to_bytes()));
    let links = rosters.room_projects().into_iter().map(|(room, project)| {
        (room, *rosters.rooms[&room].place(), crate::encode(&project))
    });
    let descriptions = rosters.descriptions.iter().map(|(&id, d)| {
        (id, *rosters.rooms[&id].place(), crate::encode(d))
    });
    rewrite_table(view, TABLE_ROOM, KIND_ROOM_ROSTER, rooms)
        .and(rewrite_table(view, TABLE_DESCRIPTION, TABLE_DESCRIPTION, descriptions))
        .and(rewrite_table(view, TABLE_THREAD, KIND_THREAD_AUDIENCE, threads))
        .and(rewrite_table(view, TABLE_ROOM_PROJECT, KIND_ROOM_PROJECT, links))
}

pub(crate) fn rewrite_table(
    view: &dyn View,
    table: Name,
    kind: Name,
    state: impl IntoIterator<Item = (Id, Place, Vec<u8>)>,
) -> Batch {
    let wanted: BTreeMap<_, _> = state.into_iter()
        .map(|(id, place, body)| (RowKey::by_id(table.clone(), id).key, (place, body)))
        .collect();
    let mut batch = Batch::new();
    for (key, row) in view.scan(&table, b"") {
        if !wanted.contains_key(&key) {
            let key = RowKey::new(table.clone(), key);
            batch = batch.expect(key.clone(), Expected::Version(row.version())).delete(key);
        }
    }
    for (key, (place, body)) in wanted {
        let key = RowKey::new(table.clone(), key);
        let found = view.get(&key);
        if found.as_ref().is_some_and(|r| r.kind == kind && r.place == place && r.body == body) {
            continue;
        }
        let is = found.map_or(Expected::Absent, |r| Expected::Version(r.version()));
        batch = batch.expect(key.clone(), is).put(Draft::new(key, kind.clone(), place, body));
    }
    batch
}

fn under_another_key(table: Name, roster: Id) -> Refusal {
    Refusal::new(words::OTHER_ROSTER, format!("a row of {table} holds the roster {roster} under the key of another"))
}

impl Rosters {
    /// The rooms and threads the rows of `view` hold, for a vault with no root (no act is signed,
    /// so none is carried). Each row is read through the strict reader of its form and must sit
    /// under its own roster's id; a row that does not read is refused, not passed over.
    pub fn from_rows(view: &dyn View) -> Result<Rosters, Refusal> {
        let mut rosters = Rosters::default();
        for (key, row) in view.scan(&TABLE_ROOM, b"") {
            let room = RoomRoster::from_bytes(&row.body)?;
            if key != RowKey::by_id(TABLE_ROOM, room.room()).key {
                return Err(under_another_key(TABLE_ROOM, room.room()));
            }
            if let Some(row) = view.get(&RowKey::by_id(TABLE_DESCRIPTION, room.room())) {
                let description = crate::decode(&row.body, "a room description")?;
                rosters.descriptions.insert(room.room(), description);
            }
            rosters.rooms.insert(room.room(), room);
        }
        for (key, row) in view.scan(&TABLE_THREAD, b"") {
            let thread = PrivateThread::from_bytes(&row.body)?;
            if key != RowKey::by_id(TABLE_THREAD, thread.thread()).key {
                return Err(under_another_key(TABLE_THREAD, thread.thread()));
            }
            rosters.threads.insert(thread.thread(), thread);
        }
        Ok(rosters)
    }

    /// The place of the room a line of a room's member list is about: the place at which the Gate
    /// reads [`crate::room::SETTING_AGENT_JOINS_BY_ITSELF`] for [`crate::acts::Mover`]. `None` for
    /// an act of another kind, a payload that does not read, or a room this part does not hold
    /// (the fold then refuses the line as Scope's rule says).
    pub fn room_place_of(&self, act: &ActParts) -> Option<&Place> {
        let line = (act.kind == ACT_ROOM_LINE).then(|| core_rows::form::decode::<LineOfAct>(&act.payload).ok()).flatten()?;
        self.rooms.get(&line.roster).map(RoomRoster::place)
    }

    /// The exact Owner-openable Scope operation and target place carried by `act`, if any.
    /// Every non-openable kind or line variant (`room.made`, `Leave`, `Erase`, thread `SetRole`,
    /// or an act naming an unknown roster) maps to `None` so the fold never upgrades unrelated
    /// `Mover` actions.
    pub fn owner_open_act(&self, act: &ActParts) -> Option<(OwnerOpenAct, Place)> {
        self.owner_open_target(act)
            .map(|(target, place)| (target.op(), place))
    }

    /// The exact Owner-openable Scope operation, its canonical operands, and target place carried
    /// by `act`, if any. Used both by `owner_open_act` and by signed once-yes verification.
    pub fn owner_open_target(&self, act: &ActParts) -> Option<(OwnerOpenTarget, Place)> {
        if act.kind == ACT_ROOM_LINKED {
            let pair: RoomProject = core_rows::form::decode(&act.payload).ok()?;
            let place = *self.rooms.get(&pair.room)?.place();
            return Some((
                OwnerOpenTarget::LinkRoomProject {
                    room: pair.room,
                    project: pair.project,
                },
                place,
            ));
        }
        if act.kind == ACT_THREAD_STARTED {
            let made: PrivateThread = core_rows::form::decode(&act.payload).ok()?;
            let room_place = *self.rooms.get(&made.room())?.place();
            return Some((
                OwnerOpenTarget::StartThread {
                    room: made.room(),
                    place: *made.place(),
                },
                room_place,
            ));
        }
        if act.kind == ACT_ROOM_LINE {
            return self.room_line_target(act);
        }
        if act.kind == ACT_THREAD_LINE {
            return self.thread_line_target(act);
        }
        None
    }

    fn room_line_target(&self, act: &ActParts) -> Option<(OwnerOpenTarget, Place)> {
        let line: LineOfAct = core_rows::form::decode(&act.payload).ok()?;
        let room = self.rooms.get(&line.roster)?;
        let place = *room.place();
        let target = match line.line.what() {
            ChangeWhat::Add { who, history, role } => OwnerOpenTarget::AddToRoom {
                room: line.roster,
                who: *who,
                history: *history,
                role: role
                    .clone()
                    .unwrap_or_else(|| room.roles().on_add().clone()),
            },
            ChangeWhat::SetRole { who, role } => OwnerOpenTarget::SetRoomRole {
                room: line.roster,
                who: *who,
                role: role.clone(),
            },
            ChangeWhat::Remove { who } => OwnerOpenTarget::RemoveFromRoom {
                room: line.roster,
                who: *who,
            },
            // A status is not one of the operations an Owner can open.
            ChangeWhat::Leave { .. } | ChangeWhat::Erase { .. } | ChangeWhat::SetStatus { .. } => {
                return None;
            }
        };
        Some((target, place))
    }

    fn thread_line_target(&self, act: &ActParts) -> Option<(OwnerOpenTarget, Place)> {
        let line: LineOfAct = core_rows::form::decode(&act.payload).ok()?;
        let place = *self.threads.get(&line.roster)?.place();
        let target = match line.line.what() {
            ChangeWhat::Add {
                who,
                history,
                role: None,
            } => OwnerOpenTarget::AddToThread {
                thread: line.roster,
                who: *who,
                history: *history,
            },
            ChangeWhat::Remove { who } => OwnerOpenTarget::RemoveFromThread {
                thread: line.roster,
                who: *who,
            },
            ChangeWhat::Add { role: Some(_), .. }
            | ChangeWhat::Leave { .. }
            | ChangeWhat::Erase { .. }
            | ChangeWhat::SetRole { .. }
            | ChangeWhat::SetStatus { .. } => return None,
        };
        Some((target, place))
    }
}

/// The exact signed Scope operation that has an Owner-openable branch.
/// Encoding the seven signed operations as a closed enum prevents the fold from mapping any
/// non-openable Scope act (`room.made`, `Leave`, `Erase`) or sharing one key across sibling acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerOpenAct {
    LinkRoomProject,
    StartThread,
    AddToRoom,
    SetRoomRole,
    RemoveFromRoom,
    AddToThread,
    RemoveFromThread,
}

impl OwnerOpenAct {
    /// The exact Scope verb name whose `scope.owner_open.<rest>` key governs this operation.
    pub const fn verb(self) -> Name {
        match self {
            Self::LinkRoomProject => Name::new("scope.link_room_project"),
            Self::StartThread => Name::new("scope.start_thread"),
            Self::AddToRoom => Name::new("scope.add_to_room"),
            Self::SetRoomRole => Name::new("scope.set_room_role"),
            Self::RemoveFromRoom => Name::new("scope.remove_from_room"),
            Self::AddToThread => Name::new("scope.add_to_thread"),
            Self::RemoveFromThread => Name::new("scope.remove_from_thread"),
        }
    }
}

/// Canonical operands of one Owner-openable signed Scope act, matching the held write frame
/// committed by a signed `checkin.once_yes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnerOpenTarget {
    LinkRoomProject {
        room: Id,
        project: Id,
    },
    StartThread {
        room: Id,
        place: Place,
    },
    AddToRoom {
        room: Id,
        who: Id,
        history: crate::log::History,
        role: Name,
    },
    SetRoomRole {
        room: Id,
        who: Id,
        role: Name,
    },
    RemoveFromRoom {
        room: Id,
        who: Id,
    },
    AddToThread {
        thread: Id,
        who: Id,
        history: crate::log::History,
    },
    RemoveFromThread {
        thread: Id,
        who: Id,
    },
}

impl OwnerOpenTarget {
    pub const fn op(&self) -> OwnerOpenAct {
        match self {
            Self::LinkRoomProject { .. } => OwnerOpenAct::LinkRoomProject,
            Self::StartThread { .. } => OwnerOpenAct::StartThread,
            Self::AddToRoom { .. } => OwnerOpenAct::AddToRoom,
            Self::SetRoomRole { .. } => OwnerOpenAct::SetRoomRole,
            Self::RemoveFromRoom { .. } => OwnerOpenAct::RemoveFromRoom,
            Self::AddToThread { .. } => OwnerOpenAct::AddToThread,
            Self::RemoveFromThread { .. } => OwnerOpenAct::RemoveFromThread,
        }
    }

    pub const fn verb(&self) -> Name {
        self.op().verb()
    }
}

/// The person a line of a roster says was erased from the vault, if the act carries such a line:
/// the one person the Gate asks People about, and hands in as [`crate::acts::Mover::erased`] when
/// People's part counted their erasure among the acts this act was written after.
pub fn erasure_in(act: &ActParts) -> Option<Id> {
    let line = core_rows::form::decode::<LineOfAct>(&act.payload).ok()?;
    match line.line.what() {
        ChangeWhat::Erase { who } => Some(*who),
        _ => None,
    }
}

/// The person a line of a roster adds, if the act carries such a line: the one person the Gate asks People about, and
/// hands in as [`crate::acts::Mover::let_back_in`] when People let them back in as this act knew it.
pub fn addition_in(act: &ActParts) -> Option<Id> {
    let line = core_rows::form::decode::<LineOfAct>(&act.payload).ok()?;
    match line.line.what() {
        ChangeWhat::Add { who, .. } => Some(*who),
        _ => None,
    }
}

/// For a room remove/leave line or private-thread start, the `(room_id, subject)` pair so the Gate
/// can hand in [`crate::acts::Mover::implicit_member`] when `subject` is an implicit house-room
/// agent on `room_id`.
pub fn implicit_member_in(act: &ActParts) -> Option<(Id, Id)> {
    if act.kind == ACT_ROOM_LINE {
        let line = core_rows::form::decode::<LineOfAct>(&act.payload).ok()?;
        match line.line.what() {
            ChangeWhat::Remove { who } | ChangeWhat::Leave { who } => Some((line.roster, *who)),
            _ => None,
        }
    } else if act.kind == ACT_THREAD_STARTED {
        let made: PrivateThread = core_rows::form::decode(&act.payload).ok()?;
        let first = made.log().lines().next()?;
        Some((made.room(), first.by()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::{RosterActs, head_payload};
    use crate::log::History;
    use crate::room::Changed;
    use crate::test_values::{Rows, human, id, person};
    use crate::two_threads::{act, room_of_three, thread_with};
    use crate::{Axis, Moment, VaultStanding};
    use core_rows::act::FoldRule;
    use core_rows::store::Want;
    use proptest::prelude::*;

    fn projected(rosters: &Rosters) -> Rows {
        Rows::default().applied(rewrite_rows(&Rows::default(), rosters))
    }

    // After three room acts, three independent keys issue two threads and a fourth addition.
    fn graph() -> Vec<ActParts> {
        let (made, second, third) = room_of_three();
        let ((start_a, add_a), (start_b, add_b)) = (thread_with(&third.roster, 4, "second"), thread_with(&third.roster, 5, "third"));
        let fourth: Changed<RoomRoster> = third.roster.add(&human(id("first")), id("fourth"), History::Full, None, Moment(6)).unwrap();
        let by_key = |key: &str, a: ActParts| ActParts { signer: id(key), ..a };
        let r1 = act(1, "first", made.as_act(), &[]);
        let r2 = act(2, "first", second.as_act(), &[&r1]);
        let r3 = act(3, "first", third.as_act(), &[&r2]);
        let a1 = act(4, "first", start_a.as_act(), &[&r3]);
        let a2 = act(5, "first", add_a.as_act(), &[&a1]);
        let b1 = by_key("another key of first", act(1, "first", start_b.as_act(), &[&r3]));
        let b2 = by_key("another key of first", act(2, "first", add_b.as_act(), &[&b1]));
        let r4 = by_key("a third key of first", act(1, "first", fourth.as_act(), &[&r3]));
        vec![r1, r2, r3, a1, a2, b1, b2, r4]
    }

    fn folded(acts: &[ActParts], order: &[usize]) -> Rosters {
        let (mut part, mut arrived) = (Rosters::default(), Vec::<Id>::new());
        while arrived.len() < acts.len() {
            let before = arrived.len();
            for a in order.iter().map(|n| &acts[*n]) {
                if !arrived.contains(&a.id) && a.parents.iter().all(|p| arrived.contains(&p.0)) {
                    RosterActs.fold_act(&mut part, a, &person(id("first"))).unwrap();
                    arrived.push(a.id);
                }
            }
            assert!(arrived.len() > before, "every act must follow its parents");
        }
        part
    }

    proptest! {
        #[test]
        fn the_rows_rewritten_from_the_fold_are_the_same_in_every_order_of_arrival(
            order in Just((0..8usize).collect::<Vec<_>>()).prop_shuffle(),
        ) {
            let acts = graph();
            let rows = projected(&folded(&acts, &(0..8).collect::<Vec<_>>()));
            let shuffled = folded(&acts, &order);
            prop_assert_eq!(shuffled.rooms.len() + shuffled.threads.len(), 3);
            prop_assert_eq!(&rows, &projected(&shuffled));
            prop_assert!(rewrite_rows(&rows, &shuffled).is_empty());
            let read_back = Rosters::from_rows(&rows).unwrap();
            prop_assert_eq!((&read_back.rooms, &read_back.threads), (&shuffled.rooms, &shuffled.threads));
        }
    }

    #[test]
    fn every_roster_the_fold_holds_has_its_row_and_no_other_row_stays() {
        let acts = graph();
        let state = folded(&acts, &(0..8).collect::<Vec<_>>());
        let rows = projected(&state);
        for (room, roster) in &state.rooms {
            assert_eq!(RoomRoster::from_bytes(&rows.get(&RowKey::by_id(TABLE_ROOM, *room)).unwrap().body).unwrap(), *roster);
        }
        for (thread, roster) in &state.threads {
            assert_eq!(&PrivateThread::of_thread(thread, &rows.get(&RowKey::by_id(TABLE_THREAD, *thread)).unwrap().body).unwrap(), roster);
        }
        // A stale moment: one room as an earlier act left it, and a thread the state does not hold.
        let before_r4 = folded(&acts[..7], &(0..7).collect::<Vec<_>>());
        let place = Place { relationship: Axis::One(id("a stray place")), ..Place::whole_world(id("world")) };
        let room = before_r4.rooms.values().next().unwrap();
        let stray = PrivateThread::start_in(room, place, &human(id("first")), VaultStanding::Other, Moment(7)).unwrap().roster;
        let mut stale = before_r4;
        stale.threads.insert(stray.thread(), stray.clone());
        let stale_rows = projected(&stale);
        let batch = rewrite_rows(&stale_rows, &state);
        let (puts, deletes): (Vec<&Want>, Vec<&Want>) = batch.wants.iter().partition(|w| matches!(w, Want::Put(_)));
        assert_eq!((puts.len(), deletes.len()), (1, 1), "the room that moved on is put, the two threads that are as they were are not, the stray thread is deleted");
        assert!(matches!(puts[0], Want::Put(d) if d.key == RowKey::by_id(TABLE_ROOM, *state.rooms.keys().next().unwrap())));
        assert!(matches!(deletes[0], Want::Delete(k) if *k == RowKey::by_id(TABLE_THREAD, stray.thread())));
        assert_eq!(stale_rows.applied(batch), rows);
    }

    #[test]
    fn the_fold_reads_the_rooms_place_and_the_erased_person_from_the_act() {
        let acts = graph();
        let state = folded(&acts, &(0..8).collect::<Vec<_>>());
        let room = state.rooms.values().next().unwrap();
        assert_eq!(state.room_place_of(&acts[7]), Some(room.place()), "a line of the room");
        assert_eq!(state.room_place_of(&acts[3]), None, "the start of a thread is no line of a room");
        let erase = room.erase(id("second"), id("first"), Moment(8));
        let erasing = act(9, "first", erase.as_act(), &[&acts[7]]);
        assert_eq!((erasure_in(&erasing), erasure_in(&acts[7])), (Some(id("second")), None));
        assert_eq!(erasure_in(&act(9, "first", (ACT_ROOM_LINE, head_payload(room)), &[])), None, "a payload that is no line names nobody");
    }

    #[test]
    fn owner_open_act_matches_only_the_seven_signed_operations() {
        let acts = graph();
        let state = folded(&acts, &(0..8).collect::<Vec<_>>());
        let room = state.rooms.values().next().unwrap();
        let thread = state.threads.values().find(|t| t.state_of(&id("second")) == crate::thread::ThreadState::In).unwrap();
        let first = human(id("first"));

        let role = room.set_role(&first, id("second"), crate::roles::ADMIN, Moment(10)).unwrap();
        let remove = room.remove(&first, id("second"), Moment(11)).unwrap();
        let drop_member = thread.remove_by(&first, VaultStanding::Other, id("second"), Moment(16)).unwrap();
        let link = |seq, room| {
            let payload = head_payload(&RoomProject { room, project: id("proj") });
            act(seq, "first", (ACT_ROOM_LINKED, payload), &[&acts[7]])
        };
        let set_role = act(10, "first", role.as_act(), &[&acts[7]]);
        let remove_room = act(11, "first", remove.as_act(), &[&acts[7]]);
        let remove_thread = act(16, "first", drop_member.as_act(), &[&acts[4]]);
        use OwnerOpenAct::*;
        for (signed, operation, place, verb) in [
            (&acts[1], AddToRoom, room.place(), "scope.add_to_room"),
            (&set_role, SetRoomRole, room.place(), "scope.set_room_role"),
            (&remove_room, RemoveFromRoom, room.place(), "scope.remove_from_room"),
            (&link(14, room.room()), LinkRoomProject, room.place(), "scope.link_room_project"),
            (&acts[3], StartThread, room.place(), "scope.start_thread"),
            (&acts[4], AddToThread, thread.place(), "scope.add_to_thread"),
            (&remove_thread, RemoveFromThread, thread.place(), "scope.remove_from_thread"),
        ] {
            assert_eq!(state.owner_open_act(signed), Some((operation, *place)));
            assert_eq!(operation.verb(), Name::new(verb));
        }
        let start = OwnerOpenTarget::StartThread { room: room.room(), place: *thread.place() };
        assert_eq!(state.owner_open_target(&acts[3]), Some((start, *room.place())));

        let second = human(id("second"));
        let left = room.leave(&second, Moment(12)).unwrap();
        let erased = room.erase(id("second"), first.who, Moment(13));
        let left_thread = thread.leave(&second, Moment(17)).unwrap();
        let erased_thread = thread.erase(id("second"), first.who, Moment(18));
        let bad_role = (ACT_THREAD_LINE, crate::acts::line_payload(thread.thread(), &role.line));
        for denied in [
            &acts[0],
            &act(12, "second", left.as_act(), &[&acts[7]]),
            &act(13, "first", erased.as_act(), &[&acts[7]]),
            &link(15, id("missing")),
            &act(17, "second", left_thread.as_act(), &[&acts[4]]),
            &act(18, "first", erased_thread.as_act(), &[&acts[4]]),
            &act(19, "first", bad_role, &[&acts[4]]),
        ] {
            assert_eq!(state.owner_open_act(denied), None);
        }
    }

    #[test]
    fn overlapping_threads_meet_across_subplace_and_start_thread_binds_room_place() {
        use crate::reader::{Proved, reader_scope};
        use crate::thread::sights_of_every_thread;
        use crate::{ScopeValueRules, level};

        let world = Place::whole_world(id("world"));
        let parent = Place { relationship: Axis::One(id("shared")), ..world };
        let sub = Place { facet: Axis::One(id("sub")), ..parent };
        let other = Place { facet: Axis::One(id("other")), ..parent };
        let disjoint = Place { relationship: Axis::One(id("disjoint")), ..world };
        let first = human(id("first"));
        let (made, _, third) = room_of_three();
        let room = third.roster.add(&first, id("fourth"), History::Full, None, Moment(3)).unwrap().roster;
        let start = |place, when| {
            PrivateThread::start_in(&room, place, &first, VaultStanding::Other, Moment(when)).unwrap()
        };
        let add = |thread: &PrivateThread, who, history, when| {
            thread.add_by(&first, VaultStanding::Other, id(who), history, Moment(when)).unwrap().roster
        };
        let wide = add(&start(parent, 4).roster, "second", History::Full, 5);
        let wide = add(&wide, "fourth", History::Full, 5);
        let narrow_start = start(sub, 5);
        let narrow = add(&narrow_start.roster, "third", History::Full, 6);
        let narrow = add(&narrow, "fourth", History::FromNow, 7);
        let alone = add(&start(disjoint, 4).roster, "second", History::Full, 5);

        let wide_second = wide.thread_sights_of(&id("second"));
        assert_eq!(wide_second.len(), 1);
        assert_eq!(wide_second[0].thread(), wide.thread());
        assert!(wide_second[0].in_thread(&wide.thread()).is_some());
        assert!(wide_second[0].in_thread(&narrow.thread()).is_none());

        let threads = [wide, narrow, alone];
        for (who, place, when, allowed) in [
            ("second", sub, 8, false),
            ("second", parent, 8, false),
            ("second", disjoint, 8, true),
            ("third", sub, 8, false),
            ("fourth", sub, 7, true),
            ("fourth", sub, 6, false),
            ("fourth", other, 8, false),
        ] {
            let sights = sights_of_every_thread(&threads, &id(who));
            let scope = reader_scope(id(who), Moment(10), Proved::Sights(&sights));
            assert_eq!(scope.admits(&place, Moment(when), level::RESTRICTED), allowed, "{who} {place:?} at {when}");
        }

        let a_room = act(1, "first", made.as_act(), &[]);
        let mut state = Rosters::default();
        RosterActs.fold_act(&mut state, &a_room, &person(id("first"))).unwrap();
        let signed = act(2, "first", narrow_start.as_act(), &[&a_room]);
        let target = OwnerOpenTarget::StartThread { room: room.room(), place: sub };
        assert_eq!(state.owner_open_target(&signed), Some((target, *room.place())));
        assert_eq!(state.owner_open_act(&signed), Some((OwnerOpenAct::StartThread, *room.place())));

        let orphan = PrivateThread::start(id("orphan"), id("unknown-room"), sub, &first, Moment(5)).unwrap();
        assert_eq!(state.owner_open_target(&act(3, "first", orphan.as_act(), &[&a_room])), None);
    }
}
