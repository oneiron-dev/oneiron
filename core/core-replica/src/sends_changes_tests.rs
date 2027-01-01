//! A delta should deliver the same row and its companions as a full pass.

use crate::behind::{units_for_peer, units_for_peer_counted, units_for_rows};
use crate::tests::{Copy, NOTE, Vault, id, memo, mid, note_key, pack_kinds, registered, unit_of, world};
use crate::unit::{Unit, encode};
use core_base::register::Name;
use core_memory::{entity_key, holders_key, holders_without, put_entity};
use core_rows::memory::{EntityBody, EntityId, Holders, KIND_HOLDERS, TABLE_ENTITY};
use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use std::collections::BTreeSet;

fn changed_since(c: &Copy, after: u64) -> BTreeSet<RowKey> {
    c.store.feed_since(after).into_iter().map(|entry| entry.key).collect()
}

fn note(n: &str, body: &str) -> Batch {
    Batch::new().put(Draft::of(note_key(n), NOTE, world("w1"), &body))
}

const HELD: Name = Name::new("notes.held");

fn filled() -> (Vault, Copy, Copy, Copy) {
    let v = Vault::of(&["a", "b"]);
    let mut notes = pack_kinds();
    let held = KindDecl::new(HELD, TABLE_ENTITY, Shape::Entity { document: None });
    notes.push(held.read_by(ReaderRule::Holders));
    let kinds = registered(true, [("notes", notes)]);
    let mut a = Copy::with_kinds("a", kinds.clone());
    for n in 0..300 {
        a.write(10, note(&format!("n{n}"), &format!("note {n}")));
    }
    let (_, batch) = memo(&a, 11, "m1", "a record with its index entries");
    a.write(11, batch);
    let full = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let mut by_changes = Copy::with_kinds("b", kinds.clone());
    let mut by_full = Copy::with_kinds("b", kinds);
    by_changes.take_all(&v, mid("a"), &full);
    by_full.take_all(&v, mid("a"), &full);
    (v, a, by_changes, by_full)
}

#[test]
fn the_rows_changed_since_the_peer_applied_bring_it_where_the_full_pass_brings_it_and_pass_over_those_rows_alone() {
    let (v, mut a, mut by_changes, mut by_full) = filled();
    let applied = a.view().seq();
    a.write(20, note("new", "a note written after the peer applied"));
    a.write(21, note("n5", "note 5 written again"));
    let (_, batch) = memo(&a, 22, "m2", "a second record");
    a.write(22, batch);
    let changed = changed_since(&a, applied);
    let (units, looked) = units_for_rows(&a.view(), &v.machines, &v.full(mid("b")), None, &changed);
    let (full, all) = units_for_peer_counted(&a.view(), &v.machines, &v.full(mid("b")), None);
    assert_eq!(looked, changed.len(), "it passes over the rows changed and no other");
    assert!(looked * 10 < all, "far fewer rows than the vault holds: {looked} of {all}");
    let full_bytes: BTreeSet<Vec<u8>> = full.iter().map(encode).collect();
    assert!(!units.is_empty());
    for unit in &units {
        assert!(full_bytes.contains(&encode(unit)));
    }
    by_changes.take_all(&v, mid("a"), &units);
    by_full.take_all(&v, mid("a"), &full);
    assert_eq!(by_changes.travelling(), by_full.travelling(), "the peer ends where the full pass brings it");
    assert!(by_changes.view().get(&note_key("new")).is_some());
}

#[test]
fn a_holders_list_that_changes_sends_its_row_again_with_the_list_beside_it() {
    let (v, mut a, mut by_changes, mut by_full) = filled();
    let peer = v.full(by_full.me);
    let held = EntityId::of(&[b"note origin"]);
    let batch = put_entity(
        &a.view(),
        a.kinds.get(&HELD).unwrap(),
        &a.cx(20),
        held,
        world("w1"),
        &EntityBody::new(HELD, "Private note"),
        &[],
    ).unwrap();
    a.write(20, batch);
    let plain = note_key("n7");
    let invalid = Draft::of(
        holders_key(&plain),
        KIND_HOLDERS,
        world("w1"),
        &Holders::of_writer(id("member-a")),
    );
    // B missed the private note. A change only to its list must still deliver the parent.
    for (key, update, valid) in [
        (entity_key(held), holders_without(&a.view(), a.me.0), true),
        (plain, Batch::new().put(invalid), false),
    ] {
        let applied = a.view().seq();
        let list = holders_key(&key);
        a.write(30, update);
        let changed = changed_since(&a, applied);
        assert_eq!(changed, BTreeSet::from([list.clone()]));

        let (delta, _) = units_for_rows(&a.view(), &v.machines, &peer, None, &changed);
        let full = units_for_peer(&a.view(), &v.machines, &peer, None);
        let holder = a.view().get(&list).unwrap();
        let [Unit::Row(row)] = delta.as_slice() else { panic!("one parent row expected") };
        assert_eq!(row.key, key);
        assert!(row.with.contains(&(list.clone(), holder.clone())));
        assert_eq!(unit_of(&full, &key), &delta[0]);

        for (copy, units) in [(&mut by_changes, &delta), (&mut by_full, &full)] {
            for unit in units {
                let result = copy.take(&v, a.me, unit);
                if !valid && unit == &delta[0] {
                    assert_eq!(result.unwrap_err().word, crate::words::HOLDERS_NOT_AS_MEMORY_MADE);
                } else {
                    result.unwrap();
                }
            }
            assert_eq!(copy.view().get(&list).as_ref(), valid.then_some(&holder));
        }
        assert_eq!(by_changes.travelling(), by_full.travelling());
    }
}
