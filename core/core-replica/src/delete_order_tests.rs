//! A body's plain delete that travels, ordered by stamps against a row written again under the same
//! key (`deletes_that_travel`, `DeleteMark::by_stamp`): the row is gone on every machine; written again
//! later it stands on every machine; the same end in every order of arrival. An erase is never undone
//! by a later write, and a record's key stays out for good.

use crate::behind::{move_copy, take_replacement, units_for_peer};
use crate::holding::Carriage;
use crate::life::{BehindMove, BehindState};
use crate::tests::{Copy, NOTE, RECEIPT, Vault, mid, note_key, note_unit, permutations, row_by, world};
use crate::unit::{CarriedRow, MarkUnit, Unit, mark_key_in};
use crate::{DeleteMark, KIND_DELETE_MARK, MergeRule, TABLE_DELETE_MARK, deletes_that_travel, words};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use std::collections::BTreeSet;

/// One act of a body at the commit door: its batch through `deletes_that_travel`, applied with the stamp
/// `stamp_from` names (as the Gate's one commit function stamps). Gives the moment it was stamped with.
pub(crate) fn act(c: &mut Copy, clock: u64, batch: Batch) -> u64 {
    let batch = deletes_that_travel(&c.view(), &c.kinds, batch, Moment(clock)).expect("the batch passes");
    let from = crate::stamp_from(&c.view(), &c.kinds, &batch, Moment(clock));
    c.write(from.0, batch);
    from.0
}

pub(crate) fn put(text: &str) -> Batch {
    Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &text.to_string()))
}

/// The plain delete of the row held at `key`, as a body writes it.
pub(crate) fn delete(c: &Copy, key: &RowKey) -> Batch {
    let held = c.view().get(key).expect("the row is held");
    Batch::new().expect(key.clone(), Expected::Version(held.version())).delete(key.clone())
}

pub(crate) fn exchange(v: &Vault, from: &Copy, to: &mut Copy) {
    to.take_all(v, from.me, &units_for_peer(&from.view(), &v.machines, &v.full(to.me), None));
}

pub(crate) fn text(c: &Copy) -> Option<String> {
    c.view().get(&note_key("n1")).and_then(|r| r.read::<String>())
}

pub(crate) fn mark(c: &Copy) -> Option<DeleteMark> {
    c.view().get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n1"))).and_then(|r| r.read_in_form().ok())
}

/// Replica's delete mark of the note as a unit, written by `machine` at `at`.
pub(crate) fn mark_unit(machine: &str, at: u64, by_stamp: bool) -> Unit {
    let mut mark = row_by(machine, at, KIND_DELETE_MARK, Place::whole_world(world("w1").world), "");
    mark.body = core_rows::form::encode(&DeleteMark { at: Moment(at), by_stamp }).unwrap();
    Unit::DeleteMark(MarkUnit::new(mark_key_in(TABLE_DELETE_MARK, &note_key("n1")), mark))
}

#[test]
fn a_row_a_body_deletes_is_gone_on_both_machines_and_written_again_later_it_stands_on_both() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let note = note_key("n1");
    act(&mut a, 10, put("a note"));
    exchange(&v, &a, &mut b);
    assert_eq!(text(&b).as_deref(), Some("a note"), "b holds the note");

    let gone = delete(&a, &note);
    act(&mut a, 20, gone);
    assert_eq!(mark(&a), Some(DeleteMark { at: Moment(20), by_stamp: true }), "the mark holds a moment and its order, nothing of the row");
    exchange(&v, &a, &mut b);
    exchange(&v, &b, &mut a);
    assert!(text(&a).is_none() && text(&b).is_none(), "the delete travelled, and no exchange brings the row back");

    // Written again by a LATER act in the very millisecond of the delete: the door stamps it past the mark.
    assert_eq!(act(&mut a, 20, put("written again")), 21, "one past the mark that stands at the key");
    for _ in 0..2 {
        exchange(&v, &a, &mut b);
        exchange(&v, &b, &mut a);
    }
    assert_eq!(text(&a).as_deref(), Some("written again"), "the row written again stands on its writer");
    assert_eq!(text(&b).as_deref(), Some("written again"), "and on the second machine");
    assert_eq!(a.travelling(), b.travelling(), "the two machines hold the same rows and the same mark");
    assert_eq!(mark(&b), Some(DeleteMark { at: Moment(20), by_stamp: true }), "the mark is kept");

    // The mark still keeps out a copy of the row written BEFORE it, on both machines, whatever stands now.
    for c in [&mut a, &mut b] {
        let late = c.take(&v, mid("b"), &note_unit("b", 15, "n1", "an old copy")).expect_err("written before the mark");
        assert_eq!(late.word, core_memory::words::ROW_DELETED);
    }
    // Deleted again on the second machine, whose clock is behind: its mark covers the row it saw and replaces the earlier.
    let gone = delete(&b, &note);
    act(&mut b, 5, gone);
    assert_eq!(mark(&b), Some(DeleteMark { at: Moment(21), by_stamp: true }), "the later of the clock and the stamp of the row deleted");
    exchange(&v, &b, &mut a);
    exchange(&v, &a, &mut b);
    assert!(text(&a).is_none() && text(&b).is_none(), "gone on both again");
    assert_eq!(a.travelling(), b.travelling());
}

