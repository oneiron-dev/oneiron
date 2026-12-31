//! Stored vector formats and retrieval over the real index laboratory.

use super::graph_selected::Written;
use super::*;
use crate::index::vector_codec::{VectorRow, VectorRowRef};
use crate::stored;
use core_rows::store::{Expected, Want};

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
fn vector_i8_batch_mixed_encodings_search_and_funnel() {
    let (store, mut w) = Store::open_in_memory();
    let rows = [
        ("legacy", "1 2 1", VectorEncoding::F32),
        ("half", "1 1 1", VectorEncoding::F16),
        ("full", "1 0 0", VectorEncoding::F32),
        ("byte", "1 0.25 1", VectorEncoding::I8),
    ];
    let space = unnamed_space();
    for (name, text, encoding) in rows {
        let row = key(&NOTE, name);
        let document = doc(&row, world(), 1, 0, text, &[]);
        index(&store, &mut w, &document);
        let entry = VectorEntry {
            of: IndexedRow::of(&document),
            vector: Written.embed(text).unwrap(),
            text: text_fingerprint(text),
            space,
        };
        let view = store.snapshot();
        let batch = if name == "legacy" {
            Flat(&view).upsert(entry, encoding)
        } else {
            GraphVectorIndex::new(&view).upsert(entry, encoding)
        };
        apply(&mut w, batch).unwrap();
    }
    let search_rows = |view: &Snapshot, funnel| {
        GraphVectorIndex::new(view).search(&[1.0, 0.0, 1.0], space, 4, funnel, &sees_all())
    };
    let before = store.snapshot();
    let exact = search_rows(&before, None);
    assert_eq!(
        exact.iter().map(|hit| hit.row.clone()).collect::<Vec<_>>(),
        ["byte", "half", "full", "legacy"].map(|name| key(&NOTE, name))
    );
    // The full vector wins on the prefix alone; rescoring puts the I8 row first.
    let funnel = Some(MrlFunnel::new(2, 2));
    assert_eq!(
        search_rows(&before, funnel),
        [exact[0].clone(), exact[2].clone()]
    );
    for (name, text, encoding) in rows {
        let row = key(&NOTE, name);
        let vector = vector_key(&encode_row_key(&row));
        let old = VectorRow::read(&before.get(&vector).unwrap()).unwrap();
        assert_eq!(old.vector.encoding(), encoding);
        index(&store, &mut w, &doc(&row, room("next"), 2, 1, text, &[]));
        let new = store.snapshot().get(&vector).unwrap();
        assert_eq!(VectorRow::read(&new).unwrap().vector, old.vector);
        assert_eq!(
            stored::read_whole::<VectorEntry>(&new.body).is_some(),
            name == "legacy"
        );
    }
    assert_eq!(search_rows(&store.snapshot(), None), exact);
}

#[test]
fn vector_i8_batch_upsert_many_cuts_node_writes_and_matches_search() {
    let (single, mut sw) = Store::open_in_memory();
    let (many, mut mw) = Store::open_in_memory();
    let mut keys = Vec::new();
    let mut single_puts = 0;
    let node_puts = |batch: &Batch| {
        batch
            .wants
            .iter()
            .filter(|want| matches!(want, Want::Put(draft) if draft.key.table == TABLE_VECTOR_NODE))
            .count()
    };
    for n in 0..64 {
        let row = key(&NOTE, &format!("r{n:02}"));
        // Scale one: the default F16 and I8 represent these components exactly.
        let document = doc(&row, world(), 1, 0, &format!("127 {n} 0"), &[]);
        index(&single, &mut sw, &document);
        index(&many, &mut mw, &document);
        let encoded = encode_row_key(&row);
        let VectorFill::Filled(batch) = vector_fill(&single.snapshot(), &encoded, &Written) else {
            panic!("owed")
        };
        single_puts += node_puts(&batch);
        apply(&mut sw, batch).unwrap();
        keys.push(encoded);
    }
    let fill =
        vector_fill_batch_with_encoding(&many.snapshot(), &keys, &Written, VectorEncoding::I8);
    assert_eq!(fill.cleared, keys);
    assert!(fill.no_answer.is_empty());
    assert_eq!(node_puts(&fill.batch), keys.len());
    assert!(node_puts(&fill.batch) < single_puts);
    let mut expected = BTreeSet::new();
    for guard in &fill.batch.expects {
        assert!(expected.insert(&guard.key));
    }
    assert_eq!(expected.len(), keys.len() * 2);
    apply(&mut mw, fill.batch).unwrap();
    let view = many.snapshot();
    let space = unnamed_space();
    for encoded in &keys {
        let node = view.get(&node_key(&space, encoded)).unwrap();
        assert_eq!(
            node.body::<NodeEntry>().unwrap().neighbours.len(),
            keys.len() - 1
        );
        let row = view.get(&vector_key(encoded)).unwrap();
        assert_eq!(
            VectorRowRef::parse(&row.body).unwrap().encoding,
            VectorEncoding::I8
        );
    }
    let top = |view: &Snapshot| {
        GraphVectorIndex::new(view).search(&[127.0, 31.0, 0.0], space, 10, None, &sees_all())
    };
    let hits = top(&single.snapshot());
    assert_eq!(hits.len(), 10);
    assert_eq!(top(&view), hits);
}

