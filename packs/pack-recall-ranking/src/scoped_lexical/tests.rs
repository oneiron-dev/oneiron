use crate::blocks::{self, SCOPED_LEXICAL};
use crate::plan::{BlockStep, Next, Operation, Process, ProgramAsked, RowAsked, shipped};
use crate::shown_more::Links;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn step() -> BlockStep {
    let plan = shipped("scoped_lexical_v1").unwrap();
    let Process::Block(block) = &plan.rounds[0].process else {
        panic!("a block")
    };
    block.clone()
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
}
