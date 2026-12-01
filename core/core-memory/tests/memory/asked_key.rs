//! The key a delete or an erase is ASKED for (the core audit of 2 Dec 2026, memory finding 1): a row of Memory's
//! content tables or of a declared kind's plain table, never one of Memory's side rows. A side row goes with its
//! row; asked for by its own key it would leave the row behind: a derived row without its sources, an erased row
//! without its mark.

use super::body_moves::{Vault, human, id, record, record_kind, whole, word};
use super::erased_with::{declared, register, vault as declared_vault};
use core_memory::words as w;
use core_memory::*;
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{RowKey, View};
use core_scope::{ScopeValue, Sight};
use std::collections::{BTreeMap, BTreeSet};

fn record_at(v: &mut Vault, at: u64, text: &str, level: u8, from: Vec<RowKey>, origin: &str) -> RowKey {
    let new = NewRecord { place: whole(), text: text.into(), fields: BTreeMap::new(), source: Source::UserStated, level, written_from: from, origin: origin.as_bytes().to_vec() };
    let (rid, b) = put_record(&v.view(), &record_kind(), &human(at), new).expect("the record is put");
    v.apply(&human(at), b);
    record_key(rid)
}

/// A reader of the whole world up to the band "private".
fn up_to_private() -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::PRIVATE }] }
}

/// The promise "a floor only grows: no write, rebuild, merge, sync or erase takes a source off it" at the door of a
/// delete: a member who wrote a derived row cannot take its sources off it by deleting its lineage row.
#[test]
fn a_delete_of_a_lineage_row_is_refused_and_the_derived_row_keeps_its_sources() {
    let mut v = Vault::new();
    let in_force = register(declared());
    let s = record_at(&mut v, 10, "the restricted source", level::RESTRICTED, vec![], "act-1/s");
    let d = record_at(&mut v, 20, "a summary of it", level::PUBLIC, vec![s.clone()], "act-2/d");
    assert!(read_row(&v.view(), &up_to_private(), &d).is_none(), "the derived row is withheld by its source's band");

    for refused in [
        delete_with(&v.view(), &in_force, &human(30), &lineage_key(&d), DeleteCause::Asked).map(|_| ()),
        delete(&v.view(), &human(30), &lineage_key(&d), DeleteCause::Asked).map(|_| ()),
        erase_taken_with(&v.view(), &in_force, &human(30), &lineage_key(&d)).map(|_| ()),
        erase_taken(&v.view(), &human(30), &lineage_key(&d)).map(|_| ()),
        erase_begin(&v.view(), &human(30), &lineage_key(&d)).map(|_| ()),
    ] {
        assert_eq!(word(refused), w::NO_SUCH_ROW, "a lineage row is no row a delete or an erase is asked for");
    }
    assert_eq!(lineage_of(&v.view(), &d).expect("the lineage stands").written_from, BTreeSet::from([s.clone()]));
    assert!(read_row(&v.view(), &up_to_private(), &d).is_none(), "and its reader is still judged by the source");
    assert!(erase_statement(&v.view(), &s).keys().contains(&d), "an erase of the source still reaches the derived row");
}

/// The promise "an erase mark absorbs every other state; its mark is kept for good" (RP-3) at the door of a
/// delete: whoever may delete cannot lift what an erase wrote.
#[test]
fn a_delete_of_an_erase_mark_is_refused_and_the_erased_row_stays_out() {
    let mut v = Vault::new();
    let in_force = register(declared());
    let r = record(&mut v, 10, "words that were erased", "act-1/r");
    let (_, erase) = erase_taken_with(&v.view(), &in_force, &human(20), &r).expect("the erase is taken");
    v.apply(&human(20), erase);
    let mark = mark_key_of(&r);
    assert!(v.view().get(&mark).is_some(), "the erase left its mark");

    assert_eq!(word(delete_with(&v.view(), &in_force, &human(30), &mark, DeleteCause::Asked)), w::NO_SUCH_ROW);
    assert_eq!(word(erase_taken_with(&v.view(), &in_force, &human(30), &mark)), w::NO_SUCH_ROW);
    assert!(v.view().get(&mark).is_some(), "the mark stands");
    assert_eq!(word(admit_way_in(&v.view(), &r, WayIn::Arrival)), w::ROW_ERASED, "and the erased row is never made again");
}

/// The door stays open for what it is for: a row of a plain table that a kind in force declares is deleted and
/// erased by its key; a row of a table no kind in force declares is not.
#[test]
fn a_row_of_a_declared_plain_table_is_still_deleted_and_erased_by_its_key() {
    let (mut v, rows, _, _) = declared_vault();
    let in_force = register(declared());
    let (statement, batch) = delete_with(&v.view(), &in_force, &human(30), &rows.other_voiceprint, DeleteCause::Asked).expect("a pack's row is deleted");
    assert_eq!(statement.keys(), [rows.other_voiceprint.clone()]);
    v.apply(&human(30), batch);
    assert!(v.view().get(&rows.other_voiceprint).is_none());
    let (_, batch) = erase_taken_with(&v.view(), &in_force, &human(40), &rows.voiceprint).expect("a pack's row is erased");
    v.apply(&human(40), batch);
    assert!(v.view().get(&rows.voiceprint).is_none());

    let undeclared = register(kinds());
    assert_eq!(word(delete_with(&v.view(), &undeclared, &human(50), &rows.badge_by_lineage, DeleteCause::Asked)), w::NO_SUCH_ROW, "no kind in force declares the table");
}
