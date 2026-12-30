use crate::arms;
use crate::blocks::{self, SCOPED_LEXICAL};
use crate::plan::{BlockStep, Next, Operation, Process, ProgramAsked, RowAsked, shipped};
use crate::shown_more::Links;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn step() -> BlockStep {
    let plan = shipped("scoped_lexical_v1").unwrap();
    let Process::Block(block) = &plan.rounds[0].process else {
        panic!("a block")
    };
    block.clone()
}

#[test]
fn lexical_query_terms_share_one_spelling_for_uppercase_and_final_sigma() {
    let config = super::ScopedLexical::of(&step()).unwrap();
    assert_eq!(config.query_terms("ΦΩΣ φως"), ["φως"]);
}

#[test]
fn scoped_lexical_v1_plan_holds_and_checks_values() {
    let step = step();
    assert_eq!(step.name, SCOPED_LEXICAL);
    assert_eq!(blocks::check(&step), Ok(()));
    for key in step.values.keys() {
        let mut missing = step.clone();
        missing.values.remove(key);
        assert!(blocks::check(&missing).unwrap_err().contains(key));
    }
    for (key, value) in [
        ("unknown", "0"),
        ("bm25_k1", "NaN"),
        ("bm25_floor", "inf"),
        ("bm25_b", "1.01"),
        ("identity_bigram_cap", "256"),
        ("title_weight", "-1"),
        ("link_boost", "10.1"),
        ("window_terms", "0"),
        ("window_stride", "4097"),
        ("heading_terms", "1.5"),
        ("code_range_max", "65"),
        ("superseded_factor", "-0.1"),
        ("pending_factor", "2"),
        ("abstain_enabled", "yes"),
        ("abstain_coverage", "1.1"),
        ("abstain_mate_top", "0"),
        ("abstain_bigram_top", "1001"),
        ("rows", "0"),
        ("tokens", "4294967296"),
    ] {
        let mut bad = step.clone();
        bad.values.insert(key.into(), value.into());
        assert!(blocks::check(&bad).unwrap_err().contains(key));
    }
}

fn input(question: String, texts: Vec<String>) -> ProgramAsked {
    let place = Place::whole_world(Id::of(Purpose::new("recall.block_test"), &[b"here"]));
    let rows = (0..).zip(texts).map(|(n, text)| RowAsked {
        n,
        kind: core_memory::shapes::KIND_RECORD,
        place,
        text,
        fields: Default::default(),
        occurred: None,
        learned: 0,
        legs: Default::default(),
    });
    ProgramAsked {
        question,
        rows: rows.collect(),
        round: 1,
        now_ms: 0,
        values: Default::default(),
        reader_tokens: Some(37),
    }
}

#[test]
fn passage_bounds_anchors_winning_body_code_when_window_exceeds_part_limit() {
    let mut block = step();
    // Only the code scanner can match the identifier, not the two ordinary terms.
    block
        .values
        .get_mut("stop_words")
        .unwrap()
        .push_str(" adr 0042");
    let padding = "préambule ".repeat(100);
    let text = format!("Introduction\n## Notes\n{padding}ADR-0042 {padding}harbor");
    let told = input("adr_0042 harbor".into(), vec![text]);
    let decision = blocks::decide(&block, &told).unwrap();
    let Some(Operation::Order { rows }) = decision.operations.first() else {
        panic!("expected a ranked passage")
    };
    let span = rows[0].span.unwrap().of(&told.rows[0].text).unwrap();
    assert!(span.len() <= 1024 && span.contains("ADR-0042"));
}

