use super::*;
use crate::spawn_need::{LeaderNeedRefusal, LeaderPins, LeaderTask, NEED_TEXT_BYTES_MAX, need_from_leader_task};
use crate::spend::{DollarBasis, SpendBasis};

fn digest(bytes: &[u8]) -> String {
    format!("{:032x}", bytes.len())
}

fn spend(units: u64) -> ExpectedSpend {
    ExpectedSpend { units, samples: 3, basis: SpendBasis::Calibrated, expected_usd_micros: None, dollar_basis: DollarBasis::UnknownPrice }
}

fn rate(mean: f64, own_runs: f64) -> MeasuredRate {
    MeasuredRate { mean, own_runs, weight_runs: own_runs + 2.0 }
}

fn seat(model: &str, units: u64) -> AvailableModel {
    AvailableModel { model: model.into(), agent_def: format!("def-{model}"), expected: spend(units) }
}

fn evidence(solo_mean: f64, vote_mean: f64, budget: PlanBudget) -> PlannerEvidence {
    PlannerEvidence {
        models: vec![seat("model-a", 100), seat("model-b", 40)],
        solo: BTreeMap::from([("model-a".into(), rate(solo_mean, 5.0)), ("model-b".into(), rate(solo_mean - 0.3, 5.0))]),
        patterns: vec![PatternCandidate {
            skill: "skill-vote".into(),
            pattern: CoordinationPattern::Vote,
            works_well_for: "judging finished options".into(),
            rates: BTreeMap::from([("model-a".into(), rate(vote_mean, 5.0)), ("model-b".into(), rate(vote_mean, 5.0))]),
            widths: BTreeMap::new(),
            borrowed_widths: BTreeMap::new(),
        }],
        budget,
    }
}

fn need() -> SpawnNeed {
    SpawnNeed::new("review the release notes for the next version", "type-review")
}

#[test]
fn the_need_door_refuses_each_broken_rule_in_order() {
    let mut blank = need();
    blank.need = "  ".into();
    blank.type_node = String::new();
    assert_eq!(blank.validate(), Err(PlanRefusal::NeedRequired));
    let mut long = need();
    long.need = "x".repeat(NEED_TEXT_BYTES_MAX + 1);
    assert_eq!(long.validate(), Err(PlanRefusal::NeedTooLong));
    assert_eq!(SpawnNeed::new("n", "").validate(), Err(PlanRefusal::TypeStampMissing));
    let mut zero = need();
    zero.width = Some(SpawnOverride::Seed { value: 0, weight_runs: 1.0 });
    assert_eq!(zero.validate(), Err(PlanRefusal::WidthZero));
    let mut broke = need();
    broke.budget_cap_units = Some(SpawnOverride::Pin { value: 0 });
    assert_eq!(broke.validate(), Err(PlanRefusal::BudgetZero));
    let mut disagree = need();
    disagree.pattern = Some(SpawnOverride::Pin { value: CoordinationPattern::Vote });
    disagree.width = Some(SpawnOverride::Pin { value: 2 });
    assert_eq!(disagree.validate(), Err(PlanRefusal::PinnedWidthOutsidePattern));
    for weight in [0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
        let mut seed = need();
        seed.model = Some(SpawnOverride::Seed { value: "model-a".into(), weight_runs: weight });
        assert_eq!(seed.validate(), Err(PlanRefusal::SeedWeightNotPositive));
    }
    let mut infinite = need();
    infinite.model = Some(SpawnOverride::Seed { value: "model-a".into(), weight_runs: f64::INFINITY });
    assert_eq!(infinite.validate(), Ok(()));
}

