//! Need SI-EDGE: an edge between two entities of a pack's own kind, put in the batch that puts them (a note's link
//! to another note, imported together). Only a reader of both ends reads the edge, and an erase of either end takes it.

use super::body_moves::{Vault, everyone, human, id, page, page_kind, whole, word};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, TABLE_EDGE};
use core_rows::scope::{Moment, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{KindDecl, Shape, View};

fn link_kind() -> KindDecl {
    KindDecl::new(Name::new("test.link"), TABLE_EDGE, Shape::Table)
}
fn link(from: EntityId, to: EntityId) -> NewEdge {
    NewEdge { from, to, relation: Name::new("test.links_to"), weight: 1.0, place: whole(), level: level::PUBLIC, written_from: vec![] }
}
/// A reader shown rows up to the private band: the public note, not the restricted one.
fn low() -> ScopeValue {
    ScopeValue { reader: id("low"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::PRIVATE }] }
}

/// The promise: two notes and the edge between them land in ONE batch; the edge's lineage names both ends as the
/// batch writes them, a reader of one end alone does not read it, and an erase of an end takes it. The doors: an end
/// of another pack's kind, and an end neither put by the batch nor shown, are refused.
#[test]
fn an_edge_between_two_entities_put_in_one_batch_is_read_only_by_a_reader_of_both_ends() {
    let mut v = Vault::new();
    let vault = v.view();
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(everyone()), SideRows(&vault), Name::new("test"));
    let (a, put_a) = door.put_entity(&vault, &page_kind(), &human(20), page("import-1/a", None, vec![])).expect("the first note");
    let (b, put_b) = door.put_entity(&vault, &page_kind(), &human(20), NewEntity { level: level::RESTRICTED, ..page("import-1/b", None, vec![]) }).expect("the second note");
    let batch = put_a.and(put_b);
    let edge = door.put_edge_in_batch(&vault, &link_kind(), &human(20), link(a, b), &batch).expect("the link, in the notes' batch");
    let other = KindDecl { name: Name::new("other.page"), ..page_kind() };
    let (c, put_c) = put_entity_with_document(&vault, &|_| true, &other, &human(20), page("import-1/c", None, vec![])).expect("another pack's note");
    assert_eq!(word(door.put_edge_in_batch(&vault, &link_kind(), &human(20), link(a, c), &batch.clone().and(put_c))), w::SOURCE_NOT_SHOWN, "an end of another pack's kind");
    assert_eq!(word(door.put_edge_in_batch(&vault, &link_kind(), &human(20), link(a, c), &batch)), w::SOURCE_NOT_SHOWN, "an end neither put nor shown");
    v.apply(&human(20), batch.and(edge));

    let (vault, key) = (v.view(), edge_key(a, b, &Name::new("test.links_to")));
    let lineage = lineage_of(&vault, &key).expect("the edge's lineage");
    assert!([a, b].iter().all(|end| matches!(lineage.sources.get(&entity_key(*end)), Some(SourceMark::Seen { written: Moment(20), .. }))), "both ends as the batch wrote them");
    let reads = |reader: ScopeValue, row| ScopedMemory::for_reader(ReaderScope::sealed(reader)).read_row(&vault, &row).is_some();
    assert!(reads(everyone(), key.clone()), "a reader of both ends reads the edge");
    assert!(reads(low(), entity_key(a)) && !reads(low(), key.clone()), "a reader of one end alone does not");

    let (_, taken) = erase_taken(&vault, &human(30), &entity_key(b)).expect("the erase of an end");
    v.apply(&human(30), taken);
    assert!(v.view().get(&key).is_none(), "the edge went with it");
}
