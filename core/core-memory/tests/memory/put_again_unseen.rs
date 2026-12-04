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

/// The door (reading of run 1, HIGH and LOW): the "adds nothing" answer leaves the old lineage where it stands, so it
/// is answered only where the row stands at the draft's own place. A card put again at another project, or at a key
/// where only a bare delete's lineage is left, by an act not shown one source, is refused with the one word, and the
/// row and its lineage never sit at two places.
#[test]
fn a_row_put_again_elsewhere_or_after_a_bare_delete_by_an_act_not_shown_a_source_is_refused_with_the_one_word() {
    let mut v = Vault::new();
    let (seen, unseen) = (record(&mut v, 1, "a reply shown", "act-1/a"), record(&mut v, 2, "a reply withheld", "act-1/b"));
    v.apply(&human(10), put(&v, 10, &|_| true, &[seen.clone(), unseen.clone()]).expect("the card, from both"));
    let not_unseen = |key: &RowKey| *key != unseen;
    let project = core_rows::scope::Place { project: core_rows::scope::Axis::One(super::body_moves::id("another project")), ..whole() };
    let view = v.view();
    let elsewhere = Draft::of(card(11).key, card_kind().name, project, &"numbers at 11".to_string());
    assert_eq!(word(put_table_row(&view, SideRows(&view), &not_unseen, &card_kind(), &human(11), elsewhere, std::slice::from_ref(&seen))), w::NOT_SHOWN);
    v.apply(&human(12), Batch::new().delete(card(12).key));
    assert_eq!(word(put(&v, 13, &not_unseen, std::slice::from_ref(&seen))), w::NOT_SHOWN, "no row stands: the dead lineage is no row's");
}

/// The promise (reading of run 1, MED): the unseen source is SAVED AGAIN, and the history written again from it, so
/// the history now carries a later reading of it. The card written again from the history by an act not shown that
/// source is made: the source is read again by its key at a band no lower, and the lineage written is this act's own
/// reading, with no byte of the old one; the source's erase still takes the card.
#[test]
fn a_row_written_again_after_its_unseen_source_was_saved_again_keeps_it_with_the_act_s_own_reading() {
    let mut v = Vault::new();
    let page = super::body_moves::page_kind();
    let (file_id, history_id) = (entity_id(&page.name, b"act-1/f"), entity_id(&page.name, b"act-1/h"));
    let (file, history) = (shapes::entity_key(file_id), shapes::entity_key(history_id));
    let write = |v: &mut Vault, at: u64, subject: EntityId, from: &[RowKey]| {
        let batch = put_entity(&v.view(), &page, &human(at), subject, whole(), &EntityBody::new(page.name.clone(), &format!("words at {at}")), from).expect("the entity");
        v.apply(&human(at), batch);
    };
    write(&mut v, 1, file_id, &[]);
    write(&mut v, 2, history_id, std::slice::from_ref(&file));
    v.apply(&human(10), put(&v, 10, &|_| true, std::slice::from_ref(&history)).expect("the card, from the history"));
    write(&mut v, 20, file_id, &[]);
    write(&mut v, 21, history_id, std::slice::from_ref(&file));
    let not_the_file = |key: &RowKey| *key != file;
    let again = put(&v, 22, &not_the_file, std::slice::from_ref(&history)).expect("the card again, after the file was saved again");
    let read = lineage_for(&v.view(), std::slice::from_ref(&history)).expect("the history's reading");
    v.apply(&human(22), again);
    assert_eq!(lineage_of(&v.view(), &card(22).key).expect("the card's lineage").sources, read.sources, "the act's own reading, no byte of the old one");
    assert!(erase_takes(&v, &file, &card(22).key), "the erase of the source the act was not shown takes the card");
}

