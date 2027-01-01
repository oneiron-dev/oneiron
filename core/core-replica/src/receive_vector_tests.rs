//! The receive joins Memory's vector upkeep to the commit of a travelling
//! primary or partition, using the local directory before the landing.

use crate::MergeRule;
use crate::tests::{Copy, Vault, id, world};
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

#[test]
fn the_first_partition_migrates_legacy_vectors_and_a_tagged_replacement_retires_the_old_space() {
    use index::{GraphVectorIndex, VectorEncoding, VectorIndex, vector_partition_key};

    let vault = Vault::of(&["a", "b"]);
    let [row, other] = ["n1", "n2"].map(crate::tests::note_key);
    let place = world("w1");
    let encoded = index::encode_row_key(&row);
    let key = vector_key(&encoded);
    let node = node_key(&id("one"), &encoded);
    let part = |r| vector_partition_key(&id("one"), &place, &index::encode_row_key(r));
    let new_part = vector_partition_key(&id("two"), &place, &encoded);
    let legacy = |r, space| {
        let key = vector_key(&index::encode_row_key(r));
        draft(key, index::TABLE_VECTOR, place, &vector(r, space))
    };

    for tagged in [false, true] {
        let mut a = Copy::new("a", true, true);
        let mut b = Copy::new("b", true, true);
        let send = |a: &Copy, b: &mut Copy, key: &RowKey| {
            let arriving = a.view().get(key).unwrap();
            let unit = CarriedRow::new(key.clone(), arriving, MergeRule::LaterStamp, vec![]);
            b.take(&vault, a.me, &Unit::Row(unit)).unwrap();
            assert_eq!(b.view().get(key), a.view().get(key));
        };
        let old = Batch::new().put(legacy(&row, "one"));
        if tagged {
            b.write(1, old.put(legacy(&other, "one")));
            let view = a.view();
            let graph = GraphVectorIndex::new(&view);
            let write = graph.upsert(vector(&row, "two"), VectorEncoding::F16);
            a.write(20, write);
            send(&a, &mut b, &new_part);
            let migrated = b.view();
            assert!(migrated.get(&part(&row)).is_some());
            assert!(migrated.get(&part(&other)).is_some());
            let index = GraphVectorIndex::new(&migrated);
            b.write(5, index.upsert(vector(&row, "one"), VectorEncoding::I8));
        } else {
            let empty = NodeEntry { neighbours: Vec::new() };
            let entry = draft(node.clone(), index::TABLE_VECTOR_NODE, place, &empty);
            b.write(5, old.put(entry));
            a.write(20, Batch::new().put(legacy(&row, "two")));
        }
        assert!(b.view().get(&node).is_some());
        send(&a, &mut b, &key);
        let after = b.view();
        let arrived = after.get(&key).unwrap().body::<VectorEntry>().unwrap();
        assert_eq!(arrived.space, id("two"));
        assert!(after.get(&node).is_none());
        if tagged {
            assert!(after.get(&part(&row)).is_none());
            assert!(after.get(&part(&other)).is_some());
            assert!(after.get(&new_part).is_some());
        } else {
            assert!(b.store.markers(&index::WORK_VECTOR).iter().any(|m| m.key == encoded));
        }
    }
}