#[test]
fn corpus_idf_uses_visible_corpus_stats_preventing_small_pool_abstention_collapse() {
    let config = super::ScopedLexical::of(&step()).unwrap();
    let mut told = input(
        "cobalt silver copper zinc nickel".into(),
        vec!["blue".into(), "green".into(), "red".into()],
    );
    told.rows[0].fields.insert("title".into(), "Cobalt".into());
    let docs: Vec<_> = told.rows.iter().map(super::Document::of).collect();
    let query = super::Query::new(&told.question, &config);
    let i = query.terms["cobalt"];
    let stats = super::WordCorpusStats {
        documents: 100,
        term_df: [("cobalt".into(), 1)].into(),
    };
    let local = super::Corpus::new(&docs, &query, &config, None);
    let visible = super::Corpus::new(&docs, &query, &config, Some(&stats));
    assert_eq!(visible.average, 2.0);
    assert_eq!(visible.idf[i], (99.5_f64 / 1.5).ln_1p());
    assert!(local.idf[i] < 3.0 && visible.idf[i] >= 3.0);
    // One term out of five fails coverage, so only rare title evidence can support the row.
    assert_eq!(config.decide(&told, &[]).next, Next::Nothing);
    assert_eq!(
        config.decide_with_stats(&told, &[], Some(&stats)).next,
        Next::Return
    );
}

#[test]
fn a_visible_source_can_supply_coverage_but_only_within_the_mate_cut() {
    let mut block = step();
    block.values.insert("title_weight".into(), "4".into());
    let mut told = input(
        "quartz silver copper zinc nickel".into(),
        vec!["quartz".into(), "silver and other copper".into()],
    );
    told.rows[0].fields.insert("title".into(), "quartz".into());
    told.rows[1].fields.insert("title".into(), "metals".into());
    told.rows[0].n = 7;
    let edge = |n, source| Links {
        n,
        subject: None,
        supersedes: None,
        written_from: vec![source],
    };
    let links = [edge(1, 7), edge(7, 1)];
    let decide = |step: &BlockStep, links: &[Links]| {
        blocks::decide_with_links(step, &told, links).unwrap().next
    };
    assert_eq!(decide(&block, &links[..1]), Next::Nothing);
    assert_eq!(decide(&block, &links), Next::Return);
    block.values.insert("abstain_mate_top".into(), "1".into());
    assert_eq!(decide(&block, &links), Next::Nothing);
}

fn step_v2() -> BlockStep {
    let plan = shipped("scoped_lexical_v2").unwrap();
    let Process::Block(block) = &plan.rounds[0].process else {
        panic!("a block")
    };
    block.clone()
}

fn place(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("recall.block_test"), &[label]))
}

#[test]
fn scoped_lexical_v2_optional_keys_validate_and_default() {
    let v1 = super::ScopedLexical::of(&step()).unwrap();
    assert!(v1.allow_text_mentions);
    assert_eq!((v1.hop_seeds, v1.hop_rows), (0, 0));

    let v2_step = step_v2();
    assert_eq!(blocks::check(&v2_step), Ok(()));
    let v2 = super::ScopedLexical::of(&v2_step).unwrap();
    assert!(!v2.allow_text_mentions);
    assert_eq!((v2.hop_seeds, v2.hop_rows), (15, 60));

    for (key, value) in [
        ("allow_text_mentions", "yes"),
        ("hop_seeds", "65"),
        ("hop_seeds", "-1"),
        ("hop_rows", "201"),
        ("hop_rows", "1.5"),
        ("unknown_hop_key", "1"),
    ] {
        let mut bad = v2_step.clone();
        bad.values.insert(key.into(), value.into());
        assert!(
            blocks::check(&bad).unwrap_err().contains(key),
            "{key}={value}"
        );
    }
}

