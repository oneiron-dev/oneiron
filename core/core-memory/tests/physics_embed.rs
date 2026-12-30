//! The Store-facing tests use the real in-memory Store and its marker batches.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::{
    self, BuiltInPhysicsEmbedder, Embedder, GraphVectorIndex, IndexDoc, MrlFunnel,
    PartitionedPhysicsIndex, PhysicsEmbedder, PhysicsRowMeta, PhysicsViewerSight, Query,
    VectorFill, VectorIndex, fwht_inplace, physics_embed_space,
};
use core_memory::shapes::KIND_RECORD;
use core_memory::{
    NewRecord, Source, WriteContext, Writer, WriterClass, erase_begin, kinds, purge_step,
    put_record, record_key, words,
};
use core_rows::scope::{Moment, Place, ScopeValue, Sight, Window};
use core_rows::store::{Change, Indexed, Op, RowKey, Stamp, View};
use core_store::Store;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.memory.physics"), &[name.as_bytes()])
}

fn stamp(at: u64) -> Stamp {
    Stamp {
        who: id("writer"),
        when: Moment(at),
        basis: id("act"),
        machine: id("machine"),
    }
}

fn row(n: u8, text: &str) -> PhysicsRowMeta {
    PhysicsRowMeta {
        key: RowKey::new(Name::new("test.note"), vec![n]),
        place: Place::whole_world(id("world")),
        level: 0,
        held: false,
        readers: BTreeSet::new(),
        writer_class: 0,
        written_at: Moment(10),
        text: text.to_owned(),
    }
}

fn viewer() -> PhysicsViewerSight {
    PhysicsViewerSight {
        place: Place::whole_world(id("world")),
        max_level: 0,
        reader_id: id("reader"),
        allowed_writer_mask: u64::MAX,
        since: None,
        until: None,
    }
}

proptest! {
    #[test]
    fn fwht_is_exact_orthogonal_involution(values in prop::collection::vec(-1.0f64..1.0, 512)) {
        for dim in [64, 128, 256, 512] {
            let original = &values[..dim];
            let mut v = original.to_vec();
            let norm = |x: &[f64]| x.iter().map(|v| v * v).sum::<f64>().sqrt();
            fwht_inplace(&mut v);
            prop_assert!((norm(&v) - norm(original)).abs() < 1e-11);
            fwht_inplace(&mut v);
            for (a, b) in v.iter().zip(original) {
                prop_assert!((a - b).abs() < 1e-11);
            }
        }
    }
}

