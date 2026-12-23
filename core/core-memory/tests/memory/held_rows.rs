//! The row only named holders read (the first build run): Memory writes a held row's holders row at its birth (it
//! names its writer), keeps it through the holder's rewrite, judges the row by it on every read, takes it with the row,
//! and an erased person leaves every list; a held row enters no shared index, and no other reader's walk of the graph
//! crosses it.

use super::body_moves::{Vault, id, page, page_kind, whole};
use core_base::register::Name;
use core_memory::narrowed::{ReaderScope, ScopeSeal, scoped};
use core_memory::shapes::KIND_EDGE;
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

/// The index entry of an edge says nothing of who reads its two ends, so a body's walk asks for the rows: what is linked
/// through ann's held page alone is reached by her walk and not by bo's, and by nobody's once that page is archived.
#[test]
fn a_walk_crosses_no_row_its_reader_is_not_given() {
    let mut v = Vault::new();
    let ann = person("ann", 10);
    let mut pages = Vec::new();
    for (origin, kind) in [("pier", page_kind()), ("diary", held()), ("mill", page_kind())] {
        let new = page(origin, None, vec![]);
        let put = body_moves::put_entity_with_document(&v.view(), &|_| true, &kind, &ann, new);
        let (page, batch) = put.expect("the page is put");
        v.apply(&ann, batch);
        pages.push(page);
    }
    let edge = kinds().into_iter().find(|k| k.name == KIND_EDGE).expect("Memory's edge kind");
    for ends in pages.windows(2) {
        let new = NewEdge {
            from: ends[0],
            to: ends[1],
            relation: Name::new("test.links_to"),
            weight: 1.0,
            place: whole(),
            level: level::PUBLIC,
            written_from: vec![],
        };
        let batch = put_edge(&v.view(), &edge, &ann, new).expect("the edge is put");
        v.apply(&ann, batch);
    }
    let start = pages[0].0;
    let reached = |v: &Vault, name: &str| {
        let reader = ReaderScope::sealed(member(name));
        let mut nodes = scoped::graph_walk(&v.view(), &reader, &[start], 2);
        nodes.sort_by_key(|(node, _)| *node);
        nodes.into_iter().map(|(node, _)| EntityId(node)).collect::<Vec<_>>()
    };
    let mut all = pages.clone();
    all.sort();
    assert_eq!(reached(&v, "ann"), all);
    assert_eq!(reached(&v, "bo"), [pages[0]]);
    let batch = archive(&v.view(), &ann, &entity_key(pages[1])).expect("the page is archived");
    v.apply(&ann, batch);
    assert_eq!(reached(&v, "ann"), [pages[0]]);
}

// Guards against a row written from a held row being read by someone the source does not name.
#[test]
fn a_row_written_from_a_held_row_is_read_by_its_holders_and_the_owner_alone() {
    let mut v = Vault::new();
    let key = anns_page(&mut v, &held());
    let ann = person("ann", 60);
    let record_kind = kinds().into_iter().find(|k| k.name == core_memory::shapes::KIND_RECORD).expect("Memory's record kind");
    let summary = NewRecord { place: whole(), text: "a summary of the diary".into(), fields: Default::default(), source: Source::Inferred, level: 0, written_from: vec![key.clone()], origin: b"summary".to_vec(), occurred: None };
    let (rid, batch) = put_record(&v.view(), &record_kind, &ann, summary).expect("ann writes a summary of her page");
    v.apply(&ann, batch);
    let row = record_key(rid);
    let view = v.view();
    assert!(read_row(&view, &member("ann"), &row).is_some(), "ann, the source's holder, reads the summary");
    assert!(read_row(&view, &member("bo"), &row).is_none(), "bo, not named by the source, does not read the summary");
    assert!(read_row(&view, &owner(), &row).is_some(), "the Owner reads the summary");
}

