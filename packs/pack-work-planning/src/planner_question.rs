// PORTED FROM crates/oneiron/src/agent_dispatch/planner.rs @ fc850abbb26
//! The ladder's question over a plan's ranked quotes (old lines 772 to 928: `planner_dial`, `plan_ranked`,
//! `routed_shape_pick`), as values: which rung asks at all, the options, the state the answering rung reads, and
//! the dial it runs under. The ladder itself (the question's key, its wording, the model call) is the hub's: the
//! spine hands the question over and the answer back, and the pick goes into `plan_from_quotes` as `routed`. An
//! abstention, an answer outside the options or a failed run hands back `None`: the deterministic pick holds.

use serde::Serialize;

use crate::planner::{PlannerEvidence, ShapeQuote, resolve_care};
use crate::spawn_need::{PlannerRung, SpawnNeed};
use crate::spend::SpendBasis;
use crate::team_shape::TEAM_SHAPE_LESSONS;

/// The quotes the answering rung is shown: the first six of the ranking.
pub const QUOTES_SHOWN: usize = 6;

/// The dial a shape question runs under: it starts at the rung the care selected and climbs no further than the
/// strong rung (the big model): a planner never queues a person to pick a team's shape, the deterministic floor
/// answers instead. An answer whose confidence lies inside the band is unsure. The old ladder's rungs are
/// `CheapClassifier` = local, `SmallThinking` = escalation, `Strong` = big.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PlannerDial {
    pub first: PlannerRung,
    pub ceiling: PlannerRung,
    pub unsure_low: f64,
    pub unsure_high: f64,
}

/// The dial for a question planned at `rung` (old `planner_dial`): the band 0.35 to 0.65.
#[must_use]
pub const fn planner_dial(rung: PlannerRung) -> PlannerDial {
    PlannerDial { first: rung, ceiling: PlannerRung::Strong, unsure_low: 0.35, unsure_high: 0.65 }
}

/// What the answering rung reads beside the quotes: the team-shape skill's loaded content and the rung's own
/// workflow skill, as their packs carry them. The wording lives in the skills, not here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuestionContext<'a> {
    pub team_shape: Option<&'a str>,
    pub rung_skill: Option<&'a str>,
}

/// One seat as the answering rung reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SeatState {
    pub model: String,
    pub agent_def: String,
    pub expected_units_per_agent: u64,
    pub spend_basis: SpendBasis,
}

/// One shown quote as the answering rung reads it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QuoteState {
    pub candidate: String,
    pub shape: String,
    pub width: u32,
    pub model: String,
    pub pattern_skill: Option<String>,
    pub expected_success_rate: f64,
    pub own_runs: f64,
    pub expected_spend_units: u64,
    pub works_well_for: Option<String>,
}

/// The state the answering rung reads (the old question's JSON state, field by field).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QuestionState {
    pub need: String,
    pub care: &'static str,
    pub notes: Option<String>,
    pub type_node: String,
    pub lessons: [&'static str; TEAM_SHAPE_LESSONS.len()],
    pub team_shape: Option<String>,
    pub rung_skill: Option<String>,
    pub models: Vec<SeatState>,
    pub shapes: Vec<QuoteState>,
}

/// One shape question: a choice among `options` (candidate ids, each once, in their sorted order), asked under
/// `dial`. Picking a shape starts agents: the question is asked as one with an outbound effect, so a cut
/// abstains to the floor.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShapeQuestion {
    pub dial: PlannerDial,
    pub options: Vec<String>,
    pub state: QuestionState,
}

/// The question for quotes ranked and planned at `rung` (old `plan_ranked` and `routed_shape_pick`): `None` when
/// the cheap classifier plans (only the small thinking and the strong rung ask) and when the shown quotes give
/// fewer than two options.
#[must_use]
pub fn shape_question(need: &SpawnNeed, quotes: &[ShapeQuote], evidence: &PlannerEvidence, rung: PlannerRung, context: QuestionContext<'_>) -> Option<ShapeQuestion> {
    if rung == PlannerRung::CheapClassifier {
        return None;
    }
    let shown = &quotes[..quotes.len().min(QUOTES_SHOWN)];
    let mut options: Vec<String> = shown.iter().map(|quote| quote.candidate.clone()).collect();
    options.sort_unstable();
    options.dedup();
    if options.len() < 2 {
        return None;
    }
    let models = evidence
        .models
        .iter()
        .map(|seat| SeatState {
            model: seat.model.clone(),
            agent_def: seat.agent_def.clone(),
            expected_units_per_agent: seat.expected.units,
            spend_basis: seat.expected.basis,
        })
        .collect();
    let shapes = shown
        .iter()
        .map(|quote| QuoteState {
            candidate: quote.candidate.clone(),
            shape: quote.shape.token(),
            width: quote.shape.width,
            model: quote.model.clone(),
            pattern_skill: quote.pattern_skill.clone(),
            expected_success_rate: quote.expected_success_rate,
            own_runs: quote.own_runs,
            expected_spend_units: quote.envelope.expected_spend_units,
            works_well_for: quote.works_well_for.clone(),
        })
        .collect();
    let state = QuestionState {
        need: need.need.clone(),
        care: resolve_care(need).as_str(),
        notes: need.notes.clone(),
        type_node: need.type_node.clone(),
        lessons: TEAM_SHAPE_LESSONS,
        team_shape: context.team_shape.map(str::to_owned),
        rung_skill: context.rung_skill.map(str::to_owned),
        models,
        shapes,
    };
    Some(ShapeQuestion { dial: planner_dial(rung), options, state })
}

