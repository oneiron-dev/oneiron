//! The key a delete or an erase is ASKED for (the core audit of 2 Dec 2026, memory finding 1): a row of Memory's
//! content tables or of a declared kind's plain table, never one of Memory's side rows. A side row goes with its
//! row; asked for by its own key it would leave the row behind: a derived row without its sources, an erased row
//! without its mark.

use super::body_moves::{Vault, human, id, record, record_kind, whole, word};
use super::erased_with::{declared, register};
use core_memory::words as w;
use core_memory::*;
use core_base::register::Name;
use core_rows::scope::{Moment, level, Window};
use core_memory::shapes::{KIND_DELETE_MARK, KIND_ERASE_MARK, KIND_REDACTION_MARK};
use core_rows::store::{Row, RowKey, Stamp, View};
use std::collections::{BTreeMap, BTreeSet};
use core_scope::{ScopeValue, Sight};

fn record_at(v: &mut Vault, at: u64, text: &str, level: u8, from: Vec<RowKey>, origin: &str) -> RowKey {
    let new = NewRecord {
        place: whole(),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, b) = put_record(&v.view(), &record_kind(), &human(at), new).expect("the record is put");
    v.apply(&human(at), b);
    record_key(rid)
}

/// A reader of the whole world up to the band "private".
fn up_to_private() -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::PRIVATE }] }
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

/// A mark as another machine's Replica sends it: its key, and the row with the sender's stamp.
fn arriving(marked: &RowKey, kind: Name, mark: &Mark, at: u64) -> (RowKey, Row) {
    let sender = Stamp { who: id("a"), when: Moment(at), basis: id("a-act"), machine: id("a") };
    (mark_key_of(marked), Row { kind, place: whole(), stamp: sender, body: core_memory::stored::bytes(mark), readers: None })
}

/// The same promise on the way in ("no write, rebuild, merge, sync or erase takes a source off it"): a delete mark
/// or an erase mark that ARRIVES for the key of a lineage row is no mark this machine takes in, so a machine that
/// wrote one cannot take the sources off a derived row here.
#[test]
fn a_mark_that_arrives_for_a_lineage_row_is_refused_and_the_derived_row_keeps_its_sources() {
    let mut v = Vault::new();
    let in_force = register(declared());
    let s = record_at(&mut v, 10, "the restricted source", level::RESTRICTED, vec![], "act-1/s");
    let d = record_at(&mut v, 20, "a summary of it", level::PUBLIC, vec![s.clone()], "act-2/d");
    // A lineage row's key, and the key a mark of the source has: a mark for either is a mark for a side row.
    for side in [lineage_key(&d), mark_key_of(&s)] {
        let (mk, deleted) = arriving(&side, KIND_DELETE_MARK, &Mark::Deleted { at: Moment(30), by_retention: false, parts: Vec::new(), kind: None }, 30);
        let erased = Mark::Erased { at: Moment(30), case: side.clone(), stage: PresenceState::ErasedSweepOwed, detail: Some(EraseCase { reach: vec![side.clone()], ..EraseCase::default() }), kind: None };
        let (_, erased) = arriving(&side, KIND_ERASE_MARK, &erased, 30);
        let (_, redacted) = arriving(&side, KIND_REDACTION_MARK, &Mark::Redacted { at: Moment(30) }, 30);
        for landing in [MarkLanding::InBatch, MarkLanding::ByCaller] {
            assert_eq!(word(delete_arrived_with(&v.view(), &in_force, &mk, &deleted, landing)), w::NOT_A_MARK);
            assert_eq!(word(delete_arrived(&v.view(), &mk, &deleted, landing)), w::NOT_A_MARK);
            assert_eq!(word(erase_arrived_with(&v.view(), &in_force, &mk, &erased, landing)), w::NOT_A_MARK);
            assert_eq!(word(erase_arrived(&v.view(), &mk, &erased, landing)), w::NOT_A_MARK);
            assert_eq!(word(redaction_arrived(&v.view(), &mk, &redacted, landing)), w::NOT_A_MARK, "a redaction mark for a side row's key ({})", side.table);
        }
    }
    assert_eq!(lineage_of(&v.view(), &d).expect("the lineage stands").written_from, BTreeSet::from([s]));
}

// Deleting a lineage row alone would leave its row reading as ground content past its source's band.
#[test]
fn a_delete_of_a_lineage_row_is_refused_and_the_derived_row_keeps_its_sources() {
    let mut v = Vault::new();
    let in_force = register(declared());
    let s = record_at(&mut v, 10, "the restricted source", level::RESTRICTED, vec![], "act-1/s");
    let d = record_at(&mut v, 20, "a summary of it", level::PUBLIC, vec![s.clone()], "act-2/d");
    assert!(read_row(&v.view(), &up_to_private(), &d).is_none(), "the derived row is withheld by its source's band");
    for (door, refused) in [
        ("a delete", delete(&v.view(), &human(30), &lineage_key(&d), DeleteCause::Asked).map(|_| ())),
        ("a delete with kinds in force", delete_with(&v.view(), &in_force, &human(30), &lineage_key(&d), DeleteCause::Asked).map(|_| ())),
        ("an erase", erase_taken(&v.view(), &human(30), &lineage_key(&d)).map(|_| ())),
        ("an erase with kinds in force", erase_taken_with(&v.view(), &in_force, &human(30), &lineage_key(&d)).map(|_| ())),
        ("an erase begun", erase_begin(&v.view(), &human(30), &lineage_key(&d)).map(|_| ())),
    ] {
        assert_eq!(word(refused), w::NO_SUCH_ROW, "{door} asked for a lineage row by its own key");
    }
    assert_eq!(lineage_of(&v.view(), &d).expect("the lineage stands").written_from, BTreeSet::from([s.clone()]));
    assert!(read_row(&v.view(), &up_to_private(), &d).is_none(), "and its reader is still judged by the source");
    assert!(erase_statement(&v.view(), &s).keys().contains(&d), "an erase of the source still reaches the derived row");
}
