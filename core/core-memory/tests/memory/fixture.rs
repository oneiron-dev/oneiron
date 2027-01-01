use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Register};
use core_memory::index::{Embedder, VectorFill};
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_memory::*;
use core_rows::memory::Query;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{
    Batch, Change, DocumentForm, KindDecl, Op, ReaderRule, RowKey, Shape, Stamp,
};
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
        let stamp = Self::stamp(cx);
        self.handle
            .apply(Change::from_batch(batch, &stamp))
            .expect("the batch applies");
    }
    pub fn stamp(cx: &WriteContext) -> Stamp {
        Stamp {
            who: cx.writer.id,
            when: cx.at,
            basis: id("act"),
            machine: id("machine"),
        }
    }
}

pub(super) fn whole() -> Place {
    Place::whole_world(id("world"))
}
pub(super) fn human(at: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("alder"),
            class: WriterClass::Human,
        },
        at: Moment(at),
    }
}
pub(super) fn record_kind() -> KindDecl {
    kind(KIND_RECORD)
}
pub(super) fn page_kind() -> KindDecl {
    text_kind(Name::new("test.page"))
}
pub(super) fn indexed_page_kind() -> KindDecl {
    let mut kind = page_kind();
    kind.indexed.vector = true;
    kind
}
pub(super) fn note_kind() -> KindDecl {
    text_kind(Name::new("test.note"))
}

pub(super) fn card_kind() -> KindDecl {
    KindDecl::new(Name::new("test.card"), Name::new("test.card"), Shape::Table)
        .read_by(ReaderRule::ReadersOfSources)
}
pub(super) fn page(origin: &str, document: Option<&str>, from: Vec<RowKey>) -> NewEntity {
    NewEntity {
        origin: origin.as_bytes().to_vec(),
        place: whole(),
        label: "field notes".into(),
        fields: BTreeMap::new(),
        level: 0,
        document: document.map(str::to_string),
        source: Source::UserStated,
        written_from: from,
    }
}
pub(super) fn word(r: Result<impl Sized, core_base::register::Refusal>) -> Name {
    r.err().expect("the move is refused").word
}
pub(super) fn everyone() -> ScopeValue {
    reader(vec![Sight {
        place: whole(),
        window: Window::ALWAYS,
        floor: level::RESTRICTED,
    }])
}
pub(super) fn agent(at: u64) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: id("dreamer"),
            class: WriterClass::Agent,
        },
        at: Moment(at),
    }
}
pub(super) fn sight(place: Place, from: Option<u64>, until: Option<u64>) -> Sight {
    Sight {
        place,
        window: Window {
            from: from.map(Moment),
            until: until.map(Moment),
        },
        floor: 9,
    }
}
pub(super) fn reader(sights: Vec<Sight>) -> ScopeValue {
    ScopeValue {
        reader: id("reader"),
        at: Moment(1000),
        sights,
    }
}
pub(super) fn sees(places: &[Place]) -> ScopeValue {
    reader(places.iter().map(|p| sight(*p, None, None)).collect())
}
pub(super) fn kind(name: Name) -> KindDecl {
    kinds()
        .into_iter()
        .find(|k| k.name == name)
        .expect("a kind of Memory")
}
fn text_kind(name: Name) -> KindDecl {
    let mut k = KindDecl::new(
        name,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    k.indexed.words = true;
    k
}
pub(super) fn register(kinds: Vec<KindDecl>) -> Register<KindDecl> {
    let mut b = core_base::register::RegisterBuilder::new("kind");
    for k in kinds {
        b.declare(
            &Name::parse(k.name.first_segment()).unwrap(),
            k.name.clone(),
            k,
        )
        .expect("a kind declared once");
    }
    b.close()
}

pub(super) fn memory_kinds() -> Register<KindDecl> {
    register(kinds().into_iter().chain([note_kind()]).collect())
}
pub(super) fn new_record(place: Place, text: &str, from: Vec<RowKey>, origin: &str) -> NewRecord {
    NewRecord {
        place,
        text: text.into(),
        fields: Default::default(),
        source: Source::Observed,
        level: 0,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    }
}
pub(super) fn stated(place: Place, text: &str, origin: &str) -> NewRecord {
    NewRecord {
        source: Source::UserStated,
        ..new_record(place, text, vec![], origin)
    }
}
pub(super) fn record(v: &mut Vault, at: u64, text: &str, origin: &str) -> RowKey {
    v.put(&human(at), stated(whole(), text, origin))
}

pub(super) fn record_at(
    v: &mut Vault,
    cx: &WriteContext,
    place: Place,
    text: &str,
    sources: Vec<RowKey>,
    origin: &str,
) -> RowKey {
    v.put(cx, new_record(place, text, sources, origin))
}

impl Vault {
    pub fn word_rows(
        &self,
        reader: &ScopeValue,
        word: &str,
        table: Option<Name>,
        limit: usize,
    ) -> Vec<RowKey> {
        let view = self.view();
        let q = Query {
            words: Some(word.into()),
            tables: table.into_iter().collect(),
            limit,
            ..Default::default()
        };
        let hits = index::search(&view, reader, &q);
        let seen = plain_search(&view, reader, &q);
        assert!(
            seen.iter().map(|entry| &entry.hit).eq(&hits),
            "plain and indexed results for {word:?}"
        );
        hits.into_iter().map(|hit| hit.row).collect()
    }
    pub fn open_page(&mut self, at: u64, new: NewEntity) -> EntityId {
        let cx = human(at);
        let (entity, batch) =
            put_entity_with_document(&self.view(), &|_| true, &page_kind(), &cx, new).unwrap();
        self.apply(&cx, batch);
        entity
    }
    pub fn put(&mut self, cx: &WriteContext, new: NewRecord) -> RowKey {
        let (id, batch) = put_record(&self.view(), &record_kind(), cx, new).unwrap();
        self.apply(cx, batch);
        record_key(id)
    }
    pub fn drain_vectors(&mut self, at: u64, embedder: &dyn Embedder) -> (usize, usize) {
        let (mut filled, mut kept) = (0, 0);
        for m in self.store.markers(&index::WORK_VECTOR) {
            let mut change = match index::vector_fill(&self.view(), &m.key, embedder) {
                VectorFill::Filled(b) => {
                    filled += 1;
                    Change::from_batch(b, &Vault::stamp(&human(at)))
                }
                VectorFill::NothingOwed => Change::default(),
                VectorFill::NoAnswer => {
                    kept += 1;
                    continue;
                }
            };
            change.ops.push(Op::Clear {
                work: m.work.clone(),
                key: m.key.clone(),
                token: m.token,
            });
            self.handle.apply(change).expect("a fill applies");
        }
        (filled, kept)
    }
    pub fn tick(&mut self, at: u64) {
        self.drain_vectors(at, &Letters);
        for m in self.store.markers(&index::WORK_INDEX_OWED) {
            let row = index::decode_row_key(&m.key).expect("the marker names a row");
            let mut change = Change::from_batch(
                index_arrived(&self.view(), &row, &memory_kinds()),
                &Vault::stamp(&human(at)),
            );
            change.ops.push(Op::Clear {
                work: m.work.clone(),
                key: m.key.clone(),
                token: m.token,
            });
            self.handle.apply(change).expect("the owed entries apply");
        }
    }
}

pub(super) struct Letters;
impl Embedder for Letters {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        let mut v = vec![0f32; 6];
        for c in text.chars() {
            match c {
                'a'..='e' => v[(c as u8 - b'a') as usize] += 1.0,
                _ => v[5] += 0.1,
            }
        }
        Some(v)
    }
}