/// The pick an answer makes: the answered candidate when it is one of the options, else `None` (the floor's
/// pick holds). `answer` is `None` for an abstention or a failed run.
#[must_use]
pub fn routed_pick<'a>(question: &'a ShapeQuestion, answer: Option<&str>) -> Option<&'a str> {
    let answer = answer?;
    question.options.binary_search_by(|option| option.as_str().cmp(answer)).ok().map(|at| question.options[at].as_str())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::planner::{AvailableModel, MeasuredRate, PatternCandidate, PlanBudget, PlannerThresholds, plan_from_quotes, ranked_quotes};
    use crate::spend::{DollarBasis, ExpectedSpend};
    use crate::team_shape::CoordinationPattern;

    fn digest(bytes: &[u8]) -> String {
        format!("{:032x}", bytes.len())
    }

    fn rate(mean: f64) -> MeasuredRate {
        MeasuredRate { mean, own_runs: 5.0, weight_runs: 7.0 }
    }

    fn evidence() -> PlannerEvidence {
        let seat = |model: &str, units| AvailableModel {
            model: model.into(),
            agent_def: format!("def-{model}"),
            expected: ExpectedSpend { units, samples: 3, basis: SpendBasis::Calibrated, expected_usd_micros: None, dollar_basis: DollarBasis::UnknownPrice },
        };
        PlannerEvidence {
            models: vec![seat("model-a", 100), seat("model-b", 40)],
            solo: BTreeMap::from([("model-a".into(), rate(0.5)), ("model-b".into(), rate(0.4))]),
            patterns: vec![PatternCandidate {
                skill: "skill-vote".into(),
                pattern: CoordinationPattern::Vote,
                works_well_for: "judging finished options".into(),
                rates: BTreeMap::from([("model-a".into(), rate(0.8)), ("model-b".into(), rate(0.7))]),
                widths: BTreeMap::new(),
                borrowed_widths: BTreeMap::new(),
            }],
            budget: PlanBudget { cap_units: None, available_units: None },
        }
    }

    fn need() -> SpawnNeed {
        SpawnNeed::new("review the release notes for the next version", "type-review")
    }

    #[test]
    fn the_cheap_classifier_asks_nothing_and_the_two_rungs_above_it_ask_under_the_old_dial() {
        let (need, evidence) = (need(), evidence());
        let quotes = ranked_quotes(&need, &evidence, &digest).unwrap();
        assert!(shape_question(&need, &quotes, &evidence, PlannerRung::CheapClassifier, QuestionContext::default()).is_none());
        for rung in [PlannerRung::SmallThinking, PlannerRung::Strong] {
            let question = shape_question(&need, &quotes, &evidence, rung, QuestionContext::default()).unwrap();
            assert_eq!(question.dial, PlannerDial { first: rung, ceiling: PlannerRung::Strong, unsure_low: 0.35, unsure_high: 0.65 });
        }
    }

    #[test]
    fn the_options_are_the_first_six_quotes_candidates_each_once_in_sorted_order_and_one_option_asks_nothing() {
        let (need, evidence) = (need(), evidence());
        let quotes = ranked_quotes(&need, &evidence, &digest).unwrap();
        // Eight quotes named against their rank, the first named twice: the seventh and eighth are not shown.
        let mut doubled: Vec<ShapeQuote> = (0..8).map(|at| ShapeQuote { candidate: format!("candidate-{}", 8 - at), ..quotes[0].clone() }).collect();
        doubled.insert(1, doubled[0].clone());
        let context = QuestionContext { team_shape: Some("the team-shape skill"), rung_skill: None };
        let question = shape_question(&need, &doubled, &evidence, PlannerRung::Strong, context).unwrap();
        let mut expected: Vec<String> = doubled[..QUOTES_SHOWN].iter().map(|quote| quote.candidate.clone()).collect();
        expected.sort();
        expected.dedup();
        assert_eq!(question.options, expected);
        assert_eq!(question.state.shapes.len(), QUOTES_SHOWN);
        assert_eq!(question.state.models.len(), 2);
        assert_eq!((question.state.care, question.state.team_shape.as_deref()), ("medium", Some("the team-shape skill")));
        assert!(shape_question(&need, &[quotes[0].clone(), quotes[0].clone()], &evidence, PlannerRung::Strong, context).is_none());
    }

    #[test]
    fn an_answer_outside_the_options_or_none_keeps_the_floors_pick_and_an_option_routes_the_plan() {
        let (need, evidence) = (need(), evidence());
        let quotes = ranked_quotes(&need, &evidence, &digest).unwrap();
        let question = shape_question(&need, &quotes, &evidence, PlannerRung::Strong, QuestionContext::default()).unwrap();
        assert_eq!(routed_pick(&question, None), None);
        assert_eq!(routed_pick(&question, Some("no-such-candidate")), None);
        let thresholds = PlannerThresholds::seeded();
        let floor = plan_from_quotes(&need, quotes.clone(), &evidence, thresholds, None, &digest).unwrap();
        let other = question.state.shapes.iter().find(|shown| (shown.shape.as_str(), shown.model.as_str()) != (floor.plan.shape.token().as_str(), floor.plan.model.as_str())).unwrap();
        let picked = routed_pick(&question, Some(&other.candidate));
        assert_eq!(picked, Some(other.candidate.as_str()));
        let routed = plan_from_quotes(&need, quotes, &evidence, thresholds, picked, &digest).unwrap();
        assert_eq!((routed.plan.shape.token(), routed.plan.model.as_str()), (other.shape.clone(), other.model.as_str()));
    }
}
