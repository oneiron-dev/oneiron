use super::*;

// Isolate the signals under test from the other weights of the shipped plan.
fn only(values: &[(&str, &str)]) -> BlockStep {
    let mut block = block("program_synth_v4");
    block.values.retain(|k, _| !k.contains('.'));
    block
        .values
        .extend(values.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())));
    block
}

fn ids(decision: &Decision) -> Vec<u32> {
    order(decision).iter().map(|r| r.row).collect()
}

fn monotone(rows: &[Ranked]) -> bool {
    rows.iter().all(|r| r.score.is_finite() && r.score > 0.0)
        && rows.windows(2).all(|w| w[0].score >= w[1].score)
}

#[test]
fn invalid_controls_are_rejected_before_scoring() {
    for key in block("program_synth_v4")
        .values
        .keys()
        .filter(|k| !k.contains('.') && *k != "stop_words")
    {
        rejected(block("program_synth_v4"), key, None);
    }
    for (key, value) in [
        ("tokens", "4294967296"),
        ("rows", "0"),
        ("rank_k", "NaN"),
        ("z_min", "4"),
        ("z_max", "-2.5"),
        ("missing_z", "0.1"),
        ("rm_max", "inf"),
        ("submodular_top_k", "201"),
        ("submodular_tau_order", "0"),
        ("z.", "1"),
        ("rr.x", "101"),
        ("rm.x", "NaN"),
        ("f.coh_gar_ppr", "-inf"),
        ("leg.lex_primary", "a b"),
        ("stop_words", "UPPER"),
        ("r2_enabled", "1"),
        ("r2_trigger_multi", "yes"),
        ("submodular_enabled", "False"),
        ("r2_legs", ""),
        ("r2_legs", "x:10"),
        ("r2_legs", "a=bad..name:10"),
        ("r2_legs", "a=read:1 a=other:10"),
        ("r2_legs", "=read:3"),
        ("r2_legs", "a=read:0"),
        ("r2_legs", "a=read:1001"),
        ("f.unheard", "0"),
        ("group.other", "a"),
        ("leg.no_primary", "a"),
        ("extra", ""),
    ] {
        rejected(block("program_synth_v4"), key, Some(value));
    }
}

#[test]
fn coherence_rewards_joint_positive_evidence_not_just_a_high_single_score() {
    let step = only(&[
        ("leg.lex_primary", "a"),
        ("leg.emb_primary", "b"),
        ("f.coh_lex_pemb", "1"),
    ]);
    let mut told = asked("", &["", "", ""]);
    hit(&mut told.rows[0], "a", 0, 10.0);
    hit(&mut told.rows[1], "a", 1, 9.0);
    hit(&mut told.rows[1], "b", 0, 8.0);
    hit(&mut told.rows[2], "a", 2, 1.0);
    hit(&mut told.rows[2], "b", 1, 2.0);
    assert_eq!(ids(&decide(&step, &told).unwrap()), [1, 0, 2]);
}

#[test]
fn a_vector_hit_needs_lexical_evidence_to_escape_the_ghost_penalty() {
    let step = only(&[
        ("leg.vector_primary", "v"),
        ("group.lex", "l"),
        ("f.cosine_ghost", "-2"),
    ]);
    let mut told = asked("orchids", &["toolbox", "orchid", "planter"]);
    for row in &mut told.rows {
        hit(row, "v", 0, 0.9);
    }
    hit(&mut told.rows[2], "l", 0, 0.1);
    assert_eq!(ids(&decide(&step, &told).unwrap()), [1, 2, 0]);
}

#[test]
fn absent_legs_do_not_dilute_consensus_or_change_ties() {
    let mut step = only(&[
        ("group.lex", "a"),
        ("f.modality_support", "1"),
        ("f.top3_consensus", "1"),
    ]);
    let mut told = asked("", &["", "", ""]);
    hit(&mut told.rows[0], "a", 0, 2.0);
    hit(&mut told.rows[1], "a", 1, 1.0);
    hit(&mut told.rows[2], "a", 2, 1.0);
    told.rows.reverse();
    let before = decide(&step, &told).unwrap();
    assert_eq!(ids(&before), [0, 1, 2]);
    assert!(order(&before)[0].score > order(&before)[1].score);
    step.values.insert("z.absent".into(), "100".into());
    step.values.insert("group.graph".into(), "absent".into());
    assert_eq!(decide(&step, &told).unwrap(), before);
}

#[test]
fn rare_terms_and_ordered_pairs_count_after_inflection_and_stop_removal() {
    let step = only(&[("f.lex_rare1_hit", "1"), ("f.lex_bigram_idf", "1")]);
    let told = asked(
        "running the cafés",
        &["run", "cafés run", "run CAFÉS", "run"],
    );
    assert_eq!(ids(&decide(&step, &told).unwrap()), [2, 1, 0, 3]);
}

