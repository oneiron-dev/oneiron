//! An erase takes the delete mark and the lineage with the row, including after restore.

use crate::DeleteMark;
use crate::delete_order_tests::{act, delete, mark, mark_unit, put, text};
use crate::behind::units_for_peer;
use crate::tests::{Copy, Vault, exchange, note_key, world};
use core_memory::{Lineage, SourceMark, lineage_key, mark_key_of};
use core_rows::memory::KIND_LINEAGE;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Row, RowKey, View};

fn lineage_here(c: &Copy) -> Option<Row> {
    c.view().get(&lineage_key(&note_key("n1")))
}

fn put_derived(text: &str) -> Batch {
    let source = note_key("a source");
    let lineage = Lineage { written_from: [source.clone()].into(), sources: [(source, SourceMark::Unknown)].into(), ..Lineage::default() };
    put(text).put(Draft::of(lineage_key(&note_key("n1")), KIND_LINEAGE, world("w1"), &lineage))
}

#[test]
fn a_delete_that_travels_takes_out_on_its_writer_what_its_mark_takes_out_on_a_peer() {
    for writes_again in ["a", "b"] {
        let v = Vault::of(&["a", "b"]);
        let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
        let note = note_key("n1");
        act(&mut a, 10, put_derived("a note"));
        exchange(&v, &a, &mut b);
        assert!(text(&b).is_some() && lineage_here(&b).is_some(), "the lineage rode beside the note");

        let gone = delete(&a, &note);
        let door = crate::deletes_that_travel(&a.view(), &a.kinds, gone.clone(), Moment(20)).expect("a plain delete passes");
        let deletes_of_the_note = door.wants.iter().filter(|w| matches!(w, core_rows::store::Want::Delete(k) if *k == note)).count();
        assert_eq!(deletes_of_the_note, 1, "the body's own delete of the row, and no second one");
        act(&mut a, 20, gone);
        assert!(lineage_here(&a).is_none(), "the writer takes the lineage out with the row, as a peer does");
        exchange(&v, &a, &mut b);
        exchange(&v, &b, &mut a);
        assert!(text(&b).is_none() && lineage_here(&b).is_none(), "the peer holds neither");

        act(if writes_again == "a" { &mut a } else { &mut b }, 30, put("written again"));
        for _ in 0..2 {
            exchange(&v, &a, &mut b);
            exchange(&v, &b, &mut a);
        }
        assert_eq!(text(&a).as_deref(), Some("written again"), "written again on {writes_again}");
        assert_eq!(a.travelling(), b.travelling(), "the same rows and the same mark on both");
        assert_eq!((lineage_here(&a), lineage_here(&b)), (None, None), "no machine keeps the first row's lineage under the row written again");
    }
}

#[test]
fn memorys_own_delete_of_a_packs_row_gets_no_second_mark_and_no_second_removal() {
    use core_rows::store::Want;
    let mut a = Copy::new("a", true, true);
    let note = note_key("n1");
    act(&mut a, 10, put_derived("a note"));
    let gone = core_memory::delete(&a.view(), &a.cx(20), &note, core_memory::DeleteCause::Asked).expect("Memory deletes the pack's row");
    let door = crate::deletes_that_travel(&a.view(), &a.kinds, gone.clone(), Moment(20)).expect("the batch passes");
    assert_eq!(door, gone, "the door adds nothing to Memory's own delete");
    let deletes = |key: &RowKey| door.wants.iter().filter(|w| matches!(w, Want::Delete(k) if k == key)).count();
    assert_eq!((deletes(&note), deletes(&lineage_key(&note))), (1, 1), "one delete of the row and one of its lineage");
    act(&mut a, 20, gone);
    assert!(text(&a).is_none() && lineage_here(&a).is_none() && mark(&a).is_none(), "the row and its lineage are gone, under Memory's mark alone");
    assert!(a.view().get(&mark_key_of(&note)).is_some(), "Memory's mark stands");
}

#[test]
fn a_write_over_a_row_that_stands_is_stamped_past_it_when_the_clock_went_back() {
    for deleted_before in [true, false] {
        let v = Vault::of(&["a", "b"]);
        let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
        if deleted_before {
            act(&mut a, 10, put("a note"));
            let gone = delete(&a, &note_key("n1"));
            act(&mut a, 100, gone);
        }
        assert_eq!(act(&mut a, 200, put("made at 200")), 200);
        exchange(&v, &a, &mut b);
        // A's clock says 50 now. Stamped 50 (or one past the mark, 101), B's copy at 200 would win the join.
        assert_eq!(act(&mut a, 50, put("edited after the clock went back")), 201, "one past the row it replaces");
        for _ in 0..2 {
            exchange(&v, &b, &mut a);
            exchange(&v, &a, &mut b);
        }
        assert_eq!(text(&a).as_deref(), Some("edited after the clock went back"), "the edit stands on its writer");
        assert_eq!(text(&b).as_deref(), Some("edited after the clock went back"), "and on the second machine");
        assert_eq!(a.travelling(), b.travelling());
    }
}

