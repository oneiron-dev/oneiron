//! The moves a pack's body asks beyond a record (`core_memory::body_moves`), through a store in
//! memory, as the Gate would apply the batches: each batch holds exactly the rows the design gives
//! it, and nothing of a row the body's reader is not shown.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::INDEX_PREFIX;
use core_memory::shapes::{KIND_RECORD, TABLE_DOCUMENT, TABLE_LINEAGE};
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{Query, TABLE_CLAIM, TABLE_RECORD};
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{Batch, Change, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape, Stamp, View, Want};
use core_scope::reader::Sources;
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
    let new = NewRecord { place: whole(), text: text.into(), fields: BTreeMap::new(), source: Source::UserStated, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() };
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

#[test]
fn a_body_puts_an_entity_with_its_document_in_one_batch_that_holds_exactly_its_rows() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let all = |_: &RowKey| true;
    let (eid, batch) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(20), page("act-2/1", Some("the heron stands"), vec![source.clone()])).expect("the entity is put");
    let ekey = entity_key(eid);
    let put = puts(&batch);
    let tables: Vec<&str> = put.keys().map(String::as_str).collect();
    assert_eq!(tables, ["index", TABLE_DOCUMENT.as_str(), TABLE_ENTITY.as_str(), TABLE_LINEAGE.as_str()], "the entity, one edit, their lineage and the index entries; no other table");
    assert_eq!((put[TABLE_ENTITY.as_str()], put[TABLE_DOCUMENT.as_str()], put[TABLE_LINEAGE.as_str()]), (1, 1, 2), "one entity, one edit, a lineage row for each");
    assert!(!batch.wants.iter().any(|want| matches!(want, Want::Delete(_))), "a first write deletes nothing");
    v.apply(&human(20), batch);
    assert_eq!(eid, entity_id(&page_kind().name, b"act-2/1"), "the id is made from the kind and the origin");
    assert_eq!(document_text(&v.view(), eid), "the heron stands");
    assert_eq!(lineage_of(&v.view(), &ekey).expect("its lineage").written_from.into_iter().collect::<Vec<_>>(), [source.clone()]);
    let found = plain_search(&v.view(), &everyone(), &Query { words: Some("stands".into()), limit: 5, ..Query::default() });
    assert_eq!(found.iter().map(|f| f.hit.row.clone()).collect::<Vec<_>>(), [ekey.clone()], "the entity is found by a word of the document written with it");

    // A later write gives the document as it now reads: one more edit; the same text again writes no edit.
    let (_, again) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(30), page("act-2/1", Some("the heron flew"), vec![])).expect("the entity is rewritten");
    assert_eq!(puts(&again)[TABLE_DOCUMENT.as_str()], 1);
    v.apply(&human(30), again);
    assert_eq!(document_text(&v.view(), eid), "the heron flew");
    let (_, same) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(40), page("act-2/1", Some("the heron flew"), vec![])).expect("the same text again");
    assert!(!puts(&same).contains_key(TABLE_DOCUMENT.as_str()), "a document that already reads so gets no edit");

    // A document for a kind that declares none, and an id made from the content, are refused.
    let bare = KindDecl::new(Name::new("test.thing"), TABLE_ENTITY, Shape::Entity { document: None });
    assert_eq!(word(put_entity_with_document(&v.view(), &all, &bare, &human(50), page("act-3/1", Some("words"), vec![]))), w::WRONG_SHAPE);
    assert_eq!(word(put_entity_with_document(&v.view(), &all, &page_kind(), &human(50), page("field notes", None, vec![]))), w::ID_FROM_CONTENT);
}

