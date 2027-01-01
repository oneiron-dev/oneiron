use super::graph_selected::Written;
use super::*;
use crate::index::vector_codec::VectorRowRef;
use crate::stored;

#[test]
fn vector_i8_batch_codec_rejects_bad_scales_and_truncated_headers() {
    let of = IndexedRow::of(&doc(&key(&NOTE, "v"), world(), 1, 0, "1", &[]));
    let body = |data: &[u8]| {
        stored::bytes(&(
            0u8,
            2u8,
            &of,
            text_fingerprint("1"),
            unnamed_space(),
            VectorEncoding::I8,
            data,
        ))
    };
    let valid = body(&[0; 5]);
    assert_eq!(VectorRowRef::parse(&valid).unwrap().dimensions(), 1);
    assert!(VectorRowRef::parse(&body(&[])).is_some());
    for len in 1..=3 {
        assert!(VectorRowRef::parse(&body(&[0; 3][..len])).is_none());
    }
    for scale in [-1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut data = scale.to_le_bytes().to_vec();
        data.push(1);
        let invalid = body(&data);
        assert!(VectorRowRef::parse(&invalid).is_none());
        assert!(postcard::from_bytes::<VectorEntry>(&invalid).is_err());
    }
}

#[test]
fn multi_space_owner_borrows_the_original_payload_and_rejects_truncated_directories() {
    let (store, mut w) = Store::open_in_memory();
    let row = key(&NOTE, "packed");
    let encoded = encode_row_key(&row);
    let document = doc(&row, room("packed"), 1, 0, "1 -0.2", &[]);
    index(&store, &mut w, &document);
    drain_vectors(&store, &mut w, &Written);
    let before = store.snapshot();
    let owner = vector_key(&encoded);
    let original = before.get(&owner).unwrap();
    let extra = VectorEntry {
        space: id("second"),
        ..read_vector_entry(&original).unwrap()
    };
    let batch = GraphVectorIndex::new(&before).upsert_space(extra, VectorEncoding::I8);
    apply(&mut w, batch).unwrap();
    let body = store.snapshot().get(&owner).unwrap().body;
    let borrowed = VectorRowRef::parse(&body).unwrap();
    assert_eq!(
        borrowed.data,
        VectorRowRef::parse(&original.body).unwrap().data
    );
    assert!(body.as_ptr_range().contains(&borrowed.data.as_ptr()));
    assert_eq!(vector_entry_owner(&body), Some(IndexedRow::of(&document)));
    for end in original.body.len()..body.len() {
        assert!(vector_entry_owner(&body[..end]).is_none());
    }
}

#[test]
fn concurrent_additions_in_disjoint_graphs_cannot_lose_a_partition_from_erasure() {
    let (store, mut w) = Store::open_in_memory();
    let row = key(&NOTE, "concurrent");
    let document = doc(&row, world(), 1, 0, "1", &[]);
    index(&store, &mut w, &document);
    drain_vectors(&store, &mut w, &Written);
    let add = |view: &Snapshot, space| {
        let entry = VectorEntry {
            of: IndexedRow::of(&document),
            vector: vec![1.0],
            text: text_fingerprint("1"),
            space,
        };
        GraphVectorIndex::new(view).upsert_space(entry, VectorEncoding::F32)
    };
    let before = store.snapshot();
    let stale = add(&before, id("later"));
    apply(&mut w, add(&before, id("first"))).unwrap();
    assert!(apply(&mut w, stale).is_err());
    apply(&mut w, add(&store.snapshot(), id("later"))).unwrap();
    let view = store.snapshot();
    let body = view.get(&vector_key(&encode_row_key(&row))).unwrap().body;
    let held = VectorRowRef::parse(&body).unwrap();
    assert_eq!(
        held.extras().unwrap(),
        BTreeMap::from([(id("first"), world()), (id("later"), world())])
    );
}