#[test]
fn a_row_written_again_on_a_machine_whose_clock_is_behind_the_deleting_machine_stands_on_both() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    act(&mut a, 100, put("a note"));
    exchange(&v, &a, &mut b);
    let gone = delete(&a, &note_key("n1"));
    act(&mut a, 200, gone);
    exchange(&v, &a, &mut b);
    assert!(text(&b).is_none());
    // B's clock says 50. Stamped 50, the row would be ordered before the mark and taken away on both.
    assert_eq!(act(&mut b, 50, put("written again on b")), 201);
    exchange(&v, &b, &mut a);
    exchange(&v, &a, &mut b);
    assert_eq!(text(&a).as_deref(), Some("written again on b"));
    assert_eq!(text(&b).as_deref(), Some("written again on b"));
    assert_eq!(a.travelling(), b.travelling());
}

/// The end that the values name, whatever the order: the latest mark, and the latest row where it is
/// stamped after that mark.
fn end_by_value(rows: &[(u64, &str)], marks: &[u64]) -> (Option<String>, Option<u64>) {
    let mark = marks.iter().copied().max();
    let row = rows.iter().copied().max().filter(|(at, _)| mark.is_none_or(|m| *at > m));
    (row.map(|(_, text)| text.to_string()), mark)
}

#[test]
fn a_delete_mark_and_the_rows_of_its_key_end_the_same_in_every_order_of_arrival() {
    let v = Vault::of(&["a", "b", "c", "d"]);
    // Rows and marks of one key from three machines; one row is stamped in the very moment of a mark.
    let rows = [("a", 10, "first"), ("c", 30, "written again"), ("b", 50, "written a third time")];
    let marks = [("b", 20), ("a", 30), ("c", 40)];
    let units: Vec<(Unit, Option<(u64, &str)>, Option<u64>)> = rows
        .iter()
        .map(|(m, at, text)| (note_unit(m, *at, "n1", text), Some((*at, *text)), None))
        .chain(marks.iter().map(|(m, at)| (mark_unit(m, *at, true), None, Some(*at))))
        .collect();
    let mut runs = 0;
    // Every subset of the six units, in every order.
    for subset in 1u32..(1 << units.len()) {
        let chosen: Vec<_> = units.iter().enumerate().filter(|(i, _)| subset & (1 << i) != 0).map(|(_, u)| u).collect();
        let want = end_by_value(
            &chosen.iter().filter_map(|u| u.1).collect::<Vec<_>>(),
            &chosen.iter().filter_map(|u| u.2).collect::<Vec<_>>(),
        );
        let mut first = None;
        for order in permutations(chosen.len()) {
            let mut d = Copy::new("d", true, false);
            for i in &order {
                let _ = d.take(&v, mid("a"), &chosen[*i].0);
            }
            assert_eq!((text(&d), mark(&d).map(|m| m.at.0)), want, "subset {subset:b} in the order {order:?}");
            let held = d.travelling();
            assert_eq!(first.get_or_insert_with(|| held.clone()), &held, "the same rows, stamps included, in the order {order:?}");
            runs += 1;
        }
    }
    assert_eq!(runs, 1956, "every order of every subset was met");
    // Both ends were met: a row that stands beside its mark, and a mark alone.
    assert_eq!(end_by_value(&[(50, "x")], &[40]), (Some("x".to_string()), Some(40)));
    assert_eq!(end_by_value(&[(30, "x")], &[30]), (None, Some(30)), "a tie goes to the delete");
}