#[test]
fn a_body_s_move_takes_no_source_no_subject_and_no_entity_its_reader_is_not_shown() {
    let mut v = Vault::new();
    let shown_source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let hidden = record(&mut v, 11, "the keeper's own diary", "act-1/2");
    let never_there = record_key(record_id(&KIND_RECORD, b"act-1/never"));
    let all = |_: &RowKey| true;
    let (subject, b) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(20), page("act-2/1", None, vec![])).expect("the subject");
    v.apply(&human(20), b);
    let (hidden_entity, b) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(21), page("act-2/2", None, vec![])).expect("an entity the reader will not be shown");
    v.apply(&human(21), b);

    // The reader of this body is shown everything but the diary and the second entity.
    let (hidden_key, hidden_entity_key) = (hidden.clone(), entity_key(hidden_entity));
    let shown = move |key: &RowKey| *key != hidden_key && *key != hidden_entity_key && *key != never_there;
    let view = v.view();
    for unshown in [hidden.clone(), record_key(record_id(&KIND_RECORD, b"act-1/never"))] {
        let from = vec![shown_source.clone(), unshown.clone()];
        assert_eq!(word(put_entity_with_document(&view, &shown, &page_kind(), &human(30), page("act-3/1", None, from.clone()))), w::SOURCE_NOT_SHOWN);
        assert_eq!(word(state_claim_from_shown(&view, &shown, &claim_kind(), &human(30), claim(subject, from.clone(), "act-3/2"))), w::SOURCE_NOT_SHOWN, "withheld and never there are one answer");
        assert_eq!(word(put_table_row(&view, SideRows(&view), &shown, &card_kind(), &human(30), Draft::of(RowKey::new(card_kind().table, &b"card-1"[..]), card_kind().name, whole(), &"a card".to_string()), &from)), w::SOURCE_NOT_SHOWN);
    }
    assert_eq!(word(state_claim_from_shown(&view, &shown, &claim_kind(), &human(30), claim(hidden_entity, vec![], "act-3/3"))), w::SOURCE_NOT_SHOWN, "a subject the reader is not shown");
    assert_eq!(word(put_entity_with_document(&view, &shown, &page_kind(), &human(30), page("act-2/2", None, vec![]))), w::ROW_EXISTS, "an entity the reader is not shown is not rewritten");

    // From the source it is shown, the claim's batch holds the claim, its lineage and index entries, and names that source alone.
    let (cid, batch) = state_claim_from_shown(&view, &shown, &claim_kind(), &human(30), claim(subject, vec![shown_source.clone()], "act-3/4")).expect("the claim is stated");
    let put = puts(&batch);
    assert_eq!(put.keys().map(String::as_str).collect::<Vec<_>>(), ["index", TABLE_CLAIM.as_str(), TABLE_LINEAGE.as_str()]);
    assert_eq!((put[TABLE_CLAIM.as_str()], put[TABLE_LINEAGE.as_str()]), (1, 1));
    v.apply(&human(30), batch);
    let lineage = lineage_of(&v.view(), &claim_key(subject, cid)).expect("the claim's lineage");
    assert_eq!(lineage.sources.keys().cloned().collect::<Vec<_>>(), [shown_source], "nothing of a row the reader is not shown is in the batch");
    assert!(v.view().scan(&TABLE_RECORD, b"").len() == 2 && v.view().get(&hidden).is_some(), "and no row was touched besides");
}

