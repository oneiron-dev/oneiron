//! What a delete that travels reaches at the commit door (`deletes_that_travel`): on its writer exactly what its
//! mark takes out on a peer (the row's side rows too), no second mark beside Memory's own delete, the stamp of a
//! write over a row that stands, and a kind not known here kept out for good (ported from the kept replica line:
//! fo-replica-29, 30, 32, 47); and a row's erase, which takes the row's delete mark with it.

use crate::DeleteMark;
use crate::delete_order_tests::{act, delete, exchange, mark, mark_unit, put, text};
use crate::behind::{move_copy, take_replacement, units_for_peer};
use crate::holding::Carriage;
use crate::life::{BehindMove, BehindState};
use crate::tests::{Copy, Vault, mid, note_key, note_unit, world};
use core_memory::{Lineage, SourceMark, lineage_key, mark_key_of};
use core_rows::memory::KIND_LINEAGE;
use core_rows::scope::Moment;
use core_rows::store::{Draft, Row, RowKey, View};

fn lineage_here(c: &Copy) -> Option<Row> {
    c.view().get(&lineage_key(&note_key("n1")))
}

/// The note with a lineage beside it, as Memory's move for a derived row of a pack's own table writes both.
fn put_derived(text: &str) -> core_rows::store::Batch {
    let source = note_key("a source");
    let lineage = Lineage { written_from: [source.clone()].into(), sources: [(source, SourceMark::Unknown)].into(), ..Lineage::default() };
    put(text).put(Draft::of(lineage_key(&note_key("n1")), KIND_LINEAGE, world("w1"), &lineage))
}

/// One removal for both sides: the writer of a delete that travels keeps no lineage of the row, as the
/// peer that took the mark keeps none; written again on either machine, the row and what stands beside
/// it are the same on both.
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
        let deletes_of_the_note = door.batch.wants.iter().filter(|w| matches!(w, core_rows::store::Want::Delete(k) if *k == note)).count();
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

/// Memory's own delete of a pack's row is whole: it writes Memory's mark and takes the side rows out itself, so the
/// commit door joins no mark of Replica's to it and no second removal of the lineage.
#[test]
fn memorys_own_delete_of_a_packs_row_gets_no_second_mark_and_no_second_removal() {
    use core_rows::store::Want;
    let mut a = Copy::new("a", true, true);
    let note = note_key("n1");
    act(&mut a, 10, put_derived("a note"));
    let gone = core_memory::delete(&a.view(), &a.cx(20), &note, core_memory::DeleteCause::Asked).expect("Memory deletes the pack's row");
    let door = crate::deletes_that_travel(&a.view(), &a.kinds, gone.clone(), Moment(20)).expect("the batch passes");
    assert_eq!(door.batch, gone, "the door adds nothing to Memory's own delete");
    let deletes = |key: &RowKey| door.batch.wants.iter().filter(|w| matches!(w, Want::Delete(k) if k == key)).count();
    assert_eq!((deletes(&note), deletes(&lineage_key(&note))), (1, 1), "one delete of the row and one of its lineage");
    act(&mut a, 20, gone);
    assert!(text(&a).is_none() && lineage_here(&a).is_none() && mark(&a).is_none(), "the row and its lineage are gone, under Memory's mark alone");
    assert!(a.view().get(&mark_key_of(&note)).is_some(), "Memory's mark stands");
}

/// A clock that went back loses no acknowledged edit: a write over a row joined by its later stamp is
/// stamped past the row it replaces, with a delete mark at the key or with none.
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

/// The order of a kind this machine does not know is not guessed: on a machine that knows the kind as a record,
/// two contents under its key are not ordered by their stamps, so the mark keeps the key out for good.
#[test]
fn the_delete_of_a_row_whose_kind_is_not_known_here_keeps_its_key_out_for_good() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", false, false);
    a.take(&v, mid("b"), &note_unit("b", 10, "n1", "a note")).expect("a row of a kind not known here lands untouched");
    let gone = delete(&a, &note_key("n1"));
    act(&mut a, 20, gone);
    assert_eq!(mark(&a), Some(DeleteMark { at: Moment(20), by_stamp: false }), "no order by stamps for a kind not known here");
}

