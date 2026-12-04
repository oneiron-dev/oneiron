//! Need HEALTH-PUT-AGAIN: a plain row written AGAIN by an act that is not shown every source of its old lineage. Such
//! a source stays on the row, so its erase still takes the row, and the batch the body is answered with holds no byte
//! of it that the act did not read itself. A body shown every source replaces them, as `put_again_sources` proves.

use super::body_moves::{Vault, card_kind, human, record, record_kind, whole, word};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{NewRecord, Source};
use core_rows::store::{Batch, Draft, RowKey, View, Want};
use std::collections::{BTreeMap, BTreeSet};

fn card(at: u64) -> Draft {
    Draft::of(RowKey::new(card_kind().table, b"a summary".to_vec()), card_kind().name, whole(), &format!("numbers at {at}"))
}
fn put(v: &Vault, at: u64, shown: &dyn Fn(&RowKey) -> bool, from: &[RowKey]) -> Result<Batch, core_base::register::Refusal> {
    let view = v.view();
    put_table_row(&view, SideRows(&view), shown, &card_kind(), &human(at), card(at), from)
}
/// A record written from `from`: its lineage carries `from` as a source of its own.
fn record_from(v: &mut Vault, at: u64, from: &RowKey) -> RowKey {
    let new = NewRecord { place: whole(), text: "an imported history".into(), fields: BTreeMap::new(), source: Source::UserStated, level: 0, written_from: vec![from.clone()], origin: b"act-2/h".to_vec() };
    let (rid, b) = put_record(&v.view(), &record_kind(), &human(at), new).expect("the history");
    v.apply(&human(at), b);
    shapes::record_key(rid)
}
/// Whether any step of the batch names `key`: at it, or with its bytes inside a row's body.
fn names(batch: &Batch, key: &RowKey) -> bool {
    batch.wants.iter().any(|want| match want {
        Want::Put(d) => d.key == *key || d.body.windows(key.key.len()).any(|bytes| bytes == key.key.as_slice()),
        Want::Delete(k) => k == key,
        Want::Owe { .. } => false,
    })
}
fn erase_takes(v: &Vault, source: &RowKey, row: &RowKey) -> bool {
    erase_taken(&v.view(), &human(90), source).expect("the erase").0.keys().contains(row)
}

/// The promise: a card written from a history, whose own source (the imported file's row) the act is not shown, is
/// written again from that history. The history carries its source exactly as the card's old lineage holds it, so
/// the write is made, its batch names only what the act read, and the erase of the unseen source still takes the card.
#[test]
fn a_row_written_again_from_a_source_that_carries_one_the_act_is_not_shown_keeps_it_and_its_erase_takes_the_row() {
    let mut v = Vault::new();
    let file = record(&mut v, 1, "the imported file", "act-1/f");
    let history = record_from(&mut v, 2, &file);
    v.apply(&human(10), put(&v, 10, &|_| true, std::slice::from_ref(&history)).expect("the card, from the history"));
    let not_the_file = |key: &RowKey| *key != file;
    let again = put(&v, 11, &not_the_file, std::slice::from_ref(&history)).expect("the card again, from the same history");
    let read = lineage_for(&v.view(), std::slice::from_ref(&history)).expect("the history's reading");
    v.apply(&human(11), again);
    let drafted: BTreeSet<RowKey> = lineage_of(&v.view(), &card(11).key).expect("the card's lineage").sources.into_keys().collect();
    assert_eq!(drafted, read.sources.keys().cloned().collect(), "the lineage written names what the act read, and nothing else");
    assert!(erase_takes(&v, &file, &card(11).key), "the erase of the source the act was not shown takes the card");
}

/// The promise: a card written from two rows is written again from one of them by an act not shown the other. The
/// lineage is left as it stands (the write adds nothing to it), so the batch names the unseen row nowhere, and its
/// erase still takes the card.
#[test]
fn a_row_written_again_from_fewer_sources_by_an_act_not_shown_the_rest_leaves_its_lineage_and_their_erase_takes_it() {
    let mut v = Vault::new();
    let (seen, unseen) = (record(&mut v, 1, "a reply shown", "act-1/a"), record(&mut v, 2, "a reply withheld", "act-1/b"));
    v.apply(&human(10), put(&v, 10, &|_| true, &[seen.clone(), unseen.clone()]).expect("the card, from both"));
    let again = put(&v, 11, &|key: &RowKey| *key != unseen, std::slice::from_ref(&seen)).expect("the card again, from the one shown");
    assert!(!names(&again, &unseen), "the batch names the unseen row nowhere: {again:?}");
    assert!(!again.wants.iter().any(|want| matches!(want, Want::Put(d) if d.key == lineage_key(&card(11).key))), "the lineage stands unwritten");
    v.apply(&human(11), again);
    assert_eq!(v.view().get(&card(11).key).map(|row| row.body), Some(card(11).body), "the card holds the new numbers");
    assert!(erase_takes(&v, &unseen, &card(11).key), "the erase of the row the act was not shown takes the card");
}

/// The door that stays: a write again that names a NEW source beside an old one the act is not shown would have to
/// hand the body the unseen reading; it is refused with the one word, as before, and the old lineage stands.
#[test]
fn a_row_written_again_with_a_new_source_beside_an_old_one_the_act_is_not_shown_is_refused_with_the_one_word() {
    let mut v = Vault::new();
    let (seen, unseen, new) = (record(&mut v, 1, "a reply shown", "act-1/a"), record(&mut v, 2, "a reply withheld", "act-1/b"), record(&mut v, 3, "a new reply", "act-1/c"));
    v.apply(&human(10), put(&v, 10, &|_| true, &[seen.clone(), unseen.clone()]).expect("the card, from both"));
    assert_eq!(word(put(&v, 11, &|key: &RowKey| *key != unseen, &[seen.clone(), new])), w::NOT_SHOWN);
    assert!(erase_takes(&v, &unseen, &card(10).key));
}
