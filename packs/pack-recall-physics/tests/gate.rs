use pack::PartitionedPhysicsVault as Index;
use pack_recall_physics as pack;

#[path = "../../test_memory.rs"]
mod memory;
include!("../../recall_arm_cases.rs");

const ARM_COUNT: usize = 11;
const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
const TEST_PURPOSE: &str = "recall_physics.test";
const TIMED_ARM: Name = PHYS_RIDGE;
const SCOPE_ARM: Name = PHYS_EMBED;
const KEEPER_ARMS: &[Name] = &ALL;
const ERASE_ARMS: &[Name] = &ALL;
const ROOM: [&str; 9] = [
    Q,
    "burr grinder calibration",
    "mountain railway",
    "espresso recipes",
    "tea ceremony in Kyoto",
    "ceramic glaze",
    "garden furniture",
    "new calendar",
    "press release",
];
const ERASE: fn(&mut Index, &str) -> bool = Index::erase_exact;
fn index_scores(index: &Index, viewer: &ViewerSight) -> [Vec<(String, f32)>; 3] {
    let (base, r7, r8) = index.search_phys_embed_with_local_ridges_for_viewer(viewer, GRINDER, 20);
    [base, r7, r8]
}

fn query() -> ArmAsked {
    ArmAsked {
        question: Q.into(),
        rows: Some(20),
        with: [("dim".into(), "128".into())].into(),
        ..Default::default()
    }
}

#[test]
fn written_plans_follow_two_seeded_legs() {
    for first in [
        [PHYS_EMBED, PHYS_MAXSIM, PHYSICS_TRIBAND],
        [PHYS_EMBED, LOCAL_RIDGE_QPROJ, CAUSAL_CHOL_RIDGE],
    ] {
        check_plan("physics", &first, [PHYSICS_SEEDED, PHYS_PRF_R2]);
    }
}

#[test]
fn one_turn_and_duplicate_seeds() {
    let mut v = vault();
    let seed = put(&mut v, 1, Q, home(), level::PUBLIC);
    let reader = v.let_in("reader", Some(home()));
    for arm in ALL {
        let hits = read(&mut v, reader, arm.clone(), &query());
        assert_eq!(hits.rows.len(), 1, "{arm}");
        assert_eq!(hits.rows[0].key, seed);
        assert!(!hits.stopped_at_limit);
        let blank = ArmAsked {
            question: "  ".into(),
            ..query()
        };
        assert_eq!(read(&mut v, reader, arm, &blank), ArmRows::default());
    }
    let other = put(&mut v, 2, Q, home(), level::PUBLIC);
    let mut ask = ArmAsked {
        inside: vec![home()],
        kinds: vec![RECORD],
        rows: Some(1),
        seeds: vec![seed.clone(), seed],
        ..query()
    };
    for name in ALL {
        let hits = read(&mut v, reader, name.clone(), &ask);
        assert_eq!(hits.rows.len(), 1, "{name}");
        assert_eq!(hits.rows[0].key, other, "{name}");
        assert!(!hits.stopped_at_limit);
    }
    ask.seeds.clear();
    for arm in [LOCAL_RIDGE_QPROJ, CAUSAL_CHOL_RIDGE] {
        assert!(read(&mut v, reader, arm.clone(), &ask).stopped_at_limit);
        let mut capped = ask.clone();
        capped.rows = None;
        capped.with.insert("max_corpus".into(), "1".into());
        let hits = read(&mut v, reader, arm, &capped);
        assert_eq!(hits.rows.len(), 1);
        assert!(hits.stopped_at_limit);
    }
}

fn corpus(texts: &[&str], spacing: u64) -> (Vault, Vec<RowKey>) {
    let mut v = vault();
    let rows = texts
        .iter()
        .enumerate()
        .map(|(i, text)| (home(), text.to_string(), Some(Moment(i as u64 * spacing))));
    let keys = fill(&mut v, rows);
    (v, keys)
}

fn search(v: &mut Vault, arm: Name, q: &str, seeds: Vec<RowKey>) -> ArmRows {
    let ask = ArmAsked {
        question: q.into(),
        kinds: vec![RECORD],
        seeds,
        ..query()
    };
    v.owner_at(arm, &ask, home())
}

