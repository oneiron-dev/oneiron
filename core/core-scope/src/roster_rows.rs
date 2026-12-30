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

/// The batch that makes the roster rows of `view` exactly what `rosters` holds: a row is put only
/// where the one there differs (or none is there), and a row of a roster `rosters` does not hold is
/// deleted. Each change expects the row as `view` shows it, so a batch worked out on a moment that
/// has passed is refused, not applied over a newer row. The rows depend on `rosters` alone, never
/// on the order its acts arrived in.
pub fn rewrite_rows(view: &dyn View, rosters: &Rosters) -> Batch {
    let rooms = rosters.rooms.iter().map(|(id, r)| (*id, (*r.place(), r.to_bytes()))).collect();
    let threads = rosters.threads.iter().map(|(id, t)| (*id, (*t.place(), t.to_bytes()))).collect();
    let links = rosters.room_projects().into_iter().map(|(room, project)| {
        (room, (*rosters.rooms[&room].place(), crate::encode(&project)))
    }).collect();
    let descriptions = rosters
        .descriptions
        .iter()
        .map(|(&id, d)| (id, (*rosters.rooms[&id].place(), crate::encode(d))))
        .collect();
    rewrite_table(view, TABLE_ROOM, KIND_ROOM_ROSTER, rooms)
        .and(rewrite_table(view, TABLE_DESCRIPTION, TABLE_DESCRIPTION, descriptions))
        .and(rewrite_table(view, TABLE_THREAD, KIND_THREAD_AUDIENCE, threads))
        .and(rewrite_table(view, TABLE_ROOM_PROJECT, KIND_ROOM_PROJECT, links))
}

