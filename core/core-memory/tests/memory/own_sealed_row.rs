//! "A sealed row is sealed from everyone else by default; the Owner of the vault opens it" (the owner's ruling of
//! 1 Dec 2026; the fan-out's need CLIP-N4): the person who WROTE a row at the sealed band reads it back, the Owner
//! opens it, and nobody else does. Only the person's own row: never another's, and never a row that its lineage
//! sealed.

use super::body_moves::{Vault, id, page, page_kind, record_kind, whole};
use core_memory::*;
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::memory::NewEntity;
use core_rows::store::RowKey;
use core_scope::reader::{Proved, reader_scope};
use core_scope::{ScopeValue, Sight};

fn person(name: &str, at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id(name), class: WriterClass::Human }, at: Moment(at) }
}
/// A member's own value: the whole home world, every moment, up to the highest band a member is given.
fn member(name: &str) -> ScopeValue {
    reader_scope(id(name), Moment(1000), Proved::Sights(&[Sight { place: whole(), window: Window::ALWAYS, floor: level::SEALED }]))
}
fn clip(v: &mut Vault, by: &WriteContext, text: &str, band: u8, from: Vec<RowKey>) -> RowKey {
    let new = NewRecord { place: whole(), text: text.into(), fields: Default::default(), source: Source::UserStated, level: band, written_from: from, origin: format!("act-{}/1", by.at.0).into_bytes() };
    let (rid, batch) = put_record(&v.view(), &record_kind(), by, new).expect("the record is put");
    v.apply(by, batch);
    record_key(rid)
}

/// The promise: a person reads back the row they wrote at the sealed band, and no other member does, whatever
/// that member reaches; the plain read stays the Owner's alone.
#[test]
fn a_person_reads_their_own_sealed_row_and_no_other_member_does() {
    let mut v = Vault::new();
    let sealed = clip(&mut v, &person("ann", 10), "what ann copied", level::SEALED, vec![]);
    let view = v.view();
    let (ann, bo) = (member("ann"), member("bo"));
    let owner = reader_scope(id("owner"), Moment(1000), Proved::Owner { worlds: &[whole().world] });
    assert!(read_row(&view, &ann, &sealed).is_none() && read_row(&view, &bo, &sealed).is_none(), "by the plain read a sealed row is the Owner's alone, as before");
    assert!(read_row(&view, &owner, &sealed).is_some() && read_row_by_one_reader(&view, &owner, &sealed).is_some(), "the Owner opens it");
    assert!(read_row_by_one_reader(&view, &ann, &sealed).is_some(), "ann reads back the row she wrote at the sealed band");
    assert!(read_row_by_one_reader(&view, &bo, &sealed).is_none(), "bo, who reaches the same place at the same band, does not");

    // Being the writer is not enough: the person must still reach the row's place and moment.
    let elsewhere = ScopeValue { sights: vec![Sight { place: Place::whole_world(id("another world")), window: Window::ALWAYS, floor: level::RESTRICTED }], ..ann.clone() };
    let before_it = ScopeValue { sights: vec![Sight { place: whole(), window: Window { from: None, until: Some(Moment(10)) }, floor: level::RESTRICTED }], ..ann.clone() };
    for (value, why) in [(ScopeValue::nothing(id("ann"), Moment(1000)), "a value of no sight"), (elsewhere, "a sight of another world"), (before_it, "a window that ends before the row was written")] {
        assert!(read_row_by_one_reader(&view, &value, &sealed).is_none(), "{why} reads nothing, the writer's own row included");
    }
}

/// What the rule does NOT open: a row that its LINEAGE sealed (its source was redacted) stays the Owner's alone,
/// also for the person who wrote it; and a person's own sealed row made from a source that person no longer
/// reaches is not given.
#[test]
fn a_row_sealed_by_its_lineage_is_not_opened_by_its_writer() {
    let mut v = Vault::new();
    let source = clip(&mut v, &person("bo", 10), "what bo said", level::PRIVATE, vec![]);
    let derived = clip(&mut v, &person("ann", 20), "ann's note of what bo said", level::PRIVATE, vec![source.clone()]);
    let own_sealed = clip(&mut v, &person("ann", 21), "ann's sealed note of what bo said", level::SEALED, vec![source.clone()]);
    let ann = member("ann");
    assert!(read_row_by_one_reader(&v.view(), &ann, &derived).is_some() && read_row_by_one_reader(&v.view(), &ann, &own_sealed).is_some());
    let batch = redact(&v.view(), &record_kind(), &person("bo", 30), &source, "taken back".into()).expect("bo redacts the source");
    v.apply(&person("bo", 30), batch);
    let owner = reader_scope(id("owner"), Moment(1000), Proved::Owner { worlds: &[whole().world] });
    for row in [&derived, &own_sealed] {
        assert!(read_row_by_one_reader(&v.view(), &ann, row).is_none(), "a row sealed by the redaction of its source is not ann's to open, though she wrote it");
        assert!(read_row_by_one_reader(&v.view(), &owner, row).is_some(), "the Owner opens it");
    }
}

/// The same promise for an entity with a text document (a note, a letter): the person who wrote a sealed entity
/// reads its document back, no other member does, and an edit that ANOTHER person wrote into it withholds the
/// document whole from everyone but the Owner.
#[test]
fn a_person_reads_the_document_of_their_own_sealed_entity_and_no_other_member_does() {
    let mut v = Vault::new();
    let note = |text: &str| NewEntity { level: level::SEALED, ..page("act-1/note", Some(text), vec![]) };
    let put = |v: &mut Vault, by: &WriteContext, text: &str| {
        let (eid, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), by, note(text)).expect("the note is put");
        v.apply(by, batch);
        eid
    };
    let eid = put(&mut v, &person("ann", 10), "what ann wrote down");
    let (ann, bo) = (member("ann"), member("bo"));
    let owner = reader_scope(id("owner"), Moment(1000), Proved::Owner { worlds: &[whole().world] });
    assert!(core_memory::read::read_document(&v.view(), &ann, eid).is_none(), "by the plain read a sealed entity's document is the Owner's alone, as before");
    assert_eq!(read_document_by_one_reader(&v.view(), &ann, eid).as_deref(), Some("what ann wrote down"), "ann reads back the document of her own sealed note");
    assert!(read_document_by_one_reader(&v.view(), &bo, eid).is_none(), "bo does not");
    assert_eq!(read_document_by_one_reader(&v.view(), &owner, eid).as_deref(), Some("what ann wrote down"), "the Owner opens it");

    // The Owner writes the document again: the note and the new edit are the Owner's writing now, not ann's.
    put(&mut v, &person("owner", 20), "what the owner made of it");
    assert!(read_document_by_one_reader(&v.view(), &ann, eid).is_none(), "an edit another person wrote withholds the document whole from ann");
    assert_eq!(read_document_by_one_reader(&v.view(), &owner, eid).as_deref(), Some("what the owner made of it"));
}
