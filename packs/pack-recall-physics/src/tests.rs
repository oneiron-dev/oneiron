use super::*;
use arms::*;
use core_pack_api::{
    FormNames,
    rows::{memory::TABLE_RECORD, scope::Moment, store::RowKey},
};
use forms_recall_ranking::ArmRows;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 c86e5838968e650d629e3ea38744b668a1b7923c9cf169d357e5db0fe83667b2",
    );
}

#[test]
fn declaration_and_forms_cover_the_eleven_sighted_reads() {
    let d = declaration();
    core_pack::validate(&d).unwrap();
    assert_eq!(body().pin(), d.pin());
    assert_eq!(d.files, vec![FileDecl::of("PACK.md", PACK_TEXT)]);
    assert_eq!(d.verbs.len(), 11);
    for v in &d.verbs {
        assert!(v.name.as_str().starts_with("recall_physics.arm."));
        assert_eq!((&v.input, &v.output), (&names::ARM_ASKED, &names::ARM_ROWS));
        assert!(v.answer_not_kept);
        assert!(
            d.verb_marks
                .contains(&(v.name.clone(), VerbMark::RequiresReadSight))
        );
        for role in [MEMBER, STEWARD, DELEGATE] {
            assert!(
                d.words
                    .role_presets
                    .iter()
                    .any(|p| p.role == role && p.powers.contains(&v.name))
            );
        }
    }
    let mut walker = FormNames::default();
    forms(&mut walker);
    assert_eq!(walker.against(&d), Ok(2));
}

fn key(i: u8) -> RowKey {
    RowKey::new(TABLE_RECORD, vec![i; 16])
}

fn rank(arm: Name, question: &str, texts: &[&str], seeds: &[u8]) -> ArmRows {
    let docs = texts
        .iter()
        .enumerate()
        .map(|(i, s)| (key(i as u8), (Moment(i as u64 * 1000), s.to_string())))
        .collect();
    let asked = ArmAsked {
        question: question.into(),
        seeds: seeds.iter().copied().map(key).collect(),
        rows: Some(20),
        with: [("dim".into(), "128".into())].into(),
        ..Default::default()
    };
    corpus::rank(&arm, &asked, docs, false, &|| Ok(())).unwrap()
}

#[test]
fn all_arms_handle_empty_and_one_visible_turn() {
    for arm in ALL {
        let q = "Kyoto espresso";
        assert_eq!(rank(arm.clone(), q, &[], &[]), ArmRows::default());
        assert_eq!(rank(arm.clone(), "  ", &[q], &[]), ArmRows::default());
        let answer = rank(arm.clone(), q, &[q], &[]);
        assert_eq!(answer.rows.len(), 1, "{arm}");
        assert_eq!(answer.rows[0].key, key(0));
        assert!(answer.rows[0].score > 0. && answer.rows[0].score.is_finite());
        assert!(!answer.stopped_at_limit);
    }
}

#[test]
fn whitened_cosine_ridge_and_single_pass_find_a_named_instrument() {
    let mut docs = vec!["guitar shipment packing notes"; 12];
    let query = "Mistral chromatic harmonica";
    docs[7] = query;
    for name in [PHYS_EMBED, PHYS_RIDGE, PHYSICS_FAST] {
        let hits = rank(name.clone(), query, &docs, &[]);
        assert_eq!(hits.rows[0].key, key(7), "{name}");
    }
}

#[test]
fn maxsim_recovers_a_buried_passage() {
    let filler =
        "routine architecture discussion about generic project layout and meetings ".repeat(20);
    let fact = format!(
        "{filler} On April 20 Bryan and Alice launched the Kyoto ceramic espresso press {filler}"
    );
    let hits = rank(
        PHYS_MAXSIM,
        "Kyoto ceramic espresso press Bryan",
        &[&filler, &fact, "general hardware details"],
        &[],
    );
    assert_eq!(hits.rows[0].key, key(1));
}

