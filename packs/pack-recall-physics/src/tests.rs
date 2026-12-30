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
        "0.1.0 d4fcf96585ba32026ff6502776f1cd0a5e8b839c960b2d631de67120168d514a",
    );
}

#[test]
fn declaration_and_forms_cover_the_nine_sighted_reads() {
    let d = declaration();
    core_pack::validate(&d).unwrap();
    assert_eq!(body().pin(), d.pin());
    assert_eq!(d.files, vec![FileDecl::of("PACK.md", PACK_TEXT)]);
    assert_eq!(d.verbs.len(), 9);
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

#[test]
fn partition_sight_and_exact_erase_match_a_clean_room_bit_for_bit() {
    let q = "Kyoto ceramic burr grinder espresso calibration";
    let base = RowAccessMeta {
        id: "mill".into(),
        place_id: 7,
        level: 1,
        held: false,
        readers: vec![],
        writer_class: 0,
        timestamp: 0,
        text: q.into(),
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
