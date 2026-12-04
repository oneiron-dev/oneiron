//! Need LANE-N2: rows of a pack's own kinds that are ABOUT a project (a family's seats and arms, an arm's claims and
//! reviews) go with the erase of that project's row, and who reads them is unchanged. The erase-only bind
//! (`bind_goes_with`, need TASK-ABOUT-READ) binds an Entity and a Record of the pack's own kind alike: an erase of the
//! family reaches the arm bound to it, and from the arm the rows bound to the arm.

use super::body_moves::{Vault, human, page, page_kind, whole};
use core_base::register::Name;
use core_memory::*;
use core_rows::memory::TABLE_RECORD;
use core_rows::store::{KindDecl, RowKey, Shape, View};
use std::collections::BTreeMap;

fn record_of_the_pack(v: &mut Vault, at: u64, origin: &str) -> RowKey {
    let kind = KindDecl::new(Name::new("test.seat"), TABLE_RECORD, Shape::Record);
    let new = NewRecord { place: whole(), text: "a seat".into(), fields: BTreeMap::new(), source: Source::UserStated, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() };
    let (id, batch) = put_record(&v.view(), &kind, &human(at), new).expect("the record");
    v.apply(&human(at), batch);
    record_key(id)
}
fn entity_of_the_pack(v: &mut Vault, at: u64, origin: &str) -> RowKey {
    let (id, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(at), page(origin, None, vec![])).expect("the entity");
    v.apply(&human(at), batch);
    entity_key(id)
}

/// The promise: a family (the project's row), an arm and a seat bound to it, a claim and a review bound to the arm;
/// the erase of the family takes all four, and none of them has a source (no reader narrowed). The door: a row of
/// another pack's kind is not bound.
#[test]
fn an_erase_of_a_project_reaches_the_packs_rows_bound_to_it_and_to_them() {
    let mut v = Vault::new();
    let (family, other) = (entity_of_the_pack(&mut v, 1, "act-1/family"), entity_of_the_pack(&mut v, 1, "act-1/other"));
    let (arm, claim) = (entity_of_the_pack(&mut v, 2, "act-2/arm"), entity_of_the_pack(&mut v, 2, "act-2/claim"));
    let (seat, review) = (record_of_the_pack(&mut v, 3, "act-3/seat"), record_of_the_pack(&mut v, 3, "act-3/review"));
    let own = |kind: &Name| kind.is_under(&Name::new("test"));
    for (row, project) in [(&arm, &family), (&seat, &family), (&claim, &arm), (&review, &arm)] {
        let batch = bind_goes_with(SideRows(&v.view()), &|_| true, &own, row, std::slice::from_ref(project)).expect("the bind");
        v.apply(&human(4), batch);
        assert_eq!(sources_of(SideRows(&v.view()), &|_| true, row), None, "no source: who reads the row is unchanged");
    }
    let theirs = |kind: &Name| kind.is_under(&Name::new("other"));
    assert_eq!(bind_goes_with(SideRows(&v.view()), &|_| true, &theirs, &seat, std::slice::from_ref(&family)).err().map(|r| r.word), Some(words::NOT_SHOWN), "a row of another pack's kind");

    let (statement, batch) = erase_taken(&v.view(), &human(5), &family).expect("the erase of the family");
    for row in [&arm, &seat, &claim, &review] {
        assert!(statement.keys().contains(row), "the erase reaches {row:?}");
    }
    v.apply(&human(5), batch);
    let view = v.view();
    assert!([&arm, &seat, &claim, &review].iter().all(|row| view.get(row).is_none()), "each went with the family");
    assert!(view.get(&other).is_some(), "a row bound to nothing stays");
}
