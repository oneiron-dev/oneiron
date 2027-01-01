use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_recall_ranking::blocks::{self, check, decide};
use pack_recall_ranking::plan::{
    BlockStep, Decision, Found, Next, Operation, Process, ProgramAsked, Ranked, RowAsked, shipped,
};
use proptest::prelude::*;
use std::collections::BTreeSet;

mod lexical;
mod synth;

fn block(name: &str) -> BlockStep {
    match &shipped(name).unwrap().rounds[0].process {
        Process::Block(step) => step.clone(),
        other => panic!("expected block for {name}, got {other:?}"),
    }
}

fn asked(question: &str, texts: &[&str]) -> ProgramAsked {
    let place = Place::whole_world(proofs_host::seats::id("shown"));
    let rows = (0..)
        .zip(texts)
        .map(|(n, &text)| RowAsked {
            n,
            place,
            text: text.into(),
            kind: core_memory::shapes::KIND_RECORD,
            learned: 0,
            occurred: None,
            fields: Default::default(),
            legs: Default::default(),
        })
        .collect();
    ProgramAsked {
        question: question.into(),
        round: 1,
        now_ms: 0,
        values: Default::default(),
        rows,
        reader_tokens: None,
    }
}

fn hit(row: &mut RowAsked, leg: &str, rank: u32, score: f32) {
    row.legs.insert(
        leg.into(),
        Found {
            rank,
            score,
            span: None,
        },
    );
}

fn valid_ranking(rows: &[Ranked], candidates: usize) -> bool {
    let mut seen = BTreeSet::new();
    rows.is_sorted_by(|a, b| a.score >= b.score)
        && rows.iter().all(|row| {
            row.score.is_finite() && (row.row as usize) < candidates && seen.insert(row.row)
        })
}

fn rejected(mut step: BlockStep, key: &str, value: Option<&str>) -> String {
    step.values.remove(key);
    if let Some(value) = value {
        step.values.insert(key.into(), value.into());
    }
    check(&step).unwrap_err()
}

fn order(decision: &Decision) -> &[Ranked] {
    match &decision.operations[0] {
        Operation::Order { rows } => rows,
        Operation::Cut { rows: Some(0) } => &[],
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_step_says_every_value_of_its_block_and_no_other() {
    assert_eq!(check(&block("unicode_v3")), Ok(()));
    for (name, value, said) in [
        ("rows", None, "goes by a value rows"),
        ("rows", Some("0"), "rows is a whole number from 1"),
        ("bm25_b", Some("1.5"), "bm25_b is a number from 0 to 1"),
        ("weight_terms", Some("NaN"), "weight_terms is a number"),
        ("ranks", Some("w"), "ranks is names, each with a weight"),
        ("luck", Some("1"), "knows no value \"luck\""),
    ] {
        let why = rejected(block("unicode_v3"), name, value);
        assert!(why.contains(said), "{why}");
    }
    let unknown = BlockStep {
        name: Name::new("recall.block.luck"),
        ..block("unicode_v3")
    };
    let why = check(&unknown).expect_err("no such block");
    assert!(why.contains("no block is shipped"), "{why}");
}

#[test]
fn parts_keep_original_offsets_when_lowercase_expands() {
    let mut step = block("unicode_v3");
    step.values.insert("part".into(), "3".into());
    step.values.insert("part_before".into(), "0".into());
    for (text, word) in [("İ cat dog", "cat"), ("İİİ🦆dog", "dog")] {
        let d = decide(&step, &asked(word, &[text])).unwrap();
        assert_eq!(order(&d)[0].span.and_then(|s| s.of(text)), Some(word));
    }
}

const TEXT: &str = "[abAB12.% '_\\-éİΣσж水車のカ🦆\u{a0}]{0,40}";

proptest! {
    #[test]
    fn a_decision_places_each_row_once_and_names_parts_of_its_text(
        question in TEXT,
        texts in prop::collection::vec((TEXT, -1.0f32..9.0), 0..6),
        most in 1usize..5,
        part in 0usize..12,
    ) {
        let mut step = block("unicode_v3");
        for (name, value) in [("rows", most), ("part", part), ("part_before", part / 3)] {
            step.values.insert(name.into(), value.to_string());
            step.values.insert(format!("{name}_cjk"), value.to_string());
        }
        let text: Vec<_> = texts.iter().map(|r| r.0.as_str()).collect();
        let mut told = asked(&question, &text);
        told.now_ms = 7;
        for (row, (_, score)) in told.rows.iter_mut().zip(&texts) {
            row.learned = 7;
            let rank = row.n;
            hit(row, "w", rank, *score);
        }
        let decision = decide(&step, &told).expect("the step holds together");
        prop_assert_eq!(decision.check(), Ok(()));
        let placed = texts.len().min(most);
        let cut = Operation::Cut { rows: Some(placed as u32) };
        prop_assert_eq!(decision.operations.last(), Some(&cut));
        let ranked = order(&decision);
        prop_assert_eq!(ranked.len(), placed);
        prop_assert!(valid_ranking(ranked, texts.len()));
        for row in ranked {
            let text = &texts[row.row as usize].0;
            let Some(span) = row.span else { continue };
            let served = span.of(text).map(|served| served.encode_utf16().count());
            prop_assert!(text.encode_utf16().count() > part && served.is_some_and(|len| len <= part + 1));
        }
    }
}