pub(super) fn entity(v: &mut Vault, cx: &WriteContext, place: Place, label: &str) -> EntityId {
    let eid = entity_id(&note_kind().name, format!("act-1/{label}").as_bytes());
    let b = put_entity(
        &v.view(),
        &note_kind(),
        cx,
        eid,
        place,
        &EntityBody::new(note_kind().name, label),
        &[],
    )
    .unwrap();
    v.apply(cx, b);
    eid
}
pub(super) fn sourced_claim(
    subject: EntityId,
    predicate: &'static str,
    value: &str,
    source: Source,
    stake: Stake,
    origin: &str,
) -> NewClaim {
    NewClaim {
        subject,
        predicate: Name::new(predicate),
        value: value.into(),
        holds: Window::ALWAYS,
        place: whole(),
        source,
        stake,
        level: 0,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    }
}

pub(super) fn new_claim(
    subject: EntityId,
    predicate: &'static str,
    value: &str,
    origin: &str,
) -> NewClaim {
    sourced_claim(
        subject,
        predicate,
        value,
        Source::UserStated,
        Stake::Ordinary,
        origin,
    )
}
pub(super) fn claim(v: &mut Vault, cx: &WriteContext, new: NewClaim) -> (ClaimId, RowKey) {
    let subject = new.subject;
    let (cid, b) = state_claim(&v.view(), &kind(KIND_CLAIM), cx, new).expect("the claim is stated");
    v.apply(cx, b);
    (cid, claim_key(subject, cid))
}
pub(super) fn erase_fully(v: &mut Vault, key: &RowKey, at: u64) {
    let (_, b) = erase_begin(&v.view(), &human(at), key).unwrap();
    v.apply(&human(at), b);
    let b = purge(&v.view(), &human(at + 1), key).unwrap();
    v.apply(&human(at + 1), b);
}

pub(super) fn fact_kind() -> KindDecl {
    KindDecl::new(
        Name::new("test.fact"),
        core_rows::memory::TABLE_CLAIM,
        Shape::Claim,
    )
}
