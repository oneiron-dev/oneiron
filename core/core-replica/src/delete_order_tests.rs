//! A newer write can replace a plain delete. Erasures and receipt deletes are permanent.

use crate::behind::units_for_peer;
use crate::tests::{Copy, NOTE, RECEIPT, Vault, exchange, mid, note_key, note_unit, permutations, row_by, world};
use crate::unit::{CarriedRow, MarkUnit, Unit, mark_key_in};
use crate::{DeleteMark, KIND_DELETE_MARK, MergeRule, TABLE_DELETE_MARK, deletes_that_travel, words};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};

/// Use the Gate’s stamp for the whole commit, even when the writer clock lags.
pub(crate) fn act(c: &mut Copy, clock: u64, batch: Batch) -> u64 {
    let batch = deletes_that_travel(&c.view(), &c.kinds, batch, Moment(clock)).expect("the batch passes");
    let from = crate::stamp_from(&c.view(), &c.kinds, &batch, Moment(clock));
    c.write(from.0, batch);
    from.0
}

pub(crate) fn put(text: &str) -> Batch {
    Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &text.to_string()))
}

pub(crate) fn delete(c: &Copy, key: &RowKey) -> Batch {
    let held = c.view().get(key).expect("the row is held");
    Batch::new().expect(key.clone(), Expected::Version(held.version())).delete(key.clone())
}

pub(crate) fn text(c: &Copy) -> Option<String> {
    c.view().get(&note_key("n1")).and_then(|r| r.read::<String>())
}

pub(crate) fn mark(c: &Copy) -> Option<DeleteMark> {
    c.view().get(&mark_key_in(TABLE_DELETE_MARK, &note_key("n1"))).and_then(|r| r.read_in_form().ok())
}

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

    // Both acts occur in the same clock tick.
    assert_eq!(act(&mut a, 20, put("written again")), 21, "one past the mark that stands at the key");
    for _ in 0..2 {
        exchange(&v, &a, &mut b);
        exchange(&v, &b, &mut a);
    }
    assert_eq!(text(&a).as_deref(), Some("written again"), "the row written again stands on its writer");
    assert_eq!(text(&b).as_deref(), Some("written again"), "and on the second machine");
    assert_eq!(a.travelling(), b.travelling(), "the two machines hold the same rows and the same mark");
    assert_eq!(mark(&b), Some(DeleteMark { at: Moment(20), by_stamp: true }), "the mark is kept");

    for c in [&mut a, &mut b] {
        let late = c.take(&v, mid("b"), &note_unit("b", 15, "n1", "an old copy")).expect_err("written before the mark");
        assert_eq!(late.word, core_memory::words::ROW_DELETED);
    }
    // B saw the rewrite even though its own clock lags.
    let gone = delete(&b, &note);
    act(&mut b, 5, gone);
    assert_eq!(mark(&b), Some(DeleteMark { at: Moment(21), by_stamp: true }), "the later of the clock and the stamp of the row deleted");
    exchange(&v, &b, &mut a);
    exchange(&v, &a, &mut b);
    assert!(text(&a).is_none() && text(&b).is_none(), "gone on both again");
    assert_eq!(a.travelling(), b.travelling());
}

#[test]
fn a_mark_for_good_outranks_a_mark_ordered_by_stamps_and_of_two_ordered_by_stamps_the_later_stands() {
    let v = Vault::of(&["a", "b"]);
    for (first, second, at, by_stamp) in [(5, 60, 5, false), (70, 120, 120, true)] {
        let units = [
            mark_unit("a", first, by_stamp),
            mark_unit("b", second, true),
            note_unit("a", 99, "n1", "written later"),
        ];
        for order in permutations(units.len()) {
            let mut b = Copy::new("b", true, false);
            for &index in &order {
                if let Err(refusal) = b.take(&v, mid("a"), &units[index]) {
                    assert_eq!(index, 2);
                    assert_eq!(refusal.word, core_memory::words::ROW_DELETED);
                }
            }
            assert_eq!(text(&b), None, "order {order:?}");
            assert_eq!(mark(&b), Some(DeleteMark { at: Moment(at), by_stamp }), "order {order:?}");
        }
    }
}

#[test]
fn a_records_key_stays_out_for_good_and_a_put_under_it_is_refused_at_the_door() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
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
    for c in [&a, &b] {
        for text in ["the receipt", "another receipt"] {
            let refused = deletes_that_travel(&c.view(), &c.kinds, receipt(text), Moment(30)).expect_err("the key was deleted for good");
            assert_eq!(refused.word, words::KEY_DELETED_FOR_GOOD);
            assert!(refused.why.contains("new key") && refused.why.contains(RECEIPT.as_str()) && !refused.why.contains("114"), "it names the table, never the key: {}", refused.why);
        }
    }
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
    b.replace_from(a.me, &sent, 50);
    assert_eq!(text(&b).as_deref(), Some("written again"), "the row written after its mark lands with the fresh state");
    assert_eq!(mark(&b), Some(DeleteMark { at: Moment(20), by_stamp: true }), "and so does the mark");
    let mut c = Copy::new("c", true, false);
    c.write(1, put("held from before"));
    let stale = [mark_unit("a", 20, true), note_unit("b", 15, "n1", "written before the mark")];
    c.replace_from(a.me, &stale, 50);
    assert_eq!((text(&c), mark(&c).map(|m| m.at.0)), (None, Some(20)), "a row at or before the mark of its own copy never lands beside it");
}