#[test]
fn round1_hop_short_circuits_on_empty_seeds_and_preserves_all_rows_with_sanitized_missing_links() {
    let config = super::ScopedLexical::of(&step_v2()).unwrap();

    // Empty seeds short-circuit in round 1 without triggering round 2.
    let empty_seeds = input("cobalt".into(), vec!["maple".into(), "cedar".into()]);
    let empty_dec = config.decide(&empty_seeds, &[]);
    assert_eq!(empty_dec.next, Next::Nothing);
    assert!(empty_dec.operations.is_empty());

    // Round-1 seeds keep all rows (seeds first descending, remaining with score 0.0) and emit
    // sanitized, case-insensitively deduplicated missing explicit link tokens only.
    let mut told = input(
        "cobalt harbor".into(),
        vec![
            "unrelated zero row".into(),
            "cobalt harbor cobalt".into(),
            "already here".into(),
            "harbor".into(),
        ],
    );
    told.rows[0]
        .fields
        .insert("supersedes".into(), "old".into());
    told.rows[1]
        .fields
        .insert("doc_id".into(), "seed-hi".into());
    told.rows[1]
        .fields
        .insert("qualified_id".into(), "p1/seed-hi".into());
    let oversized = "x".repeat(257);
    told.rows[1].fields.insert(
        "links".into(),
        format!("p1/already, Missing-One; bad!tok, missing-one {oversized} ok/2:3.4_5"),
    );
    told.rows[1]
        .fields
        .insert("supersedes".into(), "not-fetched".into());
    told.rows[2]
        .fields
        .insert("doc_id".into(), "already".into());
    told.rows[2]
        .fields
        .insert("qualified_id".into(), "p1/already".into());
    told.rows[3]
        .fields
        .insert("doc_id".into(), "seed-lo".into());
    told.rows[3]
        .fields
        .insert("backlinks".into(), "Missing-Two, bad?query".into());

    let decision = config.decide(&told, &[]);
    assert_eq!(decision.check(), Ok(()));
    let [Operation::Order { rows }] = decision.operations.as_slice() else {
        panic!("expected round-1 order: {decision:?}");
    };
    let ordered_n: Vec<u32> = rows.iter().map(|r| r.row).collect();
    assert_eq!(ordered_n, [1, 3, 0, 2]);
    assert!(rows[0].score > rows[1].score && rows[1].score > 0.0);
    assert_eq!((rows[2].score, rows[3].score), (0.0, 0.0));
    assert!(rows.iter().all(|r| r.at.is_none() && r.span.is_none()));

    let Next::Again { gather: Some(legs) } = decision.next else {
        panic!("expected round-2 gather");
    };
    assert_eq!(legs.len(), 3);
    assert_eq!(
        (legs[0].named.as_str(), legs[0].read.clone(), legs[0].rows),
        ("s", arms::SOURCES, Some(60))
    );
    assert_eq!(
        (
            legs[1].named.as_str(),
            legs[1].read.clone(),
            legs[1].rows,
            legs[1].with.get("links").map(String::as_str)
        ),
        ("g", arms::WALK, Some(60), Some("1"))
    );
    assert_eq!(
        (
            legs[2].named.as_str(),
            legs[2].read.clone(),
            legs[2].rows,
            legs[2].question.as_deref()
        ),
        (
            "h",
            arms::WORDS,
            Some(60),
            Some("Missing-One ok/2:3.4_5 Missing-Two")
        )
    );

    // When all explicit links already resolve, omit the "h" words leg while keeping "s" and "g".
    told.rows[1]
        .fields
        .insert("links".into(), "p1/already".into());
    told.rows[3].fields.remove("backlinks");
    let no_missing = config.decide(&told, &[]);
    let Next::Again { gather: Some(legs) } = no_missing.next else {
        panic!("expected round-2 gather");
    };
    assert_eq!(legs.len(), 2);
    assert_eq!((legs[0].named.as_str(), legs[1].named.as_str()), ("s", "g"));

    // Byte ceiling: 200-byte tokens cap joined question length at <= 8192 bytes.
    let many_long: String = (0..50)
        .map(|k| format!("{:0200}", k))
        .collect::<Vec<_>>()
        .join(" ");
    told.rows[1].fields.insert("links".into(), many_long);
    let capped = config.decide(&told, &[]);
    let Next::Again { gather: Some(legs) } = capped.next else {
        panic!("expected round-2 gather");
    };
    let q = legs[2].question.as_deref().unwrap();
    assert!(
        q.len() <= 8192 && q.split_whitespace().count() == 40,
        "len={}",
        q.len()
    );
}

const TEXT: &str = "[aéİ水Ω🦆1_# .\\n-]{0,50}";