#[test]
fn care_is_read_from_urgency_words_and_length_when_not_given() {
    assert_eq!(resolve_care(&SpawnNeed::new("fix the production outage", "t")), CareLevel::XHigh);
    assert_eq!(resolve_care(&SpawnNeed::new("short", "t")), CareLevel::Light);
    assert_eq!(resolve_care(&SpawnNeed::new("be thorough", "t")), CareLevel::High);
    assert_eq!(resolve_care(&SpawnNeed::new("y".repeat(281), "t")), CareLevel::High);
    assert_eq!(resolve_care(&need()), CareLevel::Medium);
    let mut given = SpawnNeed::new("production", "t");
    given.care = Some(CareLevel::Light);
    assert_eq!(resolve_care(&given), CareLevel::Light);
    assert_eq!(CareLevel::from_token(" XHigh "), Some(CareLevel::XHigh));
    assert_eq!(CareLevel::Max.reasoning_effort(), "xhigh");
}

#[test]
fn the_rung_climbs_with_care_crowd_and_width() {
    let t = PlannerThresholds::seeded();
    assert_eq!(planner_rung_for(CareLevel::Light, 2, 3, t), PlannerRung::CheapClassifier);
    assert_eq!(planner_rung_for(CareLevel::Light, 4, 3, t), PlannerRung::SmallThinking);
    assert_eq!(planner_rung_for(CareLevel::High, 1, 1, t), PlannerRung::SmallThinking);
    assert_eq!(planner_rung_for(CareLevel::Light, 1, 16, t), PlannerRung::Strong);
    assert_eq!(planner_rung_for(CareLevel::XHigh, 1, 1, t), PlannerRung::Strong);
    assert_eq!(PlannerThresholds::from_settings(700, 50, 0).big_plan_width, 1);
}

fn one_seat(solo_mean: f64, vote_mean: f64) -> PlannerEvidence {
    let mut one = evidence(solo_mean, vote_mean, PlanBudget::UNMETERED);
    one.models.truncate(1);
    one
}

#[test]
fn solo_first_holds_unless_a_team_beats_it_by_the_margin_or_a_pin_says_so() {
    let t = PlannerThresholds::seeded();
    let team = "vote:3@model-a#skill-vote";
    let close = one_seat(0.80, 0.84);
    let quotes = ranked_quotes(&need(), &close, &digest).unwrap();
    let gated = plan_from_quotes(&need(), quotes, &close, t, Some(team), &digest).unwrap();
    assert_eq!(gated.plan.shape, TeamShape::SOLO);
    assert!(gated.why.iter().any(|line| line == TEAM_SHAPE_LESSONS[0]));
    let ahead = one_seat(0.80, 0.90);
    let quotes = ranked_quotes(&need(), &ahead, &digest).unwrap();
    assert_eq!(plan_from_quotes(&need(), quotes, &ahead, t, Some(team), &digest).unwrap().plan.shape.token(), "vote:3");
    let mut pinned = need();
    pinned.pattern = Some(SpawnOverride::Pin { value: CoordinationPattern::Vote });
    let kept = plan_spawn(&pinned, &close, t, &digest).unwrap();
    assert_eq!(kept.plan.shape.pattern, CoordinationPattern::Vote);
    assert_eq!(kept.plan.pattern_skill.as_deref(), Some("skill-vote"));
    assert!(kept.why.iter().any(|line| line == "pinned spawn fields honoured exactly"));
    let weak = evidence(0.50, 0.99, PlanBudget::UNMETERED);
    let quotes = ranked_quotes(&need(), &weak, &digest).unwrap();
    let routed = plan_from_quotes(&need(), quotes, &weak, t, Some("vote:3@model-b#skill-vote"), &digest).unwrap();
    assert_eq!(routed.plan.shape.token(), "vote:3");
    assert!(routed.alternatives.len() <= ALTERNATIVES_KEPT);
    assert!(routed.alternatives.iter().all(|quote| quote.candidate != "vote:3@model-b#skill-vote"));
}

