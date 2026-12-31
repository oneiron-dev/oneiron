use super::*;
use crate::corpus::Hits;
use core_pack_api::FormNames;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 4bbf265cee02ab607ba845bc025f0800e2945200ee87909f1556ea478ae3f5f4",
    );
}

#[test]
fn declaration_and_forms_cover_the_thirteen_sighted_reads() {
    let d = declaration();
    core_pack::validate(&d).unwrap();
    assert_eq!(body().pin(), d.pin());
    assert_eq!(d.files, vec![FileDecl::of("PACK.md", PACK_TEXT)]);
    assert_eq!(d.verbs.len(), 13);
    for v in &d.verbs {
        assert!(v.name.as_str().starts_with("recall_graph.arm."));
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

fn docs(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|s| s.to_string()).collect()
}

#[test]
fn diffusion_reaches_beyond_direct_links_and_gar_adds_one_hop() {
    let texts: Vec<_> = (0..26)
        .map(|i| format!("Station {i} connects to station {}", i + 1))
        .collect();
    let times: Vec<_> = (0..26).map(|i| i * 90).collect();
    let graph = MemoryGraph::build(&texts, &times);
    let seeds = [(0, 1.0)];
    let (ppr, discover) = graph.run_ppr_both(&seeds, 0.24, 16, 26);
    let heat = graph.run_heat_kernel(&seeds, 1.35, 5, 26);
    let (gar, support) = run_gar_corpus_graph(&graph, &seeds, 26);
    assert!(ppr.iter().any(|x| x.0 == 0));
    assert!(!discover.iter().any(|x| x.0 == 0));
    assert!(gar.iter().any(|&(id, s)| id != 0 && s > 0.0));
    for hits in [ppr, discover, heat] {
        assert!(
            hits.iter()
                .any(|&(id, s)| id != 0 && s > 0.0 && !support.contains_key(&id))
        );
    }
}

#[test]
fn graph_ppr_gamma_changes_scores_along_a_chain_with_unequal_degrees() {
    use core_pack_api::rows::{memory::TABLE_RECORD, store::RowKey};

    // Endpoints have fewer temporal neighbors than the middle stations.
    let key = |i: u8| RowKey::new(TABLE_RECORD, vec![i; 16]);
    let neighbor = |gamma: &str| {
        let docs = (0..12)
            .map(|i| {
                let text = format!("Station {i} connects to station {}", i + 1);
                (key(i), (u64::from(i) * 90_000, text, SpeakerRole::Unknown))
            })
            .collect();
        let asked = ArmAsked {
            question: "station".into(),
            seeds: vec![key(0)],
            with: [("gamma".into(), gamma.into())].into(),
            ..Default::default()
        };
        let found = corpus::rank(&arms::GRAPH_PPR, &asked, docs, false, &|| Ok(())).unwrap();
        found
            .rows
            .iter()
            .find(|row| row.key == key(1))
            .unwrap()
            .score
    };
    assert!((neighbor("0.1") - neighbor("0.9")).abs() > 1e-5);
}

#[test]
fn phase_follows_causal_direction_not_insertion_order() {
    let texts = vec!["itinerary revision".into(); 3];
    let graph = MemoryGraph::build(&texts, &[2000, 0, 1000]);
    let neighbor = |q| {
        graph
            .run_temporal_phase_ppr(q, &[(2, 1.)], 3)
            .into_iter()
            .find(|x| x.0 != 2)
            .unwrap()
            .0
    };
    assert_eq!(neighbor("before revision"), 1);
    assert_eq!(neighbor("after revision"), 0);
}

#[test]
fn strata_cover_the_timeline_despite_a_dense_early_peak() {
    let texts = vec!["milestone".into(); 16];
    let times: Vec<u64> = (0..16).map(|i| i * 7 % 16).collect();
    let graph = MemoryGraph::build(&texts, &times);
    let base: Hits = (0..16)
        .map(|i| (i, 1.0 / (1.0 + times[i] as f32)))
        .collect();
    let ppr = graph.run_ppr(&[(0, 1.0)], 0.24, 16, 16, false);
    let hits = run_temporal_strata_ppr("timeline", &texts, &base, &ppr, &graph, 8);
    let mut epochs: Vec<_> = hits.iter().map(|&(id, _)| times[id] / 2).collect();
    epochs.sort_unstable();
    assert_eq!(epochs, (0..8).collect::<Vec<_>>());
}

#[test]
fn recall_honest_fixes_strata_zero_evidence_and_same_pass_spacing() {
    let texts = docs(&["cedar 2025"; 6]);
    let graph = MemoryGraph::build(&texts, &[0, 1, 2, 3, 4, 5]);
    for q in ["the", "timeline"] {
        let hits = run_temporal_strata_ppr(q, &texts, &[], &[], &graph, 20);
        assert!(hits.is_empty());
    }

    let base: Hits = (0..6).map(|i| (i, (6 - i) as f32)).collect();
    let hits = run_temporal_strata_ppr("cedar", &texts, &base, &[], &graph, 20);
    assert_eq!(hits.len(), 6);
    // Each turn is its own bucket. Turn 1 is stronger than 4 but must wait for backfill.
    assert_eq!((hits[0].0, hits[1].0, hits[2].0), (0, 4, 1));
    assert!(hits.windows(2).all(|w| w[0].1 > w[1].1));
    assert!((hits[0].1 - (0.58 + 0.08)).abs() < 1e-6);
    assert_eq!(hits[1].1, hits[2].1.next_up());
    assert!((hits[5].1 - (0.58 / 6.0 + 0.08)).abs() < 1e-6);
}

#[test]
fn recall_honest_fixes_unicode_edit_distance_1() {
    use terms::within_edit_distance_1;

    for (a, b) in [
        ("cafe", "café"),
        ("naïve", "naive"),
        ("clam", "calm"),
        ("ab界é", "abé界"),
        ("東京", "東京都"),
        ("ab", "a🦀b"),
    ] {
        assert!(within_edit_distance_1(a, b), "{a} -> {b}");
        assert!(within_edit_distance_1(b, a), "{b} -> {a}");
    }
    assert!(!within_edit_distance_1("résumé", "resume"));
    assert!(!within_edit_distance_1("ab", "a東京b"));

    // A substitution at the start adds two bytes and shares no ASCII boundary grams.
    let texts = docs(&["界arket"]);
    let lem = LemmaSpanIndex::build(&texts);
    let sub = SubwordMorphIndex::build(&texts);
    let dfr = DfrRareAnchorIndex::build(&texts, &lem);
    assert_eq!(lem.search_lemma_fuzzy("market", 20)[0].0, 0);
    assert_eq!(sub.search("market", 20)[0].0, 0);
    assert_eq!(dfr.search_with_signals("market", &lem, &sub, 20).0[0].0, 0);
}

#[test]
fn recall_honest_fixes_span_no_same_position_double_count() {
    let index = LemmaSpanIndex::build(&docs(&["paint", "paint painter"]));
    let hits = index.search_span_proximity("paint painter", &[0, 1], 20);
    assert_eq!(hits.len(), 2);
    assert_eq!((hits[0].0, hits[1].0), (1, 0));
    assert!(hits[0].1 > hits[1].1);

    // One position earns the single-token score scaled by exact + root coverage,
    // without a second-position density or ordered-pair bonus.
    let single = index.search_span_proximity("paint", &[0], 20)[0].1;
    let paint = index.lemma_idf["paint"];
    let painter = index.lemma_idf["painter"];
    let coverage = (paint + 0.62 * painter) / (paint + painter);
    assert!((f64::from(hits[1].1) - coverage * f64::from(single)).abs() < 1e-6);
}

#[test]
fn lemma_and_edit_one_find_inflections_and_transpositions() {
    let index = LemmaSpanIndex::build(&docs(&["blueprints", "harmonica", "billing"]));
    assert_eq!(index.search_lemma_fuzzy("blueprint", 3)[0].0, 0);
    assert_eq!(index.search_lemma_fuzzy("harmnoica", 3)[0].0, 1);
}

#[test]
fn span_prefers_adjacent_ordered_concepts() {
    let index = LemmaSpanIndex::build(&docs(&[
        "press ceramic Kyoto",
        "Kyoto museum ceramics exhibition ceramic painted teapot press",
        "Kyoto ceramic press",
    ]));
    let hits = index.search_span_proximity("Kyoto ceramic press", &[0, 1, 2], 3);
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0].0, 2);
    assert!(hits[0].1 > hits[1].1);
}