#[test]
fn advice_and_quantity_cues_respect_the_speaker_shown() {
    let step = only(&[("f.ix_asst_voice_x_asst", "1"), ("f.ix_qty_x_hasqty", "1")]);
    let mut told = asked(
        "how many did you suggest?",
        &["user: 5", "assistant: several", "5"],
    );
    told.rows[2]
        .fields
        .insert("role".into(), "assistant".into());
    assert_eq!(ids(&decide(&step, &told).unwrap())[0], 2);
}

#[test]
fn expand_only_when_needed_and_keep_every_candidate_until_return() {
    let mut step = only(&[("leg.lex_primary", "a"), ("rm.a", "2"), ("rows", "1")]);
    let mut told = asked("quartz", &["a", "b"]);
    hit(&mut told.rows[0], "a", 1, 1.0);
    hit(&mut told.rows[1], "a", 0, 10.0);
    let confident = decide(&step, &told).unwrap();
    assert_eq!(confident.next, Next::Return);
    assert_eq!(ids(&confident), [1]);

    let again = |step: &BlockStep, told: &ProgramAsked| {
        let d = decide(step, told).unwrap();
        assert!(matches!(d.operations.as_slice(), [Operation::Order { .. }]));
        assert_eq!(ids(&d), [1, 0]);
        assert!(monotone(order(&d)));
        d.next
    };
    told.question = "compare all samples".into();
    assert_eq!(again(&step, &told), Next::Again { gather: None });
    told.question = "quartz".into();
    step.values.insert("r2_lex_weak_thresh".into(), "0".into());
    hit(&mut told.rows[0], "a", 1, 9.9);
    assert_eq!(again(&step, &told), Next::Again { gather: None });

    step.values.insert("r2_margin_thresh".into(), "0".into());
    step.values.insert("r2_lex_weak_thresh".into(), "1".into());
    step.values
        .insert("r2_legs".into(), "more=recall.arm.words:7".into());
    told.rows[0].legs.clear();
    hit(&mut told.rows[1], "a", 0, 0.1);
    let Next::Again { gather: Some(legs) } = again(&step, &told) else {
        panic!("custom gather")
    };
    assert_eq!(
        (legs[0].name(), &legs[0].read, legs[0].rows),
        ("more", &pack_recall_ranking::arms::WORDS, Some(7))
    );
    told.round = 2;
    let last = decide(&step, &told).unwrap();
    assert_eq!(last.next, Next::Return);
    assert_eq!(ids(&last), [1]);
}

#[test]
fn chronological_coverage_spreads_the_prefix_only_when_sessions_are_known() {
    let step = only(&[("rm.a", "1"), ("submodular_top_k", "2")]);
    let mut told = asked("timeline", &["", "", "", ""]);
    told.round = 2;
    for (rank, row) in (0..).zip(&mut told.rows) {
        hit(row, "a", rank, 10.0 - rank as f32);
    }
    let raw = decide(&step, &told).unwrap();
    assert_eq!(ids(&raw), [0, 1, 2, 3]);
    told.rows[3].occurred = Some(4_000_000);
    let spread = decide(&step, &told).unwrap();
    assert_eq!(ids(&spread), [0, 3, 1, 2]);
    assert!(monotone(order(&spread)));
    for row in &mut told.rows {
        let session = if row.n == 2 { "b" } else { "a" };
        row.fields.insert("session_id".into(), session.into());
    }
    assert_eq!(ids(&decide(&step, &told).unwrap()), [0, 2, 1, 3]);
    told.question = "quartz".into();
    assert_eq!(decide(&step, &told).unwrap(), raw);
}

proptest! {
    #[test]
    fn decisions_are_bounded_orders(
        question in ".{0,80}", round in prop_oneof![Just(1u32), Just(2), any::<u32>()],
        docs in prop::collection::vec((".{0,100}", any::<u32>(), any::<f32>(), any::<u64>()), 0..30),
    ) {
        let texts: Vec<_> = docs.iter().map(|d| d.0.as_str()).collect();
        let mut told = asked(&question, &texts);
        told.round = round;
        let plan = shipped("program_synth_v4").unwrap();
        for (row, (_, subset, score, time)) in told.rows.iter_mut().zip(docs) {
            row.learned = time;
            for (i, leg) in plan.rounds.iter().flat_map(|r| &r.gather).enumerate() {
                if subset & (1 << i) != 0 {
                    let rank = row.n;
                    hit(row, leg.name(), rank, score);
                }
            }
        }
        let step = block("program_synth_v4");
        let d = decide(&step, &told).unwrap();
        prop_assert_eq!(d.check(), Ok(()));
        prop_assert!(round == 1 && !told.rows.is_empty() || d.next == Next::Return);
        let rows = order(&d);
        prop_assert!(valid_ranking(rows, told.rows.len()));
        let limit = step.values["rows"].parse::<usize>().unwrap();
        let count = if d.next == Next::Return {
            limit.min(told.rows.len())
        } else {
            told.rows.len()
        };
        prop_assert_eq!(rows.len(), count);
        prop_assert!(monotone(rows));
    }
}
