//! The rows of rooms and private threads as the fold of Scope's signed acts says they are. In a
//! rooted vault a roster's row is never a body's word: the Gate's fold counts the acts into
//! [`Rosters`] and writes the rows from it with [`rewrite_rows`]. In a vault with no root nothing is
//! signed, and [`Rosters::from_rows`] reads the rosters back from the rows a body wrote.

use crate::acts::{ACT_ROOM_LINE, LineOfAct, Rosters};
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
}