/// A marker is erased with its row's erase: a row written again after a delete that travelled, then erased, leaves
/// no delete mark on its writer nor on a peer (the mark would keep the row's key where no erase reaches it), and a
/// delete mark that comes later from a machine that has not seen the erase does not land beside it.
#[test]
fn a_rows_erase_takes_its_delete_mark_with_it_on_the_writer_and_on_a_peer() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let note = note_key("n1");
    act(&mut a, 10, put("a note"));
    let gone = delete(&a, &note);
    act(&mut a, 20, gone);
    act(&mut a, 30, put("written again"));
    exchange(&v, &a, &mut b);
    assert!(mark(&a).is_some() && mark(&b).is_some() && text(&b).is_some(), "the row written again stands beside its delete mark on both");

    let (_, first) = core_memory::erase_begin(&a.view(), &a.cx(40), &note).expect("the erase begins");
    act(&mut a, 40, first);
    let purge = core_memory::purge(&a.view(), &a.cx(41), &note).expect("the purge");
    act(&mut a, 41, purge);
    assert!(matches!(core_memory::mark_of(&a.view(), &note), Some(core_memory::Mark::Erased { .. })), "the erase stands on its writer");
    assert_eq!(mark(&a), None, "and took the delete mark with it there");
    exchange(&v, &a, &mut b);
    assert!(text(&b).is_none() && matches!(core_memory::mark_of(&b.view(), &note), Some(core_memory::Mark::Erased { .. })), "the erase reached the peer");
    assert_eq!(mark(&b), None, "and took the delete mark with it there too");

    b.take(&v, mid("a"), &mark_unit("a", 20, true)).expect("a late delete mark is taken in as nothing, not refused");
    assert_eq!(mark(&b), None, "a late delete mark does not land beside the erase");
}

/// The same by a bulk way in: a machine behind an erase that holds a row written again after a delete, with its
/// delete mark, takes a fresh state that holds the row's erase; the erase takes the delete mark with it, and a delete
/// mark of the fresh state is not landed beside the erase.
#[test]
fn a_fresh_state_that_holds_a_rows_erase_takes_its_delete_mark_with_it() {
    let v = Vault::of(&["a", "c"]);
    let history = |c: &mut Copy| {
        act(c, 10, put("a note"));
        let gone = delete(c, &note_key("n1"));
        act(c, 20, gone);
        act(c, 30, put("written again"));
    };
    let (mut a, mut c) = (Copy::new("a", true, false), Copy::new("c", true, false));
    history(&mut a);
    history(&mut c);
    let note = note_key("n1");
    let (_, first) = core_memory::erase_begin(&a.view(), &a.cx(40), &note).expect("the erase begins");
    act(&mut a, 40, first);
    let purge = core_memory::purge(&a.view(), &a.cx(41), &note).expect("the purge");
    act(&mut a, 41, purge);
    let mut fresh = units_for_peer(&a.view(), &v.machines, &v.full(c.me), None);
    fresh.push(mark_unit("a", 20, true));
    assert!(mark(&c).is_some(), "c holds the delete mark beside the row written again");
    for (at, by, to) in [(42, BehindMove::Fill, BehindState::Behind), (43, BehindMove::FallBehindErase, BehindState::BehindErase)] {
        let moved = move_copy(&c.view(), mid("a"), by, to, None).expect("the copy falls behind an erase");
        c.write(at, moved);
    }
    let taken = take_replacement(&c.view(), mid("a"), &Carriage::whole_vault(), &fresh, &std::collections::BTreeSet::new()).expect("a fresh state");
    let stamp = c.stamp(50);
    c.handle.apply(taken.into_change(&stamp)).expect("the fresh state lands");
    assert!(text(&c).is_none() && matches!(core_memory::mark_of(&c.view(), &note), Some(core_memory::Mark::Erased { .. })), "the erase landed");
    assert_eq!(mark(&c), None, "and took the delete mark with it; the fresh state's delete mark did not land beside it");
}