#[test]
fn exact_instrument_buried_passage_and_feedback_bridge() {
    let instrument = "Mistral chromatic harmonica";
    let mut docs = ["guitar shipment packing notes"; 12];
    docs[7] = instrument;
    let (mut v, keys) = corpus(&docs, 1000);
    for arm in [PHYS_EMBED, PHYS_RIDGE, PHYSICS_FAST] {
        let hits = search(&mut v, arm.clone(), instrument, vec![]);
        assert_eq!(hits.rows[0].key, keys[7], "{arm}");
    }
    let filler =
        "routine architecture discussion about generic project layout and meetings ".repeat(20);
    let fact = format!(
        "{filler} On April 20 Bryan and Alice launched the Kyoto ceramic espresso press {filler}"
    );
    let (mut v, keys) = corpus(&[&filler, &fact, "general hardware details"], 1000);
    let hits = search(
        &mut v,
        PHYS_MAXSIM,
        "Kyoto ceramic espresso press Bryan",
        vec![],
    );
    assert_eq!(hits.rows[0].key, keys[1]);
    let mut docs = ["staff meeting reports"; 40];
    docs[..3].copy_from_slice(&[
        "grinder calibration axolotl",
        "axolotls grinder calibration",
        "axolotl",
    ]);
    let (mut v, keys) = corpus(&docs, 1000);
    let hits = search(
        &mut v,
        PHYS_PRF_R2,
        "grinder calibration",
        keys[..2].to_vec(),
    );
    assert_eq!(hits.rows[0].key, keys[2]);
}

#[test]
fn stopwords_supply_no_evidence_even_after_centering() {
    let mut docs = ["cedar atlas"; 20];
    docs[19] = "the";
    let (mut v, _) = corpus(&docs, 1000);
    for arm in [PHYS_EMBED, PHYS_EMBED_SLATER] {
        assert!(search(&mut v, arm, "the", vec![]).rows.is_empty());
    }
    for (q, docs, expected) in [
        ("the", &["cedar"; 4][..], None),
        ("cedar", &["the"; 4], None),
        ("cedar", &["the", "cedar"], Some(1)),
    ] {
        let (mut v, keys) = corpus(docs, 1000);
        for arm in [
            PHYSICS_FAST,
            PHYSICS_TRIBAND,
            PHYSICS_SLEEP,
            PHYSICS_SEEDED,
            PHYS_EMBED_SLATER,
        ] {
            let hits = search(&mut v, arm.clone(), q, vec![]);
            assert_eq!(
                hits.rows.iter().map(|r| &r.key).collect::<Vec<_>>(),
                expected.map(|i| &keys[i]).as_slice(),
                "{arm} for {q} against {docs:?}"
            );
        }
    }
}

#[test]
fn distinct_evidence_gaps_and_duplicate_margins() {
    let (mut twins, keys) = corpus(&["cedar"; 2], 7_200_000);
    let (mut partial, _) = corpus(&["cedar", "cedar atlas"], 7_200_000);
    let mut ask = ArmAsked {
        question: "cedar".into(),
        kinds: vec![RECORD],
        ..Default::default()
    };
    for arm in [PHYSICS_FAST, PHYSICS_TRIBAND] {
        let scores = |v: &mut Vault| {
            let hits: ArmRows = v.owner_at(arm.clone(), &ask, home());
            assert_eq!(
                hits.rows.iter().map(|r| &r.key).collect::<Vec<_>>(),
                keys.iter().collect::<Vec<_>>(),
                "{arm}"
            );
            let (hi, lo) = (hits.rows[0].score, hits.rows[1].score);
            assert!(0.0 < lo && lo < hi && hi < 2.0);
            (hi, lo)
        };
        let (hi, lo) = scores(&mut twins);
        assert_eq!(hi, lo.next_up());
        let (hi, lo) = scores(&mut partial);
        assert!(hi - lo > 0.05);
    }
    let hits: ArmRows = twins.owner_at(PHYS_EMBED_SLATER, &ask, home());
    assert_eq!(hits.rows.len(), 2);
    for (row, expected) in hits.rows.iter().zip([1.0, 0.45]) {
        assert!((row.score - expected).abs() < 1e-6);
    }
    ask.with.insert("pauli_lam".into(), "2".into());
    assert_eq!(
        twins
            .owner_at::<_, ArmRows>(PHYS_EMBED_SLATER, &ask, home())
            .rows
            .len(),
        1
    );
    let (mut v, _) = corpus(
        &[
            "cedar atlas",
            "cedar atlas",
            "atlas",
            "cedar atlas",
            "cedar",
        ],
        1000,
    );
    for arm in [PHYS_EMBED_SLATER, PHYSICS_TRIBAND] {
        let hits = search(&mut v, arm, "cedar atlas", vec![]);
        assert!(hits.rows.len() >= 3);
        assert!(hits.rows.windows(2).all(|w| w[0].score > w[1].score));
    }
}

#[test]
fn only_visible_seeds_steer_the_packing_and_never_return() {
    let q = "harbor lights";
    let (mut v, keys) = corpus(
        &[
            "driftwood",
            "blue kayak",
            "river chart",
            "winter hat",
            q,
            "sandstone",
        ],
        1000,
    );
    let missing = RowKey::new(RECORD, vec![18; 16]);
    let mut plain = search(&mut v, PHYSICS_TRIBAND, q, vec![]);
    assert_eq!(
        plain,
        search(&mut v, PHYSICS_SEEDED, q, vec![missing.clone()])
    );
    let seeded = search(&mut v, PHYSICS_SEEDED, q, vec![keys[1].clone(), missing]);
    assert!(seeded.rows.iter().all(|r| r.key != keys[1]));
    plain.rows.retain(|r| r.key != keys[1]);
    assert_ne!(plain.rows, seeded.rows);
}