#[test]
fn a_pinned_model_no_seat_carries_is_refused_before_no_seats() {
    let mut pinned = need();
    pinned.model = Some(SpawnOverride::Pin { value: "model-z".into() });
    let mut empty = evidence(0.5, 0.5, PlanBudget::UNMETERED);
    empty.models.clear();
    assert_eq!(ranked_quotes(&pinned, &empty, &digest), Err(PlanRefusal::ModelPinUnavailable("model-z".into())));
    assert_eq!(ranked_quotes(&need(), &empty, &digest), Err(PlanRefusal::NoModels));
    let mut no_solo = evidence(0.5, 0.5, PlanBudget::UNMETERED);
    no_solo.solo.clear();
    assert_eq!(ranked_quotes(&need(), &no_solo, &digest), Err(PlanRefusal::NoSoloRateForSeat));
    let mut market = need();
    market.pattern = Some(SpawnOverride::Pin { value: CoordinationPattern::Market });
    assert_eq!(ranked_quotes(&market, &evidence(0.5, 0.5, PlanBudget::UNMETERED), &digest), Err(PlanRefusal::NoShapeForPins));
}

#[test]
fn the_budget_narrows_width_then_moves_the_seat_then_falls_to_solo_and_never_refuses() {
    let t = PlannerThresholds::seeded();
    let mut wide = need();
    wide.width = Some(SpawnOverride::Seed { value: 9, weight_runs: 50.0 });
    wide.pattern = Some(SpawnOverride::Pin { value: CoordinationPattern::Vote });
    wide.model = Some(SpawnOverride::Pin { value: "model-a".into() });
    let budget = PlanBudget { cap_units: Some(500), available_units: Some(450) };
    let routed = |need: &SpawnNeed, evidence: &PlannerEvidence, pick: &str| {
        let quotes = ranked_quotes(need, evidence, &digest).unwrap();
        plan_from_quotes(need, quotes, evidence, t, Some(pick), &digest).unwrap()
    };
    let narrowed = routed(&wide, &evidence(0.1, 0.9, budget), "vote:9@model-a#skill-vote");
    assert_eq!((narrowed.plan.shape.width, narrowed.plan.fitted_to_budget, narrowed.plan.over_budget), (4, true, false));
    assert!(narrowed.plan.what_more_would_buy.as_deref().unwrap().starts_with("raise the available cap by 450 lease units for vote:9@model-a#skill-vote"));
    let tight = PlanBudget { cap_units: Some(150), available_units: None };
    let mut free_model = wide.clone();
    free_model.model = None;
    let moved = routed(&free_model, &evidence(0.1, 0.9, tight), "vote:9@model-a#skill-vote");
    assert_eq!((moved.plan.model.as_str(), moved.plan.shape.width, moved.plan.fitted_to_budget), ("model-b", 3, true));
    let solo = plan_spawn(&need(), &evidence(0.1, 0.9, PlanBudget { cap_units: Some(50), available_units: None }), t, &digest).unwrap();
    assert_eq!((solo.plan.shape, solo.plan.model.as_str(), solo.plan.over_budget), (TeamShape::SOLO, "model-b", false));
    let none = plan_spawn(&need(), &evidence(0.1, 0.9, PlanBudget { cap_units: Some(10), available_units: None }), t, &digest).unwrap();
    assert!(none.plan.over_budget && none.plan.shape == TeamShape::SOLO);
    let over = plan_spawn(&wide, &evidence(0.1, 0.9, PlanBudget { cap_units: Some(10), available_units: None }), t, &digest).unwrap();
    assert_eq!((over.plan.shape.width, over.plan.over_budget, over.plan.model.as_str()), (3, true, "model-a"));
    assert!(over.why.iter().any(|line| line == "pinned spawn fields keep the plan over the 10-unit budget"));
}

#[test]
fn the_narrowing_in_one_division_gives_the_old_walk_s_answer() {
    for width in 1..40_u32 {
        for floor in 1..5_u32 {
            for per_agent in [1_u64, 3, 7, 100] {
                for most in [0_u64, 1, 5, 20, 99, 300, 5000] {
                    let mut walked = width;
                    while walked > floor && per_agent.saturating_mul(u64::from(walked)) > most {
                        walked -= 1;
                    }
                    assert_eq!(widest_fitting(width, floor, per_agent, most), walked, "{width} {floor} {per_agent} {most}");
                }
            }
        }
    }
    assert_eq!(widest_fitting(u32::MAX, 2, 1, u64::MAX), u32::MAX);
}

