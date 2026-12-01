//! A mark that keeps a row out (a delete, an erase) reaches every machine that is in, whatever its
//! Grant reaches NOW: a machine whose Grant was taken back or moved still holds what it took while
//! the Grant reached the row, and a mark holds no content. And an erase waits only for the machines
//! whose Grant EVER reached the row's world: no other machine can hold its bytes.

use crate::behind::units_for_peer;
use crate::holding::{Carriage, HolderAnswer, confirmations, who_else_holds_by_grant};
use crate::merge::mark_delete;
use crate::receive::Outcome;
use crate::tests::{Copy, NOTE, Vault, delete_mark_unit, id, memo, mid, note_key, note_unit, world};
use crate::tests_second_pass::erase_on;
use crate::unit::Unit;
use crate::{POWER_HOLD, words};
use core_decls::grant::Holder;
use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
use core_grant::{Giver, Grant, GrantId, GrantKind, GrantState, Reach};
use core_machine::MachineId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, RowKey, View};
use core_vault::log::log_place;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn a_mark_lands_on_a_machine_whose_grant_no_longer_admits_the_rows_world() {
    // A delete mark, after B's Grant was taken back (B stays in).
    let mut v = Vault::of(&["a", "b"]);
    let mut b = Copy::new("b", true, false);
    b.take(&v, mid("a"), &note_unit("a", 1, "n", "x")).expect("taken while B's Grant reached w1");
    v.carries.insert(mid("b"), Carriage::nothing());
    let mark = delete_mark_unit("a", 9, &note_key("n"), world("w1"));
    assert_eq!(b.take(&v, mid("a"), &mark).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    assert!(b.view().get(&note_key("n")).is_none(), "the deleted row is gone from B");
    assert_eq!(b.take(&v, mid("a"), &note_unit("a", 10, "n2", "y")).unwrap_err().word, words::NOT_CARRIED_HERE, "a row is refused there as before");

    // An erase mark, after B's Grant was moved to another world: the bytes go, and B confirms.
    let mut v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let mut b = Copy::new("b", true, true);
    let (source, batch) = memo(&a, 10, "s1", "words to be erased");
    a.write(10, batch);
    b.take_all(&v, mid("a"), &units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None));
    assert!(b.view().get(&source).is_some(), "B took the record while its Grant reached w1");
    v.carries.insert(mid("b"), Carriage::at(&[world("w2")]));
    for mark in &erase_on(&mut a, &v, &source, 30) {
        assert_eq!(b.take(&v, mid("a"), mark).map(|t| t.0).map_err(|r| r.word), Ok(Outcome::Applied));
    }
    assert!(b.view().get(&source).is_none(), "the erased bytes are gone from B");
    b.sweep_arrived(40);
    assert!(confirmations(&b.view(), &source).contains(&mid("b")), "and B confirms the erase after its sweep");

    // The sender's Grant is asked as before: this decides nothing about what a machine may write.
    v.carries.insert(mid("a"), Carriage::at(&[world("w2")]));
    let from_outside = delete_mark_unit("a", 50, &note_key("other"), world("w1"));
    assert_eq!(b.take(&v, mid("a"), &from_outside).unwrap_err().word, words::SENDER_MAY_NOT_CARRY);
}

#[test]
fn a_mark_is_sent_to_a_machine_that_is_in_whatever_its_grant_reaches_now() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    for (at, n) in [(1, "kept"), (2, "gone")] {
        a.write(at, Batch::new().put(Draft::of(note_key(n), NOTE, world("w1"), &n.to_string())));
    }
    let deleted = mark_delete(&a.view(), &note_key("gone"), Moment(3)).expect("the delete");
    a.write(3, deleted);
    let (source, batch) = memo(&a, 4, "s1", "words to be erased");
    a.write(4, batch);
    erase_on(&mut a, &v, &source, 10);
    let mut wants = v.full(mid("b"));
    for carriage in [Carriage::nothing(), Carriage::at(&[world("w2")])] {
        let none = carriage.is_nothing();
        wants.carriage = carriage;
        let sent = units_for_peer(&a.view(), &v.machines, &wants, None);
        assert!(sent.iter().any(|u| matches!(u, Unit::DeleteMark(m) if m.marked() == Some(note_key("gone")))), "the delete mark is sent");
        assert!(sent.iter().any(|u| matches!(u, Unit::EraseMark(m) if m.marked() == Some(source.clone()))), "the erase mark is sent");
        assert!(!sent.iter().any(|u| matches!(u, Unit::Row(r) if r.row.place.world == world("w1").world)), "and no row of the world");
        let only_marks = sent.iter().all(|u| matches!(u, Unit::DeleteMark(_) | Unit::EraseMark(_)));
        assert!(only_marks || !none, "a machine with no Grant is sent the marks and nothing else");
    }
}

fn grant_row(c: &mut Copy, n: &str, holder: MachineId, reach: Reach, state: GrantState) {
    let grant = Grant {
        id: GrantId(id(n)),
        holder: Holder::machine(holder.0),
        role: None,
        powers: BTreeSet::from([POWER_HOLD]),
        reach,
        giver: Giver::Root,
        parent: None,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        narrowings: Vec::new(),
    };
    c.write(5, Batch::new().put(Draft::of(RowKey::by_id(TABLE_GRANT, id(n)), KIND_GRANT, log_place(), &GrantRow::Vault { grant, state })));
}

#[test]
fn an_erase_waits_only_for_the_machines_whose_grant_ever_reached_the_world() {
    let v = Vault::of(&["a", "b", "c", "d", "e"]);
    let mut a = Copy::new("a", true, true);
    // B holds a Grant at w1. C held one that was taken back. D was paired at w2 alone. E has none.
    grant_row(&mut a, "g-b", mid("b"), Reach::At(world("w1")), GrantState::Standing);
    grant_row(&mut a, "g-c", mid("c"), Reach::At(world("w1")), GrantState::Ended);
    grant_row(&mut a, "g-d", mid("d"), Reach::At(world("w2")), GrantState::Standing);
    let (part, unreadable) = part_from_rows(&a.view());
    assert!(unreadable.is_empty());
    assert!(Carriage::of(&part, mid("c")).is_nothing(), "C carries nothing now");
    assert!(Carriage::ever(&part, mid("c")).admits_world(world("w1").world), "and its Grant once reached w1");
    // No machine can be reached: each one that may hold the bytes is unknown and must confirm.
    let who = who_else_holds_by_grant(&a.view(), mid("a"), &v.machines, &part, &world("w1"), &BTreeSet::new(), 0);
    assert_eq!(who.must_confirm(), BTreeSet::from([mid("b"), mid("c")]), "D and E never could hold a row of w1");
    assert_eq!((who.machines[&mid("d")], who.machines[&mid("e")]), (HolderAnswer::DoesNotHold, HolderAnswer::DoesNotHold));
    assert_eq!(who.machines[&mid("c")], HolderAnswer::Unknown, "a machine whose Grant was taken back may still hold them");
    // A row of the whole vault is on every machine: each is asked.
    let vault_wide = who_else_holds_by_grant(&a.view(), mid("a"), &v.machines, &part, &log_place(), &BTreeSet::new(), 0);
    assert_eq!(vault_wide.must_confirm(), BTreeSet::from([mid("b"), mid("c"), mid("d"), mid("e")]));
}