#[test]
fn multi_place_cap_counts_only_distinct_records_inside_the_requested_projects() {
    use proofs_host::models::id;
    let mut v = vault();
    let a = Place::whole_world(id("A"));
    let a1 = v.start_project("A1", a.world);
    let a2 = v.start_project("A2", a.world);
    let b = Place::whole_world(id("B"));
    let keys = fill(
        &mut v,
        (0..2600).map(|i| {
            let place = match i {
                0..2500 => b,
                2500..2550 => a1,
                _ => a2,
            };
            (place, GRINDER.into(), None)
        }),
    );
    let expected: BTreeSet<_> = keys.into_iter().skip(2500).collect();
    let mut get = |inside, cap: usize| {
        let ask = ArmAsked {
            question: GRINDER.into(),
            inside,
            kinds: vec![RECORD],
            rows: Some(200),
            with: [
                ("max_corpus".into(), cap.to_string()),
                ("dim".into(), "64".into()),
            ]
            .into(),
            ..Default::default()
        };
        v.owner_at::<_, ArmRows>(PHYS_EMBED, &ask, a)
    };
    for hits in [get(vec![a1, a2], 200), get(vec![a, a1, a2], 100)] {
        assert!(!hits.stopped_at_limit);
        assert!(hits.rows.iter().map(|r| &r.key).eq(&expected));
    }
    assert!(get(vec![a1, a2], 99).stopped_at_limit);
}

#[test]
fn local_ridges_respect_seed_exclusion_and_the_causal_window() {
    let q = "Kyoto ceramic espresso press Kyoto";
    let (mut v, keys) = corpus(&[Q; 3], 1000);
    let baseline = search(&mut v, PHYS_EMBED, q, vec![]);
    let mut projected = || search(&mut v, LOCAL_RIDGE_QPROJ, q, vec![keys[1].clone()]);
    let hits = projected();
    assert!(hits.rows.iter().map(|r| &r.key).eq([&keys[0], &keys[2]]));
    assert!(hits.rows[0].score > baseline.rows[0].score);
    assert!(
        hits.rows
            .iter()
            .all(|r| r.score.is_finite() && r.score > 0.)
    );
    assert_eq!(hits, projected());

    let (mut v, _) = corpus(&[GRINDER; 80], 0);
    let ask = ArmAsked {
        question: GRINDER.into(),
        rows: Some(60),
        with: [("dim".into(), "64".into())].into(),
        ..Default::default()
    };
    let hits: ArmRows = v.owner_at(CAUSAL_CHOL_RIDGE, &ask, home());
    assert_eq!(hits.rows.len(), 48);
    assert!(!hits.stopped_at_limit);
}

#[test]
fn causal_ridge_keeps_the_leader_and_deflates_duplicates() {
    let (mut v, keys) = corpus(&["cedar", "cedar", "atlas", "atlas"], 1000);
    let mut rank = |beta: &str| {
        let mut ask = ArmAsked {
            question: "cedar cedar atlas".into(),
            ..query()
        };
        ask.with.insert("beta".into(), beta.into());
        v.owner_at::<_, ArmRows>(CAUSAL_CHOL_RIDGE, &ask, home())
            .rows
    };
    let base = rank("0");
    assert_eq!(base[0].key, keys[0]);
    assert_eq!(base[1].key, keys[1]);
    for beta in ["1", "0.55"] {
        let ranked = rank(beta);
        assert_eq!(ranked[0], base[0]);
        assert!(ranked[1].score > ranked[2].score && ranked[2].score > 0.);
        assert_eq!(ranked[1].key, keys[2]);
    }
}

#[test]
fn single_scan_phys_embed_with_local_ridges_matches_standalone_bit_for_bit() {
    let rows: Vec<_> = (0..130)
        .rev()
        .map(|i| row(&format!("row-{i:03}")))
        .collect();
    let index = Index::build(&rows, 64, 4);
    let viewer = viewer();
    for k in [3, 130] {
        let (base, r7, r8) =
            index.search_phys_embed_with_local_ridges_for_viewer(&viewer, GRINDER, k);
        assert_eq!((base.len(), r7.len(), r8.len()), (k, k.min(128), k.min(48)));
        assert_eq!(base[0].0, "row-000");
        assert_eq!(r8[0].0, "row-000");
        for (joint, separate) in [
            (base, index.search_for_viewer(&viewer, GRINDER, k)),
            (
                r7,
                index.search_local_ridge_qproj_for_viewer(&viewer, GRINDER, k),
            ),
            (
                r8,
                index.search_causal_chol_ridge_for_viewer(&viewer, GRINDER, k),
            ),
        ] {
            assert!(joint.iter().all(|(_, s)| s.is_finite() && *s > 0.));
            assert_eq!(joint, separate);
        }
    }
}
