use super::*;
use pack_recall_ranking::arms;

const V1: &str = "scoped_lexical_v1";
const V2: &str = "scoped_lexical_v2";

fn input(question: &str, texts: &[&str]) -> ProgramAsked {
    ProgramAsked {
        reader_tokens: Some(37),
        ..asked(question, texts)
    }
}

#[test]
fn greek_final_sigma_and_uppercase_score_as_one_term() {
    let s = block(V1);
    let search = |q| decide(&s, &input(q, &["φως", "noise"])).unwrap();
    let single = search("φως");
    assert_eq!(single.next, Next::Return);
    assert_eq!(order(&single)[0].row, 0);
    assert_eq!(search("ΦΩΣ φως"), single);
    assert_eq!(search("ΦΩΣ"), single);
}

#[test]
fn scoped_lexical_v1_plan_holds_and_checks_values() {
    let step = block(V1);
    assert_eq!(step.name, blocks::SCOPED_LEXICAL);
    assert_eq!(check(&step), Ok(()));
    for key in step.values.keys() {
        assert!(rejected(step.clone(), key, None).contains(key));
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
        assert!(
            rejected(step.clone(), key, Some(value)).contains(key),
            "{key}={value}"
        );
    }
}

#[test]
fn passage_bounds_anchors_winning_body_code_when_window_exceeds_part_limit() {
    let mut block = block(V1);
    // Only the code scanner can match the identifier, not the two ordinary terms.
    block
        .values
        .get_mut("stop_words")
        .unwrap()
        .push_str(" adr 0042");
    let padding = "préambule ".repeat(100);
    let text = format!("Introduction\n## Notes\n{padding}ADR-0042 {padding}harbor");
    let told = input("adr_0042 harbor", &[&text]);
    let decision = decide(&block, &told).unwrap();
    let Some(Operation::Order { rows }) = decision.operations.first() else {
        panic!("expected a ranked passage")
    };
    let span = rows[0].span.unwrap().of(&told.rows[0].text).unwrap();
    assert!(span.len() <= 1024 && span.contains("ADR-0042"));
}

#[test]
fn v2_pins_the_hop_limits_and_disabled_mentions() {
    let v2_step = block(V2);
    assert_eq!(check(&v2_step), Ok(()));
    for (key, value) in [
        ("allow_text_mentions", "false"),
        ("hop_seeds", "15"),
        ("hop_rows", "60"),
    ] {
        assert_eq!(v2_step.values[key], value);
        assert!(!block(V1).values.contains_key(key));
    }
    for (key, value) in [
        ("allow_text_mentions", "yes"),
        ("hop_seeds", "65"),
        ("hop_seeds", "-1"),
        ("hop_rows", "201"),
        ("hop_rows", "1.5"),
        ("unknown_hop_key", "1"),
    ] {
        assert!(
            rejected(v2_step.clone(), key, Some(value)).contains(key),
            "{key}={value}"
        );
    }
}

fn gather(told: &ProgramAsked) -> Vec<pack_recall_ranking::plan::Leg> {
    let d = decide(&block(V2), told).unwrap();
    match d.next {
        Next::Again { gather: Some(legs) } => legs,
        other => panic!("{other:?}"),
    }
}

#[test]
fn hop_keeps_all_rows_but_fetches_only_missing_and_valid_link_ids() {
    let step = block(V2);
    let empty = decide(&step, &input("cobalt", &["maple", "cedar"])).unwrap();
    assert_eq!(empty.next, Next::Nothing);
    assert!(empty.operations.is_empty());
    let mut told = input(
        "cobalt harbor",
        &[
            "unrelated zero row",
            "cobalt harbor cobalt",
            "already here",
            "harbor",
        ],
    );
    let oversized = "x".repeat(257);
    let links = format!("p1/already, Missing-One; bad!tok, missing-one {oversized} ok/2:3.4_5");
    for (row, key, value) in [
        (0, "supersedes", "old"),
        (1, "doc_id", "seed-hi"),
        (1, "qualified_id", "p1/seed-hi"),
        (1, "links", &links),
        (1, "supersedes", "not-fetched"),
        (2, "doc_id", "already"),
        (2, "qualified_id", "p1/already"),
        (3, "doc_id", "seed-lo"),
        (3, "backlinks", "Missing-Two, bad?query"),
    ] {
        told.rows[row].fields.insert(key.into(), value.into());
    }
    let d = decide(&step, &told).unwrap();
    assert_eq!(d.check(), Ok(()));
    let rows = order(&d);
    assert!(rows.iter().map(|r| r.row).eq([1, 3, 0, 2]));
    assert!(rows[0].score > rows[1].score && rows[1].score > 0.);
    assert_eq!((rows[2].score, rows[3].score), (0., 0.));
    assert!(rows.iter().all(|r| r.at.is_none() && r.span.is_none()));
    let legs = gather(&told);
    let reads: Vec<_> = legs
        .iter()
        .map(|l| (l.name(), l.read.clone(), l.rows))
        .collect();
    assert_eq!(
        reads,
        [
            ("s", arms::SOURCES, Some(60)),
            ("g", arms::WALK, Some(60)),
            ("h", arms::WORDS, Some(60))
        ]
    );
    assert_eq!(legs[1].with["links"], "1");
    assert_eq!(
        legs[2].question.as_deref(),
        Some("Missing-One ok/2:3.4_5 Missing-Two")
    );

    told.rows[1]
        .fields
        .insert("links".into(), "p1/already".into());
    told.rows[3].fields.remove("backlinks");
    assert!(gather(&told).iter().map(|l| l.name()).eq(["s", "g"]));

    let long = (0..50)
        .map(|k| format!("{k:0200}"))
        .collect::<Vec<_>>()
        .join(" ");
    told.rows[1].fields.insert("links".into(), long);
    let capped = gather(&told);
    let q = capped[2].question.as_deref().unwrap();
    assert!(q.len() <= 8192 && q.split_whitespace().count() == 40);
}