#[test]
fn a_row_of_a_plain_table_names_its_sources_and_is_sealed_and_erased_with_them() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let all = |_: &RowKey| true;
    let card = RowKey::new(card_kind().table, &b"card-1"[..]);
    let draft = |text: &str| Draft::of(card.clone(), card_kind().name, whole(), &text.to_string());

    // What the move refuses: a row read by the readers of its sources that names none, and a table of Memory's.
    assert_eq!(word(put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), draft("a card"), &[])), w::NO_SOURCE_NAMED);
    let in_memory = KindDecl::new(Name::new("test.edge"), core_memory::shapes::TABLE_EDGE, Shape::Table);
    let forged = Draft::of(RowKey::new(in_memory.table.clone(), &b"k"[..]), in_memory.name.clone(), whole(), &"x".to_string());
    assert_eq!(word(put_table_row(&v.view(), SideRows(&v.view()), &all, &in_memory, &human(20), forged, &[source.clone()])), w::WRONG_SHAPE, "no row of Memory's tables is written by this move");

    let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), draft("a card"), &[source.clone()]).expect("the row is put");
    let put: Vec<RowKey> = batch.wants.iter().filter_map(|want| if let Want::Put(d) = want { Some(d.key.clone()) } else { None }).collect();
    assert_eq!(put, [card.clone(), lineage_key(&card)], "the row and its lineage, and nothing else");
    assert_eq!(batch.wants.len(), 2);
    v.apply(&human(20), batch);

    // What the Gate hands Scope's rule for this row: its band and its one proved source.
    let (band, sources) = band_and_sources(level::UNSTAMPED, &lineage_held(&v.view(), &card));
    assert_eq!(band, level::UNSTAMPED);
    assert!(matches!(&sources, Sources::Proved(named) if named.len() == 1 && named[0].shown.place == whole() && named[0].shown.written == Moment(10)));

    // The one call the Gate's view makes for a plain row: every reader the answer reaches, by the kind's rule.
    let sees = |who: &str, place: Place, floor: u8| ScopeValue { reader: id(who), at: Moment(1000), sights: vec![Sight { place, window: Window::ALWAYS, floor }] };
    let elsewhere = Place { relationship: core_rows::scope::Axis::One(id("another room")), ..whole() };
    let (owner, member, outsider) = (sees("owner", whole(), level::SEALED), sees("member", whole(), level::RESTRICTED), sees("outsider", elsewhere, level::RESTRICTED));
    let shown_to = |v: &Vault, readers: &[&ScopeValue]| plain_row_shown_to(&v.view(), &card_kind(), &card, &v.view().get(&card).expect("the card"), readers.iter().copied());
    assert!(shown_to(&v, &[&member]) && shown_to(&v, &[&owner, &member]), "whoever may read its place and its source");
    assert!(!shown_to(&v, &[&outsider]) && !shown_to(&v, &[&member, &outsider]), "one reader of the answer who may not, and it is given to none");
    let undeclared = KindDecl::new(card_kind().name, card_kind().table, Shape::Table);
    assert!(plain_row_shown_to(&v.view(), &undeclared, &card, &v.view().get(&card).unwrap(), [&outsider]), "a kind with no rule reads as before");

    // A redaction of the source seals the row: it is judged at the sealed band, which the Owner alone reaches.
    let redacted = redact(&v.view(), &record_kind(), &human(30), &source, "[redacted]".into()).expect("the source is redacted");
    v.apply(&human(30), redacted);
    assert!(shown_to(&v, &[&owner]) && !shown_to(&v, &[&member]) && !shown_to(&v, &[&owner, &member]), "sealed from everyone else, and the Owner opens it");
    assert!(!plain_row_shown_to(&v.view(), &undeclared, &card, &v.view().get(&card).unwrap(), [&member]), "also where the kind declares no rule");
    assert_eq!(band_and_sources(level::UNSTAMPED, &lineage_held(&v.view(), &card)).0, level::SEALED);
    assert_eq!(presence(&v.view(), &card), Some(PresenceState::Sealed));

    // An erase of the source reaches the row by its lineage. The row only went with it: it may be made again at its key
    // from sources that stand, and never from the erased source, whoever asks (the lead's ruling of 2 Dec 2026).
    let (statement, taken) = erase_taken(&v.view(), &human(40), &source).expect("the erase is taken");
    assert!(statement.reach.iter().any(|r| r.key == card && r.why == Reach::DerivedFrom(source.clone())));
    v.apply(&human(40), taken);
    assert!(v.view().get(&card).is_none() && v.view().get(&lineage_key(&card)).is_none(), "the row and its lineage are gone");
    assert_eq!(word(put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(50), draft("a card again"), &[source.clone()])), w::SOURCE_NOT_SHOWN);
}