#[test]
fn a_seeded_budget_is_weighed_against_learned_spend_and_a_pin_is_exact() {
    let mut seeded = need();
    seeded.budget_cap_units = Some(SpawnOverride::Seed { value: 1000, weight_runs: 1.0 });
    let resolved = PlanBudget::UNMETERED.resolved_for(&seeded, 2, spend(100));
    assert_eq!(resolved.cap_units, Some(400));
    let prior = PlanBudget { cap_units: Some(300), available_units: None }.resolved_for(&seeded, 2, ExpectedSpend::prior());
    assert_eq!(prior.cap_units, Some(300));
    let mut pinned = need();
    pinned.budget_cap_units = Some(SpawnOverride::Pin { value: 77 });
    assert_eq!(resolved_budget_ask(pinned.budget_cap_units.as_ref(), None), Some(77));
    assert_eq!(resolved_budget_ask(seeded.budget_cap_units.as_ref(), None), Some(1000));
}

#[test]
fn borrowed_outcomes_add_mass_never_own_runs() {
    let candidate = PatternCandidate {
        skill: "s".into(),
        pattern: CoordinationPattern::Vote,
        works_well_for: String::new(),
        rates: BTreeMap::new(),
        widths: BTreeMap::from([(3, BTreeMap::from([("m".into(), (2.0, 0.0))]))]),
        borrowed_widths: BTreeMap::from([(5, BTreeMap::from([("m".into(), (0.0, 4.0))]))]),
    };
    let base = MeasuredRate { mean: 0.5, own_runs: 0.0, weight_runs: 2.0 };
    let own = candidate.width_rate(3, "m", base);
    assert_eq!((own.mean, own.own_runs, own.weight_runs), (0.75, 2.0, 4.0));
    let lent = candidate.width_rate(5, "m", base);
    assert_eq!((lent.own_runs, lent.weight_runs), (0.0, 6.0));
    assert_eq!(candidate.width_rate(4, "m", base), base);
    assert_eq!(candidate.measured_widths(), BTreeSet::from([3, 5]));
}

#[test]
fn a_long_candidate_id_is_its_digest() {
    let skill = "k".repeat(CANDIDATE_TOKEN_BYTES_MAX);
    let token = candidate_token(&TeamShape { pattern: CoordinationPattern::Vote, width: 3 }, "m", Some(&skill), &digest);
    assert!(token.starts_with("candidate:") && token.len() < CANDIDATE_TOKEN_BYTES_MAX);
    assert_eq!(candidate_token(&TeamShape::SOLO, "m", None, &digest), "solo@m");
}

#[test]
fn a_lead_s_need_comes_from_its_brief_then_objective_then_label() {
    let task = LeaderTask {
        intent_need: Some(" ".into()),
        objective: Some("ship the guide".into()),
        label: Some("label".into()),
        type_node: "type-docs".into(),
        notes: vec!["a".into(), "b".into()],
        pins: LeaderPins { pattern: Some("council".into()), width: Some(3), ..LeaderPins::default() },
        ..LeaderTask::default()
    };
    let need = need_from_leader_task(&task).unwrap();
    assert_eq!((need.need.as_str(), need.notes.as_deref()), ("ship the guide", Some("a; b")));
    assert_eq!((need.pinned_pattern(), need.pinned_width()), (Some(CoordinationPattern::Committee), Some(3)));
    let unknown = LeaderTask { pins: LeaderPins { pattern: Some("debate".into()), ..LeaderPins::default() }, ..task.clone() };
    assert_eq!(need_from_leader_task(&unknown), Err(LeaderNeedRefusal::UnknownPattern));
    assert_eq!(need_from_leader_task(&LeaderTask { type_node: "t".into(), ..LeaderTask::default() }), Err(LeaderNeedRefusal::NoNeed));
}
