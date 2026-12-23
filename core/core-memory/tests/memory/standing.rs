//! What stands for a reader: a belief at an instant, a sealed row that is archived, and a row built on a source
//! whose own lineage does not read. Through a store in memory, as the Gate would apply the batches.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::shapes::{KIND_RECORD};
use core_memory::*;
use core_rows::memory::KIND_LINEAGE;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{Batch, Change, Draft, KindDecl, RowKey, Stamp};
use core_scope::{ScopeValue, Sight};
use core_store::{Snapshot, Store, WriteHandle};

fn id(s: &str) -> Id {
    Id::of(Purpose::new("test.memory.standing"), &[s.as_bytes()])
}
fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) }
}
fn reader(at: u64, floor: u8) -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(at), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }
}
fn kind(name: Name) -> KindDecl {
    kinds().into_iter().find(|k| k.name == name).expect("a kind of Memory")
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn apply(&mut self, cx: &WriteContext, batch: Batch) {
        let stamp = Stamp { who: cx.writer.id, when: cx.at, basis: id("act"), machine: id("machine") };
        self.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
    }
    fn record(&mut self, at: u64, text: &str, from: Vec<RowKey>) -> RowKey {
        let new = NewRecord {
            place: whole(),
            text: text.into(),
            fields: Default::default(),
            source: Source::Observed,
            level: 0,
            written_from: from,
            origin: format!("act-{at}/1").into_bytes(),
            occurred: None,
        };
        let (record, batch) = put_record(&self.view(), &kind(KIND_RECORD), &human(at), new).expect("the record is put");
        self.apply(&human(at), batch);
        record_key(record)
    }
}

/// ME8: a row written from a source whose own lineage does not read has unproved sources, and admits no one.
#[test]
fn a_row_built_on_a_source_whose_lineage_does_not_read_admits_no_one() {
    let mut v = Vault::new();
    let ground = v.record(10, "ground truth", Vec::new());
    let middle = v.record(11, "made of ground truth", vec![ground]);
    let unreadable = Draft { key: lineage_key(&middle), kind: KIND_LINEAGE, place: whole(), body: vec![0xff; 3], readers: None };
    v.apply(&human(12), Batch::new().put(unreadable));
    let last = v.record(13, "made of the middle row", vec![middle.clone()]);
    let lineage = lineage_of(&v.view(), &last).expect("the last row has a lineage");
    assert_eq!(lineage.sources.get(&middle), Some(&SourceMark::Unknown), "the source whose lineage does not read is held as unknown");
    let owner = reader(1000, level::SEALED);
    assert!(read_row(&v.view(), &owner, &last).is_none() && read_row(&v.view(), &owner, &middle).is_none(), "unproved: not even the Owner reads either row");
}