#[test]
fn vector_i8_batch_relinks_and_new_vectors_share_one_guarded_graph() {
    let (store, mut w) = Store::open_in_memory();
    let space = unnamed_space();
    let [linked, held, fresh, empty, nan, blank] = [
        ("linked", "1 0"),
        ("held", "1 0.5"),
        ("fresh", "0 1"),
        ("empty", "none"),
        ("nan", "1 NaN"),
        ("blank", " "),
    ]
    .map(|(name, text)| {
        let row = key(&NOTE, name);
        index(&store, &mut w, &doc(&row, world(), 1, 0, text, &[]));
        encode_row_key(&row)
    });
    let unanswered = vector_fill_batch(&store.snapshot(), std::slice::from_ref(&fresh), &Silent);
    assert_eq!(unanswered.no_answer, [fresh.clone()]);
    assert!(unanswered.cleared.is_empty() && unanswered.batch.is_empty());
    let initial = [linked.clone(), held.clone()];
    let fill = vector_fill_batch(&store.snapshot(), &initial, &Written);
    apply(&mut w, fill.batch).unwrap();
    apply(&mut w, Batch::new().delete(node_key(&space, &held))).unwrap();
    let wrong = encode_row_key(&key(&NOTE, "wrong"));
    let text = store.snapshot().get(&text_key(&fresh)).unwrap();
    let copy = stored::draft(
        text_key(&wrong),
        TABLE_TEXT,
        world(),
        &text.body::<TextEntry>().unwrap(),
    );
    apply(&mut w, Batch::new().put(copy)).unwrap();
    let view = store.snapshot();
    let missing = encode_row_key(&key(&NOTE, "missing"));
    let resolved = vec![
        linked.clone(),
        held.clone(),
        fresh.clone(),
        fresh.clone(),
        held.clone(),
        vec![],
        missing,
        wrong,
        blank,
    ];
    let mut markers = resolved.clone();
    markers.extend([empty.clone(), nan.clone()]);
    let fill = vector_fill_batch_with_encoding(&view, &markers, &Written, VectorEncoding::I8);
    assert_eq!(fill.cleared, resolved);
    assert_eq!(fill.no_answer, [empty, nan]);
    let mut expected = BTreeMap::new();
    for guard in &fill.batch.expects {
        assert!(expected.insert(guard.key.clone(), guard.is).is_none());
    }
    for key in [text_key(&held), text_key(&fresh), node_key(&space, &linked)] {
        assert_eq!(
            expected[&key],
            Expected::Version(view.get(&key).unwrap().version())
        );
    }
    assert_eq!(expected.len(), 5);
    assert_eq!(fill.batch.wants.len(), 4); // One vector, three node lists.
    apply(&mut w, fill.batch).unwrap();
    let after = store.snapshot();
    assert_eq!(after.get(&vector_key(&held)), view.get(&vector_key(&held)));
    for encoded in [linked, held, fresh] {
        let node = after.get(&node_key(&space, &encoded)).unwrap();
        assert_eq!(node.body::<NodeEntry>().unwrap().neighbours.len(), 2);
    }
}

#[test]
fn vector_i8_batch_upsert_many_last_write_moves_between_active_spaces() {
    let (store, mut w) = Store::open_in_memory();
    let old = unnamed_space();
    let new = id("new");
    let entry = |name, space| VectorEntry {
        of: IndexedRow::of(&doc(&key(&NOTE, name), world(), 1, 0, "1", &[])),
        text: text_fingerprint("1"),
        vector: vec![1.0],
        space,
    };
    let seed = GraphVectorIndex::new(&store.snapshot())
        .upsert_many(vec![entry("a", old), entry("b", old)], VectorEncoding::I8);
    apply(&mut w, seed).unwrap();
    let batch = GraphVectorIndex::new(&store.snapshot()).upsert_many(
        vec![
            entry("a", old),
            entry("c", old),
            entry("d", new),
            entry("a", new),
        ],
        VectorEncoding::I8,
    );
    let mut written = BTreeSet::new();
    for want in &batch.wants {
        let key = match want {
            Want::Put(draft) => &draft.key,
            Want::Delete(key) => key,
            Want::Owe { .. } => panic!("no marker owed"),
        };
        assert!(written.insert(key));
    }
    apply(&mut w, batch).unwrap();
    let view = store.snapshot();
    let encoded = |name| encode_row_key(&key(&NOTE, name));
    assert!(view.get(&node_key(&old, &encoded("a"))).is_none());
    let moved = view.get(&vector_key(&encoded("a"))).unwrap();
    assert_eq!(read_vector_entry(&moved).unwrap().space, new);
    for (space, name, neighbour) in [(old, "b", "c"), (new, "a", "d")] {
        let node = view.get(&node_key(&space, &encoded(name))).unwrap();
        assert_eq!(
            node.body::<NodeEntry>().unwrap().neighbours,
            [encoded(neighbour)]
        );
    }
}