/// The same by an image restored over a live vault: the image holds the row's erase (and, written after it, a delete
/// mark of the row); the vault holds the row written again after a delete, with its delete mark. The erase lands, the
/// delete mark held here goes with it, and the image's delete mark does not land beside the erase.
#[test]
fn an_image_that_holds_a_rows_erase_takes_the_delete_mark_held_here_with_it() {
    use crate::copies::{ImageForm, KeyCustody, RestoreFacts, restore_over_live, seal_image};
    let history = |c: &mut Copy| {
        act(c, 10, put("a note"));
        let gone = delete(c, &note_key("n1"));
        act(c, 20, gone);
        act(c, 30, put("written again"));
    };
    let kinds_of = |c: &Copy| -> Vec<core_rows::store::KindDecl> { c.kinds.iter().map(|d| d.what.clone()).collect() };
    let (mut a, mut z) = (Copy::new("a", true, true), Copy::new("z", true, true));
    history(&mut a);
    history(&mut z);
    let note = note_key("n1");
    let (_, first) = core_memory::erase_begin(&a.view(), &a.cx(40), &note).expect("the erase begins");
    act(&mut a, 40, first);
    let purge = core_memory::purge(&a.view(), &a.cx(41), &note).expect("the purge");
    act(&mut a, 41, purge);
    let late = crate::draft_in_form(crate::unit::mark_key_in(crate::TABLE_DELETE_MARK, &note), crate::KIND_DELETE_MARK, world("w1"), &DeleteMark { at: Moment(20), by_stamp: true });
    a.write(42, core_rows::store::Batch::new().put(late));
    let key = core_secret::FileKey::generate();
    let image = seal_image(&a.view(), ImageForm::Backup, &kinds_of(&a), &key, None, Moment(43)).expect("an image");
    assert!(mark(&z).is_some(), "z holds the delete mark beside the row written again");
    let (zkinds, custody) = (kinds_of(&z), KeyCustody::default());
    let facts = RestoreFacts { kinds: &zkinds, custody: &custody, now: Moment(50), by: crate::tests::id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = restore_over_live(&z.view(), &image, &key, &facts).expect("restores");
    let stamp = z.stamp(50);
    z.handle.apply(restored.into_change(&stamp)).expect("applies");
    assert!(text(&z).is_none() && matches!(core_memory::mark_of(&z.view(), &note), Some(core_memory::Mark::Erased { .. })), "the erase landed");
    assert_eq!(mark(&z), None, "and took the delete mark held here with it; the image's did not land beside it");
}

/// The erase of a SOURCE reaches a row derived from it (by its lineage): that row's delete mark goes too. On the
/// machine that erased (its erase marks for the rows it reaches are in the same batch), and on a machine where the row
/// was derived, deleted and written again ALONE, which the erase of the source reaches when it arrives there.
#[test]
fn an_erase_that_reaches_a_derived_row_takes_that_rows_delete_mark_on_both_machines() {
    let v = Vault::of(&["a", "b"]);
    let source = note_key("a source");
    let derived_then_written_again = |c: &mut Copy| {
        act(c, 10, put_derived("a note"));
        let gone = delete(c, &note_key("n1"));
        act(c, 20, gone);
        act(c, 30, put_derived("written again"));
    };
    let erase_source = |c: &mut Copy| {
        let (_, first) = core_memory::erase_begin(&c.view(), &c.cx(40), &source).expect("the erase begins");
        act(c, 40, first);
        let purge = core_memory::purge(&c.view(), &c.cx(41), &source).expect("the purge");
        act(c, 41, purge);
    };
    let source_row = || core_rows::store::Batch::new().put(Draft::of(source.clone(), crate::tests::NOTE, world("w1"), &"the source".to_string()));
    // On the machine that erases.
    let mut a = Copy::new("a", true, true);
    act(&mut a, 5, source_row());
    derived_then_written_again(&mut a);
    assert!(mark(&a).is_some(), "the derived row written again stands beside its delete mark");
    erase_source(&mut a);
    assert!(text(&a).is_none(), "the erase of the source reached the derived row");
    assert_eq!(mark(&a), None, "and took its delete mark");
    // On a machine where the row was derived alone: the arriving erase of the source reaches it there.
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    act(&mut a, 5, source_row());
    exchange(&v, &a, &mut b);
    derived_then_written_again(&mut b);
    assert!(mark(&b).is_some() && text(&b).is_some(), "b derived the row, deleted it and wrote it again, alone");
    erase_source(&mut a);
    exchange(&v, &a, &mut b);
    assert!(text(&b).is_none(), "the arriving erase of the source reached the row derived on b");
    assert_eq!(mark(&b), None, "and took its delete mark there");
}