const TEXT: &str = "[aéİ水Ω🦆1_# .\\n-]{0,50}";

proptest! {
    #[test]
    fn scoped_lexical_decision_is_valid_sorted_and_within_text_spans(
        question in prop_oneof![Just(" ".to_string()), Just("水".to_string()), TEXT],
        texts in prop::collection::vec(TEXT, 0..7),
        max in 1usize..6,
        part in 0usize..32,
        stride in 2u32..20,
    ) {
        let mut step = block(V1);
        step.values.insert("rows".into(), max.to_string());
        step.values.insert("part".into(), part.to_string());
        let told = input(&question, &texts.iter().map(String::as_str).collect::<Vec<_>>());
        let decision = decide(&step, &told).unwrap();
        prop_assert_eq!(decision.check(), Ok(()));

        // Row numbers belong to the caller and need not be array positions.
        let rename = |n| 7 + stride * n;
        let mut renamed = told.clone();
        for row in &mut renamed.rows {
            row.n = rename(row.n);
        }
        let mut expected = decision.clone();
        for operation in &mut expected.operations {
            if let Operation::Order { rows } = operation {
                for row in rows {
                    row.row = rename(row.row);
                }
            }
        }
        prop_assert_eq!(decide(&step, &renamed), Ok(expected));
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
        prop_assert!(valid_ranking(rows, told.rows.len()));
        if blank {
            prop_assert_eq!(rows.len(), told.rows.len().min(max));
            prop_assert!(rows.iter().map(|r| r.row).eq(0..rows.len() as u32));
        }
        for row in rows {
            prop_assert!(row.score > 0.0);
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
        let mut step = block(V1);
        step.values.insert("part".into(), part.to_string());
        let told = input(&question, &texts.iter().map(String::as_str).collect::<Vec<_>>());
        let decision = decide(&step, &told).unwrap();
        let Some(Operation::Order { rows }) = decision.operations.first() else {
            return Ok(());
        };
        let has_match = |text: &str| {
            text.split(|c: char| !c.is_alphanumeric()).any(|word| {
                word.len() <= part && question.split_whitespace().any(|q| q.to_lowercase() == word.to_lowercase())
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
        let mut block = block(V2);
        block.values.insert("hop_seeds".into(), hop_seeds.to_string());
        block.values.insert("hop_rows".into(), hop_rows.to_string());
        let texts: Vec<_> = rows_spec.iter().map(|r| r.3.as_str()).collect();
        let mut told = input("quartz harbor", &texts);
        for (row, (p, id, qualified, _, links)) in told.rows.iter_mut().zip(rows_spec) {
            row.place = Place::whole_world(proofs_host::seats::id(&format!("p{p}")));
            for (key, value) in [("doc_id", id), ("qualified_id", qualified), ("links", links)] {
                if !value.is_empty() {
                    row.fields.insert(key.into(), value);
                }
            }
        }
        let dec1 = decide(&block, &told).unwrap();
        prop_assert_eq!(dec1.check(), Ok(()));
        match &dec1.next {
            Next::Again { gather: Some(legs) } => {
                prop_assert_eq!(dec1.operations.len(), 1);
                let order = order(&dec1);
                prop_assert_eq!(order.len(), told.rows.len());
                prop_assert!(valid_ranking(order, told.rows.len()));
                let positive = order.iter().take_while(|r| r.score > 0.0).count();
                prop_assert!((1..=hop_seeds).contains(&positive));
                let rest = &order[positive..];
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
                prop_assert!(told.rows.iter().all(|r| r.text == "maple cedar"));
            }
            other => prop_assert!(false, "unexpected next: {other:?}"),
        }

        told.round = 2;
        let dec2 = decide(&block, &told).unwrap();
        prop_assert_eq!(dec2.check(), Ok(()));
        let terminates = !matches!(dec2.next, Next::Again { .. });
        prop_assert!(terminates, "round 2 must terminate: {:?}", dec2.next);
    }
}