#[test]
fn conduct_separates_standing_instructions_and_preferences_from_prose() {
    let texts = docs(&[
        "Timeline date format and session reports",
        "Always format dates as ISO when I ask about timelines",
        "I prefer short sessions in bursts",
    ]);
    let index = LemmaSpanIndex::build(&texts);
    let top = |q| run_directive_rule_arm(q, &texts, &index.active, &index, 3)[0].0;
    assert_eq!(top("How should I format timeline dates?"), 1);
    assert_eq!(top("Suggest a session schedule"), 2);
}

#[test]
fn derivation_prefix_and_boundary_grams_rescue_distinct_hits() {
    let index = SubwordMorphIndex::build(&docs(&[
        "accountability",
        "unverified",
        "harmonica",
        "bicycle",
        "furniture",
        "seating",
    ]));
    for (id, q) in ["accountable", "verified", "xarmonica"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(index.search(q, 6)[0].0, id, "{q}");
    }
}

#[test]
fn rare_head_beats_common_frame_bigrams() {
    let texts = vec![
            "Choose creators by audience fit and engagement, not follower count alone.".to_string(),
            "Monitor buying should start with whether you need reference HDR accuracy or Mac workspace.".to_string(),
            "Many creators choose their first camera based on lens ecosystem.".to_string(),
            "How creators choose lighting depends on room size and desk depth.".to_string(),
            "Creators should choose a microphone that rejects room reverb cleanly.".to_string(),
            "Solo independence needs an accountability design, not just freedom.".to_string(),
            "Design the current life against a blank-slate ideal, not past ambition.".to_string(),
        ];
    let lem = LemmaSpanIndex::build(&texts);
    let sub = SubwordMorphIndex::build(&texts);
    let dfr = DfrRareAnchorIndex::build(&texts, &lem);

    // Rare-head anchor: "monitor" (df=1) beats generic frame words "choose" + "creator" (df=4)
    let (hits, _) =
        dfr.search_with_signals("How should I choose a creator monitor?", &lem, &sub, 5);
    assert_eq!(
        hits[0].0, 1,
        "Rare head 'monitor' must rank #1 over generic 'choose creator' decoy!"
    );
}