#[test]
fn builtin_physics_embedder_integrates_with_vector_fill_mrl_funnel_and_me8_erase() {
    let embedder = BuiltInPhysicsEmbedder::default();
    let space = embedder.space();
    assert_eq!(space, physics_embed_space());
    assert_eq!(embedder.embed(" \n\t"), None);
    assert_eq!(embedder.progress(), Some(0));
    for (requested, dim) in [(1, 64), (65, 128), (255, 256), (700, 512)] {
        let e = BuiltInPhysicsEmbedder::with_dim(requested);
        assert_eq!(e.space() == space, dim == 256);
        assert_eq!(e.embed("grinder").unwrap().len(), dim);
    }

    let (store, mut write) = Store::open_in_memory();
    let docs = [
        row(1, "ceramic espresso grinder in Kyoto"),
        row(2, "京都の抹茶と日本庭園"),
        row(3, "satellite telemetry and orbital mechanics"),
    ];
    let flags = Indexed {
        vector: true,
        ..Indexed::default()
    };
    for r in &docs {
        let mut doc = IndexDoc::new(r.key.clone(), r.place, r.written_at, r.level);
        doc.text = Some(r.text.clone());
        let entries = index::entries_for(&store.snapshot(), &doc, &flags);
        write
            .apply(Change::from_batch(entries, &stamp(10)))
            .unwrap();
    }
    for marker in store.markers(&index::WORK_VECTOR) {
        let VectorFill::Filled(batch) =
            index::vector_fill(&store.snapshot(), &marker.key, &embedder)
        else {
            panic!("the built-in embedder answers immediately");
        };
        let mut change = Change::from_batch(batch, &stamp(11));
        change.ops.push(Op::Clear {
            work: marker.work,
            key: marker.key,
            token: marker.token,
        });
        write.apply(change).unwrap();
    }
    let view = store.snapshot();
    assert_eq!(index::vectors_standing_in(&view, space), docs.len());
    let scope = ScopeValue {
        reader: id("reader"),
        at: Moment(12),
        sights: vec![Sight {
            place: docs[0].place,
            window: Window::ALWAYS,
            floor: 0,
        }],
    };
    let graph = GraphVectorIndex::new(&view);
    let funnel = MrlFunnel::new(64, 16);
    for (question, expected) in [
        ("ceramic esprzsso grznder", &docs[0]),
        ("京都の抹茶", &docs[1]),
    ] {
        let v = embedder.embed_question(question, 0).unwrap();
        assert_eq!(v.len(), 256);
        assert!(v.iter().all(|x| x.is_finite()));
        assert!((v.iter().map(|x| x * x).sum::<f32>().sqrt() - 1.0).abs() < 1e-6);
        let hits = graph.search(&v, space, 3, Some(funnel), &scope);
        assert_eq!(hits[0].row, expected.key);
        let query = Query {
            vector: Some(v),
            vector_space: Some(space),
            limit: 3,
            ..Query::default()
        };
        assert_eq!(index::search(&view, &scope, &query)[0].row, expected.key);
    }

    let removed = &docs[0];
    let batch = index::remove_entries(&view, &removed.key);
    write.apply(Change::from_batch(batch, &stamp(13))).unwrap();
    let after = store.snapshot();
    let encoded = index::encode_row_key(&removed.key);
    for key in [
        index::vector_key(&encoded),
        index::text_key(&encoded),
        index::node_key(&space, &encoded),
    ] {
        assert!(after.get(&key).is_none());
    }
    let wanted = embedder.embed(&removed.text).unwrap();
    let hits = GraphVectorIndex::new(&after).search(&wanted, space, 3, Some(funnel), &scope);
    assert!(hits.iter().all(|hit| hit.row != removed.key));
    assert_eq!(index::vectors_standing_in(&after, space), docs.len() - 1);
}

#[test]
fn physics_embedder_exact_erase_parity_under_active_soft_zca_bg_and_ridge() {
    // Above 101 even after erasure: neither lambda is pinned at its lower bound.
    let docs: Vec<_> = (0..107)
        .map(|i| {
            let topic = ["orchard", "quartz", "turbine", "teapot", "terrace"][i % 5];
            format!(
                "Station {i} {topic} sensor reading {} on route R{}",
                i * 31,
                i % 13
            )
        })
        .collect();
    let idf = BTreeMap::new();
    let mut model = PhysicsEmbedder::build(1, &docs, &idf, 128, 8);
    assert!(!model.bg_modes.is_empty());
    assert!(model.erase_exact(0));
    assert!(!model.active[0] && model.whitened_vecs[0].is_empty());
    assert!(!model.erase_exact(0));
    let fresh = PhysicsEmbedder::build(1, &docs[1..], &idf, 128, 8);
    assert_eq!(model.n_active, fresh.n_active);
    assert!(!model.bg_modes.is_empty());
    assert_eq!(model.ridge_lam_sharp, fresh.ridge_lam_sharp);
    assert_eq!(model.ridge_lam_smooth, fresh.ridge_lam_smooth);
    assert_eq!(model.mrl_order, fresh.mrl_order);
    let mut drift = 0.0_f64;
    for (i, b) in fresh.whitened_vecs.iter().enumerate() {
        let a = &model.whitened_vecs[i + 1];
        assert_eq!(a.len(), 128);
        for (x, y) in a.iter().zip(b) {
            drift = drift.max((x - y).abs());
        }
        let ordered = model.mrl_ordered_f32(a);
        assert_eq!(ordered, fresh.mrl_ordered_f32(b));
        let prefix = model.mrl_prefix(a, 64);
        let norm = ordered[..64].iter().map(|v| v * v).sum::<f32>().sqrt();
        assert_eq!(prefix.len(), 64);
        for (x, y) in prefix.iter().zip(&ordered) {
            assert!((x - f64::from(y / norm)).abs() < 1e-6);
        }
    }
    assert!(drift < 1e-12, "maximum whitening drift {drift}");
    let question = "quartz sensor reading R4";
    let hits = model.search_phys_ridge(question, &idf, docs.len());
    let reference = fresh.search_phys_ridge(question, &idf, docs.len());
    assert!(!reference.is_empty());
    assert_eq!(hits.len(), reference.len());
    for ((i, a), (j, b)) in hits.into_iter().zip(reference) {
        assert_eq!(i, j + 1);
        assert!((a - b).abs() < 1e-10);
    }
}

