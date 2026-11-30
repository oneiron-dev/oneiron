//! A vector that arrives from another machine goes through Memory's move for an arrived vector
//! (`index::vector_arrived_over`, joined in the receive): the node of the vector held before
//! leaves the graph of its space, and the fill that links the node of the arrived one is owed.

use crate::MergeRule;
use crate::tests::{Copy, NOTE, Vault, id, world};
use crate::unit::{CarriedRow, Unit};
use core_memory::Body;
use core_memory::index::{self, IndexedRow, NodeEntry, VectorEntry, node_key, vector_key};
use core_memory::stored::draft;
use core_rows::scope::Moment;
use core_rows::store::{Batch, RowKey, View};

fn vector(of: &RowKey, space: &str) -> VectorEntry {
    let of = IndexedRow { row: of.clone(), place: world("w1"), written: Moment(1), level: 0, sources: Vec::new() };
    VectorEntry { of, vector: vec![1.0, 0.0], text: id("the text"), space: id(space) }
}

/// The promise of an index that travels: an arrived vector that replaces one of another space
/// leaves no node of the old space, so a search in the old space never finds a row whose vector
/// is no longer of it, and the new node is owed to the fill.
#[test]
fn an_arrived_vector_that_replaces_one_of_another_space_leaves_no_node_of_the_old_space() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let mut b = Copy::new("b", true, true);
    let row = RowKey::new(NOTE, b"n1".to_vec());
    let encoded = index::encode_row_key(&row);
    let key = vector_key(&encoded);
    let old_node = node_key(&id("space one"), &encoded);
    b.write(
        5,
        Batch::new()
            .put(draft(key.clone(), index::TABLE_VECTOR, world("w1"), &vector(&row, "space one")))
            .put(draft(old_node.clone(), index::TABLE_VECTOR_NODE, world("w1"), &NodeEntry { neighbours: Vec::new() })),
    );
    a.write(20, Batch::new().put(draft(key.clone(), index::TABLE_VECTOR, world("w1"), &vector(&row, "space two"))));
    let arriving = a.view().get(&key).expect("A holds the vector of the new space");

    b.take(&v, a.me, &Unit::Row(CarriedRow::new(key.clone(), arriving, MergeRule::LaterStamp, Vec::new()))).expect("the vector lands");

    let held = b.view().get(&key).and_then(|r| r.body::<VectorEntry>()).expect("B holds the arrived vector");
    assert_eq!(held.space, id("space two"));
    assert!(b.view().get(&old_node).is_none(), "no node of the old space is left in its graph");
    assert!(
        b.store.markers(&index::WORK_VECTOR).iter().any(|m| m.key == encoded),
        "the fill that links the node of the arrived vector is owed"
    );
}
