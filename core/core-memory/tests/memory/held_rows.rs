//! The row only named holders read (the first build run): Memory writes a held row's holders row at its birth (it
//! names its writer), keeps it through the holder's rewrite, judges the row by it on every read, takes it with the row,
//! and an erased person leaves every list; a held row enters no shared index.

use super::body_moves::{Vault, id, page, page_kind, whole};
use core_memory::*;
use core_rows::memory::{Holders};
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{KindDecl, ReaderRule};
use core_scope::reader::{Proved, reader_scope};
use core_scope::{ScopeValue, Sight};

fn person(name: &str, at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id(name), class: WriterClass::Human }, at: Moment(at) }
}
fn member(name: &str) -> ScopeValue {
    reader_scope(id(name), Moment(1000), Proved::Sights(&[Sight { place: whole(), window: Window::ALWAYS, floor: level::RESTRICTED }]))
}
fn owner() -> ScopeValue {
    reader_scope(id("owner"), Moment(1000), Proved::Owner { worlds: &[whole().world] })
}
fn held() -> KindDecl {
    page_kind().read_by(ReaderRule::Holders)
}
/// ann's held page, put by Memory's move through the whole view.
fn anns_page(v: &mut Vault, kind: &KindDecl) -> RowKey {
    let ann = person("ann", 10);
    let (eid, batch) = body_moves::put_entity_with_document(&v.view(), &|_| true, kind, &ann, page("diary", Some("a line about the harbour"), vec![])).expect("the page is put");
    v.apply(&ann, batch);
    entity_key(eid)
}
use core_rows::store::RowKey;

#[test]
fn a_held_rows_writer_is_its_first_holder_and_only_its_holders_read_it() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held());
    assert_eq!(holders_of(&v.view(), &key), Some(Holders::of_writer(id("ann"))), "the list names its writer");
    let view = v.view();
    let eid = EntityId(core_base::fingerprint::Id::from_stored(&key.key).expect("an entity's key"));
    assert!(read_row(&view, &member("ann"), &key).is_some() && read_document(&view, &member("ann"), eid).is_some(), "ann reads her page and its words");
    let bo = member("bo");
    assert!(read_row(&view, &bo, &key).is_none() && read_row_by_one_reader(&view, &bo, &key).is_none(), "bo is given no row");
    assert!(read_document(&view, &bo, eid).is_none() && read_document_by_one_reader(&view, &bo, eid).is_none(), "bo is given no words");
    assert!(write_target(&view, &bo, &key, true).is_err() && erase_target(&view, &bo, &key).is_err(), "bo cannot write it nor erase it");
    assert!(read_row_by_one_reader(&view, &owner(), &key).is_some() && read_document_by_one_reader(&view, &owner(), eid).is_some(), "the Owner reads it (PERSONBAND-OWNER-READ)");
    assert!(write_target(&view, &owner(), &key, true).is_ok() && erase_target(&view, &owner(), &key).is_ok(), "the Owner writes and erases it");
    let hits = plain_search(&view, &member("ann"), &core_rows::memory::Query { words: Some("harbour".into()), ..Default::default() });
    assert!(hits.is_empty(), "a held row enters no shared index");
}