/// The door a seal could slip through: a plain row is rewritten from a view taken BEFORE its source was redacted.
/// The batch expects the lineage row as it was read, so it is refused as stale and the seal stands.
#[test]
fn a_rewrite_of_a_plain_row_built_before_its_seal_is_refused_and_the_seal_stands() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let all = |_: &RowKey| true;
    let card = RowKey::new(card_kind().table, &b"card-1"[..]);
    let draft = |text: &str| Draft::of(card.clone(), card_kind().name, whole(), &text.to_string());
    let first = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), draft("a card"), &[source.clone()]).expect("the row is put");
    v.apply(&human(20), first);

    let built_before = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(30), draft("a card, rewritten"), &[source.clone()]).expect("a rewrite");
    let redacted = redact(&v.view(), &record_kind(), &human(31), &source, "[redacted]".into()).expect("the source is redacted");
    v.apply(&human(31), redacted);
    let stamp = Stamp { who: id("alder"), when: Moment(32), basis: id("act"), machine: id("machine") };
    let refused = v.handle.apply(Change::from_batch(built_before, &stamp)).expect_err("the batch is stale");
    assert_eq!(refused.word, core_rows::store::words::STALE);
    assert_eq!(presence(&v.view(), &card), Some(PresenceState::Sealed), "the seal stands");
}

/// The door a pack's body is really handed (`ScopedMemory`, as `&dyn MemoryCalls`): the reader's sealed scope
/// decides what is shown, over a WHOLE view. A source and a subject in a place the reader has no sight of refuse
/// the move, and from what the reader is shown the same call answers the batch.
#[test]
fn through_the_door_a_body_is_handed_a_source_outside_the_readers_scope_refuses_the_move() {
    use core_rows::memory::MemoryCalls;
    use core_rows::scope::Axis;
    let mut v = Vault::new();
    let all = |_: &RowKey| true;
    let room = Place { relationship: Axis::One(id("room")), ..whole() };
    let elsewhere = Place { relationship: Axis::One(id("another room")), ..whole() };
    let put_record_at = |v: &mut Vault, place: Place, origin: &str| {
        let new = NewRecord { place, text: "words".into(), fields: BTreeMap::new(), source: Source::UserStated, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() };
        let (rid, b) = put_record(&v.view(), &record_kind(), &human(10), new).expect("the record is put");
        v.apply(&human(10), b);
        record_key(rid)
    };
    let (in_room, outside) = (put_record_at(&mut v, room, "act-1/1"), put_record_at(&mut v, elsewhere, "act-1/2"));
    let page_at = |place: Place, origin: &str, from: Vec<RowKey>| NewEntity { place, ..page(origin, Some("a page"), from) };
    let (subject_outside, b) = put_entity_with_document(&v.view(), &all, &page_kind(), &human(11), page_at(elsewhere, "act-2/1", vec![])).expect("an entity elsewhere");
    v.apply(&human(11), b);

    let scope = ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: room, window: Window::ALWAYS, floor: level::RESTRICTED }] };
    let view = v.view();
    let memory = core_memory::narrowed::ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(scope), SideRows(&view), Name::new("test"));
    let door: &dyn MemoryCalls = &memory;
    assert_eq!(word(door.put_entity(&view, &page_kind(), &human(20), page_at(room, "act-3/1", vec![in_room.clone(), outside.clone()]))), w::SOURCE_NOT_SHOWN);
    assert_eq!(word(door.state_claim(&view, &claim_kind(), &human(20), NewClaim { place: room, ..claim(subject_outside, vec![], "act-3/2") })), w::SOURCE_NOT_SHOWN);
    let card = Draft::of(RowKey::new(card_kind().table, &b"card-9"[..]), card_kind().name, room, &"a card".to_string());
    assert_eq!(word(door.put_table_row(&view, &card_kind(), &human(20), card.clone(), std::slice::from_ref(&outside))), w::SOURCE_NOT_SHOWN);

    let (eid, batch) = door.put_entity(&view, &page_kind(), &human(20), page_at(room, "act-3/1", vec![in_room.clone()])).expect("from the source in the room");
    v.apply(&human(20), batch);
    let batch = door.put_table_row(&v.view(), &card_kind(), &human(21), card, std::slice::from_ref(&in_room)).expect("a card from the source in the room");
    v.apply(&human(21), batch);
    let (_, batch) = door.state_claim(&v.view(), &claim_kind(), &human(22), NewClaim { place: room, ..claim(eid, vec![in_room], "act-3/3") }).expect("a claim about the entity it is shown");
    v.apply(&human(22), batch);
}

