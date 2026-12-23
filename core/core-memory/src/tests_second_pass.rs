//! Tests of the second pass that need what is private to the crate: the reading of ME-7 that is
//! not built (TRIAL[memory-9]), reached through the one switch's parameter.

use crate::lineage::{DerivedOnErase, Reach, erase_statement_by};
use crate::moves::erase_begin_by;
use crate::shapes::{KIND_RECORD, Source, WriteContext, Writer, WriterClass, record_key};
use crate::{NewRecord, kinds, presence, purge, put_record, read_row};
use crate::life::PresenceState;
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::{Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, RowKey, Stamp, View};
use core_store::{Store, WriteHandle};

const P: Purpose = Purpose::new("test.memory.inside");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn cx(at: u64, class: WriterClass) -> WriteContext {
    WriteContext { writer: Writer { id: id("w"), class }, at: Moment(at) }
}
fn apply(handle: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("w"), when: Moment(at), basis: id("act"), machine: id("m") };
    handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
fn put(store: &Store, handle: &mut WriteHandle, at: u64, text: &str, from: Vec<RowKey>, origin: &str) -> RowKey {
    let kind = kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("Memory's record kind");
    let new = NewRecord {
        place: Place::whole_world(id("world")),
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let class = if at == 10 { WriterClass::Human } else { WriterClass::Agent };
    let (rid, batch) = put_record(&store.snapshot(), &kind, &cx(at, class), new).expect("the record is put");
    apply(handle, at, batch);
    record_key(rid)
}

#[test]
fn memory_9_the_other_reading_a_row_derived_before_the_erase_keeps_what_it_had() {
    let (store, mut handle) = Store::open_in_memory();
    let r = put(&store, &mut handle, 10, "the source", vec![], "act-10/1");
    let d = put(&store, &mut handle, 11, "a summary of it", vec![r.clone()], "act-11/1");
    let statement = erase_statement_by(&store.snapshot(), &r, DerivedOnErase::KeepsWhatItHad);
    assert!(statement.reach.iter().all(|x| x.why == Reach::Asked || x.key != d), "the derived row is not in the reach");
    let (_, begin) = erase_begin_by(&store.snapshot(), &cx(20, WriterClass::Human), &r, DerivedOnErase::KeepsWhatItHad).unwrap();
    apply(&mut handle, 20, begin);
    let purged = purge(&store.snapshot(), &cx(21, WriterClass::Human), &r).unwrap();
    apply(&mut handle, 21, purged);
    let view = store.snapshot();
    assert!(view.get(&r).is_none(), "the source is gone");
    assert_eq!(presence(&view, &d), Some(PresenceState::Shown), "the derived row stays");
    let reader = ScopeValue {
        reader: id("reader"),
        at: Moment(1000),
        sights: vec![Sight { place: Place::whole_world(id("world")), window: Window::ALWAYS, floor: 9 }],
    };
    assert!(read_row(&view, &reader, &d).is_some(), "read by the source's marks it copied at its write");
    // A row born after the erase is sealed under either reading (ME-7, first half).
    let late = put(&store, &mut handle, 30, "born after", vec![r.clone()], "act-30/1");
    assert_eq!(presence(&store.snapshot(), &late), Some(PresenceState::Sealed));
}
