//! A hand-over of the rows changed since the commit a peer applied (row m3-replica-sends-only-what-changed): what it
//! gives is what the full pass gives of those rows and the rows that carry them, it passes over those rows alone, and
//! the mark of the peer's wants moves when they do.

use crate::behind::{Level, units_for_peer, units_for_peer_counted, units_for_rows, wants_mark};
use crate::tests::{Copy, NOTE, Vault, memo, mid, note_key, world};
use crate::unit::{Unit, encode};
use core_memory::holders_key;
use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
use core_rows::store::{Batch, Draft, RowKey, View};
use std::collections::BTreeSet;

fn changed_since(c: &Copy, after: u64) -> BTreeSet<RowKey> {
    c.store.feed_since(after).into_iter().map(|entry| entry.key).collect()
}

fn note(n: &str, body: &str) -> Batch {
    Batch::new().put(Draft::of(note_key(n), NOTE, world("w1"), &body.to_string()))
}

/// A vault of 300 notes and a record with its index entries, taken by B in full.
fn filled() -> (Vault, Copy, Copy, Copy) {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    for n in 0..300 {
        a.write(10, note(&format!("n{n}"), &format!("note {n}")));
    }
    let (_, batch) = memo(&a, 11, "m1", "a record with its index entries");
    a.write(11, batch);
    let full = units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None);
    let (mut by_changes, mut by_full) = (Copy::new("b", true, true), Copy::new("b", true, true));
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
    assert!(!units.is_empty() && units.iter().all(|u| full_bytes.contains(&encode(u))), "every unit is one the full pass gives, as it gives it");
    by_changes.take_all(&v, mid("a"), &units);
    by_full.take_all(&v, mid("a"), &full);
    assert_eq!(by_changes.travelling(), by_full.travelling(), "the peer ends where the full pass brings it");
    assert!(by_changes.view().get(&note_key("new")).is_some());
}

#[test]
fn a_holders_list_that_changes_sends_its_row_again_with_the_list_beside_it() {
    let (v, mut a, mut by_changes, mut by_full) = filled();
    let applied = a.view().seq();
    let list = Holders { named: vec![Holder::Person(crate::tests::id("member-a"))] };
    a.write(30, Batch::new().put(Draft::of(holders_key(&note_key("n7")), KIND_HOLDERS, world("w1"), &list)));
    let changed = changed_since(&a, applied);
    assert_eq!(changed, BTreeSet::from([holders_key(&note_key("n7"))]), "the commit changed the list alone");
    let (units, _) = units_for_rows(&a.view(), &v.machines, &v.full(mid("b")), None, &changed);
    let sent: Vec<&RowKey> = units.iter().filter_map(|u| if let Unit::Row(c) = u { Some(&c.key) } else { None }).collect();
    assert_eq!(sent, vec![&note_key("n7")], "the row the list is about goes again");
    assert!(matches!(&units[0], Unit::Row(c) if c.with.iter().any(|(k, _)| *k == holders_key(&note_key("n7")))), "with its list beside it");
    by_changes.take_all(&v, mid("a"), &units);
    by_full.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    assert_eq!(by_changes.travelling(), by_full.travelling());
}

#[test]
fn a_row_gone_since_gives_nothing_as_the_full_pass_gives_nothing() {
    let (v, mut a, _, _) = filled();
    let applied = a.view().seq();
    a.write(40, Batch::new().delete(note_key("n9")));
    let changed = changed_since(&a, applied);
    assert!(changed.contains(&note_key("n9")));
    let (units, looked) = units_for_rows(&a.view(), &v.machines, &v.full(mid("b")), None, &changed);
    assert!(units.is_empty() && looked == changed.len(), "{units:?}");
}

#[test]
fn the_mark_of_a_peers_wants_moves_with_its_level_and_stays_while_they_stay() {
    let (v, mut a, _, _) = filled();
    let full = v.full(mid("b"));
    let before = wants_mark(&a.view(), &v.machines, &full);
    a.write(50, note("n1", "a commit that changes no want"));
    assert_eq!(wants_mark(&a.view(), &v.machines, &full), before, "a commit of rows moves no want");
    let shallow = crate::behind::PeerWants { level: Level::Shallow, ..full.clone() };
    assert_ne!(wants_mark(&a.view(), &v.machines, &shallow), before, "another level is another mark");
    let follows = crate::behind::PeerWants { follows: BTreeSet::from([crate::tests::id("w2")]), ..full };
    assert_ne!(wants_mark(&a.view(), &v.machines, &follows), before, "another world followed is another mark");
}