fn bits<K>(hits: Vec<(K, f32)>) -> Vec<(K, u32)> {
    hits.into_iter()
        .map(|(key, score)| (key, score.to_bits()))
        .collect()
}

#[test]
fn ft109_zero_leakage_from_held_higher_level_other_place_window_and_writer() {
    let reader = PhysicsViewerSight {
        allowed_writer_mask: 1,
        since: Some(Moment(10)),
        until: Some(Moment(33)),
        ..viewer()
    };
    let public: Vec<_> = (0..24)
        .map(|n| {
            let mut r = row(
                n,
                &format!("telescope mirror {n} observatory sector {}", n % 7),
            );
            r.written_at = Moment(10 + u64::from(n));
            r
        })
        .collect();
    assert!(public.iter().all(|r| reader.can_see(r)));
    let question = "telescope lunar eclipse";
    let hidden: Vec<_> = (24..59)
        .map(|n| {
            let mut r = row(n, &format!("{question} {question}"));
            match n {
                24..=33 => {
                    r.held = true;
                    r.readers.insert(id("holder"));
                }
                34..=43 => r.level = 1,
                44..=48 => r.place = Place::whole_world(id("elsewhere")),
                49..=53 => r.written_at = Moment(9),
                _ => r.writer_class = 65,
            }
            r
        })
        .collect();
    assert!(hidden.iter().all(|r| !reader.can_see(r)));
    let answers = |index: &PartitionedPhysicsIndex| {
        let (hits, support) = index.search_phys_embed(&reader, question, 64);
        let slater = index.search_phys_embed_slater(&reader, question, 64, 0.45);
        let ridge = index.search_phys_ridge(&reader, question, 64);
        assert!(!hits.is_empty() && !slater.is_empty() && !ridge.is_empty());
        (bits(hits), support.to_bits(), bits(slater), bits(ridge))
    };
    let expected = answers(&PartitionedPhysicsIndex::build(&public, 64, 3));
    let mut all = public.clone();
    all.extend_from_slice(&hidden);
    all.reverse();
    let mut index = PartitionedPhysicsIndex::build(&all, 64, 3);
    assert_eq!(answers(&index), expected);

    let holder = PhysicsViewerSight {
        reader_id: id("holder"),
        ..reader.clone()
    };
    let higher = PhysicsViewerSight {
        max_level: 1,
        ..reader.clone()
    };
    for (authorized, extra) in [(&holder, &hidden[..10]), (&higher, &hidden[10..20])] {
        let (hits, _) = index.search_phys_embed(authorized, question, 64);
        let added: Vec<_> = hits
            .into_iter()
            .filter(|(key, _)| extra.iter().any(|r| r.key == *key))
            .collect();
        assert_eq!(added.len(), extra.len());
        for ((key, _), r) in added.iter().zip(extra) {
            assert_eq!(key, &r.key);
        }
    }

    // Change an excluded writer to a readers-only row and back to an out-of-window row.
    let mut changed = hidden.last().unwrap().clone();
    changed.writer_class = 0;
    changed.readers.insert(holder.reader_id);
    changed.text.push_str(" telescope lunar eclipse");
    index.upsert_row(changed.clone());
    assert_eq!(answers(&index), expected);
    changed.readers.clear();
    changed.written_at = Moment(34);
    index.upsert_row(changed);
    assert_eq!(answers(&index), expected);
    let keys: Vec<_> = hidden.iter().map(|r| r.key.clone()).collect();
    assert_eq!(index.erase_exact_rows(&keys), keys.len());
    assert_eq!(answers(&index), expected);
    assert_eq!(index.erase_exact_rows(&keys), 0);
}