fn write_again(c: &mut Copy, make: fn(&str) -> Batch) {
    act(c, 10, make("a note"));
    let deleted = delete(c, &note_key("n1"));
    act(c, 20, deleted);
    act(c, 30, make("written again"));
    assert_eq!(text(c).as_deref(), Some("written again"));
    assert_eq!(
        mark(c),
        Some(DeleteMark {
            at: Moment(20),
            by_stamp: true
        })
    );
}

fn erase(c: &mut Copy, key: &RowKey) {
    let (_, begin) = core_memory::erase_begin(&c.view(), &c.cx(40), key).unwrap();
    act(c, 40, begin);
    let purge = core_memory::purge(&c.view(), &c.cx(41), key).unwrap();
    act(c, 41, purge);
}

#[track_caller]
fn assert_erased(c: &Copy) {
    let mark_here = core_memory::mark_of(&c.view(), &note_key("n1"));
    assert!(matches!(mark_here, Some(core_memory::Mark::Erased { .. })));
    assert_eq!((text(c), mark(c)), (None, None));
}

#[test]
fn a_rows_erase_takes_its_delete_mark_with_it_on_the_writer_and_on_a_peer() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    write_again(&mut a, put);
    exchange(&v, &a, &mut b);
    assert_eq!((text(&b), mark(&b)), (text(&a), mark(&a)));
    erase(&mut a, &note_key("n1"));
    assert_erased(&a);
    exchange(&v, &a, &mut b);
    assert_erased(&b);
    b.take(&v, a.me, &mark_unit("a", 20, true)).unwrap();
    assert_erased(&b);
}

#[test]
fn a_fresh_state_that_holds_a_rows_erase_takes_its_delete_mark_with_it() {
    let v = Vault::of(&["a", "c"]);
    let (mut a, mut c) = (Copy::new("a", true, false), Copy::new("c", true, false));
    write_again(&mut a, put);
    write_again(&mut c, put);
    erase(&mut a, &note_key("n1"));
    let mut fresh = units_for_peer(&a.view(), &v.machines, &v.full(c.me), None);
    fresh.push(mark_unit("a", 20, true));
    c.replace_from(a.me, &fresh, 50);
    assert_erased(&c);
}

#[test]
fn an_image_that_holds_a_rows_erase_takes_the_delete_mark_held_here_with_it() {
    use crate::copies::{ImageForm, KeyCustody, RestoreFacts, restore_over_live, seal_image};
    let (mut a, mut z) = (Copy::new("a", true, true), Copy::new("z", true, true));
    write_again(&mut a, put);
    write_again(&mut z, put);
    erase(&mut a, &note_key("n1"));
    let crate::unit::Unit::DeleteMark(late) = mark_unit("a", 20, true) else {
        unreachable!()
    };
    let mut mark = late.mark;
    mark.stamp = a.stamp(42);
    a.seed([(late.key, mark)]);

    let key = core_secret::FileKey::generate();
    let image = seal_image(
        &a.view(),
        ImageForm::Backup,
        &a.declared_kinds(),
        &key,
        None,
        Moment(43),
    )
    .unwrap();
    let facts = RestoreFacts {
        kinds: &z.declared_kinds(),
        custody: &KeyCustody::default(),
        now: Moment(50),
        by: crate::tests::id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    let restored = restore_over_live(&z.view(), &image, &key, &facts).unwrap();
    z.handle.apply(restored.into_change(&z.stamp(50))).unwrap();
    assert_erased(&z);
}

#[test]
fn an_erase_that_reaches_a_derived_row_takes_that_rows_delete_mark_on_both_machines() {
    let v = Vault::of(&["a", "b"]);
    let source = note_key("a source");
    for origin in ["a", "b"] {
        let mut a = Copy::new("a", true, true);
        let mut b = Copy::new("b", true, true);
        let row = Draft::of(
            source.clone(),
            crate::tests::NOTE,
            world("w1"),
            &"the source",
        );
        act(&mut a, 5, Batch::new().put(row));
        exchange(&v, &a, &mut b);
        write_again(if origin == "a" { &mut a } else { &mut b }, put_derived);
        erase(&mut a, &source);
        exchange(&v, &a, &mut b);
        for c in [&a, &b] {
            assert_eq!((text(c), mark(c)), (None, None), "derived on {origin}");
        }
    }
}