/// The door that stays (the band of a source read again): the unseen source is saved again at a LOWER band and a new
/// history written from it; the card written again from that history by an act not shown the source would keep the
/// old, higher band as its floor, a byte of the old lineage in the batch. It is refused with the one word.
#[test]
fn a_row_written_again_from_an_unseen_source_read_at_a_lower_band_is_refused_with_the_one_word() {
    let mut v = Vault::new();
    let page = super::body_moves::page_kind();
    let ids = |origin: &[u8]| entity_id(&page.name, origin);
    let write = |v: &mut Vault, at: u64, subject: EntityId, level: u8, from: &[RowKey]| {
        let body = EntityBody { level, ..EntityBody::new(page.name.clone(), &format!("words at {at}")) };
        let batch = put_entity(&v.view(), &page, &human(at), subject, whole(), &body, from).expect("the entity");
        v.apply(&human(at), batch);
    };
    let (file, first, second) = (ids(b"act-1/f"), ids(b"act-1/h1"), ids(b"act-1/h2"));
    write(&mut v, 1, file, 2, &[]);
    write(&mut v, 2, first, 2, &[shapes::entity_key(file)]);
    v.apply(&human(10), put(&v, 10, &|_| true, &[shapes::entity_key(first)]).expect("the card, from the first history"));
    write(&mut v, 20, file, 0, &[]);
    write(&mut v, 21, second, 0, &[shapes::entity_key(file)]);
    let not_the_file = |key: &RowKey| *key != shapes::entity_key(file);
    assert_eq!(word(put(&v, 22, &not_the_file, &[shapes::entity_key(second)])), w::NOT_SHOWN);
    assert!(erase_takes(&v, &shapes::entity_key(file), &card(10).key), "the old lineage stands");
}

/// The door's sentence on an ARCHIVED source (reading of run 2, MED): the Gate shows no archived row, so an archived
/// source is as any source not shown. A card written from two rows, one of them archived since, is written again from
/// the other: the write is made (never refused for the archive alone), the batch names the archived row nowhere, and
/// its erase still takes the card.
#[test]
fn a_row_written_again_while_one_of_its_sources_is_archived_keeps_that_source_and_its_erase_takes_the_row() {
    let mut v = Vault::new();
    let (seen, kept) = (record(&mut v, 1, "a reply shown", "act-1/a"), record(&mut v, 2, "a reply archived", "act-1/b"));
    v.apply(&human(10), put(&v, 10, &|_| true, &[seen.clone(), kept.clone()]).expect("the card, from both"));
    v.apply(&human(11), archive(&v.view(), &human(11), &kept).expect("the archive"));
    let view = v.view();
    let not_archived = |key: &RowKey| !is_archived(&view, key);
    let again = put(&v, 12, &not_archived, std::slice::from_ref(&seen)).expect("the card again, while the source is archived");
    assert!(!names(&again, &kept), "the batch names the archived row nowhere: {again:?}");
    v.apply(&human(12), again);
    assert_eq!(v.view().get(&card(12).key).map(|row| row.body), Some(card(12).body), "the card holds the new numbers");
    assert!(erase_takes(&v, &kept, &card(12).key), "the erase of the archived source takes the card");
}

/// The join half of the door's sentence on an ARCHIVED source (reading of run 3, LOW): a card written from a history
/// that carries an imported file as its own source, the file archived since, is written again from the same history.
/// The write is made, the lineage keeps the archived file as the history carries it, and its erase takes the card.
#[test]
fn a_row_written_again_from_a_source_that_carries_an_archived_row_keeps_it_and_its_erase_takes_the_row() {
    let mut v = Vault::new();
    let file = record(&mut v, 1, "the imported file", "act-1/f");
    let history = record_from(&mut v, 2, &file);
    v.apply(&human(10), put(&v, 10, &|_| true, std::slice::from_ref(&history)).expect("the card, from the history"));
    v.apply(&human(11), archive(&v.view(), &human(11), &file).expect("the archive"));
    let view = v.view();
    let not_archived = |key: &RowKey| !is_archived(&view, key);
    let again = put(&v, 12, &not_archived, std::slice::from_ref(&history)).expect("the card again, from the same history");
    v.apply(&human(12), again);
    assert_eq!(v.view().get(&card(12).key).map(|row| row.body), Some(card(12).body), "the card holds the new numbers");
    let lineage = lineage_of(&v.view(), &card(12).key).expect("the card's lineage");
    assert!(lineage.sources.contains_key(&file), "the archived file stays a source of the card: {lineage:?}");
    assert!(erase_takes(&v, &file, &card(12).key), "the erase of the archived file takes the card");
}
