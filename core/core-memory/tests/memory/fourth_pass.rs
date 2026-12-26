//! Arriving redactions (replica-23), through a store in memory. The Gate applies the batches;
//! arriving marks are made by hand, as another machine's Replica would send them.

use core_base::fingerprint::{Id, Purpose};
use core_memory::shapes::{KIND_RECORD, KIND_REDACTION_MARK};
use core_memory::*;
use core_base::register::Name;
use core_rows::scope::{Moment, Place, Window};
use core_scope::{ScopeValue, Sight};
use core_rows::store::{Batch, Change, KindDecl, Row, RowKey, Stamp};
use core_store::{Snapshot, Store, WriteHandle};

const P: Purpose = Purpose::new("test.memory.fourth");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

struct Vault {
    store: Store,
    handle: WriteHandle,
}

fn stamp(at: Moment) -> Stamp {
    Stamp { who: id("writer-a"), when: at, basis: id("act"), machine: id("this") }
}

impl Vault {
    fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    fn apply(&mut self, at: u64, batch: Batch) {
        self.handle.apply(Change::from_batch(batch, &stamp(Moment(at)))).expect("the batch applies");
    }
}

fn whole() -> Place {
    Place::whole_world(id("world"))
}
fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("writer-a"), class: WriterClass::Human }, at: Moment(at) }
}
fn agent(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("dreamer"), class: WriterClass::Agent }, at: Moment(at) }
}
fn kind(name: Name) -> KindDecl {
    kinds().into_iter().find(|k| k.name == name).expect("a kind of Memory")
}
fn record(v: &mut Vault, cx: &WriteContext, place: Place, text: &str, from: Vec<RowKey>, origin: &str) -> RowKey {
    let new = NewRecord {
        place,
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, b) = put_record(&v.view(), &kind(KIND_RECORD), cx, new).expect("the record is put");
    v.apply(cx.at.0, b);
    record_key(rid)
}
fn arriving(marked: &RowKey, kind: Name, mark: &Mark, at: u64) -> (RowKey, Row) {
    let sender = Stamp { who: id("a"), when: Moment(at), basis: id("a-act"), machine: id("a") };
    let row = Row { kind, place: whole(), stamp: sender, body: core_memory::stored::bytes(mark), readers: None };
    (mark_key_of(marked), row)
}
fn sees_all() -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: 9 }] }
}

// ---------------------------------------------------------------------------------------------
// Item 2: a redaction that arrives (replica-23; R5; ME-13)
// ---------------------------------------------------------------------------------------------

// A locally derived summary must not keep unredacted words after the source redaction arrives.
#[test]
fn a_redaction_that_arrives_seals_what_was_derived_here() {
    use std::collections::BTreeSet;
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo of alder", vec![], "act-10/1");
    let d = record(&mut v, &agent(11), whole(), "a summary quoting alder", vec![r.clone()], "act-11/1");
    let d2 = record(&mut v, &agent(12), whole(), "a digest quoting alder again", vec![d.clone()], "act-12/1");
    let (mk, mrow) = arriving(&r, KIND_REDACTION_MARK, &Mark::Redacted { at: Moment(20) }, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    assert_eq!(a.sealed.iter().collect::<BTreeSet<_>>(), BTreeSet::from([&d, &d2]), "derived here is sealed by the arrival, at any depth");
    v.apply(21, a.batch);
    let view = v.view();
    for k in [&d, &d2] {
        assert_eq!(presence(&view, k), Some(PresenceState::Sealed), "sealed in the commit that lands the redaction");
        assert!(read_row(&view, &sees_all(), k).is_none(), "read by no one: {k:?}");
    }
}

fn arriving_redaction(marked: &RowKey, at: u64) -> (RowKey, Row) {
    arriving(marked, core_memory::shapes::KIND_REDACTION_MARK, &Mark::Redacted { at: Moment(at) }, at)
}

// Guards against an erased or deleted row returning when a weaker mark replaces its mark.
#[test]
fn an_arriving_redaction_never_weakens_a_delete_or_erase_mark() {
    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let b = delete(&v.view(), &human(12), &r, DeleteCause::Asked).unwrap();
    v.apply(12, b);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Deleted { .. })), "the delete mark stands first");
    let (mk, mrow) = arriving_redaction(&r, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    v.apply(21, a.batch);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Deleted { .. })), "a redaction never weakens a delete");

    let mut v = Vault::new();
    let r = record(&mut v, &human(10), whole(), "the memo", vec![], "act-10/1");
    let (_, b) = erase_taken(&v.view(), &human(12), &r).unwrap();
    v.apply(12, b);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Erased { .. })), "the erase mark stands first");
    let (mk, mrow) = arriving_redaction(&r, 20);
    let a = redaction_arrived(&v.view(), &mk, &mrow, MarkLanding::InBatch).unwrap();
    v.apply(21, a.batch);
    assert!(matches!(mark_of(&v.view(), &r), Some(Mark::Erased { .. })), "a redaction never weakens an erase");

}