#[test]
fn erase_step_apply_physics_erase_retires_reach_exact_and_idempotent() {
    let (store, mut write) = Store::open_in_memory();
    let kind = kinds().into_iter().find(|k| k.name == KIND_RECORD).unwrap();
    let reader = viewer();
    let context = |at, class| WriteContext {
        writer: Writer {
            id: stamp(at).who,
            class,
        },
        at: Moment(at),
    };
    let mut rows = [
        row(1, "espresso grinder adjustment"),
        row(2, "espresso grinder adjustment notes"),
        row(3, "espresso grinder pressure"),
        row(4, "espresso grinder temperature"),
    ];
    for i in 0..rows.len() {
        let at = 10 + i as u64;
        let record = NewRecord {
            place: rows[i].place,
            text: rows[i].text.clone(),
            fields: Default::default(),
            source: Source::Observed,
            level: 0,
            written_from: if i == 1 {
                vec![rows[0].key.clone()]
            } else {
                Vec::new()
            },
            origin: vec![i as u8],
            occurred: None,
        };
        let (rid, batch) = put_record(
            &store.snapshot(),
            &kind,
            &context(at, WriterClass::Human),
            record,
        )
        .unwrap();
        write.apply(Change::from_batch(batch, &stamp(at))).unwrap();
        rows[i].key = record_key(rid);
        rows[i].written_at = Moment(at);
    }
    // The derived row lives in the reader's private overlay, not the root's partition.
    rows[1].held = true;
    rows[1].readers.insert(reader.reader_id);
    let mut index = PartitionedPhysicsIndex::build(&rows, 64, 4);
    let search =
        |index: &PartitionedPhysicsIndex| index.search_phys_embed(&reader, "espresso grinder", 4).0;
    let before = search(&index);
    for row in &rows[..2] {
        assert!(before.iter().any(|(k, _)| k == &row.key));
    }
    let (_, begun) = erase_begin(
        &store.snapshot(),
        &context(20, WriterClass::Human),
        &rows[0].key,
    )
    .unwrap();
    write.apply(Change::from_batch(begun, &stamp(20))).unwrap();
    let marker = store.markers(&words::WORK_ERASE_PURGE).pop().unwrap();
    let step = purge_step(&store.snapshot(), &context(21, WriterClass::Core), &marker).unwrap();
    write
        .apply(Change::from_batch(step.batch.clone(), &stamp(21)))
        .unwrap();
    assert_eq!(step.apply_physics_erase(&mut index), 2);
    let after = search(&index);
    let fresh = search(&PartitionedPhysicsIndex::build(&rows[2..], 64, 4));
    assert!(!fresh.is_empty());
    assert_eq!(after.len(), fresh.len());
    for ((key, score), (expected, reference)) in after.iter().zip(fresh) {
        assert_eq!(key, &expected);
        assert!(!step.retire.contains(key));
        assert!((score - reference).abs() < 1e-12);
    }
    assert_eq!(step.apply_physics_erase(&mut index), 0);
    assert_eq!(bits(search(&index)), bits(after));
}

#[test]
fn slater_pauli_order_monotonic_and_deterministic() {
    let docs: Vec<_> = [
        "ceramic espresso grinder",
        "ceramic espresso grinder",
        "espresso grinder burr alignment",
        "ceramic espresso cups",
        "grinder settings for coffee",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let idf = BTreeMap::new();
    let model = PhysicsEmbedder::build(1, &docs, &idf, 128, 4);
    let search = || model.search_phys_embed_slater(&docs[0], &idf, docs.len(), 0.95);
    let hits = search();
    assert!(hits.len() >= 3);
    assert_eq!(hits[0].0, 0);
    assert_ne!(hits[1].0, 1, "a distinct facet precedes the duplicate");
    assert!(hits.iter().all(|(_, s)| s.is_finite() && *s > 0.0));
    assert!(hits.windows(2).all(|pair| pair[0].1 > pair[1].1));
    assert_eq!(bits(hits), bits(search()));
}