#[test]
fn feedback_rescues_a_zero_overlap_row_through_a_rare_bridge() {
    let mut docs = vec!["staff meeting reports"; 40];
    docs[0] = "grinder calibration axolotl";
    docs[1] = "axolotls grinder calibration";
    docs[2] = "axolotl";
    let hits = rank(PHYS_PRF_R2, "grinder calibration", &docs, &[0, 1]);
    assert_eq!(hits.rows[0].key, key(2));
}

#[test]
fn recall_honest_fixes_zero_evidence_returns_empty_across_triband_and_slater() {
    for arm in [
        PHYSICS_FAST,
        PHYSICS_TRIBAND,
        PHYSICS_SLEEP,
        PHYSICS_SEEDED,
        PHYS_EMBED_SLATER,
    ] {
        for (q, doc) in [("the", "cedar"), ("cedar", "the")] {
            let hits = rank(arm.clone(), q, &[doc; 4], &[]);
            assert!(hits.rows.is_empty(), "{arm}: {q} against {doc}");
        }
        let mixed = rank(arm.clone(), "cedar", &["the", "cedar"], &[]);
        assert_eq!(mixed.rows.len(), 1, "{arm}");
        assert_eq!(mixed.rows[0].key, key(1), "{arm}");
    }
}

#[test]
fn recall_honest_fixes_stopword_only_vector_not_centered_to_cosine_one() {
    let mut docs = ["cedar atlas"; 20];
    docs[19] = "the";
    for arm in [PHYS_EMBED, PHYS_EMBED_SLATER] {
        let hits = rank(arm.clone(), "the", &docs, &[]);
        assert!(hits.rows.is_empty(), "{arm}");
    }
}

#[test]
fn recall_honest_fixes_triband_and_slater_preserve_evidence_gaps() {
    let mut asked = ArmAsked {
        question: "cedar".into(),
        ..Default::default()
    };
    let twins = ["cedar".into(), "cedar".into()];
    let partial = ["cedar".into(), "cedar atlas".into()];
    for arm in [PHYSICS_FAST, PHYSICS_TRIBAND] {
        // Separate sessions give duplicate fields identical temporal evidence.
        let scores = |texts: &[String]| {
            let hits =
                triband::search(&arm, &asked, texts, &[0., 7200.], &[], 20, &|| Ok(())).unwrap();
            assert_eq!(hits.len(), 2);
            let ((a, high), (b, low)) = (hits[0], hits[1]);
            assert_eq!((a, b), (0, 1));
            assert!(0.0 < low && low < high && high < 2.0, "{arm}: {hits:?}");
            (high, low)
        };
        let (high, low) = scores(&twins);
        assert_eq!(high, low.next_up());
        let (high, low) = scores(&partial);
        assert!(high - low > 0.05, "{arm}");
    }

    // Duplicate unit vectors pay the full Pauli penalty after the first hit.
    let slater = |asked: &ArmAsked| {
        spinor::search(&PHYS_EMBED_SLATER, asked, &twins, None, &[], 20, &|| Ok(()))
            .unwrap()
            .0
    };
    let hits = slater(&asked);
    assert_eq!(hits.len(), 2);
    assert!((hits[0].1 - 1.0).abs() < 1e-6);
    assert!((hits[1].1 - 0.45).abs() < 1e-6);
    asked.with.insert("pauli_lam".into(), "2".into());
    assert_eq!(slater(&asked).len(), 1);
}

#[test]
fn slater_selections_keep_strict_margins_even_for_duplicates() {
    let docs = [
        "cedar atlas",
        "cedar atlas",
        "atlas",
        "cedar atlas",
        "cedar",
    ];
    for name in [PHYS_EMBED_SLATER, PHYSICS_TRIBAND] {
        let found = rank(name.clone(), "cedar atlas", &docs, &[]);
        assert!(found.rows.len() >= 3, "{name}");
        assert!(found.rows.windows(2).all(|w| w[0].score > w[1].score));
    }
}

