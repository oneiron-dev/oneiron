use super::fixture::{Vault, everyone, human, id, record_at, whole};
use core_base::register::Name;
use core_memory::index::{
    self, BuiltInPhysicsEmbedder, Embedder, GraphVectorIndex, IndexDoc, MrlFunnel,
    PartitionedPhysicsIndex, PhysicsEmbedder, PhysicsRowMeta, PhysicsViewerSight, Query,
    VectorIndex, fwht_inplace, physics_embed_space,
};
use core_memory::{WriterClass, erase_begin, purge_step, words};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Indexed, RowKey, View};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn row(n: u8, text: &str) -> PhysicsRowMeta {
    PhysicsRowMeta {
        key: RowKey::new(Name::new("test.note"), vec![n]),
        place: whole(),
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
        place: whole(),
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

    let mut vault = Vault::new();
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
        let entries = index::entries_for(&vault.view(), &doc, &flags);
        vault.apply(&human(10), entries);
    }
    assert_eq!(vault.drain_vectors(11, &embedder), (docs.len(), 0));
    assert!(vault.store.markers(&index::WORK_VECTOR).is_empty());
    let view = vault.view();
    assert_eq!(index::vectors_standing_in(&view, space), docs.len());
    let mut scope = everyone();
    scope.at = Moment(12);
    scope.sights[0].floor = 0;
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
    vault.apply(&human(13), batch);
    let after = vault.view();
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
fn erase_step_apply_physics_erase_retires_reach_exact_and_idempotent() {
    let mut vault = Vault::new();
    let reader = viewer();
    let mut rows = [
        row(1, "espresso grinder adjustment"),
        row(2, "espresso grinder adjustment notes"),
        row(3, "espresso grinder pressure"),
        row(4, "espresso grinder temperature"),
    ];
    for i in 0..rows.len() {
        let at = 10 + i as u64;
        let from = if i == 1 {
            vec![rows[0].key.clone()]
        } else {
            Vec::new()
        };
        rows[i].key = record_at(
            &mut vault,
            &human(at),
            rows[i].place,
            &rows[i].text,
            from,
            &format!("espresso-{at}"),
        );
        rows[i].written_at = Moment(at);
    }
    // The erase crosses two partitions. Only the holder sees the derived row.
    rows[1].held = true;
    rows[1].readers.insert(reader.reader_id);
    let mut index = PartitionedPhysicsIndex::build(&rows, 64, 4);
    let search =
        |index: &PartitionedPhysicsIndex| index.search_phys_embed(&reader, "espresso grinder", 4).0;
    let before = search(&index);
    for row in &rows[..2] {
        assert!(before.iter().any(|(k, _)| k == &row.key));
    }
    let (_, begun) = erase_begin(&vault.view(), &human(20), &rows[0].key).unwrap();
    vault.apply(&human(20), begun);
    let marker = vault.store.markers(&words::WORK_ERASE_PURGE).pop().unwrap();
    let mut core = human(21);
    core.writer.class = WriterClass::Core;
    let step = purge_step(&vault.view(), &core, &marker).unwrap();
    vault.apply(&core, step.batch.clone());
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
    let docs = [
        "ceramic espresso grinder",
        "ceramic espresso grinder",
        "espresso grinder burr alignment",
        "ceramic espresso cups",
        "grinder settings for coffee",
    ]
    .map(String::from);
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

#[derive(Clone, Copy)]
enum Restriction {
    Held,
    Readers,
    Higher,
    Elsewhere,
    Early,
    Writer,
}

impl Restriction {
    fn row(self, n: u8, text: &str) -> PhysicsRowMeta {
        let mut r = row(n, text);
        match self {
            Self::Held | Self::Readers => {
                r.held = matches!(self, Self::Held);
                r.readers.insert(id("holder"));
            }
            Self::Higher => r.level = 1,
            Self::Elsewhere => r.place = Place::whole_world(id("elsewhere")),
            Self::Early => r.written_at = Moment(9),
            Self::Writer => r.writer_class = 65,
        }
        r
    }
}

#[test]
fn ft109_private_rows_cannot_change_public_hits_scores_or_support() {
    use Restriction::*;
    let question = "telescope lunar eclipse";
    let lure = format!("{question} {question}");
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
    let limited = PhysicsViewerSight {
        allowed_writer_mask: 1,
        since: Some(Moment(10)),
        until: Some(Moment(33)),
        ..viewer()
    };
    let filtered = [
        (Held, 10),
        (Higher, 10),
        (Elsewhere, 5),
        (Early, 5),
        (Writer, 5),
    ];
    let shared = [(Held, 6), (Readers, 6), (Higher, 6), (Elsewhere, 6)];
    for (reader, groups, held, elevated) in [
        (limited, filtered.as_slice(), 10, 10),
        (viewer(), shared.as_slice(), 12, 6),
    ] {
        let mut hidden = Vec::new();
        for &(policy, count) in groups {
            for _ in 0..count {
                hidden.push(policy.row(24 + hidden.len() as u8, &lure));
            }
        }
        assert!(public.iter().all(|r| reader.can_see(r)));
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
        assert_eq!(
            answers(&PartitionedPhysicsIndex::build(&all, 64, 3)),
            expected
        );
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
        let authorized = |index: &PartitionedPhysicsIndex,
                          who: &PhysicsViewerSight,
                          extra: &[PhysicsRowMeta]| {
            let (hits, _) = index.search_phys_embed(who, question, 64);
            let slater = index.search_phys_embed_slater(who, question, 64, 0.45);
            for r in extra {
                assert!(hits.iter().any(|(k, _)| *k == r.key));
                assert!(slater.iter().any(|(k, _)| *k == r.key));
            }
            if reader.since.is_some() {
                let keys = hits
                    .iter()
                    .map(|(k, _)| k)
                    .filter(|k| extra.iter().any(|r| &r.key == *k));
                assert!(keys.eq(extra.iter().map(|r| &r.key)));
            }
        };
        authorized(&index, &holder, &hidden[..held]);
        authorized(&index, &higher, &hidden[held..held + elevated]);
        if reader.since.is_some() {
            let mut changed = hidden.last().unwrap().clone();
            changed.writer_class = 0;
            changed.readers.insert(holder.reader_id);
            changed.text.push(' ');
            changed.text.push_str(question);
            index.upsert_row(changed.clone());
            assert_eq!(answers(&index), expected);
            changed.readers.clear();
            changed.written_at = Moment(34);
            index.upsert_row(changed);
            assert_eq!(answers(&index), expected);
        } else {
            let start = hidden.len();
            for (n, policy, suffix) in [
                (100, Held, "held"),
                (101, Readers, "restricted"),
                (102, Higher, "level1"),
                (103, Elsewhere, "elsewhere"),
            ] {
                let new = policy.row(n, &format!("{lure} {suffix}"));
                assert!(!reader.can_see(&new));
                index.upsert_row(new.clone());
                assert_eq!(answers(&index), expected);
                hidden.push(new);
            }
            authorized(&index, &holder, &hidden[start..start + 2]);
            authorized(&index, &higher, &hidden[start + 2..start + 3]);
        }
        let keys: Vec<_> = hidden.into_iter().map(|r| r.key).collect();
        assert_eq!(index.erase_exact_rows(&keys), keys.len());
        assert_eq!(answers(&index), expected);
        assert_eq!(index.erase_exact_rows(&keys), 0);
    }
}

const SPECTROGRAPH: &str = "spectrograph prism quartz aperture diffraction";
const CALIBRATION: &str = "spectrograph prism quartz observatory calibration";

#[test]
fn pauli_penalty_lowers_the_second_score_even_on_a_tie() {
    let idf = BTreeMap::new();
    let question = SPECTROGRAPH;
    for other in [CALIBRATION, question] {
        let docs = [question, other].map(String::from);
        let model = PhysicsEmbedder::build(0, &docs, &idf, 64, 3);
        let cosine = model.search_phys_embed(question, &idf, 2).0;
        assert_eq!(cosine.len(), 2);
        if other == question {
            assert_eq!(cosine[0].1, cosine[1].1);
        } else {
            assert!(cosine[0].1 > cosine[1].1 && cosine[1].1 > 0.0);
        }
        let slater = model.search_phys_embed_slater(question, &idf, 2, 0.45);
        let unpenalized = model.search_phys_embed_slater(question, &idf, 2, 0.0);
        assert_eq!(slater.len(), 2);
        assert!(slater[0].1 > slater[1].1 && slater[1].1 > 0.0);
        assert!(slater[1].1 < unpenalized[1].1);
    }
}

#[test]
fn slater_small_held_overlay_ranks_on_same_scale_as_large_public_partition() {
    let question = SPECTROGRAPH;
    let third = "spectrograph quartz diffraction collimator flange";
    let viewer = viewer();
    let holder = PhysicsViewerSight {
        reader_id: id("holder"),
        ..viewer.clone()
    };
    let higher = PhysicsViewerSight {
        max_level: 1,
        ..viewer.clone()
    };
    let public: Vec<_> = (0..14)
        .map(|n| {
            row(
                n,
                &format!("spectrograph prism station_{n} mirror_{}", n * 7 + 3),
            )
        })
        .collect();
    let mut index = PartitionedPhysicsIndex::build(&public, 64, 3);
    let (baseline, _) = index.search_phys_embed(&viewer, question, 64);
    let public_hits = |index: &PartitionedPhysicsIndex| {
        let embed = index.search_phys_embed(&viewer, question, 64).0;
        let slater = index.search_phys_embed_slater(&viewer, question, 64, 0.45);
        (bits(embed), bits(slater))
    };
    let expected = public_hits(&index);
    assert!(baseline.len() >= 12);

    let idf = BTreeMap::new();
    let one = PhysicsEmbedder::build(0, &[question.to_owned()], &idf, 64, 3);
    assert!(
        one.search_phys_embed_slater(question, &idf, 0, 0.45)
            .is_empty()
    );
    let cosine = one.search_phys_embed(question, &idf, 1).0;
    let slater = one.search_phys_embed_slater(question, &idf, 1, 0.45);
    assert_eq!((cosine.len(), slater.len()), (1, 1));
    assert!(cosine[0].1 > baseline[0].1);
    assert_eq!(slater[0].1, (10.0 + 0.35 * f64::from(cosine[0].1)) as f32);
    let first = Restriction::Held.row(100, question);
    let second = Restriction::Held.row(101, CALIBRATION);
    let third = Restriction::Held.row(102, third);
    let scores = [&first, &second, &third].map(|r| {
        index.upsert_row(r.clone());
        let hits = index.search_phys_embed_slater(&holder, question, 10, 0.45);
        assert_eq!(hits.len(), 10);
        assert_eq!(hits[0].0, first.key);
        assert!(hits.iter().all(|(_, s)| s.is_finite() && *s > 0.0));
        assert_eq!(public_hits(&index), expected);
        let top = hits[0].1;
        assert!(top > 9.0 && top < 11.0);
        if r.key == first.key {
            assert!(top > 10.0);
            let embed = index.search_phys_embed(&holder, question, 10).0;
            assert_eq!(embed[0].0, first.key);
        } else if r.key == second.key {
            let (_, next) = hits.iter().find(|(k, _)| *k == second.key).unwrap();
            assert!(*next > 9.0 && *next < top);
        }
        top
    });
    assert!(scores.windows(2).all(|p| (p[0] - p[1]).abs() < 0.5));
    let empty = index.search_phys_embed_slater(&holder, question, 0, 0.45);
    assert!(empty.is_empty());

    let elevated = Restriction::Higher.row(103, question);
    index.upsert_row(elevated.clone());
    let hits = index.search_phys_embed_slater(&higher, question, 10, 0.45);
    assert_eq!(hits.len(), 10);
    assert_eq!(hits[0].0, elevated.key);
    assert!(hits[0].1 > 10.0 && hits[0].1 < 11.0);
    assert!(hits.iter().any(|(k, _)| public.iter().any(|r| r.key == *k)));
    assert_eq!(public_hits(&index), expected);
}
