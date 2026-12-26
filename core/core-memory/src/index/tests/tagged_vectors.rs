//! Stored vector formats and retrieval over the real index laboratory.

use super::graph_selected::Written;
use super::*;
use crate::index::vector_codec::VectorRow;
use crate::stored;

#[test]
fn mixed_encodings_stand_together_and_survive_a_metadata_edit() {
    let (store, mut w) = Store::open_in_memory();
    let text = "1 0.1 -0.4";
    let full = Written.embed(text).unwrap();
    let space = unnamed_space();
    let rows = [key(&NOTE, "legacy"), key(&NOTE, "half"), key(&NOTE, "full")];
    for row in &rows {
        index(&store, &mut w, &doc(row, world(), 100, 0, text, &[]));
    }
    let legacy = VectorEntry {
        of: IndexedRow::of(&doc(&rows[0], world(), 100, 0, text, &[])),
        vector: full.clone(),
        text: text_fingerprint(text),
        space,
    };
    let vector = |row| vector_key(&encode_row_key(row));
    let old = stored::draft(vector(&rows[0]), TABLE_VECTOR, world(), &legacy);
    apply(&mut w, Batch::new().put(old)).unwrap();
    let encoded = encode_row_key(&rows[2]);
    let fill =
        vector_fill_with_encoding(&store.snapshot(), &encoded, &Written, VectorEncoding::F32);
    let VectorFill::Filled(batch) = fill else {
        panic!("owed")
    };
    apply(&mut w, batch).unwrap();
    drain_vectors(&store, &mut w, &Written);
    let before = store.snapshot();
    let query = Query {
        limit: 3,
        vector: Some(full.clone()),
        ..Query::default()
    };
    assert_eq!(vectors_standing_in(&before, space), 3);
    assert_eq!(vectors_owed_in(&before, space), 0);
    assert_eq!(search(&before, &sees_all(), &query).len(), 3);
    for (i, row) in rows.iter().enumerate() {
        let raw = before.get(&vector(row)).unwrap();
        let held = VectorRow::read(&raw).unwrap();
        assert_eq!(
            stored::read_whole::<VectorEntry>(&raw.body).is_some(),
            i == 0
        );
        let decoded = read_vector_entry(&raw).unwrap();
        assert_eq!(
            raw.body::<VectorEntry>(),
            Some(decoded.clone()),
            "Replica's reader"
        );
        assert_eq!(decoded.vector == full, i != 1);
        assert_eq!(held.vector.encoding() == VectorEncoding::F16, i == 1);
        let mut longer = raw.body.clone();
        longer.push(0);
        assert!(vector_entry_owner(&longer).is_none());
        if i != 0 {
            let mut unknown = raw.body;
            unknown[1] += 1;
            assert!(decode_vector_entry_bytes(&unknown).is_none());
        }
        index(&store, &mut w, &doc(row, room("next"), 200, 1, text, &[]));
        let new = store.snapshot().get(&vector(row)).unwrap();
        assert_eq!(VectorRow::read(&new).unwrap().vector, held.vector);
        assert_eq!(
            stored::read_whole::<VectorEntry>(&new.body).is_some(),
            i == 0
        );
    }
}

#[test]
fn prefixes_decide_the_shortlist_but_not_the_final_order_or_scores() {
    let (store, mut w) = Store::open_in_memory();
    for (name, level, text) in [
        ("hidden", 2, "1 0 1"),
        ("prefix", 0, "1 0 0"),
        ("best", 0, "1 0.25 1"),
        ("other", 0, "1 1 0"),
        ("opposite", 0, "-1 0 2"),
        ("short", 0, "1 0"),
    ] {
        index(
            &store,
            &mut w,
            &doc(&key(&NOTE, name), world(), 1, level, text, &[]),
        );
    }
    drain_vectors(&store, &mut w, &Written);
    let view = store.snapshot();
    let scope = reader(vec![sight(world(), None, 0)]);
    let query = Query {
        vector: Written.embed("1 0 1"),
        limit: 10,
        ..Query::default()
    };
    let exact = search(&view, &scope, &query);
    assert_eq!(exact.len(), 4);
    assert_eq!(exact[0].row, key(&NOTE, "best"));
    assert_eq!(exact[1].row, key(&NOTE, "prefix"));
    let funnel = |dims, size| search_with_funnel(&view, &scope, &query, MrlFunnel::new(dims, size));
    assert_eq!(funnel(2, 1), exact[1..2]);
    assert_eq!(funnel(2, 2), exact[..2]);
    for (dims, size) in [(2, 4), (2, usize::MAX), (0, 1), (2, 0), (3, 1), (4, 1)] {
        assert_eq!(funnel(dims, size), exact);
    }
    let built_in = GraphVectorIndex::new(&view);
    let hits = built_in.search(
        &[1.0, 0.0, 1.0],
        unnamed_space(),
        1,
        Some(MrlFunnel::new(2, 2)),
        &scope,
    );
    assert_eq!(hits, exact[..1]);
}

/// An alternative for a small, unquantized collection: a flat v1 table,
/// no neighbour lists. It can reuse the public narrowed scan.
struct Flat<'a>(&'a dyn View);

