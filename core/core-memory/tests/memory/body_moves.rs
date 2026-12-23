//! The moves a pack's body asks beyond a record (`core_memory::body_moves`), through a store in
//! memory, as the Gate would apply the batches: each batch holds exactly the rows the design gives
//! it, and nothing of a row the body's reader is not shown.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::INDEX_PREFIX;
use core_memory::shapes::{KIND_RECORD};
use core_memory::*;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{Batch, Change, DocumentForm, KindDecl, ReaderRule, RowKey, Shape, Stamp, View, Want};
use core_scope::{ScopeValue, Sight};
use core_store::{Snapshot, Store, WriteHandle};
use std::collections::BTreeMap;

const P: Purpose = Purpose::new("test.memory.body_moves");
pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

pub(super) struct Vault {
    pub store: Store,
    pub handle: WriteHandle,
}

impl Vault {
    pub fn new() -> Vault {
        let (store, handle) = Store::open_in_memory();
        Vault { store, handle }
    }
    pub fn view(&self) -> Snapshot {
        self.store.snapshot()
    }
    pub fn apply(&mut self, cx: &WriteContext, batch: Batch) {
        let stamp = Stamp { who: cx.writer.id, when: cx.at, basis: id("act"), machine: id("machine") };
        self.handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
    }
}

pub(super) fn whole() -> Place {
    Place::whole_world(id("world"))
}
pub(super) fn human(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("alder"), class: WriterClass::Human }, at: Moment(at) }
}
pub(super) fn record_kind() -> KindDecl {
    kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("Memory's record kind")
}
fn claim_kind() -> KindDecl {
    kinds().into_iter().find(|k| k.name == Name::new("memory.claim")).expect("Memory's claim kind")
}
/// A pack's kind of entity with a text document, indexed by its words.
pub(super) fn page_kind() -> KindDecl {
    let mut k = KindDecl::new(Name::new("test.page"), TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    k.indexed.words = true;
    k
}
/// A pack's plain table, read by the readers of the rows it names as sources.
pub(super) fn card_kind() -> KindDecl {
    KindDecl::new(Name::new("test.card"), Name::new("test.card"), Shape::Table).read_by(ReaderRule::ReadersOfSources)
}
pub(super) fn record(v: &mut Vault, at: u64, text: &str, origin: &str) -> RowKey {
    let new = NewRecord {
        place: whole(),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: 0,
        written_from: vec![],
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, b) = put_record(&v.view(), &record_kind(), &human(at), new).expect("the record is put");
    v.apply(&human(at), b);
    record_key(rid)
}
pub(super) fn page(origin: &str, document: Option<&str>, from: Vec<RowKey>) -> NewEntity {
    NewEntity { origin: origin.as_bytes().to_vec(), place: whole(), label: "field notes".into(), fields: BTreeMap::new(), level: 0, document: document.map(str::to_string), source: Source::UserStated, written_from: from }
}
fn claim(subject: EntityId, from: Vec<RowKey>, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.seen_at"), value: "the north pond".into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: from, origin: origin.as_bytes().to_vec() }
}
/// The tables a batch puts rows into, with how many, the index's tables counted as one.
fn puts(batch: &Batch) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for want in &batch.wants {
        if let Want::Put(d) = want {
            let table = if d.key.table.is_under(&INDEX_PREFIX) { "index".to_string() } else { d.key.table.to_string() };
            *out.entry(table).or_insert(0) += 1;
        }
    }
    out
}
pub(super) fn word(r: Result<impl Sized, core_base::register::Refusal>) -> Name {
    r.err().expect("the move is refused").word
}
pub(super) fn everyone() -> ScopeValue {
    ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::RESTRICTED }] }
}
