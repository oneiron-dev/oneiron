//! Need FOLD-OWN-ROW-DELETE: `delete_of_own_kind` (the move behind `MemoryCalls::delete_own_kind`) of a row of the
//! pack's OWN plain table written with sources takes the row AND its lineage row in one batch, and writes in Memory's
//! tables nothing but rows keyed by that row (its lineage, its mark, its index entries): rows the Gate lets a pack's
//! batch hold for a row of its own kind.

use super::body_moves::{Vault, card_kind, human, record, whole};
use super::erased_with::register;
use core_base::register::Name;
use core_memory::*;
use core_rows::store::{Draft, RowKey, View, Want};

/// The promise: after the act's batch is applied, the row and its lineage are gone and the source stands; the door:
/// every row of the batch is the row itself, its lineage, its delete mark, or an index entry of it.
#[test]
fn a_delete_of_a_packs_own_plain_row_takes_its_lineage_row_in_the_same_batch() {
    let mut v = Vault::new();
    let kinds = register(core_memory::kinds().into_iter().chain([card_kind()]).collect());
    let turn = record(&mut v, 10, "the asked turn", "act-1/turn");
    let mark = RowKey::new(card_kind().table, b"fold/1".to_vec());
    let view = v.view();
    let put = put_table_row(&view, SideRows(&view), &|_| true, &card_kind(), &human(20), Draft::of(mark.clone(), card_kind().name, whole(), &"folded".to_string()), &[turn.clone()]).expect("the mark from the turn");
    v.apply(&human(20), put);
    assert!(v.view().get(&lineage_key(&mark)).is_some(), "the mark's lineage stands");

    let own = |kind: &Name| *kind == card_kind().name;
    let view = v.view();
    let batch = delete_of_own_kind(SideRows(&view), &|_| true, &own, &kinds, &human(30), &mark).expect("the pack deletes its own row");
    for want in &batch.wants {
        let key = match want { Want::Put(d) => d.key.clone(), Want::Delete(k) => k.clone(), _ => continue };
        let of_the_row = key == mark || key == lineage_key(&mark) || key == mark_key_of(&mark) || key.key.ends_with(&postcard::to_allocvec(&mark).unwrap());
        assert!(of_the_row, "a row of the batch that is not the row's own: {key:?}");
    }
    v.apply(&human(30), batch);
    assert_eq!(v.view().get(&mark), None, "the row is gone");
    assert_eq!(v.view().get(&lineage_key(&mark)), None, "its lineage row goes with it");
    assert!(v.view().get(&turn).is_some(), "the source stands");
}