/// Three machines that hold the note; B deletes it, C (which has not heard of the delete) writes it
/// again, A deletes it at `a_deletes`. Nothing is exchanged after the first copy.
fn three_machines_that_differ(v: &Vault, a_deletes: u64) -> [Copy; 3] {
    let [mut a, mut b, mut c] = ["a", "b", "c"].map(|n| Copy::new(n, true, false));
    act(&mut a, 10, put("first"));
    exchange(v, &a, &mut b);
    exchange(v, &a, &mut c);
    let gone = delete(&b, &note_key("n1"));
    act(&mut b, 20, gone);
    act(&mut c, 30, put("written again on c"));
    let gone = delete(&a, &note_key("n1"));
    act(&mut a, a_deletes, gone);
    [a, b, c]
}

#[test]
fn three_machines_end_alike_in_every_order_of_their_exchanges() {
    let v = Vault::of(&["a", "b", "c"]);
    let pairs = [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)];
    // A's delete at 25 is before C's row of 30, which stands; at 40 it is after it, and the row is gone.
    for (a_deletes, want) in [(25, (Some("written again on c".to_string()), Some(25))), (40, (None, Some(40)))] {
        for order in permutations(pairs.len()) {
            let mut m = three_machines_that_differ(&v, a_deletes);
            // Each machine sends to each other once, in this order; then twice more round, so all is carried on.
            for (from, to) in order.iter().map(|i| pairs[*i]).chain(pairs).chain(pairs) {
                let units = units_for_peer(&m[from].view(), &v.machines, &v.full(m[to].me), None);
                let me = m[from].me;
                m[to].take_all(&v, me, &units);
            }
            for c in &m {
                assert_eq!((text(c), mark(c).map(|k| k.at.0)), want, "A deletes at {a_deletes}, the order {order:?}");
            }
            assert!(m[0].travelling() == m[1].travelling() && m[1].travelling() == m[2].travelling(), "the order {order:?}");
        }
    }
}

#[test]
fn a_mark_for_good_outranks_a_mark_ordered_by_stamps_and_of_two_ordered_by_stamps_the_later_stands() {
    let v = Vault::of(&["a", "b"]);
    let later_row = note_unit("a", 99, "n1", "written later");
    for order in permutations(3) {
        // A mark for good among them: nothing stands at the key, whatever its stamp.
        let units = [mark_unit("a", 5, false), mark_unit("b", 60, true), later_row.clone()];
        let mut b = Copy::new("b", true, false);
        for i in &order {
            let _ = b.take(&v, mid("a"), &units[*i]);
        }
        assert_eq!((text(&b), mark(&b)), (None, Some(DeleteMark { at: Moment(5), by_stamp: false })), "the order {order:?}");
        // Two marks ordered by stamps: the later one stands, and it is the one a row is ordered against.
        let units = [mark_unit("a", 70, true), mark_unit("b", 120, true), later_row.clone()];
        let mut b = Copy::new("b", true, false);
        for i in &order {
            let _ = b.take(&v, mid("a"), &units[*i]);
        }
        assert_eq!((text(&b), mark(&b)), (None, Some(DeleteMark { at: Moment(120), by_stamp: true })), "the order {order:?}");
    }
}

#[test]
fn an_erase_is_never_undone_by_a_row_written_later() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, false);
    let note = note_key("n1");
    a.write(10, put("words to be erased"));
    let (_, first) = core_memory::erase_begin(&a.view(), &a.cx(30), &note).expect("the erase begins");
    a.write(30, first);
    let second = core_memory::purge(&a.view(), &a.cx(31), &note).expect("the purge");
    a.write(31, second);
    assert!(matches!(core_memory::mark_of(&a.view(), &note), Some(core_memory::Mark::Erased { .. })), "Memory's erase mark stands for the row");
    // A delete mark ordered by stamps arrives for the same key: it changes nothing of the erase.
    let _ = a.take(&v, mid("b"), &mark_unit("b", 40, true));
    // A row stamped after the erase and after that mark: kept out, by the erase, for good.
    let late = a.take(&v, mid("b"), &note_unit("b", 99, "n1", "written later")).expect_err("an erased row never comes back");
    assert_ne!(late.word, core_memory::words::ROW_DELETED, "refused by the erase, which is asked first: {}", late.word);
    assert!(a.view().get(&note).is_none());
    // The commit door on this machine does not order a put against the erase either: no stamp past a mark makes it stand elsewhere.
    assert!(units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None).iter().all(|u| !matches!(u, Unit::Row(c) if c.key == note)), "nothing at the key is sent");
}

