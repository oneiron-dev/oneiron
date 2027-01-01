//! A plain delete travels only when the Gate records its mark in the same commit.

use crate::behind::units_for_peer;
use crate::delete_order_tests::{delete, put, text};
use crate::tests::{Copy, NOTE, RECEIPT, Vault, exchange, note_key, set_aside_rows, world};
use crate::{Unit, deletes_that_travel, words};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, RowKey, View};

#[test]
fn a_plain_delete_reaches_a_second_machine_only_once_its_mark_is_made() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let note = note_key("n1");
    a.write(10, put("a note"));
    exchange(&v, &a, &mut b);
    let original = a.view().get(&note).unwrap();
    assert_eq!(b.view().get(&note).as_ref(), Some(&original));

    for (at, marked) in [(20, false), (30, true)] {
        let batch = delete(&a, &note);
        let batch = if marked {
            deletes_that_travel(&a.view(), &a.kinds, batch, Moment(at)).unwrap()
        } else {
            batch
        };
        a.write(at, batch);
        assert!(a.view().get(&note).is_none());
        let sent = units_for_peer(&a.view(), &v.machines, &v.full(b.me), None);
        let marks: Vec<_> = sent
            .iter()
            .filter_map(|u| match u {
                Unit::DeleteMark(m) => Some(m.marked().unwrap()),
                _ => None,
            })
            .collect();
        assert_eq!(marks, if marked { vec![note.clone()] } else { vec![] });
        b.take_all(&v, a.me, &sent);
        let expected = (!marked).then_some(&original);
        assert_eq!(b.view().get(&note).as_ref(), expected);
        exchange(&v, &b, &mut a);
        assert_eq!(a.view().get(&note).as_ref(), expected);
        assert_eq!(b.view().get(&note).as_ref(), expected);
    }
}

#[track_caller]
fn check_record_rewrites(before_put: impl Fn(&RowKey) -> Batch) {
    let mut a = Copy::new("a", true, false);
    let key = RowKey::new(RECEIPT, b"r1".to_vec());
    a.write(
        10,
        Batch::new().put(Draft::of(key.clone(), RECEIPT, world("w1"), &"first")),
    );
    a.write(11, put("a note"));
    let judge = |batch| deletes_that_travel(&a.view(), &a.kinds, batch, Moment(20));
    let rewrite = |key: &RowKey, kind, place, body: &str| {
        before_put(key).put(Draft::of(key.clone(), kind, place, &body))
    };
    let same = rewrite(&key, RECEIPT, world("w1"), "first");
    let changed = rewrite(&key, RECEIPT, world("w1"), "second");
    // Only the final want for this key determines which content will stand.
    for batch in [
        changed.clone(),
        rewrite(&key, RECEIPT, world("w2"), "first"),
        rewrite(&key, NOTE, world("w1"), "first"),
        same.clone().and(changed.clone()),
    ] {
        let refusal = judge(batch).unwrap_err();
        assert_eq!(refusal.word, words::RECORD_CONTENT_CHANGED);
        let why = &refusal.why;
        assert!(
            why.contains("write a new record") && why.contains("plain row"),
            "{why}"
        );
        assert!(
            why.contains(RECEIPT.as_str()) && !why.contains("114") && !why.contains("r1"),
            "{why}"
        );
    }
    let new = RowKey::new(RECEIPT, b"r2".to_vec());
    for batch in [
        same.clone(),
        changed.and(same),
        rewrite(&new, RECEIPT, world("w1"), "another receipt"),
        rewrite(&note_key("n1"), NOTE, world("w1"), "written again"),
    ] {
        assert_eq!(judge(batch.clone()), Ok(batch));
    }
}

#[test]
fn a_record_deleted_and_put_again_with_another_content_is_refused_and_the_same_content_passes() {
    check_record_rewrites(|key| Batch::new().delete(key.clone()));
}

#[test]
fn a_plain_put_over_a_record_that_stands_with_another_content_is_refused_and_the_same_content_passes()
 {
    check_record_rewrites(|_| Batch::new());
}

#[test]
fn a_plain_row_deleted_and_put_again_with_another_content_passes_and_the_later_row_stands_on_both_machines()
 {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let note = note_key("n1");
    a.write(10, put("a note"));
    exchange(&v, &a, &mut b);
    let again = Batch::new().delete(note.clone()).and(put("written again"));
    let passed = deletes_that_travel(&a.view(), &a.kinds, again.clone(), Moment(20)).unwrap();
    assert_eq!(passed, again);
    a.write(20, passed);
    exchange(&v, &a, &mut b);
    assert_eq!(b.view().get(&note), a.view().get(&note));
    assert!(set_aside_rows(&b.view()).is_empty());
    exchange(&v, &b, &mut a);
    assert_eq!(text(&a).as_deref(), Some("written again"));
}
