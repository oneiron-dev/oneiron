//! A row that was archived and then sealed: its restore lifts the archive mark and leaves the seal.

use core_base::fingerprint::{Id, Purpose};
use core_memory::shapes::KIND_RECORD;
use core_memory::*;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{Batch, Change, RowKey, Stamp};
use core_scope::{ScopeValue, Sight};
use core_store::{Store, WriteHandle};

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.restore_sealed"), &[s.as_bytes()])
}
fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) }
}
fn reader(floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
fn apply(handle: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("writer-a"), when: Moment(at), basis: id("act"), machine: id("machine") };
    handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}

/// The ruling "a sealed row is sealed from everyone else, and the Owner opens it" for a row that
/// was archived before it was sealed: the Owner restores it, after that the Owner reads it and no
/// one else does, the seal stands, and a second restore is refused like any restore of a row that
/// is not archived.
#[test]
fn a_row_archived_and_then_sealed_is_restored_to_sealed_and_then_the_owner_reads_it() {
    let (store, mut handle) = Store::open_in_memory();
    let kind = kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("the record kind");
    let mut record = |at: u64, text: &str, from: Vec<RowKey>| {
        let new = NewRecord { place: whole(), text: text.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: from, origin: format!("act-{at}/1").into_bytes() };
        let (record, batch) = put_record(&store.snapshot(), &kind, &human(at), new).expect("the record is put");
        apply(&mut handle, at, batch);
        record_key(record)
    };
    let source = record(10, "the source", Vec::new());
    let made = record(11, "what was made of it and put away", vec![source.clone()]);
    let batch = archive(&store.snapshot(), &human(12), &made).expect("the derived row is archived");
    apply(&mut handle, 12, batch);
    let batch = redact(&store.snapshot(), &kind, &human(13), &source, "[taken out]".into()).expect("the source is redacted");
    apply(&mut handle, 13, batch);
    let (owner, other) = (reader(level::SEALED), reader(9));
    assert_eq!(presence(&store.snapshot(), &made), Some(PresenceState::Sealed));
    assert!(read_row(&store.snapshot(), &owner, &made).is_none(), "archived: out of every read, the Owner's included");

    let batch = restore(&store.snapshot(), &made).expect("the archive mark of a sealed row is lifted");
    apply(&mut handle, 14, batch);
    let view = store.snapshot();
    assert!(!is_archived(&view, &made));
    assert_eq!(presence(&view, &made), Some(PresenceState::Sealed), "the seal stands");
    assert!(read_row(&view, &owner, &made).is_some(), "the Owner opens it");
    assert!(read_row(&view, &other, &made).is_none(), "and no one else");
    assert!(restore(&view, &made).is_err(), "a sealed row that is not archived has nothing to restore");
}

/// The Gate declares a restore undone by an archive: the archive of a sealed row puts the mark
/// back and leaves the seal, so the restore above has its inverse; a second archive is refused.
#[test]
fn the_archive_of_a_sealed_row_puts_the_mark_back_and_the_seal_stands() {
    let (store, mut handle) = Store::open_in_memory();
    let kind = kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("the record kind");
    let mut record = |at: u64, text: &str, from: Vec<RowKey>| {
        let new = NewRecord { place: whole(), text: text.into(), fields: Default::default(), source: Source::Observed, level: 0, written_from: from, origin: format!("act-{at}/1").into_bytes() };
        let (record, batch) = put_record(&store.snapshot(), &kind, &human(at), new).expect("the record is put");
        apply(&mut handle, at, batch);
        record_key(record)
    };
    let source = record(10, "the source", Vec::new());
    let made = record(11, "what was made of it", vec![source.clone()]);
    let batch = redact(&store.snapshot(), &kind, &human(12), &source, "[taken out]".into()).expect("the source is redacted");
    apply(&mut handle, 12, batch);
    assert_eq!(presence(&store.snapshot(), &made), Some(PresenceState::Sealed));
    let batch = archive(&store.snapshot(), &human(13), &made).expect("a sealed row takes the archive mark");
    apply(&mut handle, 13, batch);
    let view = store.snapshot();
    assert!(is_archived(&view, &made));
    assert_eq!(presence(&view, &made), Some(PresenceState::Sealed), "the seal stands");
    assert!(read_row(&view, &reader(level::SEALED), &made).is_none(), "archived: out of the Owner's read too");
    assert!(archive(&view, &human(14), &made).is_err(), "a second archive is refused");
}
