use crate::set_up::round;
use pack_recall_ranking::effort_plan::{Effort, EffortProfile, NowAnchor, plan_reads};
use pack_recall_ranking::plan::*;
use pack_recall_ranking::{arms, blocks};
use serde_json::{Value, json};

fn plan(rounds: Value) -> Plan {
    serde_json::from_value(json!({"name":"custom","rounds":rounds})).unwrap()
}

#[test]
fn efforts_keep_their_walk_and_time_limits_without_requesting_models() {
    assert_eq!(Effort::from_name("medium "), None);
    assert_eq!(Effort::default(), Effort::Medium);
    assert_eq!(EffortProfile::today(Effort::Max).policy_steps, 12);
    let profiles = [
        (0, None),
        (1, None),
        (2, Some(30)),
        (4, Some(50)),
        (10, Some(50)),
    ];
    for (effort, (links, rerank)) in Effort::ALL.into_iter().zip(profiles) {
        assert_eq!(Effort::from_name(effort.name()), Some(effort));
        let own = of_effort(effort);
        assert_eq!((own.name.as_str(), own.check()), (effort.name(), Ok(())));
        assert_eq!(
            shipped(effort.name()),
            (effort == Effort::Medium).then_some(own)
        );
        let override_name = without_vectors(effort).map(|p| p.name.as_str());
        assert_eq!(
            override_name,
            (effort == Effort::Medium).then_some("unicode_v3")
        );

        let decision = own.end().unwrap();
        assert_eq!((own.rounds.len(), &decision.next), (1, &Next::Return));
        let table = plan_reads(effort, EffortProfile::today(effort), false, 7, 20);
        assert!(table.boost_recency_salience_confidence);
        assert_eq!(table.seed_walk_depth, (links > 0).then_some(links));
        assert_eq!(table.expand_walk_depth, rerank.map(|_| links));
        assert_eq!(table.rerank_block, rerank);
        match table.now_anchor.unwrap() {
            NowAnchor::EitherClock {
                at: 7,
                sigma_secs: 86_400,
                rows: 20,
            } => assert_ne!(effort, Effort::Max),
            NowAnchor::BothClocks {
                at: 7,
                learned: (0, 7),
                sigma_secs: 86_400,
                rows: 20,
            } => assert_eq!(effort, Effort::Max),
            other => panic!("unexpected anchor for {effort:?}: {other:?}"),
        }
        let walk = own.rounds[0]
            .gather
            .iter()
            .find(|leg| leg.read == arms::WALK);
        let depth = walk.map(|leg| leg.with["links"].parse().unwrap());
        assert_eq!(depth, table.seed_walk_depth);
        let mut anchor = None;
        for op in &decision.operations {
            match op {
                Operation::NearestNow { both_clocks } => {
                    anchor = Some(NowAnchor::of(*both_clocks, 7, 20))
                }
                Operation::Rerank { .. } => panic!("{effort:?} requested a rerank"),
                _ => {}
            }
        }
        assert_eq!(anchor, table.now_anchor);
        let price = price(own);
        assert_eq!((price.programs, price.model_calls), (0, 0));
    }

    let custom = plan(json!([{"process":{"Fixed":{
        "operations":[{"Rerank":{"rows":30}}],"next":"Return"
    }}}]));
    assert_eq!(
        custom.end().unwrap().operations,
        [Operation::Rerank { rows: 30 }]
    );
    assert_eq!(price(&custom).model_calls, 1);
}

#[test]
fn shipped_programs_and_blocks_have_checked_rounds_and_read_limits() {
    for name in [
        "exact",
        "unicode_v3",
        "scoped_lexical_v1",
        "scoped_lexical_v2",
        "program_synth_v4",
        "medium",
    ] {
        assert!(SHIPPED_NAMES.contains(&name));
        let shipped = shipped(name).unwrap();
        assert_eq!(shipped.name, name);
        assert_eq!(shipped.check(), Ok(()));
    }
    let exact = shipped("exact").unwrap();
    assert_eq!(
        (
            exact.rounds.len(),
            price(exact).programs,
            price(exact).model_calls
        ),
        (1, 1, 0)
    );

    for (name, words, characters) in [
        ("unicode_v3", 80, 1200),
        ("scoped_lexical_v1", 200, 65536),
        ("scoped_lexical_v2", 200, 65536),
    ] {
        let [round] = shipped(name).unwrap().rounds.as_slice() else {
            panic!("{name} needs one round")
        };
        let legs = round.gather.iter().map(|l| (l.name(), &l.read, l.rows));
        assert!(
            legs.eq([
                ("w", &arms::WORDS, Some(words)),
                ("t", &arms::TIME, Some(20))
            ]),
            "{name}"
        );
        let Process::Block(step) = &round.process else {
            panic!("{name} needs a block")
        };
        assert_eq!((step.characters, blocks::check(step)), (characters, Ok(())));
    }

    let rounds = &shipped("program_synth_v4").unwrap().rounds;
    assert_eq!(rounds.len(), 2);
    for (round, expand) in rounds.iter().zip(["true", "false"]) {
        let Process::Block(step) = &round.process else {
            panic!("expected a synthesis block")
        };
        assert_eq!(step.name, blocks::PROGRAM_SYNTH_V4);
        assert_eq!((step.characters, blocks::check(step)), (4096, Ok(())));
        assert_eq!(step.values["r2_enabled"], expand);
        assert_eq!(step.values["submodular_enabled"], "true");
    }
}

#[test]
fn only_a_fixed_final_cut_predicts_the_reply_length() {
    let first = round(json!([]), json!([{"Cut":{"rows":3}}]), json!({"Again":{}}));
    let last = |ops| round(json!([]), ops, json!("Return"));
    let final_cut = json!({"Cut":{"rows":7}});
    let program = json!({"process":{"Program":{"code":"finish(null)"}}});
    for (rounds, rows) in [
        (
            json!([first, last(json!([{"Cut":{"rows":9}},final_cut]))]),
            Some(7),
        ),
        (json!([first, last(json!([{"Cut":{"rows":null}}]))]), None),
        (json!([first, last(json!([]))]), None),
        (json!([program, last(json!([final_cut]))]), None),
    ] {
        assert_eq!(plan(rounds).rows(), rows);
    }
}

#[test]
fn published_plan_and_program_input_still_parse() {
    let example = include_str!("../../PACK.md")
        .split("```")
        .nth(1)
        .unwrap()
        .trim_start_matches("json");
    let PlanAsked::Written(shown) = serde_json::from_str(example).unwrap() else {
        panic!("expected a written plan")
    };
    assert_eq!(shown.check(), Ok(()));
    let previous = r#"{"question":"heron","round":1,"now_ms":7,"values":{},"rows":[]}"#;
    let asked: ProgramAsked = serde_json::from_str(previous).unwrap();
    assert_eq!(asked.reader_tokens, None);
    assert_eq!(serde_json::to_string(&asked).unwrap(), previous);
}

#[test]
fn only_programs_can_abstain_and_each_extra_input_is_named_once() {
    let naming = |second| {
        let program = json!({"more":[{"name":"links"},second],"program":{"code":""}});
        plan(json!([{"process":{"ProgramShownMore":program}}])).check()
    };
    assert_eq!(naming(json!({"name":"vectors"})), Ok(()));
    let why = naming(json!({"name":"links","rows":3})).unwrap_err();
    assert_eq!(why, "round 1: the program names links twice");
    let fixed = round(json!([]), json!([]), json!("NoExactHit"));
    let why = plan(json!([fixed])).check().unwrap_err();
    assert!(why.starts_with("round 1: a fixed process"), "{why}");
}
