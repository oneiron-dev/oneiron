use pack::{
    DfrRareAnchorIndex, LemmaSpanIndex, MemoryGraph, PartitionedGraphVault as Index,
    SessionExchangeIndex, SubwordMorphIndex, TemporalPolarity, detect_temporal_polarity,
    run_directive_rule_arm, run_gar_corpus_graph, run_rm3_lexical_round2, run_temporal_strata_ppr,
};
use pack_recall_graph as pack;

#[path = "../../test_memory.rs"]
mod memory;
include!("../../recall_arm_cases.rs");

const ARM_COUNT: usize = 13;
const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
const TEST_PURPOSE: &str = "recall_graph.test";
const TIMED_ARM: Name = GRAPH_PPR;
const SCOPE_ARM: Name = EXACT_LEMMA_FUZZY;
const KEEPER_ARMS: &[Name] = &[
    EXACT_LEMMA_FUZZY,
    SUBWORD_NGRAM_BM25,
    DFR_RARE_ANCHOR,
    GRAPH_PPR,
];
const ERASE_ARMS: &[Name] = &[
    GRAPH_PPR,
    GAR_CORPUS_GRAPH,
    SUBWORD_NGRAM_BM25,
    DFR_RARE_ANCHOR,
    EXACT_LEMMA_FUZZY,
    RM3_LEXICAL_R2,
    EXCHANGE_SESSION_PPR,
];
const ROOM: [&str; 9] = [
    "User: Kyoto ceramic espresso press",
    "Assistant: burr grinder calibration",
    "mountain railway",
    "espresso recipes",
    "tea ceremony in Kyoto",
    "ceramic glaze",
    "garden furniture",
    "Always use a ceramic espresso press in Kyoto",
    "press release",
];
const ERASE: fn(&mut Index, &str) -> bool = Index::erase_doc;
fn index_scores(index: &Index, viewer: &ViewerSight) -> [Vec<(String, f32)>; 1] {
    [index.search_for_viewer(viewer, GRINDER, 20)]
}

fn query() -> ArmAsked {
    ArmAsked {
        question: Q.into(),
        rows: Some(20),
        ..Default::default()
    }
}

#[test]
fn written_plan_reads_four_arms_and_follows_two_seeded_legs() {
    let first = [
        SUBWORD_NGRAM_BM25,
        DFR_RARE_ANCHOR,
        GRAPH_PPR,
        EXCHANGE_SESSION_PPR,
    ];
    check_plan("graph", &first, [RM3_LEXICAL_R2, GAR_CORPUS_GRAPH]);
}

#[test]
fn graph_ppr_gamma_changes_scores_along_a_chain_with_unequal_degrees() {
    let mut v = vault();
    let keys = fill(
        &mut v,
        (0..12).map(|i| {
            (
                home(),
                format!("Station {i} connects to station {}", i + 1),
                Some(Moment(i * 90_000)),
            )
        }),
    );
    let mut neighbor = |gamma: &str| {
        let ask = ArmAsked {
            question: "station".into(),
            seeds: vec![keys[0].clone()],
            with: [("gamma".into(), gamma.into())].into(),
            ..Default::default()
        };
        let hits: ArmRows = v.owner_at(GRAPH_PPR, &ask, home());
        hits.rows.iter().find(|r| r.key == keys[1]).unwrap().score
    };
    assert!((neighbor("0.1") - neighbor("0.9")).abs() > 1e-5);
}

#[test]
fn fix_hold_dfr_stopword_lemma_alignment() {
    let mut v = vault();
    let reader = v.let_in("reader", Some(home()));
    let docs = docs(&["accountable", "think"]);
    let key = put(&mut v, 1, &docs[0], home(), level::PUBLIC);
    put(&mut v, 2, &docs[1], home(), level::PUBLIC);
    let lemma = LemmaSpanIndex::build(&docs);
    let sub = SubwordMorphIndex::build(&docs);
    let dfr = DfrRareAnchorIndex::build(&docs, &lemma);
    for q in [
        "What do others think about accountability?",
        "Who wanted to think about accountability?",
        "Is yours to think about accountability?",
        "Telling me to think about accountability?",
    ] {
        let ask = ArmAsked {
            question: q.into(),
            rows: Some(10),
            ..Default::default()
        };
        assert_eq!(
            read(&mut v, reader, DFR_RARE_ANCHOR, &ask).rows[0].key,
            key,
            "{q}"
        );
        let (hits, signals) = dfr.search_with_signals(q, &lemma, &sub, 5);
        assert_eq!(hits[0].0, 0, "{q}");
        assert!(signals[&0][0] > 0.0, "{q}");
        assert_eq!(signals.get(&1).map_or(0.0, |s| s[0]), 0.0, "{q}");
    }
}