proptest! {
    #[test]
    fn scoped_lexical_decision_is_valid_sorted_and_within_text_spans(
        question in prop_oneof![Just(" ".to_string()), Just("水".to_string()), TEXT],
        texts in prop::collection::vec(TEXT, 0..7),
        max in 1usize..6,
        part in 0usize..32,
    ) {
        let mut step = step();
        step.values.insert("rows".into(), max.to_string());
        step.values.insert("part".into(), part.to_string());
        let told = input(question, texts);
        let decision = blocks::decide(&step, &told).unwrap();
        prop_assert_eq!(decision.check(), Ok(()));
        let blank = told.question.trim().is_empty();
        let rows = match decision.operations.as_slice() {
            [] => {
                prop_assert!(!blank);
                prop_assert_eq!(decision.next, Next::Nothing);
                return Ok(());
            }
            [Operation::Cut { rows: Some(0) }] => {
                prop_assert!(blank && told.rows.is_empty());
                prop_assert_eq!(decision.next, Next::Return);
                return Ok(());
            }
            [Operation::Order { rows }, Operation::Pack { tokens }, Operation::Cut { rows: n }] => {
                prop_assert_eq!(*tokens, Some(37));
                prop_assert_eq!(*n, Some(rows.len() as u32));
                rows
            }
            other => panic!("unexpected operations: {other:?}"),
        };
        prop_assert_eq!(decision.next, Next::Return);
        prop_assert!(!rows.is_empty() && rows.len() <= max);
        prop_assert!(rows.is_sorted_by(|a, b| a.score >= b.score));
        if blank {
            prop_assert_eq!(rows.len(), told.rows.len().min(max));
            prop_assert!(rows.iter().map(|r| r.row).eq(0..rows.len() as u32));
        }
        let mut seen = BTreeSet::new();
        for row in rows {
            prop_assert!(row.score.is_finite() && row.score > 0.0 && seen.insert(row.row));
            let text = &told.rows[row.row as usize].text;
            if let Some(span) = row.span {
                prop_assert!(text.len() > part);
                prop_assert!(span.of(text).is_some_and(|s| s.len() <= part));
            } else {
                prop_assert!(part < 4 || text.len() <= part);
            }
        }
    }

    #[test]
    fn scoped_lexical_span_retains_a_matched_query_token(
        question in "[éİ水Ω1]( [éİ水Ω1]){0,3}",
        texts in prop::collection::vec(TEXT, 1..7),
        part in 3usize..32,
    ) {
        let mut step = step();
        step.values.insert("part".into(), part.to_string());
        let config = super::ScopedLexical::of(&step).unwrap();
        let query = super::Query::new(&question, &config);
        let told = input(question, texts);
        let decision = config.decide(&told, &[]);
        let Some(Operation::Order { rows }) = decision.operations.first() else {
            return Ok(());
        };
        let has_match = |text: &str| {
            config.tokens(text).any(|(from, word, to)| {
                to - from <= part && query.terms.contains_key(&word)
            })
        };
        for row in rows {
            let Some(span) = row.span else { continue };
            let text = &told.rows[row.row as usize].text;
            if has_match(text) {
                prop_assert!(span.of(text).is_some_and(has_match));
            }
        }
    }

    #[test]
    fn scoped_lexical_v2_round1_hop_and_link_resolution_invariants(
        hop_seeds in 1usize..=6,
        hop_rows in 1usize..=10,
        rows_spec in prop::collection::vec(
            (
                0u8..3,
                prop_oneof![Just("".to_string()), Just("notes".to_string()), "[a-z]{3,6}"],
                prop_oneof![Just("".to_string()), "[a-z]{2}/[a-z]{3,6}"],
                prop_oneof![
                    Just("quartz harbor".to_string()),
                    Just("quartz".to_string()),
                    Just("maple cedar".to_string()),
                ],
                "[A-Za-z0-9._:/;,!? -]{0,40}",
            ),
            1..=8,
        ),
    ) {
        let mut block = step_v2();
        block.values.insert("hop_seeds".into(), hop_seeds.to_string());
        block.values.insert("hop_rows".into(), hop_rows.to_string());
        let config = super::ScopedLexical::of(&block).unwrap();
        let places = [place(b"p0"), place(b"p1"), place(b"p2")];
        let rows: Vec<RowAsked> = rows_spec
            .iter()
            .enumerate()
            .map(|(n, (p, doc_id, qid, text, links))| {
                let mut fields = BTreeMap::new();
                if !doc_id.is_empty() {
                    fields.insert("doc_id".into(), doc_id.clone());
                }
                if !qid.is_empty() {
                    fields.insert("qualified_id".into(), qid.clone());
                }
                if !links.is_empty() {
                    fields.insert("links".into(), links.clone());
                }
                RowAsked {
                    n: n as u32,
                    kind: core_memory::shapes::KIND_RECORD,
                    place: places[*p as usize],
                    text: text.clone(),
                    fields,
                    occurred: None,
                    learned: 0,
                    legs: BTreeMap::new(),
                }
            })
            .collect();
        let mut told = ProgramAsked {
            question: "quartz harbor".into(),
            round: 1,
            now_ms: 0,
            values: BTreeMap::new(),
            rows,
            reader_tokens: Some(37),
        };
        let dec1 = config.decide(&told, &[]);
        prop_assert_eq!(dec1.check(), Ok(()));
        match &dec1.next {
            Next::Again { gather: Some(legs) } => {
                let [Operation::Order { rows: order }] = dec1.operations.as_slice() else {
                    prop_assert!(false, "expected Order in round 1");
                    unreachable!();
                };
                prop_assert_eq!(order.len(), told.rows.len());
                let seen_rows: BTreeSet<u32> = order.iter().map(|r| r.row).collect();
                prop_assert_eq!(seen_rows.len(), told.rows.len());
                let positive: Vec<_> = order.iter().take_while(|r| r.score > 0.0).collect();
                prop_assert!(!positive.is_empty() && positive.len() <= hop_seeds);
                prop_assert!(positive.is_sorted_by(|a, b| a.score >= b.score));
                let rest = &order[positive.len()..];
                prop_assert!(rest.iter().all(|r| r.score == 0.0));
                prop_assert!(rest.is_sorted_by(|a, b| a.row < b.row));
                prop_assert!(order.iter().all(|r| r.at.is_none() && r.span.is_none()));
                prop_assert!(legs.len() == 2 || legs.len() == 3);
                prop_assert_eq!(legs[0].read.clone(), arms::SOURCES);
                prop_assert_eq!(legs[1].read.clone(), arms::WALK);
                prop_assert_eq!(legs[1].with.get("links").map(String::as_str), Some("1"));
                if let Some(words_leg) = legs.get(2) {
                    prop_assert_eq!(words_leg.read.clone(), arms::WORDS);
                    let q = words_leg.question.as_deref().unwrap_or_default();
                    prop_assert!(!q.is_empty() && q.len() <= 8192);
                    let toks: Vec<&str> = q.split_whitespace().collect();
                    prop_assert!(!toks.is_empty() && toks.len() <= hop_rows);
                    let mut uniq = BTreeSet::new();
                    for tok in toks {
                        prop_assert!(tok.len() <= 256);
                        let valid = tok.bytes().all(|b| {
                            b.is_ascii_alphanumeric()
                                || matches!(b, b'.' | b'_' | b':' | b'/' | b'-')
                        });
                        prop_assert!(valid, "invalid hop token: {tok:?}");
                        prop_assert!(uniq.insert(tok.to_ascii_lowercase()));
                    }
                }
            }
            Next::Nothing | Next::Return => {
                // Short-circuit only happens when no row has positive evidence.
                let docs: Vec<_> = told.rows.iter().map(super::Document::of).collect();
                let query = super::Query::new(&told.question, &config);
                let corpus = super::Corpus::new(&docs, &query, &config, None);
                let scorer = super::Scorer { config: &config, query: &query, corpus: &corpus };
                let all_zero = docs
                    .iter()
                    .enumerate()
                    .all(|(i, d)| scorer.evidence(i, d).fused <= 0.0);
                prop_assert!(all_zero);
            }
            other => prop_assert!(false, "unexpected next: {other:?}"),
        }

        // Round 2 always terminates without another Next::Again.
        told.round = 2;
        let dec2 = config.decide(&told, &[]);
        prop_assert_eq!(dec2.check(), Ok(()));
        let terminates = !matches!(dec2.next, Next::Again { .. });
        prop_assert!(terminates, "round 2 must terminate: {:?}", dec2.next);
    }
}
