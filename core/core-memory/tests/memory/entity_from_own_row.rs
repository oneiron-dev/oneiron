//! An entity written FROM a row of the calling pack's own plain table (need SI-ENTITY-FROM-OWN-ROW: a document
//! written from its `import.source` row), as `put_table_row_in_batch` and `put_record_in_batch` take one: the entity
//! is read only by the readers of that row, and goes with its erase.

use super::body_moves::{Vault, card_kind, everyone, human, id, page, page_kind, whole, word};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, ReaderScope, ScopeValue, Sight, Window, level};
use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};

fn card(name: &[u8]) -> RowKey {
    RowKey::new(card_kind().table, name.to_vec())
}
fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, whole(), &"an import source".to_string())
}
/// A reader whose window opens after the card was written and before the page was.
fn late() -> ScopeValue {
    ScopeValue { reader: id("late"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window { from: Some(Moment(15)), until: None }, floor: level::RESTRICTED }] }
}

/// The promise: through the door of the pack, an entity with a document is put from a card of the pack's own plain
/// table that stands; its lineage reads the card at the band of a plain row, a reader not shown the card is not
/// shown the entity, and an erase of the card takes the entity. The doors: a row of another pack's plain table, and
/// a card the reader is not shown, stay refused; a door made for another pack takes no card of this one.
#[test]
fn an_entity_is_put_from_a_row_of_the_packs_own_plain_table_and_goes_with_its_erase() {
    let mut v = Vault::new();
    let source = card(b"import-1");
    v.apply(&human(10), Batch::new().put(card_draft(&source)));
    let vault = v.view();
    let door = |reader: ScopeValue, pack: &'static str| ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader), SideRows(&vault), Name::new(pack));
    let new = || page("import-1/document", Some("the imported text"), vec![source.clone()]);
    let (eid, batch) = door(everyone(), "test").put_entity(&vault, &page_kind(), &human(20), new()).expect("the document is written from its source row");
    assert_eq!(word(door(everyone(), "other").put_entity(&vault, &page_kind(), &human(20), new())), w::SOURCE_NOT_MEMORY, "a door of another pack");
    v.apply(&human(20), batch);

    let (vault, key) = (v.view(), entity_key(eid));
    let lineage = lineage_of(&vault, &key).expect("the entity's lineage");
    assert_eq!(lineage.sources.get(&source), Some(&SourceMark::Seen { place: whole(), written: Moment(10), level: level::UNSTAMPED }), "the card at the band of a plain row");
    let reads = |reader: ScopeValue| ScopedMemory::for_reader(ReaderScope::sealed(reader)).read_row(&vault, &key).is_some();
    assert!(reads(everyone()), "a reader of the card reads the entity");
    assert!(!reads(late()), "a reader not shown the card is not shown the entity");

    let theirs = KindDecl::new(Name::new("other.card"), Name::new("other.card"), Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let foreign = RowKey::new(theirs.table.clone(), b"import-2".to_vec());
    v.apply(&human(21), Batch::new().put(Draft::of(foreign.clone(), theirs.name, whole(), &"theirs".to_string())));
    let vault = v.view();
    let door = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(everyone()), SideRows(&vault), Name::new("test"));
    assert_eq!(word(door.put_entity(&vault, &page_kind(), &human(22), page("import-2/document", None, vec![foreign]))), w::SOURCE_NOT_MEMORY, "another pack's row");
    let unseen = ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(late()), SideRows(&vault), Name::new("test"));
    assert_eq!(word(unseen.put_entity(&vault, &page_kind(), &human(22), page("import-3/document", None, vec![source.clone()]))), w::SOURCE_NOT_SHOWN, "a card the reader is not shown");

    let (_, taken) = erase_taken(&vault, &human(30), &source).expect("the erase of the card is taken");
    v.apply(&human(30), taken);
    assert!(v.view().get(&key).is_none(), "the entity went with the erase of its source row");
}