#[test]
fn fix_hold_temporal_strata_limit_flag_and_seeds() {
    let mut v = vault();
    let reader = v.let_in("reader", Some(home()));
    let mut keys = Vec::new();
    for (total, rows, n, expected, cut) in [
        (85, None, 0, 64, true),
        (85, Some(72), 0, 72, true),
        (85, Some(80), 0, 80, true),
        (85, Some(120), 0, 85, false),
        (85, Some(64), 10, 64, true),
        (85, Some(75), 10, 75, false),
        (85, Some(96), 10, 75, false),
        (96, Some(80), 0, 80, true),
        (96, Some(80), 10, 80, true),
        (96, Some(96), 10, 86, false),
    ] {
        for i in keys.len() as u8 + 1..=total {
            let text = format!("Kyoto milestone {i} cohort{} plan", i % 8);
            keys.push(put(&mut v, i, &text, home(), level::PUBLIC));
        }
        let ask = ArmAsked {
            question: "Kyoto milestone plan".into(),
            rows,
            seeds: keys[..n].to_vec(),
            ..Default::default()
        };
        let hits = read(&mut v, reader, TEMPORAL_STRATA_PPR, &ask);
        assert_eq!((hits.rows.len(), hits.stopped_at_limit), (expected, cut));
        let unique: BTreeSet<_> = hits.rows.iter().map(|r| &r.key).collect();
        assert_eq!(unique.len(), expected);
        for row in &hits.rows {
            assert!(!ask.seeds.contains(&row.key) && row.score.is_finite() && row.score > 0.0);
        }
        assert!(hits.rows.windows(2).all(|w| w[0].score > w[1].score));
    }
}

#[test]
fn temporal_polarity_uses_word_boundaries() {
    use TemporalPolarity::*;
    for (q, polarity) in [
        ("What do you know about the Kyoto trip?", Neutral),
        ("Do you know the earliest plan?", Backward),
        ("What is the plan now?", Forward),
        ("Where do we stand now in Q4?", Forward),
        ("Before and after the rollout", TimelineSpread),
        ("Dive headfirst into hereafter notes", Neutral),
        ("Do you know where we are now?", Forward),
        ("What happened before?", Backward),
        ("What happened after?", Forward),
        (
            "What was the consequence of unchanged tasks running concurrently?",
            Neutral,
        ),
    ] {
        assert_eq!(detect_temporal_polarity(q), polarity, "{q}");
    }
}

#[test]
fn unicode_typo_floor_is_shared_by_all_lexical_arms() {
    let words = docs(&["東京", "사람", "код", "кота", "北京市区", "market", "αβγδε"]);
    let lemma = LemmaSpanIndex::build(&words);
    let sub = SubwordMorphIndex::build(&words);
    let dfr = DfrRareAnchorIndex::build(&words, &lemma);
    for (q, expected) in [
        ("北京", None),
        ("사과", None),
        ("кот", None),
        ("北京市", None),
        ("кода", None),
        ("東京", Some(0)),
        ("사람", Some(1)),
        ("код", Some(2)),
        ("界arket", Some(5)),
        ("αβγδζ", Some(6)),
        ("markte", Some(5)),
    ] {
        for (arm, hits) in [
            ("DFR", dfr.search_with_signals(q, &lemma, &sub, 20).0),
            ("Subword", sub.search(q, 20)),
            ("Lemma", lemma.search_lemma_fuzzy(q, 20)),
        ] {
            assert!(hits.iter().map(|h| h.0).eq(expected), "{q} {arm}: {hits:?}");
            assert!(hits.iter().all(|h| h.1.is_finite() && h.1 > 0.0));
        }
    }
}

#[test]
fn fuzzy_lemma_is_symmetric_for_one_scalar_edit() {
    for (left, right, matched) in [
        ("market", "界arket", true),
        ("prefixnaïve", "prefixnaive", true),
        ("prefix東京", "prefix東京都", true),
        ("prefix界é", "prefixé界", true),
        ("prefixa𐐀b", "prefixab", true),
        ("résumé", "resume", false),
        ("prefixab", "prefixa東京b", false),
    ] {
        for (text, q) in [(left, right), (right, left)] {
            let index = LemmaSpanIndex::build(&docs(&[text]));
            assert_eq!(
                !index.search_lemma_fuzzy(q, 20).is_empty(),
                matched,
                "{q} {text}"
            );
        }
    }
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
    let base: Vec<_> = (0..16)
        .map(|i| (i, 1.0 / (1.0 + times[i] as f32)))
        .collect();
    let ppr = graph.run_ppr(&[(0, 1.0)], 0.24, 16, 16, false);
    let hits = run_temporal_strata_ppr("timeline", &texts, &base, &ppr, &graph, 8);
    let mut epochs: Vec<_> = hits.iter().map(|&(id, _)| times[id] / 2).collect();
    epochs.sort_unstable();
    assert_eq!(epochs, (0..8).collect::<Vec<_>>());
}

#[test]
fn strata_zero_evidence_and_same_pass_spacing() {
    let texts = docs(&["cedar 2025"; 6]);
    let graph = MemoryGraph::build(&texts, &[0, 1, 2, 3, 4, 5]);
    for q in ["the", "timeline"] {
        let hits = run_temporal_strata_ppr(q, &texts, &[], &[], &graph, 20);
        assert!(hits.is_empty());
    }

    let base: Vec<_> = (0..6).map(|i| (i, (6 - i) as f32)).collect();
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
fn span_no_same_position_double_count() {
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