#[test]
fn vector_batch_no_answer_repeat_never_places_unanswered_marker_in_cleared_and_calls_embedder_once()
{
    use std::cell::RefCell;

    struct Counting {
        calls: RefCell<BTreeMap<String, usize>>,
    }

    impl Embedder for Counting {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            *self.calls.borrow_mut().entry(text.to_string()).or_default() += 1;
            match text {
                "none" => None,
                "empty" => Some(vec![]),
                "nan" => Some(vec![f32::NAN, 1.0]),
                "fresh" => Some(vec![0.0, 1.0]),
                _ => Some(vec![1.0, 0.0]),
            }
        }
    }

    let (store, mut w) = Store::open_in_memory();
    let space = unnamed_space();
    let [linked, held, fresh, none, empty, nan] = [
        ("linked", "1 0"),
        ("held", "1 0.5"),
        ("fresh", "fresh"),
        ("none", "none"),
        ("empty", "empty"),
        ("nan", "nan"),
    ]
    .map(|(name, text)| {
        let row = key(&NOTE, name);
        index(&store, &mut w, &doc(&row, world(), 1, 0, text, &[]));
        encode_row_key(&row)
    });
    let seed = vector_fill_batch(&store.snapshot(), &[linked.clone(), held.clone()], &Written);
    apply(&mut w, seed.batch).unwrap();
    apply(&mut w, Batch::new().delete(node_key(&space, &held))).unwrap();

    let corrupt = b"not-a-row-key".to_vec();
    let markers = vec![
        none.clone(),
        none.clone(),
        empty.clone(),
        fresh.clone(),
        empty.clone(),
        nan.clone(),
        held.clone(),
        corrupt.clone(),
        fresh.clone(),
        nan.clone(),
        held.clone(),
        linked.clone(),
        linked.clone(),
        none.clone(),
    ];
    let embedder = Counting {
        calls: RefCell::new(BTreeMap::new()),
    };
    let view = store.snapshot();
    let fill = vector_fill_batch_with_encoding(&view, &markers, &embedder, VectorEncoding::I8);

    assert_eq!(
        fill.cleared,
        vec![
            fresh.clone(),
            held.clone(),
            corrupt,
            fresh.clone(),
            held.clone(),
            linked.clone(),
            linked,
        ]
    );
    assert_eq!(
        fill.no_answer,
        vec![
            none.clone(),
            none.clone(),
            empty.clone(),
            empty.clone(),
            nan.clone(),
            nan.clone(),
            none.clone(),
        ]
    );
    let cleared_set: BTreeSet<&Vec<u8>> = fill.cleared.iter().collect();
    let no_answer_set: BTreeSet<&Vec<u8>> = fill.no_answer.iter().collect();
    assert!(cleared_set.is_disjoint(&no_answer_set));
    assert_eq!(fill.cleared.len() + fill.no_answer.len(), markers.len());
    for unanswered in [&none, &empty, &nan] {
        assert!(!cleared_set.contains(unanswered));
        assert!(no_answer_set.contains(unanswered));
    }

    assert_eq!(
        *embedder.calls.borrow(),
        BTreeMap::from([
            ("empty".to_string(), 1),
            ("fresh".to_string(), 1),
            ("nan".to_string(), 1),
            ("none".to_string(), 1),
        ])
    );

    let mut expected = BTreeSet::new();
    for guard in &fill.batch.expects {
        assert!(expected.insert(guard.key.clone()));
    }
    assert!(expected.contains(&text_key(&fresh)));
    assert!(expected.contains(&text_key(&held)));
    for unanswered in [&none, &empty, &nan] {
        assert!(!expected.contains(&text_key(unanswered)));
    }
    apply(&mut w, fill.batch).unwrap();
    let after = store.snapshot();
    assert!(after.get(&vector_key(&fresh)).is_some());
    assert!(after.get(&node_key(&space, &held)).is_some());
    for unanswered in [&none, &empty, &nan] {
        assert!(after.get(&vector_key(unanswered)).is_none());
    }
}