#[test]
fn rm3_expands_through_a_rare_feedback_term() {
    let index = SubwordMorphIndex::build(&docs(&[
        "expedition catamaran",
        "catamaran maintenance",
        "bicycles",
    ]));
    let q = "expedition";
    assert!(index.search(q, 3).iter().all(|x| x.0 != 1));
    let hits = run_rm3_lexical_round2(q, &[(0, 1.0)], &index, 6, 12, 3);
    assert!(hits.iter().any(|&(id, s)| id == 1 && s > 0.0));
}

#[test]
fn exchanges_recover_replies_and_balance_sessions() {
    let texts = docs(&[
        "Assistant: take the ferry",
        "User: island route?",
        "User: next trip",
        "User: return",
    ]);
    let turns = SessionExchangeIndex::build(&texts, &[10, 0, 1810, 3611], &[], None);
    let (reply, _) = turns.run_exchange_session_arm("What did you recommend?", &[(1, 1.)], 2);
    assert_eq!(reply[0].0, 0);
    let (timeline, _) =
        turns.run_exchange_session_arm("timeline of trips", &[(1, 1.), (2, 0.95), (3, 0.8)], 2);
    assert_eq!([timeline[0].0, timeline[1].0], [1, 3]);
    let split = SessionExchangeIndex::build(&texts, &[10, 0, 1810, 3611], &[], Some(&[1, 0, 1, 1]));
    assert_eq!(split.partner[1], None);
}