#[test]
fn only_visible_seeds_steer_the_packing_and_never_return() {
    let docs = [
        "driftwood",
        "blue kayak",
        "river chart",
        "winter hat",
        "harbor lights",
        "sandstone",
    ];
    let q = "harbor lights";
    let plain = rank(PHYSICS_TRIBAND, q, &docs, &[]);
    assert_eq!(plain, rank(PHYSICS_SEEDED, q, &docs, &[18]));
    let seeded = rank(PHYSICS_SEEDED, q, &docs, &[1, 18]);
    assert!(seeded.rows.iter().all(|r| r.key != key(1)));
    let scores = |rows: ArmRows| {
        rows.rows
            .into_iter()
            .filter(|r| r.key != key(1))
            .collect::<Vec<_>>()
    };
    assert_ne!(scores(plain), scores(seeded));
}

const GRINDER: &str = "Kyoto ceramic burr grinder espresso calibration";

#[test]
fn multi_place_cap_counts_only_distinct_records_inside_the_requested_projects() {
    use core_pack_api::rows::memory::{
        RecordBody, RecordId, Source, Writer, WriterClass, record_key,
    };
    use core_pack_api::rows::scope::{Place, level};
    use core_pack_api::rows::store::{Batch, Change, Draft, Stamp};
    use proofs_host::{Build, Vault, models};
    use std::collections::BTreeSet;

    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let a = Place::whole_world(models::id("A"));
    let a1 = vault.start_project("A1", a.world);
    let a2 = vault.start_project("A2", a.world);
    let b = Place::whole_world(models::id("B"));
    let stamp = Stamp {
        who: vault.owner_person().0,
        when: Moment(vault.now()),
        ..models::stamp("physics projects")
    };
    let record = RecordBody {
        text: GRINDER.into(),
        fields: Default::default(),
        writer: Writer {
            id: stamp.who,
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
    // Put every unrelated key before either project, independent of fingerprint order.
    let mut keys: Vec<_> = (0u32..2_600)
        .map(|i| record_key(RecordId::of(&[&i.to_be_bytes()])))
        .collect();
    keys.sort_unstable();
    let mut batch = Batch::new();
    for (i, key) in keys.iter().enumerate() {
        let place = match i {
            0..2_500 => b,
            2_500..2_550 => a1,
            _ => a2,
        };
        batch = batch.put(Draft::of(key.clone(), TABLE_RECORD, place, &record));
    }
    vault.close();
    {
        let (_store, mut writer) = vault.machine.closed_store_with_writer();
        writer.apply(Change::from_batch(batch, &stamp)).unwrap();
    }
    vault.reopen();
    let expected: BTreeSet<_> = keys.into_iter().skip(2_500).collect();
    let mut read = |inside, cap: usize| {
        let asked = ArmAsked {
            question: GRINDER.into(),
            inside,
            kinds: vec![TABLE_RECORD],
            rows: Some(200),
            with: [
                ("max_corpus".into(), cap.to_string()),
                ("dim".into(), "64".into()),
            ]
            .into(),
            ..Default::default()
        };
        vault.owner_at::<_, ArmRows>(PHYS_EMBED, &asked, a)
    };
    for hits in [read(vec![a1, a2], 200), read(vec![a, a1, a2], 100)] {
        assert!(!hits.stopped_at_limit);
        let found: BTreeSet<_> = hits.rows.into_iter().map(|row| row.key).collect();
        assert_eq!(found, expected);
    }
    assert!(read(vec![a1, a2], 99).stopped_at_limit);
}

#[test]
fn causal_chol_ridge_exhausts_its_window_before_a_sixty_row_page() {
    let docs = (0..80)
        .map(|i| (key(i), (Moment(0), GRINDER.into())))
        .collect();
    let asked = ArmAsked {
        question: GRINDER.into(),
        rows: Some(60),
        with: [("dim".into(), "64".into())].into(),
        ..Default::default()
    };
    let hits = corpus::rank(&CAUSAL_CHOL_RIDGE, &asked, docs, false, &|| Ok(())).unwrap();
    assert_eq!(hits.rows.len(), 48);
    assert!(!hits.stopped_at_limit);
}

fn partition_room() -> (ViewerSight, Vec<RowAccessMeta>, PartitionedPhysicsVault) {
    let base = RowAccessMeta {
        id: "mill".into(),
        place_id: 7,
        level: 1,
        held: false,
        readers: vec![],
        writer_class: 0,
        timestamp: 0,
        text: GRINDER.into(),
    };
    let mut rows = vec![base.clone()];
    for i in 1..10 {
        rows.push(RowAccessMeta {
            id: format!("public-{i}"),
            text: format!("coffee beans espresso {i}"),
            ..base.clone()
        });
    }
    let clean = PartitionedPhysicsVault::build(&rows, 128, 8);
    rows.extend([
        RowAccessMeta {
            id: "held".into(),
            held: true,
            readers: vec![999],
            ..base.clone()
        },
        RowAccessMeta {
            id: "higher".into(),
            level: 2,
            ..base.clone()
        },
        RowAccessMeta {
            id: "other".into(),
            place_id: 6,
            ..base.clone()
        },
        RowAccessMeta {
            id: "writer".into(),
            writer_class: 1,
            ..base.clone()
        },
    ]);
    let viewer = ViewerSight {
        place_id: 7,
        max_level: 1,
        reader_id: 42,
        allowed_writer_mask: 1,
    };
    (viewer, rows, clean)
}

#[test]
fn partition_sight_and_exact_erase_match_a_clean_room_bit_for_bit() {
    let (viewer, mut rows, clean) = partition_room();
    let base = rows[0].clone();
    let q = GRINDER;
    let bits = |vault: &PartitionedPhysicsVault| {
        vault
            .search_for_viewer(&viewer, q, 20)
            .into_iter()
            .map(|(id, s)| (id, s.to_bits()))
            .collect::<Vec<_>>()
    };
    let mixed = PartitionedPhysicsVault::build(&rows, 128, 8);
    assert!(!bits(&clean).is_empty());
    assert_eq!(bits(&clean), bits(&mixed));
    let authorized = ViewerSight {
        reader_id: 999,
        ..viewer.clone()
    };
    assert!(
        mixed
            .search_for_viewer(&authorized, q, 20)
            .iter()
            .any(|(id, _)| id == "held")
    );
    rows.push(RowAccessMeta {
        id: "temporary".into(),
        ..base
    });
    let mut changed = PartitionedPhysicsVault::build(&rows, 128, 8);
    assert_ne!(bits(&clean), bits(&changed));
    assert!(changed.erase_exact("temporary"));
    assert_eq!(bits(&clean), bits(&changed));
}

#[test]
fn expired_work_does_not_proceed_to_scoring() {
    let asked = ArmAsked {
        question: "cedar".into(),
        ..Default::default()
    };
    let docs = [(key(0), (Moment(0), "cedar".to_owned()))].into();
    let result = corpus::rank(&PHYS_RIDGE, &asked, docs, false, &|| Err(corpus::Expired));
    assert!(result.is_err());
}

#[test]
fn local_ridge_qproj_r7_denoises_manifold_and_is_deterministic() {
    let q = "Kyoto ceramic espresso press Kyoto";
    let docs = ["Kyoto ceramic espresso press"; 3];
    let before = rank(PHYS_EMBED, q, &docs, &[]);
    let projected = || rank(LOCAL_RIDGE_QPROJ, q, &docs, &[1]);
    let hits = projected();
    assert_eq!(hits.rows.len(), 2);
    assert_eq!(hits.rows[0].key, key(0));
    assert_eq!(hits.rows[1].key, key(2));
    assert!(hits.rows[0].score > before.rows[0].score);
    let bits = |found: ArmRows| {
        found
            .rows
            .into_iter()
            .map(|r| {
                assert!(r.score.is_finite() && r.score > 0.0);
                (r.key, r.score.to_bits())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(bits(hits), bits(projected()));
}

#[test]
fn causal_chol_ridge_r8_zero_drag_rank1_and_deflates_duplicates() {
    use spinor::ridge::run_causal_cholesky_ridge_with_qw;
    // The first vector is deliberately not unit length. The third is a
    // separate facet, with a smaller raw dot product than the near-copy.
    let z: [&[f64]; 3] = [&[1.01, 0.0], &[0.999, -0.01], &[0.0, 1.0]];
    let q = [0.8, 0.6];
    let b = z.map(|zi| math::dot_f64(zi, &q));
    assert!(b[0] > b[1] && b[1] > b[2]);
    let score = |beta| run_causal_cholesky_ridge_with_qw(&z, &q, 0.50, beta, &|| Ok(())).unwrap();
    // At beta=1 the unrounded score is y[0] * chol[0] alone.
    assert!((score(1.0)[0] - b[0]).abs() < 1e-12);
    let s = score(0.55);
    assert!((s[0] - b[0]).abs() < 1e-12);
    assert!(s[0] > s[2] && s[2] > s[1] && s[1] > 0.0);
}

fn score_bits(hits: Vec<(String, f32)>) -> Vec<(String, u32)> {
    hits.into_iter()
        .map(|(id, score)| (id, score.to_bits()))
        .collect()
}

#[test]
fn single_scan_phys_embed_with_local_ridges_matches_standalone_bit_for_bit() {
    let (viewer, rows, _) = partition_room();
    let repeated: Vec<_> = (0..130)
        .rev()
        .map(|i| RowAccessMeta {
            id: format!("row-{i:03}"),
            ..rows[0].clone()
        })
        .collect();
    let vault = PartitionedPhysicsVault::build(&repeated, 64, 4);
    for k in [3, 130] {
        let (base, r7, r8) =
            vault.search_phys_embed_with_local_ridges_for_viewer(&viewer, GRINDER, k);
        assert_eq!((base.len(), r7.len(), r8.len()), (k, k.min(128), k.min(48)));
        assert_eq!(base[0].0, "row-000");
        assert_eq!(r8[0].0, "row-000");
        assert_eq!(
            score_bits(base),
            score_bits(vault.search_for_viewer(&viewer, GRINDER, k))
        );
        assert_eq!(
            score_bits(r7),
            score_bits(vault.search_local_ridge_qproj_for_viewer(&viewer, GRINDER, k))
        );
        assert_eq!(
            score_bits(r8),
            score_bits(vault.search_causal_chol_ridge_for_viewer(&viewer, GRINDER, k))
        );
    }
}

#[test]
fn local_ridges_o1_erase_parity_and_ft109_zero_leakage() {
    let (viewer, mut rows, clean) = partition_room();
    let bits = |vault: &PartitionedPhysicsVault| {
        let (_, r7, r8) =
            vault.search_phys_embed_with_local_ridges_for_viewer(&viewer, GRINDER, 20);
        [score_bits(r7), score_bits(r8)]
    };
    let expected = bits(&clean);
    assert!(expected.iter().all(|hits| !hits.is_empty()));
    assert_eq!(
        expected,
        bits(&PartitionedPhysicsVault::build(&rows, 128, 8))
    );
    rows.insert(
        1,
        RowAccessMeta {
            id: "temporary".into(),
            ..rows[0].clone()
        },
    );
    let mut changed = PartitionedPhysicsVault::build(&rows, 128, 8);
    for hits in bits(&changed) {
        assert!(hits.iter().any(|(id, _)| id == "temporary"));
    }
    assert!(changed.erase_exact("temporary"));
    assert!(!changed.erase_exact("temporary"));
    assert_eq!(expected, bits(&changed));
}
