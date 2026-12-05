//! A Record of a pack's kind written FROM a row the same batch puts (need CAL-N4: a calendar keeps an event's text as
//! a Record, put in one batch with the event): the record lands with a lineage that reads the event as the batch
//! writes it, so the readers of the event read it and an erase of the event finds it by that lineage.

use super::body_moves::{Vault, card_kind, human, whole, word};
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::TABLE_RECORD;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use std::collections::BTreeMap;

fn kept_text_kind() -> KindDecl {
    KindDecl::new(Name::new("test.kept_text"), TABLE_RECORD, Shape::Record)
}
fn own(kind: &Name) -> bool {
    kind.is_under(&Name::new("test"))
}
fn kept_text(from: &RowKey) -> NewRecord {
    NewRecord { place: whole(), text: "the event's own words".into(), fields: BTreeMap::new(), source: Source::Observed, level: 0, written_from: vec![from.clone()], origin: b"import-1/kept".to_vec() }
}

/// The promise: the event and its kept text land in ONE batch, the record's lineage reads the event as that batch
/// writes it, and the rows written from the event name the record. The door: a record whose source the batch does
/// not put and the reader is not shown is refused `memory.source_not_shown`.
#[test]
fn a_record_lands_in_the_batch_that_puts_its_source_and_reads_it_as_written() {
    let mut v = Vault::new();
    let view = v.view();
    let event = RowKey::new(card_kind().table, b"event-1".to_vec());
    let batch = Batch::new().put(Draft::of(event.clone(), card_kind().name, whole(), &"an event".to_string()));
    let stands = |key: &RowKey| view.get(key).is_some();
    let sees = |_: &Place, _: Moment, _: u8| true;
    let (rid, beside) = put_record_in_batch(&view, SideRows(&view), &stands, &sees, &own, &kept_text_kind(), &human(20), kept_text(&event), &batch).expect("the kept text is put beside its event");
    v.apply(&human(20), batch.and(beside));
    let (view, record) = (v.view(), record_key(rid));
    let lineage = lineage_of(&view, &record).expect("the record's lineage landed with it");
    assert_eq!(lineage.sources.get(&event), Some(&SourceMark::Seen { place: whole(), written: Moment(20), level: level::UNSTAMPED }), "the event as the batch wrote it");
    assert_eq!(rows_written_from(SideRows(&view), &|_| true, &own, &event), [record], "an erase of the event finds the record by its lineage");

    let elsewhere = RowKey::new(card_kind().table, b"event-2".to_vec());
    let none = |_: &RowKey| false;
    let refused = put_record_in_batch(&view, SideRows(&view), &none, &sees, &own, &kept_text_kind(), &human(21), NewRecord { origin: b"import-2/kept".to_vec(), ..kept_text(&elsewhere) }, &Batch::new());
    assert_eq!(word(refused), w::SOURCE_NOT_SHOWN, "a source neither put by the batch nor shown");
}