/// One batch, one commit: an entity, its document and claims about it. A body does not know the entity's id
/// before the put, so the move sets each claim's subject.
#[test]
fn a_body_puts_an_entity_and_claims_about_it_in_one_batch_and_one_commit() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let hidden = record(&mut v, 11, "the keeper's own diary", "act-1/2");
    let hidden_key = hidden.clone();
    let shown = move |key: &RowKey| *key != hidden_key;
    let any_subject = entity_id(&page_kind().name, b"not the entity");
    let claim_kind = claim_kind();
    let claims = |origins: [&str; 2], from: &RowKey| vec![(&claim_kind, claim(any_subject, vec![from.clone()], origins[0])), (&claim_kind, claim(any_subject, vec![], origins[1]))];

    let refused = put_entity_with_claims(&v.view(), &shown, &page_kind(), &human(20), page("act-2/1", Some("the heron stands"), vec![]), claims(["act-2/2", "act-2/3"], &hidden));
    assert_eq!(word(refused), w::SOURCE_NOT_SHOWN, "one claim names a source the reader is not shown: nothing of the batch is answered");
    let twice = put_entity_with_claims(&v.view(), &shown, &page_kind(), &human(20), page("act-2/1", None, vec![]), claims(["act-2/2", "act-2/2"], &source));
    assert_eq!(word(twice), w::ROW_EXISTS, "two claims of one id in one batch");

    let (eid, stated, batch) = put_entity_with_claims(&v.view(), &shown, &page_kind(), &human(20), page("act-2/1", Some("the heron stands"), vec![]), claims(["act-2/2", "act-2/3"], &source)).expect("the entity and its claims");
    let put = puts(&batch);
    assert_eq!(put.keys().map(String::as_str).collect::<Vec<_>>(), ["index", TABLE_CLAIM.as_str(), TABLE_DOCUMENT.as_str(), TABLE_ENTITY.as_str(), TABLE_LINEAGE.as_str()]);
    assert_eq!((put[TABLE_ENTITY.as_str()], put[TABLE_DOCUMENT.as_str()], put[TABLE_CLAIM.as_str()], put[TABLE_LINEAGE.as_str()]), (1, 1, 2, 1), "one lineage row: of the claim that names a source");
    v.apply(&human(20), batch);
    assert_eq!(stated.len(), 2);
    for cid in &stated {
        let row = v.view().get(&claim_key(eid, *cid)).expect("the claim stands under the entity's key");
        assert_eq!(row.read::<ClaimBody>().expect("a claim").subject, eid, "its subject is the entity put with it");
    }
    assert_eq!(believed_about(&v.view(), &everyone(), eid, Moment(500)).len(), 2, "both are believed about the entity, read through the scoped read");
}

/// The same door for an entity of a kind that indexes nothing (no index row guards the batch): a rewrite built
/// before a source of the entity was redacted is refused as stale, and the seal stands.
#[test]
fn a_rewrite_of_an_entity_built_before_its_seal_is_refused_and_the_seal_stands() {
    let mut v = Vault::new();
    let source = record(&mut v, 10, "a heron stood at the north pond", "act-1/1");
    let all = |_: &RowKey| true;
    let bare = KindDecl::new(Name::new("test.thing"), TABLE_ENTITY, Shape::Entity { document: None });
    let (eid, first) = put_entity_with_document(&v.view(), &all, &bare, &human(20), page("act-2/1", None, vec![source.clone()])).expect("the entity is put");
    v.apply(&human(20), first);

    let (_, built_before) = put_entity_with_document(&v.view(), &all, &bare, &human(30), NewEntity { label: "field notes, renamed".into(), ..page("act-2/1", None, vec![]) }).expect("a rewrite");
    let redacted = redact(&v.view(), &record_kind(), &human(31), &source, "[redacted]".into()).expect("the source is redacted");
    v.apply(&human(31), redacted);
    let stamp = Stamp { who: id("alder"), when: Moment(32), basis: id("act"), machine: id("machine") };
    let refused = v.handle.apply(Change::from_batch(built_before, &stamp)).expect_err("the batch is stale");
    assert_eq!(refused.word, core_rows::store::words::STALE);
    assert_eq!(presence(&v.view(), &entity_key(eid)), Some(PresenceState::Sealed), "the seal stands");
}