impl VectorIndex for Flat<'_> {
    fn upsert(&self, entry: VectorEntry, encoding: VectorEncoding) -> Batch {
        let key = vector_key(&encode_row_key(&entry.of.row));
        let vector = StoredVector::encode(&entry.vector, encoding).decode();
        let flat = VectorEntry { vector, ..entry };
        Batch::new().put(stored::draft(key, TABLE_VECTOR, flat.of.place, &flat))
    }

    fn remove(&self, row: &RowKey) -> Batch {
        remove_entries(self.0, row)
    }

    fn search(
        &self,
        vector: &[f32],
        space: Id,
        top_k: usize,
        funnel: Option<MrlFunnel>,
        scope: &ScopeValue,
    ) -> Vec<Hit> {
        let query = Query {
            vector: Some(vector.to_vec()),
            vector_space: Some(space),
            limit: top_k,
            ..Query::default()
        };
        search_with_funnel(self.0, scope, &query, funnel.unwrap_or_default())
    }
}

#[test]
fn a_custom_vector_index_can_replace_search_and_erase_through_the_same_port() {
    let (store, mut w) = Store::open_in_memory();
    let row = key(&NOTE, "flat");
    let entry = VectorEntry {
        of: IndexedRow::of(&doc(&row, world(), 1, 0, "flat", &[])),
        vector: vec![0.0, 1.0],
        text: text_fingerprint("flat"),
        space: unnamed_space(),
    };
    let write = |backend: &dyn VectorIndex, entry| backend.upsert(entry, VectorEncoding::F32);
    apply(&mut w, write(&Flat(&store.snapshot()), entry.clone())).unwrap();
    let changed = VectorEntry {
        vector: vec![1.0, 0.0],
        ..entry
    };
    apply(&mut w, write(&Flat(&store.snapshot()), changed)).unwrap();
    let view = store.snapshot();
    let backend: &dyn VectorIndex = &Flat(&view);
    let hits = backend.search(
        &[1.0, 0.0],
        unnamed_space(),
        1,
        Some(MrlFunnel::new(1, 1)),
        &sees_all(),
    );
    assert_eq!(
        hits,
        [Hit {
            row: row.clone(),
            score: 1.0
        }]
    );
    assert!(view.scan(&TABLE_VECTOR_NODE, b"").is_empty());
    apply(&mut w, backend.remove(&row)).unwrap();
    assert_eq!(vectors_standing_in(&store.snapshot(), unnamed_space()), 0);
}

#[test]
fn erase_then_rebuild_only_relinks_surviving_half_vectors() {
    use crate::shapes::{KIND_RECORD, Source, WriteContext, Writer, WriterClass, record_key};
    use core_base::register::RegisterBuilder;

    let (store, mut w) = Store::open_in_memory();
    let mut kinds = RegisterBuilder::new("kind");
    for kind in crate::kinds() {
        kinds.declare(&NOTE, kind.name.clone(), kind).unwrap();
    }
    let kinds = kinds.close();
    let kind = kinds.get(&KIND_RECORD).unwrap();
    let by = WriteContext {
        writer: Writer {
            id: id("w"),
            class: WriterClass::Human,
        },
        at: Moment(1),
    };
    let [gone, stays] = [1, 2].map(|n| {
        let new = crate::NewRecord {
            place: world(),
            text: "abc".into(),
            fields: Default::default(),
            source: Source::Observed,
            level: 0,
            written_from: vec![],
            origin: vec![n],
            occurred: None,
        };
        let (rid, put) = crate::put_record(&store.snapshot(), kind, &by, new).unwrap();
        apply(&mut w, put).unwrap();
        record_key(rid)
    });
    drain_vectors(&store, &mut w, &Letters);
    let before = store.snapshot();
    let stored = crate::narrowed::stored_vector;
    assert!(stored(&before, &gone).is_some());
    let (_, batch) = crate::erase_begin(&before, &by, &gone).unwrap();
    apply(&mut w, batch).unwrap();
    let check = |view: &Snapshot| {
        let key = encode_row_key(&gone);
        assert!(view.get(&vector_key(&key)).is_none());
        assert!(view.get(&text_key(&key)).is_none());
        assert!(view.get(&node_key(&unnamed_space(), &key)).is_none());
        assert!(stored(view, &gone).is_none());
        let query = Query {
            vector: Letters.embed("abc"),
            limit: 5,
            ..Query::default()
        };
        let hits = search(view, &sees_all(), &query);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].row, stays);
    };
    check(&store.snapshot());
    remove(&store, &mut w, &stays);
    let both = [gone.clone(), stays.clone()];
    apply(
        &mut w,
        crate::index_arrived_many(&store.snapshot(), &both, &kinds),
    )
    .unwrap();
    drain_vectors(&store, &mut w, &Letters);
    let rebuilt = store.snapshot();
    check(&rebuilt);
    assert_eq!(vectors_standing_in(&rebuilt, unnamed_space()), 1);
    let key = node_key(&unnamed_space(), &encode_row_key(&stays));
    let node: NodeEntry = rebuilt.get(&key).unwrap().body().unwrap();
    assert!(node.neighbours.is_empty());
}