#[test]
fn deleting_an_interior_turn_matches_every_fresh_index_bit_for_bit() {
    // The erased turn has the strongest seed weight and separates an exchange.
    let score = |erase: bool| {
        let mut texts = docs(&[
            "User: espresso calibration",
            "espresso calibrators espresso burr",
            "Assistant: replace burrs",
            "espresso machine",
            "User: new grinder",
            "Assistant: adjust burrs",
            "roasting notes",
            "dark roast",
            "teapot",
            "filter basket",
        ]);
        let mut times = vec![10, 20, 30, 100, 5000, 5010, 5020, 5030, 5040, 5050];
        if !erase {
            texts.remove(1);
            times.remove(1);
        }
        let mut graph = MemoryGraph::build(&texts, &times);
        let mut lemma = LemmaSpanIndex::build(&texts);
        let mut sub = SubwordMorphIndex::build(&texts);
        let mut dfr = DfrRareAnchorIndex::build(&texts, &lemma);
        let mut sessions = SessionExchangeIndex::build(&texts, &times, &[], None);
        let seeds = if erase {
            assert!(graph.erase_doc(1));
            lemma.erase_doc(1);
            sub.erase_doc(1);
            dfr.erase_doc(1);
            sessions.erase_doc(1);
            assert_eq!(graph.deg[1], 0.0);
            assert!(graph.adj[1].is_empty() && graph.adj.iter().flatten().all(|e| e.0 != 1));
            vec![(1, 9.0), (0, 1.0), (4, 0.8)]
        } else {
            vec![(0, 1.0), (3, 0.8)]
        };
        let q = "What did you recommend for espresso burr calibration?";
        let (gar, flow) = run_gar_corpus_graph(&graph, &seeds, 20);
        if erase {
            assert_eq!(flow.get(&1).copied().unwrap_or_default(), 0.0);
        }
        [
            graph.run_ppr(&seeds, 0.24, 16, 20, false),
            gar,
            lemma.search_lemma_fuzzy(q, 20),
            sub.search(q, 20),
            dfr.search_with_signals(q, &lemma, &sub, 20).0,
            run_rm3_lexical_round2(q, &seeds, &sub, 6, 12, 20),
            sessions.run_exchange_session_arm(q, &seeds, 20).0,
        ]
        .map(|hits| {
            assert!(!hits.is_empty());
            hits.into_iter()
                .map(|(id, s)| {
                    if erase {
                        assert_ne!(id, 1);
                    }
                    (texts[id].clone(), s.to_bits())
                })
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(score(true), score(false));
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
    let clean = PartitionedGraphVault::build(&rows, 128, 8);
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
    let bits = |vault: &PartitionedGraphVault| {
        vault
            .search_for_viewer(&viewer, q, 20)
            .into_iter()
            .map(|(id, s)| (id, s.to_bits()))
            .collect::<Vec<_>>()
    };
    let mixed = PartitionedGraphVault::build(&rows, 128, 8);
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
    let mut changed = PartitionedGraphVault::build(&rows, 128, 8);
    assert_ne!(bits(&clean), bits(&changed));
    assert!(changed.erase_doc("temporary"));
    assert_eq!(bits(&clean), bits(&changed));
}

#[test]
fn deadline_can_interrupt_graph_construction_after_seed_resolution() {
    use core_pack_api::rows::{memory::TABLE_RECORD, store::RowKey};
    use std::cell::Cell;
    let key = RowKey::new(TABLE_RECORD, vec![0; 16]);
    let docs = [(key.clone(), (0, "cedar".into(), SpeakerRole::Unknown))].into();
    let asked = ArmAsked {
        question: "cedar".into(),
        seeds: vec![key],
        ..Default::default()
    };
    let checks = Cell::new(0);
    let result = corpus::rank(&arms::GRAPH_PPR, &asked, docs, false, &|| {
        checks.set(checks.get() + 1);
        if checks.get() >= 5 {
            Err(corpus::Expired)
        } else {
            Ok(())
        }
    });
    assert!(result.is_err());
}

#[test]
fn fix_hold_dfr_stopword_lemma_alignment() {
    let texts = docs(&["accountable", "think"]);
    let lem = LemmaSpanIndex::build(&texts);
    let sub = SubwordMorphIndex::build(&texts);
    let dfr = DfrRareAnchorIndex::build(&texts, &lem);

    for query in [
        "What do others think about accountability?",
        "Who wanted to think about accountability?",
        "Is yours to think about accountability?",
        "Telling me to think about accountability?",
    ] {
        let (hits, signals) = dfr.search_with_signals(query, &lem, &sub, 5);
        assert!(!hits.is_empty(), "expected hits for query {query:?}");
        assert_eq!(
            hits[0].0, 0,
            "expected accountable to outrank think for query {query:?}: {hits:?}"
        );
        let acc_rare1 = signals.get(&0).map_or(0.0, |sig| sig[0]);
        let think_rare1 = signals.get(&1).map_or(0.0, |sig| sig[0]);
        assert!(
            acc_rare1 > 0.0,
            "expected accountable to receive rare1_hit for query {query:?}: {signals:?}"
        );
        assert_eq!(
            think_rare1, 0.0,
            "expected think not to receive rare1_hit for query {query:?}: {signals:?}"
        );
    }
}

#[test]
fn fix_hold_temporal_strata_limit_flag_and_seeds() {
    let n = 96usize;
    let texts: Vec<String> = (0..n)
        .map(|i| format!("Kyoto milestone {i} cohort{} plan", i % 8))
        .collect();
    let times: Vec<u64> = (0..n).map(|i| (i as u64 + 1) * 100).collect();
    let graph = MemoryGraph::build(&texts, &times);
    let base: Hits = (0..n).map(|i| (i, 1.0 / (1.0 + i as f32 * 0.05))).collect();
    let ppr = graph.run_ppr(&[(0, 1.0), (48, 0.9)], 0.24, 16, n, false);

    let hits = run_temporal_strata_ppr(
        "timeline of Kyoto milestones",
        &texts,
        &base,
        &ppr,
        &graph,
        80,
    );
    assert_eq!(hits.len(), 80);
    let unique: std::collections::BTreeSet<usize> = hits.iter().map(|&(id, _)| id).collect();
    assert_eq!(unique.len(), 80);
    assert!(hits.iter().all(|&(_, s)| s.is_finite() && s > 0.0));
    assert!(hits.windows(2).all(|w| w[0].1 > w[1].1));

    let excluded: Vec<usize> = (0..10).collect();
    let ex_hits = temporal::run_temporal_strata_ppr_excluding(
        "timeline of Kyoto milestones",
        &texts,
        &base,
        &ppr,
        &graph,
        &excluded,
        80,
    );
    assert_eq!(ex_hits.len(), 80);
    assert!(ex_hits.iter().all(|&(id, _)| !excluded.contains(&id)));
    let ex_unique: std::collections::BTreeSet<usize> = ex_hits.iter().map(|&(id, _)| id).collect();
    assert_eq!(ex_unique.len(), 80);
    assert!(ex_hits.iter().all(|&(_, s)| s.is_finite() && s > 0.0));
    assert!(ex_hits.windows(2).all(|w| w[0].1 > w[1].1));

    let ex_all = temporal::run_temporal_strata_ppr_excluding(
        "timeline of Kyoto milestones",
        &texts,
        &base,
        &ppr,
        &graph,
        &excluded,
        n,
    );
    assert_eq!(ex_all.len(), n - excluded.len());
    assert!(ex_all.iter().all(|&(id, _)| !excluded.contains(&id)));
    assert!(ex_all.iter().all(|&(_, s)| s.is_finite() && s > 0.0));
    assert!(ex_all.windows(2).all(|w| w[0].1 > w[1].1));
}

#[test]
fn fix_hold_temporal_polarity_word_boundaries() {
    assert_eq!(
        detect_temporal_polarity("What do you know about the Kyoto trip?"),
        TemporalPolarity::Neutral
    );
    assert_eq!(
        detect_temporal_polarity("Do you know the earliest plan?"),
        TemporalPolarity::Backward
    );
    assert_eq!(
        detect_temporal_polarity("What is the plan now?"),
        TemporalPolarity::Forward
    );
    assert_eq!(
        detect_temporal_polarity("Where do we stand now in Q4?"),
        TemporalPolarity::Forward
    );
    assert_eq!(
        detect_temporal_polarity("Before and after the rollout"),
        TemporalPolarity::TimelineSpread
    );
    assert_eq!(
        detect_temporal_polarity("Dive headfirst into hereafter notes"),
        TemporalPolarity::Neutral
    );
    assert_eq!(
        detect_temporal_polarity("Do you know where we are now?"),
        TemporalPolarity::Forward
    );
    assert_eq!(
        detect_temporal_polarity("What happened before?"),
        TemporalPolarity::Backward
    );
    assert_eq!(
        detect_temporal_polarity("What happened after?"),
        TemporalPolarity::Forward
    );
    assert_eq!(
        detect_temporal_polarity(
            "What was the consequence of unchanged tasks running concurrently?"
        ),
        TemporalPolarity::Neutral
    );
}

#[test]
fn unicode_typo_char_floor_blocks_short_multibyte_false_matches_in_dfr_and_subword() {
    let texts = docs(&["東京", "사람", "код", "кота", "北京市区"]);
    let lem = LemmaSpanIndex::build(&texts);
    let sub = SubwordMorphIndex::build(&texts);
    let dfr = DfrRareAnchorIndex::build(&texts, &lem);

    for query in ["北京", "사과", "кот", "北京市", "кода"] {
        assert!(
            dfr.search_with_signals(query, &lem, &sub, 20).0.is_empty(),
            "DFR should not fuzzy-match short multibyte query {query:?}"
        );
        assert!(
            sub.search(query, 20).is_empty(),
            "Subword should not fuzzy-match short multibyte query {query:?}"
        );
        assert!(
            lem.search_lemma_fuzzy(query, 20).is_empty(),
            "Lemma should not fuzzy-match short multibyte query {query:?}"
        );
    }

    for (expected_doc, query) in [(0, "東京"), (1, "사람"), (2, "код")] {
        for (arm, hits) in [
            ("DFR", dfr.search_with_signals(query, &lem, &sub, 20).0),
            ("Subword", sub.search(query, 20)),
            ("Lemma", lem.search_lemma_fuzzy(query, 20)),
        ] {
            assert_eq!(
                hits.len(),
                1,
                "{arm} exact query {query:?} should hit one doc: {hits:?}"
            );
            assert_eq!(hits[0].0, expected_doc, "{arm} exact query {query:?}");
            assert!(
                hits[0].1.is_finite() && hits[0].1 > 0.0,
                "{arm} exact query {query:?} should have positive finite score: {hits:?}"
            );
        }
    }
}

#[test]
fn unicode_typo_char_floor_preserves_long_unicode_and_ascii_typo_rescue() {
    let texts = docs(&["market", "αβγδε"]);
    let lem = LemmaSpanIndex::build(&texts);
    let sub = SubwordMorphIndex::build(&texts);
    let dfr = DfrRareAnchorIndex::build(&texts, &lem);

    for (query, expected_doc) in [("界arket", 0), ("αβγδζ", 1), ("markte", 0)] {
        for (arm, hits) in [
            ("DFR", dfr.search_with_signals(query, &lem, &sub, 20).0),
            ("Subword", sub.search(query, 20)),
            ("Lemma", lem.search_lemma_fuzzy(query, 20)),
        ] {
            assert_eq!(
                hits.len(),
                1,
                "{arm} typo query {query:?} should rescue one doc: {hits:?}"
            );
            assert_eq!(hits[0].0, expected_doc, "{arm} typo query {query:?}");
            assert!(
                hits[0].1.is_finite() && hits[0].1 > 0.0,
                "{arm} typo query {query:?} should have positive finite score: {hits:?}"
            );
        }
    }
}