fn rewrite_table(view: &dyn View, table: Name, kind: Name, state: BTreeMap<Id, (Place, Vec<u8>)>) -> Batch {
    let wanted: BTreeMap<Vec<u8>, (Place, Vec<u8>)> = state.into_iter().map(|(id, row)| (RowKey::by_id(table.clone(), id).key, row)).collect();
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
    use crate::test_values::{human, id, person};
    use crate::two_threads::{act, room_of_three, thread_with};
    use crate::{Axis, Moment, VaultStanding};
    use core_rows::act::FoldRule;
    use core_rows::store::{Row, Stamp, Want};

    /// The rows of a moment, kept in memory, with a batch applied as the Store applies one.
    #[derive(Default, Clone, PartialEq, Debug)]
    struct Rows(BTreeMap<RowKey, Row>);
    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0.iter().filter(|(k, _)| k.table == *table && k.key.starts_with(prefix)).map(|(k, r)| (k.key.clone(), r.clone())).collect()
        }
        fn seq(&self) -> u64 {
            0
        }
    }
    impl Rows {
        fn applied(&self, batch: Batch) -> Rows {
            for e in &batch.expects {
                let found = self.0.get(&e.key);
                let holds = match e.is {
                    Expected::Absent => found.is_none(),
                    Expected::Present => found.is_some(),
                    Expected::Version(v) => found.is_some_and(|r| r.version() == v),
                };
                assert!(holds, "the batch expects {:?} of {:?}", e.is, e.key);
            }
            let stamp = Stamp { who: id("the fold"), when: Moment(9), basis: id("the commit"), machine: id("this machine") };
            let mut rows = self.clone();
            for want in batch.wants {
                match want {
                    Want::Put(draft) => {
                        let (key, row) = draft.stamped(&stamp);
                        rows.0.insert(key, row);
                    }
                    Want::Delete(key) => {
                        rows.0.remove(&key);
                    }
                    Want::Owe { .. } => panic!("the rows of rosters owe no work"),
                }
            }
            rows
        }
        /// What a reader compares: each row's kind, place and body (the stamp is the commit's).
        fn bodies(&self) -> BTreeMap<RowKey, (Name, Place, Vec<u8>)> {
            self.0.iter().map(|(k, r)| (k.clone(), (r.kind.clone(), r.place, r.body.clone()))).collect()
        }
    }

    /// The signed acts of one room and two of its threads, in a graph of the shape a vault's log
    /// takes: the room's three acts are one chain, and after it three keys of the one mover write
    /// without knowing of each other (thread A, thread B, one more line of the room).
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

    /// Folds `acts` in the order `order` names, each once its parents have arrived (Vault proves an
    /// act's signed parents first).
    fn folded(acts: &[ActParts], order: &[usize]) -> Rosters {
        let (mut part, mut arrived) = (Rosters::default(), Vec::<Id>::new());
        while arrived.len() < acts.len() {
            for a in order.iter().map(|n| &acts[*n]) {
                if !arrived.contains(&a.id) && a.parents.iter().all(|p| arrived.contains(&p.0)) {
                    RosterActs.fold_act(&mut part, a, &person(id("first"))).unwrap();
                    arrived.push(a.id);
                }
            }
        }
        part
    }

    proptest::proptest! {
        /// The promise of the call the fold makes: whatever order the same signed acts arrive in,
        /// the rows rewritten from the fold are the same rows, a second rewrite changes nothing (a
        /// row is written only where it differs), and a vault with no root reads the same rooms
        /// and threads back from them.
        #[test]
        fn the_rows_rewritten_from_the_fold_are_the_same_in_every_order_of_arrival(order in proptest::strategy::Strategy::prop_shuffle(proptest::strategy::Just((0..8usize).collect::<Vec<usize>>()))) {
            let acts = graph();
            let (reference, shuffled) = (folded(&acts, &(0..8).collect::<Vec<_>>()), folded(&acts, &order));
            proptest::prop_assert_eq!(shuffled.rooms.len() + shuffled.threads.len(), 3);
            let (rows, again) = (Rows::default().applied(rewrite_rows(&Rows::default(), &reference)), Rows::default().applied(rewrite_rows(&Rows::default(), &shuffled)));
            proptest::prop_assert_eq!(rows.bodies(), again.bodies());
            proptest::prop_assert!(rewrite_rows(&rows, &shuffled).is_empty(), "a row is written only where it differs");
            let read_back = Rosters::from_rows(&rows).unwrap();
            proptest::prop_assert_eq!((&read_back.rooms, &read_back.threads), (&shuffled.rooms, &shuffled.threads));
        }
    }

    /// The fault BGF-8 (a) names: the fold counted the acts and no roster row was written, so a room
    /// made in a rooted vault could not be read. Each roster now has its row under its own id, a
    /// row that differs is put again with the row it replaces expected, and a row of a roster the
    /// state does not hold is deleted.
    #[test]
    fn every_roster_the_fold_holds_has_its_row_and_no_other_row_stays() {
        let acts = graph();
        let state = folded(&acts, &(0..8).collect::<Vec<_>>());
        let rows = Rows::default().applied(rewrite_rows(&Rows::default(), &state));
        for (room, roster) in &state.rooms {
            assert_eq!(RoomRoster::from_bytes(&rows.get(&RowKey::by_id(TABLE_ROOM, *room)).unwrap().body).unwrap(), *roster);
        }
        for (thread, roster) in &state.threads {
            assert_eq!(&PrivateThread::of_thread(thread, &rows.get(&RowKey::by_id(TABLE_THREAD, *thread)).unwrap().body).unwrap(), roster);
        }
        // A stale moment: one room as an earlier act left it, and a thread the state does not hold.
        let before_r4 = folded(&acts[..7], &(0..7).collect::<Vec<_>>());
        let stray = PrivateThread::start_in(&before_r4.rooms.values().next().unwrap().clone(), Place { relationship: Axis::One(id("a stray place")), ..Place::whole_world(id("world")) }, &human(id("first")), VaultStanding::Other, Moment(7)).unwrap().roster;
        let mut stale = before_r4;
        stale.threads.insert(stray.thread(), stray.clone());
        let stale_rows = Rows::default().applied(rewrite_rows(&Rows::default(), &stale));
        let batch = rewrite_rows(&stale_rows, &state);
        let (puts, deletes): (Vec<&Want>, Vec<&Want>) = batch.wants.iter().partition(|w| matches!(w, Want::Put(_)));
        assert_eq!((puts.len(), deletes.len()), (1, 1), "the room that moved on is put, the two threads that are as they were are not, the stray thread is deleted");
        assert!(matches!(puts[0], Want::Put(d) if d.key == RowKey::by_id(TABLE_ROOM, *state.rooms.keys().next().unwrap())));
        assert!(matches!(deletes[0], Want::Delete(k) if *k == RowKey::by_id(TABLE_THREAD, stray.thread())));
        assert_eq!(stale_rows.applied(batch).bodies(), rows.bodies());
    }

    /// The two values the fold hands in beside the proved mover: the room's place, at which the
    /// Setting an agent's own join needs is read, and the person an erasure line names.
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

        // Non-openable: making a room.
        assert_eq!(state.owner_open_act(&acts[0]), None);

        // Room lines: Add, SetRole, Remove map to their exact verbs; Leave and Erase map to None.
        assert_eq!(
            state.owner_open_act(&acts[1]),
            Some((OwnerOpenAct::AddToRoom, *room.place()))
        );
        assert_eq!(OwnerOpenAct::AddToRoom.verb(), Name::new("scope.add_to_room"));

        let role_set = room.set_role(&first, id("second"), crate::roles::ADMIN, Moment(10)).unwrap();
        let role_act = act(10, "first", role_set.as_act(), &[&acts[7]]);
        assert_eq!(
            state.owner_open_act(&role_act),
            Some((OwnerOpenAct::SetRoomRole, *room.place()))
        );
        assert_eq!(OwnerOpenAct::SetRoomRole.verb(), Name::new("scope.set_room_role"));

        let removed = room.remove(&first, id("second"), Moment(11)).unwrap();
        let remove_act = act(11, "first", removed.as_act(), &[&acts[7]]);
        assert_eq!(
            state.owner_open_act(&remove_act),
            Some((OwnerOpenAct::RemoveFromRoom, *room.place()))
        );
        assert_eq!(OwnerOpenAct::RemoveFromRoom.verb(), Name::new("scope.remove_from_room"));

        let left = room.leave(&human(id("second")), Moment(12)).unwrap();
        let leave_act = act(12, "second", left.as_act(), &[&acts[7]]);
        assert_eq!(state.owner_open_act(&leave_act), None);

        let erased = room.erase(id("second"), id("first"), Moment(13));
        let erase_act = act(13, "first", erased.as_act(), &[&acts[7]]);
        assert_eq!(state.owner_open_act(&erase_act), None);

        // Room link maps to scope.link_room_project at the room's place (unknown room -> None).
        let link_act = act(
            14,
            "first",
            (ACT_ROOM_LINKED, head_payload(&RoomProject { room: room.room(), project: id("proj") })),
            &[&acts[7]],
        );
        assert_eq!(
            state.owner_open_act(&link_act),
            Some((OwnerOpenAct::LinkRoomProject, *room.place()))
        );
        assert_eq!(OwnerOpenAct::LinkRoomProject.verb(), Name::new("scope.link_room_project"));

        let unknown_link = act(
            15,
            "first",
            (ACT_ROOM_LINKED, head_payload(&RoomProject { room: id("missing"), project: id("proj") })),
            &[&acts[7]],
        );
        assert_eq!(state.owner_open_act(&unknown_link), None);

        // Thread start maps to scope.start_thread at the enclosing room's place.
        assert_eq!(
            state.owner_open_act(&acts[3]),
            Some((OwnerOpenAct::StartThread, *room.place()))
        );
        assert_eq!(
            state.owner_open_target(&acts[3]),
            Some((
                OwnerOpenTarget::StartThread {
                    room: room.room(),
                    place: *thread.place(),
                },
                *room.place(),
            ))
        );
        assert_eq!(OwnerOpenAct::StartThread.verb(), Name::new("scope.start_thread"));

        // Thread lines: Add and Remove map to their exact verbs; Leave, Erase, and SetRole map to None.
        assert_eq!(
            state.owner_open_act(&acts[4]),
            Some((OwnerOpenAct::AddToThread, *thread.place()))
        );
        assert_eq!(OwnerOpenAct::AddToThread.verb(), Name::new("scope.add_to_thread"));

        let t_rem = thread.remove_by(&first, VaultStanding::Other, id("second"), Moment(16)).unwrap();
        let t_rem_act = act(16, "first", t_rem.as_act(), &[&acts[4]]);
        assert_eq!(
            state.owner_open_act(&t_rem_act),
            Some((OwnerOpenAct::RemoveFromThread, *thread.place()))
        );
        assert_eq!(OwnerOpenAct::RemoveFromThread.verb(), Name::new("scope.remove_from_thread"));

        let t_left = thread.leave(&human(id("second")), Moment(17)).unwrap();
        assert_eq!(state.owner_open_act(&act(17, "second", t_left.as_act(), &[&acts[4]])), None);

        let t_erased = thread.erase(id("second"), id("first"), Moment(18));
        assert_eq!(state.owner_open_act(&act(18, "first", t_erased.as_act(), &[&acts[4]])), None);

        let bad_thread_role = act(
            19,
            "first",
            (ACT_THREAD_LINE, crate::acts::line_payload(thread.thread(), &role_set.line)),
            &[&acts[4]],
        );
        assert_eq!(state.owner_open_act(&bad_thread_role), None);
    }

    #[test]
    fn overlapping_threads_meet_across_subplace_and_start_thread_binds_room_place() {
        use crate::reader::{Proved, reader_scope};
        use crate::roles::RoomRoles;
        use crate::thread::sights_of_every_thread;
        use crate::{ScopeValueRules, level};

        let world = Place::whole_world(id("world"));
        let room_place = Place {
            relationship: Axis::One(id("enclosing-room")),
            ..world
        };
        let parent_place = Place {
            relationship: Axis::One(id("shared-thread-rel")),
            ..world
        };
        let sub_place = Place {
            relationship: Axis::One(id("shared-thread-rel")),
            facet: Axis::One(id("sub-facet")),
            ..world
        };
        let other_sub = Place {
            relationship: Axis::One(id("shared-thread-rel")),
            facet: Axis::One(id("other-facet")),
            ..world
        };
        let disjoint_place = Place {
            relationship: Axis::One(id("disjoint-thread-rel")),
            ..world
        };

        let first = human(id("first"));
        let made =
            RoomRoster::make_at(room_place, RoomRoles::shipped(), &first, Moment(1)).unwrap();
        let r2 = made
            .roster
            .add(&first, id("second"), History::Full, None, Moment(2))
            .unwrap();
        let r3 = r2
            .roster
            .add(&first, id("third"), History::Full, None, Moment(3))
            .unwrap();
        let r4 = r3
            .roster
            .add(&first, id("fourth"), History::Full, None, Moment(3))
            .unwrap();
        let room = r4.roster;

        let wide =
            PrivateThread::start_in(&room, parent_place, &first, VaultStanding::Other, Moment(4))
                .unwrap();
        let wide = wide
            .roster
            .add_by(
                &first,
                VaultStanding::Other,
                id("second"),
                History::Full,
                Moment(5),
            )
            .unwrap()
            .roster;
        let wide = wide
            .add_by(
                &first,
                VaultStanding::Other,
                id("fourth"),
                History::Full,
                Moment(5),
            )
            .unwrap()
            .roster;

        let narrow_start =
            PrivateThread::start_in(&room, sub_place, &first, VaultStanding::Other, Moment(5))
                .unwrap();
        let narrow = narrow_start
            .roster
            .add_by(
                &first,
                VaultStanding::Other,
                id("third"),
                History::Full,
                Moment(6),
            )
            .unwrap()
            .roster;
        let narrow = narrow
            .add_by(
                &first,
                VaultStanding::Other,
                id("fourth"),
                History::FromNow,
                Moment(7),
            )
            .unwrap()
            .roster;

        let alone =
            PrivateThread::start_in(&room, disjoint_place, &first, VaultStanding::Other, Moment(4))
                .unwrap()
                .roster;
        let alone = alone
            .add_by(
                &first,
                VaultStanding::Other,
                id("second"),
                History::Full,
                Moment(5),
            )
            .unwrap()
            .roster;

        // `PrivateThread::thread_sights_of` stays bound to each thread's own id.
        let wide_second = wide.thread_sights_of(&id("second"));
        assert_eq!(wide_second.len(), 1);
        assert_eq!(wide_second[0].thread(), wide.thread());
        assert!(wide_second[0].in_thread(&wide.thread()).is_some());
        assert!(wide_second[0].in_thread(&narrow.thread()).is_none());

        // Overlapping parent/subplace threads meet; disjoint threads stay unaffected.
        let threads = [wide, narrow, alone];
        let sees = |who: &str, place: &Place, at: Moment| {
            reader_scope(
                id(who),
                Moment(10),
                Proved::Sights(&sights_of_every_thread(&threads, &id(who))),
            )
            .admits(place, at, level::RESTRICTED)
        };
        assert!(
            !sees("second", &sub_place, Moment(8)),
            "absent from overlapping subplace thread"
        );
        assert!(
            !sees("second", &parent_place, Moment(8)),
            "overlapping subplace thread meets wide thread to empty"
        );
        assert!(
            sees("second", &disjoint_place, Moment(8)),
            "disjoint thread remains readable"
        );
        assert!(
            !sees("third", &sub_place, Moment(8)),
            "absent from overlapping parent thread"
        );
        assert!(
            sees("fourth", &sub_place, Moment(7)),
            "member of both reads met subplace from join moment"
        );
        assert!(
            !sees("fourth", &sub_place, Moment(6)),
            "met window enforces narrower thread join moment"
        );
        assert!(
            !sees("fourth", &other_sub, Moment(8)),
            "met place narrows to subplace"
        );

        // `owner_open_target` for `ACT_THREAD_STARTED` binds to the room's place.
        let a_room = act(1, "first", made.as_act(), &[]);
        let mut state = Rosters::default();
        RosterActs
            .fold_act(&mut state, &a_room, &person(id("first")))
            .unwrap();
        let a_start = act(2, "first", narrow_start.as_act(), &[&a_room]);
        assert_eq!(
            state.owner_open_target(&a_start),
            Some((
                OwnerOpenTarget::StartThread {
                    room: room.room(),
                    place: sub_place,
                },
                room_place,
            ))
        );
        assert_eq!(
            state.owner_open_act(&a_start),
            Some((OwnerOpenAct::StartThread, room_place))
        );

        let orphan =
            PrivateThread::start(id("orphan"), id("unknown-room"), sub_place, &first, Moment(5))
                .unwrap();
        let a_orphan = act(3, "first", orphan.as_act(), &[&a_room]);
        assert_eq!(state.owner_open_target(&a_orphan), None);
    }
}
