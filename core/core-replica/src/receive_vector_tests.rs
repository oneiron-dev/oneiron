//! The receive joins Memory's vector upkeep to the commit of a travelling
//! primary or partition, using the local directory before the landing.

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

#[test]
fn the_first_partition_migrates_legacy_vectors_and_a_tagged_replacement_retires_the_old_space() {
    use index::{GraphVectorIndex, VectorEncoding, VectorIndex, vector_partition_key};

    let vault = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let mut b = Copy::new("b", true, true);
    let [row, other] = ["n1", "n2"].map(|name| RowKey::new(NOTE, name.as_bytes()));
    let encoded = index::encode_row_key(&row);
    let key = vector_key(&encoded);
    let old = |row| vector(row, "one");
    for local in [&row, &other] {
        let owner = vector_key(&index::encode_row_key(local));
        let legacy = draft(owner, index::TABLE_VECTOR, world("w1"), &old(local));
        b.write(1, Batch::new().put(legacy));
    }
    let write = GraphVectorIndex::new(&a.view()).upsert(vector(&row, "two"), VectorEncoding::F16);
    a.write(20, write);
    let send = |key: &RowKey| {
        let arriving = a.view().get(key).unwrap();
        Unit::Row(CarriedRow::new(
            key.clone(),
            arriving,
            MergeRule::LaterStamp,
            Vec::new(),
        ))
    };
    let new_part = vector_partition_key(&id("two"), &world("w1"), &encoded);
    b.take(&vault, a.me, &send(&new_part)).unwrap();
    let migrated = b.view();
    assert_eq!(migrated.get(&new_part), a.view().get(&new_part));
    let part = |row| vector_partition_key(&id("one"), &world("w1"), &index::encode_row_key(row));
    assert!(migrated.get(&part(&row)).is_some());
    assert!(migrated.get(&part(&other)).is_some());

    let tagged = GraphVectorIndex::new(&migrated).upsert(old(&row), VectorEncoding::I8);
    b.write(5, tagged);
    let node = node_key(&id("one"), &encoded);
    assert!(b.view().get(&node).is_some());
    b.take(&vault, a.me, &send(&key)).unwrap();
    let after = b.view();
    assert_eq!(after.get(&key), a.view().get(&key));
    assert!(after.get(&node).is_none());
    assert!(after.get(&part(&row)).is_none());
    assert!(after.get(&part(&other)).is_some());
    assert!(after.get(&new_part).is_some());
}
