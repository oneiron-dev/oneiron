//! The server of an ask for large bytes judges ONE row for the asking machine
//! (`row_unit_for_peer`). What that machine opened comes to it at every level above thin, an
//! entity with its parts; the judgement of one row answers "did it open this row, or the entity
//! this row is a part of" from the row's key and the machine's own word, and scans no table,
//! however many rows the machine opened. Held here against the whole list (`units_for_peer`).

use crate::behind::Level;
use crate::holding::{Carriage, say_opened};
use crate::tests::{Copy, NOTE, PAGE, Vault, mid, note_key, page_kind, world};
use crate::tests_third_pass::{entity_at, memory_kind, write_as};
use crate::{PeerWants, Unit, row_unit_for_peer, units_for_peer};
use core_base::register::Name;
use core_memory::shapes::{KIND_EDGE, TABLE_DOCUMENT, TABLE_EDGE};
use core_memory::{DocumentChange, NewEdge, edit_document, entity_key, parts_of, put_edge, put_entity};
use core_rows::memory::{EntityBody, EntityId, Source};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, View, WholeView};
use std::cell::Cell;

/// A view that counts the scans of a table made through it.
struct CountingScans<'a, V: WholeView> {
    inner: &'a V,
    scans: Cell<usize>,
}

impl<V: WholeView> View for CountingScans<'_, V> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.inner.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.scans.set(self.scans.get() + 1);
        self.inner.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

impl<V: WholeView> WholeView for CountingScans<'_, V> {
    fn raw_rows<'a>(&'a self) -> Box<dyn Iterator<Item = (&'a RowKey, &'a Row)> + 'a> {
        self.inner.raw_rows()
    }
    fn kind(&self, kind: &Name) -> Option<&KindDecl> {
        self.inner.kind(kind)
    }
}

#[test]
fn one_row_is_judged_for_a_machine_that_opened_an_entity_as_on_the_whole_list_and_by_no_scan() {
    let v = Vault::of(&["a", "b", "c"]);
    let mut a = Copy::new("a", true, true);
    let (ann, ann_key) = entity_at(&mut a, 10, "Ann", world("w1"));
    let (fay, _) = entity_at(&mut a, 11, "Fay", world("w1"));
    let (cy, _) = entity_at(&mut a, 12, "Cy", world("w1"));
    // An edge from Ann, an edge to her (both her parts), and one between the two others.
    for (at, from, to) in [(13, ann, fay), (14, cy, ann), (15, fay, cy)] {
        let new = NewEdge { from, to, relation: Name::new("knows"), weight: 1.0, place: world("w1"), level: 0, written_from: Vec::new() };
        let batch = put_edge(&a.view(), &memory_kind(KIND_EDGE), &a.cx(at), new).expect("the edge");
        a.write(at, batch);
    }
    for (at, n) in [(16, "n1"), (17, "n2")] {
        a.write(at, Batch::new().put(Draft::of(note_key(n), NOTE, world("w1"), &"a note".to_string())));
    }
    // A page with one edit of its document: the edit is a part of the page.
    let page = EntityId::of(&[b"page one"]);
    let batch = put_entity(&a.view(), &page_kind(), &a.cx(18), page, world("w1"), &EntityBody::new(PAGE, "a page"), &[]).expect("the page");
    a.write(18, batch);
    let change = DocumentChange { offset: 0, remove: 0, insert: "the words of the page".into(), source: Source::UserStated, written_from: vec![] };
    let batch = edit_document(&a.view(), &page_kind(), &a.cx(19), page, change).expect("the edit");
    a.write(19, batch);
    // B's own word, arrived here: it opened Ann, the page and one note. C opened nothing.
    let opened = [ann_key.clone(), entity_key(page), note_key("n1")];
    let batch = say_opened(&a.view(), mid("b"), &Carriage::whole_vault(), &opened, Moment(20)).expect("B's word");
    write_as(&mut a, mid("b"), 20, batch);
    let snapshot = a.view();
    let view = CountingScans { inner: &snapshot, scans: Cell::new(0) };
    let mut parts = parts_of(&view, &ann_key);
    assert_eq!(parts.iter().filter(|k| k.table == TABLE_EDGE).count(), 2, "the edge from Ann and the edge to her are her parts");
    parts.extend(parts_of(&view, &entity_key(page)));
    assert!(parts.iter().any(|k| k.table == TABLE_DOCUMENT), "the edit of the page's document is its part");
    let keys: Vec<RowKey> = view.raw_rows().map(|(k, _)| k.clone()).collect();
    let at_level = |machine: &str, level: Level| PeerWants { level, ..v.full(mid(machine)) };
    let peers = [at_level("b", Level::Shallow), at_level("c", Level::Shallow), at_level("b", Level::Predicted), at_level("b", Level::FullCopy)];
    for peer in &peers {
        let list = units_for_peer(&view, &v.machines, peer, None);
        view.scans.set(0);
        for k in &keys {
            let of_the_list = list.iter().find(|u| matches!(u, Unit::Row(c) if c.key == *k)).cloned();
            assert_eq!(row_unit_for_peer(&view, &v.machines, peer, None, k), of_the_list, "the row at {k:?}");
        }
        assert_eq!(view.scans.get(), 0, "judging one row scans no table, whatever the asking machine opened");
    }
    // The door: at the shallow level B is given what it opened, Ann with her parts, and nothing else of the content.
    let given = |peer: &PeerWants, k: &RowKey| row_unit_for_peer(&view, &v.machines, peer, None, k).is_some();
    let b = &peers[0];
    assert!(opened.iter().chain(&parts).all(|k| given(b, k)), "what B opened, each entity with its parts");
    let between_others = keys.iter().find(|k| k.table == TABLE_EDGE && !parts.contains(k)).expect("the edge between Fay and Cy");
    assert!(!given(b, between_others) && !given(b, &note_key("n2")) && !given(b, &entity_key(fay)), "what B did not open");
    assert!(opened.iter().chain(&parts).all(|k| !given(&peers[1], k)), "C opened nothing");
}