#[test]
fn a_records_key_stays_out_for_good_and_a_put_under_it_is_refused_at_the_door() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    // A receipt: a kind that travels and is joined by identity.
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    let receipt = |text: &str| Batch::new().put(Draft::of(key.clone(), RECEIPT, world("w1"), &text.to_string()));
    act(&mut a, 10, receipt("the receipt"));
    exchange(&v, &a, &mut b);
    assert!(b.view().get(&key).is_some());
    let gone = delete(&a, &key);
    act(&mut a, 20, gone);
    let stands = a.view().get(&mark_key_in(TABLE_DELETE_MARK, &key)).and_then(|r| r.read_in_form::<DeleteMark>().ok());
    assert_eq!(stands, Some(DeleteMark { at: Moment(20), by_stamp: false }), "a record's mark is for good");
    exchange(&v, &a, &mut b);
    assert!(b.view().get(&key).is_none(), "the delete travelled");
    // On both machines a put under the key is refused, with what to do in its place; the same content too.
    for c in [&a, &b] {
        for text in ["the receipt", "another receipt"] {
            let refused = deletes_that_travel(&c.view(), &c.kinds, receipt(text), Moment(30)).expect_err("the key was deleted for good");
            assert_eq!(refused.word, words::KEY_DELETED_FOR_GOOD);
            assert!(refused.why.contains("new key") && refused.why.contains(RECEIPT.as_str()) && !refused.why.contains("114"), "it names the table, never the key: {}", refused.why);
        }
    }
    // And a copy stamped later that arrives from a machine that never heard of the delete is kept out.
    let late = Unit::Row(CarriedRow::new(key.clone(), row_by("b", 99, RECEIPT, world("w1"), "the receipt"), MergeRule::ByIdentity, Vec::new()));
    assert_eq!(a.take(&v, mid("b"), &late).expect_err("for good").word, core_memory::words::ROW_DELETED);
}

#[test]
fn a_row_written_again_is_sent_beside_its_mark_and_a_fresh_state_lands_both() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let note = note_key("n1");
    act(&mut a, 10, put("a note"));
    exchange(&v, &a, &mut b);
    let gone = delete(&a, &note);
    act(&mut a, 20, gone);
    act(&mut a, 30, put("written again"));
    let sent = units_for_peer(&a.view(), &v.machines, &v.full(b.me), None);
    assert!(sent.iter().any(|u| matches!(u, Unit::DeleteMark(m) if m.marked() == Some(note.clone()))), "the mark is sent");
    assert!(sent.iter().any(|u| matches!(u, Unit::Row(c) if c.key == note && c.row.stamp.when == Moment(30))), "and the row written after it");
    // B fell behind an erase and takes A's fresh state: the row B held from before the delete goes, the later one lands.
    for (at, by, to) in [(40, BehindMove::Fill, BehindState::Behind), (41, BehindMove::FallBehindErase, BehindState::BehindErase)] {
        let moved = move_copy(&b.view(), a.me, by, to, None).expect("the copy falls behind an erase");
        b.write(at, moved);
    }
    let taken = take_replacement(&b.view(), a.me, &Carriage::whole_vault(), &sent, &BTreeSet::new()).expect("a fresh state");
    let stamp = b.stamp(50);
    b.handle.apply(taken.into_change(&stamp)).expect("the fresh state lands");
    assert_eq!(text(&b).as_deref(), Some("written again"), "the row written after its mark lands with the fresh state");
    assert_eq!(mark(&b), Some(DeleteMark { at: Moment(20), by_stamp: true }), "and so does the mark");
    // A fresh state whose row is stamped before its own mark lands the mark alone.
    let mut c = Copy::new("c", true, false);
    c.write(1, put("held from before"));
    for (at, by, to) in [(2, BehindMove::Fill, BehindState::Behind), (3, BehindMove::FallBehindErase, BehindState::BehindErase)] {
        let moved = move_copy(&c.view(), a.me, by, to, None).expect("the copy falls behind an erase");
        c.write(at, moved);
    }
    let stale = [mark_unit("a", 20, true), note_unit("b", 15, "n1", "written before the mark")];
    let taken = take_replacement(&c.view(), a.me, &Carriage::whole_vault(), &stale, &BTreeSet::new()).expect("a fresh state");
    let stamp = c.stamp(50);
    c.handle.apply(taken.into_change(&stamp)).expect("the fresh state lands");
    assert_eq!((text(&c), mark(&c).map(|m| m.at.0)), (None, Some(20)), "a row at or before the mark of its own copy never lands beside it");
}
