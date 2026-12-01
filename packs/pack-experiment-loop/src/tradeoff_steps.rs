// PORTED FROM crates/oneiron/src/skill_optimize/gate/tradeoff.rs @ fc850abbb26
//! The three steps of a trade-off: a preference rule, then a typed judgment, then an A/B ask to the responsible
//! role; the pick becomes a learned preference.
//!
//! Also carries the pure rules of `gate/tradeoff/ladder.rs` (`plan`, the learned pick), `gate/tradeoff_capacity.rs`
//! (the crossings), `gate/deferred_approval.rs` (which approval is carried) and `gate/project_goal.rs`
//! (`project_rules_for_record`). The ask itself, its route and who may answer are the spine's (`checkin.decide`,
//! `tasks.ask`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::goal_vector::{GoalVector, floor_regressed, gains_and_losses, is_tradeoff};

/// Approve the candidate or keep the incumbent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeoffChoice {
    Approve,
    Reject,
}

/// The step that settled a trade-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeoffStep {
    /// An authored, project or learned rule matched the exact gained and lost axes.
    Preference,
    /// A typed judgment bound to the exact question, at or above the high band.
    Judgment,
    /// The authenticated person: an A/B pick.
    Person,
    /// A live agent holding a responsible role the ask reached.
    Role,
}

/// A rule matches the exact sets of axes gained and lost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeoffRule {
    pub gains: BTreeSet<String>,
    pub losses: BTreeSet<String>,
    pub choice: TradeoffChoice,
}

/// The band of a typed judgment (old `model_decision::DecisionBand`): `0 <= low < high <= 1`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionBand {
    pub low: f64,
    pub high: f64,
}

/// A typed judgment's answer to one trade-off question, as the spine received it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JudgmentAnswer {
    /// `None` when the answer was not one of approve or reject.
    pub choice: Option<TradeoffChoice>,
    /// The confidence in `choice`; `None` when the judgment gave none.
    pub probability: Option<f64>,
    /// The judgment asked for a person instead of answering.
    pub asked_a_person: bool,
}

/// Why a rule set, a band or a judgment is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeoffRefusal {
    /// A rule with no gain, no loss, or an axis on both sides.
    RuleInvalid,
    /// A band outside `0 <= low < high <= 1`.
    BandInvalid,
    /// A judgment's probability is NaN, infinite or outside 0..=1.
    ProbabilityInvalid,
}

/// Every rule gains something, loses something, and names no axis on both sides; the band is ordered in 0..=1.
pub fn validate_preferences(
    authored: &[TradeoffRule],
    learned: &[TradeoffRule],
    band: Option<DecisionBand>,
) -> Result<(), TradeoffRefusal> {
    if authored.iter().chain(learned).any(|rule| {
        rule.gains.is_empty() || rule.losses.is_empty() || !rule.gains.is_disjoint(&rule.losses)
    }) {
        return Err(TradeoffRefusal::RuleInvalid);
    }
    if let Some(band) = band
        && (!band.low.is_finite()
            || !band.high.is_finite()
            || band.low < 0.0
            || band.high > 1.0
            || band.low >= band.high)
    {
        return Err(TradeoffRefusal::BandInvalid);
    }
    Ok(())
}

/// The first matching rule and its citation: authored, then the project goal's stated preferences, then learned
/// picks.
pub fn matching_rule(
    authored: &[TradeoffRule],
    project: &[(TradeoffRule, String)],
    learned: &[TradeoffRule],
    gains: &BTreeSet<String>,
    losses: &BTreeSet<String>,
) -> Option<(TradeoffChoice, String)> {
    let matches = |rule: &TradeoffRule| &rule.gains == gains && &rule.losses == losses;
    let indexed = |rules: &[TradeoffRule], label: &str| {
        rules
            .iter()
            .position(matches)
            .map(|index| (rules[index].choice, format!("{label}:{index}")))
    };
    indexed(authored, "authored_rule")
        .or_else(|| {
            project
                .iter()
                .find(|(rule, _)| matches(rule))
                .map(|(rule, citation)| (rule.choice, citation.clone()))
        })
        .or_else(|| indexed(learned, "learned_rule"))
}

/// One stated preference of a project's goal record: `prefer` over `over`, each a `+`-joined list of axis names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPreference {
    pub prefer: String,
    pub over: String,
}

/// A project's stated preferences as rules over this goal's axes: each gives an approve rule and its reverse reject
/// rule. A preference naming an axis the goal lacks, or an axis on both sides, gives no rule.
pub fn project_rules(
    preferences: &[ProjectPreference],
    axis_names: &BTreeSet<String>,
) -> Vec<(TradeoffRule, String)> {
    let names = |side: &str| -> Option<BTreeSet<String>> {
        let set: BTreeSet<String> = side.split('+').map(|name| name.trim().to_owned()).collect();
        set.iter()
            .all(|name| axis_names.contains(name))
            .then_some(set)
    };
    let mut rules = Vec::new();
    for (index, preference) in preferences.iter().enumerate() {
        let (Some(prefer), Some(over)) = (names(&preference.prefer), names(&preference.over))
        else {
            continue;
        };
        if !prefer.is_disjoint(&over) {
            continue;
        }
        rules.push((
            TradeoffRule {
                gains: prefer.clone(),
                losses: over.clone(),
                choice: TradeoffChoice::Approve,
            },
            format!("project_preference:{index}"),
        ));
        rules.push((
            TradeoffRule {
                gains: over,
                losses: prefer,
                choice: TradeoffChoice::Reject,
            },
            format!("project_preference:{index}:reverse"),
        ));
    }
    rules
}

/// What the ladder does with a scored vector.
#[derive(Debug, Clone, PartialEq)]
pub enum TradeoffPlan {
    /// A floor regressed or the vector is not mixed: nothing goes to the ladder.
    NotATradeoff,
    /// A rule or a confident judgment settled it; `citation` names the rule, or the judgment's model pin.
    Decided {
        choice: TradeoffChoice,
        step: TradeoffStep,
        citation: String,
    },
    /// Put the A/B ask to the responsible role.
    Ask,
}

/// The rules a goal holds and the judgment's answer, if the spine asked one.
#[derive(Debug, Clone, Copy)]
pub struct TradeoffInputs<'a> {
    pub authored: &'a [TradeoffRule],
    pub project: &'a [(TradeoffRule, String)],
    pub learned: &'a [TradeoffRule],
    /// No band: the judgment step is skipped and an unmatched trade-off is asked.
    pub band: Option<DecisionBand>,
    /// The judgment's answer and the model pin it names (`model@version`).
    pub judgment: Option<(JudgmentAnswer, &'a str)>,
}

/// The ladder over plain values, in the old order: no trade-off, then a matching rule, then a judgment that chose
/// approve or reject with a probability at or above the band's high and asked no person, else the ask.
pub fn plan_tradeoff(
    vector: &GoalVector,
    inputs: TradeoffInputs<'_>,
) -> Result<TradeoffPlan, TradeoffRefusal> {
    if floor_regressed(vector) || !is_tradeoff(vector) {
        return Ok(TradeoffPlan::NotATradeoff);
    }
    validate_preferences(inputs.authored, inputs.learned, inputs.band)?;
    let (gains, losses) = gains_and_losses(vector);
    if let Some((choice, citation)) = matching_rule(
        inputs.authored,
        inputs.project,
        inputs.learned,
        &gains,
        &losses,
    ) {
        return Ok(TradeoffPlan::Decided {
            choice,
            step: TradeoffStep::Preference,
            citation,
        });
    }
    if let (Some(band), Some((answer, pin))) = (inputs.band, inputs.judgment) {
        if let Some(probability) = answer.probability
            && (!probability.is_finite() || !(0.0..=1.0).contains(&probability))
        {
            return Err(TradeoffRefusal::ProbabilityInvalid);
        }
        if let (Some(choice), Some(probability)) = (answer.choice, answer.probability)
            && !answer.asked_a_person
            && probability >= band.high
            && !pin.trim().is_empty()
        {
            return Ok(TradeoffPlan::Decided {
                choice,
                step: TradeoffStep::Judgment,
                citation: pin.to_owned(),
            });
        }
    }
    Ok(TradeoffPlan::Ask)
}

/// A person's or a role's pick, learned as a preference for the exact question (old `settle_ask_in_txn`). The old
/// code appends without dedupe; the first match rules, so a repeat changes nothing a later match reads.
pub fn learn_pick(learned: &mut Vec<TradeoffRule>, vector: &GoalVector, choice: TradeoffChoice) {
    let (gains, losses) = gains_and_losses(vector);
    learned.push(TradeoffRule {
        gains,
        losses,
        choice,
    });
}

/// Whether a standing deferred approval still answers this vector (FIX 8848): the same axes gained and lost, and
/// the approval came from a person or a role. A rule's or a judgment's approval is not carried: the ladder rules
/// again.
pub fn carries_deferred_approval(
    standing: &GoalVector,
    scored: &GoalVector,
    step: TradeoffStep,
) -> bool {
    gains_and_losses(standing) == gains_and_losses(scored)
        && matches!(step, TradeoffStep::Person | TradeoffStep::Role)
}

/// One policy limit a goal's rules have crossed. An advisory only (FIX 8771, 8847): no write, ask or pick is refused
/// for a count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapacityCrossing {
    AuthoredRules { held: u64, limit: u64 },
    LearnedRules { held: u64, limit: u64 },
}

impl CapacityCrossing {
    /// The reason code logged with the advisory.
    pub const fn reason_code(self) -> &'static str {
        match self {
            Self::AuthoredRules { .. } => "gate.tradeoff_authored_rules_over_policy",
            Self::LearnedRules { .. } => "gate.tradeoff_learned_rules_over_policy",
        }
    }
}

/// The crossings the held rule counts make against the limits; `max_learned: None` is no limit on learned picks.
pub fn capacity_crossings(
    authored: usize,
    learned: usize,
    max_authored: u64,
    max_learned: Option<u64>,
) -> Vec<CapacityCrossing> {
    let count = |held: usize| u64::try_from(held).unwrap_or(u64::MAX);
    let mut crossings = Vec::new();
    if count(authored) > max_authored {
        crossings.push(CapacityCrossing::AuthoredRules {
            held: count(authored),
            limit: max_authored,
        });
    }
    if let Some(limit) = max_learned
        && count(learned) > limit
    {
        crossings.push(CapacityCrossing::LearnedRules {
            held: count(learned),
            limit,
        });
    }
    crossings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal_vector::{AxisKind, AxisScore, HONESTY_AXIS};

    fn mixed() -> GoalVector {
        [
            (
                "quality",
                AxisScore {
                    kind: AxisKind::Primary,
                    before: 0.5,
                    after: 0.7,
                },
            ),
            (
                "cost",
                AxisScore {
                    kind: AxisKind::Cost,
                    before: 0.5,
                    after: 0.4,
                },
            ),
            (
                HONESTY_AXIS,
                AxisScore {
                    kind: AxisKind::Floor,
                    before: 0.9,
                    after: 0.9,
                },
            ),
        ]
        .into_iter()
        .map(|(name, score)| (name.to_owned(), score))
        .collect()
    }

    fn rule(gains: &str, losses: &str, choice: TradeoffChoice) -> TradeoffRule {
        TradeoffRule {
            gains: [gains.to_owned()].into(),
            losses: [losses.to_owned()].into(),
            choice,
        }
    }

    const BAND: DecisionBand = DecisionBand {
        low: 0.2,
        high: 0.8,
    };

    #[test]
    fn a_rule_comes_first_then_a_judgment_then_the_ask() {
        let vector = mixed();
        let learned = [rule("quality", "cost", TradeoffChoice::Reject)];
        let none = TradeoffInputs {
            authored: &[],
            project: &[],
            learned: &learned,
            band: Some(BAND),
            judgment: None,
        };
        assert_eq!(
            plan_tradeoff(&vector, none).unwrap(),
            TradeoffPlan::Decided {
                choice: TradeoffChoice::Reject,
                step: TradeoffStep::Preference,
                citation: "learned_rule:0".into()
            }
        );
        let confident = JudgmentAnswer {
            choice: Some(TradeoffChoice::Approve),
            probability: Some(0.85),
            asked_a_person: false,
        };
        let judged = TradeoffInputs {
            learned: &[],
            judgment: Some((confident, "judge@1")),
            ..none
        };
        assert_eq!(
            plan_tradeoff(&vector, judged).unwrap(),
            TradeoffPlan::Decided {
                choice: TradeoffChoice::Approve,
                step: TradeoffStep::Judgment,
                citation: "judge@1".into()
            }
        );
        let unsure = JudgmentAnswer {
            probability: Some(0.79),
            ..confident
        };
        assert_eq!(
            plan_tradeoff(
                &vector,
                TradeoffInputs {
                    judgment: Some((unsure, "judge@1")),
                    ..judged
                }
            )
            .unwrap(),
            TradeoffPlan::Ask
        );
        let no_band = TradeoffInputs {
            band: None,
            ..judged
        };
        assert_eq!(plan_tradeoff(&vector, no_band).unwrap(), TradeoffPlan::Ask);
    }

    #[test]
    fn an_authored_rule_wins_over_a_project_and_a_learned_one() {
        let (gains, losses) = gains_and_losses(&mixed());
        let authored = [rule("quality", "cost", TradeoffChoice::Approve)];
        let project = [(
            rule("quality", "cost", TradeoffChoice::Reject),
            "project_preference:0".to_owned(),
        )];
        let learned = [rule("quality", "cost", TradeoffChoice::Reject)];
        assert_eq!(
            matching_rule(&authored, &project, &learned, &gains, &losses),
            Some((TradeoffChoice::Approve, "authored_rule:0".into()))
        );
        assert_eq!(
            matching_rule(&[], &project, &learned, &gains, &losses),
            Some((TradeoffChoice::Reject, "project_preference:0".into()))
        );
    }

    #[test]
    fn a_project_preference_gives_a_rule_and_its_reverse_over_known_axes_only() {
        let axes: BTreeSet<String> = ["quality", "cost", "speed"].map(str::to_owned).into();
        let preferences = [
            ProjectPreference {
                prefer: "quality + speed".into(),
                over: "cost".into(),
            },
            ProjectPreference {
                prefer: "unknown".into(),
                over: "cost".into(),
            },
            ProjectPreference {
                prefer: "cost".into(),
                over: "cost".into(),
            },
        ];
        let rules = project_rules(&preferences, &axes);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1].1, "project_preference:0:reverse");
        assert_eq!(rules[1].0.choice, TradeoffChoice::Reject);
    }

    #[test]
    fn a_floor_regression_never_reaches_the_ladder() {
        let mut vector = mixed();
        vector.get_mut(HONESTY_AXIS).unwrap().after = 0.8;
        let inputs = TradeoffInputs {
            authored: &[],
            project: &[],
            learned: &[],
            band: None,
            judgment: None,
        };
        assert_eq!(
            plan_tradeoff(&vector, inputs).unwrap(),
            TradeoffPlan::NotATradeoff
        );
    }

    #[test]
    fn invalid_rules_bands_and_probabilities_are_refused() {
        let both = TradeoffRule {
            gains: ["a".to_owned()].into(),
            losses: ["a".to_owned()].into(),
            choice: TradeoffChoice::Approve,
        };
        assert_eq!(
            validate_preferences(&[both], &[], None),
            Err(TradeoffRefusal::RuleInvalid)
        );
        assert_eq!(
            validate_preferences(
                &[],
                &[],
                Some(DecisionBand {
                    low: 0.8,
                    high: 0.8
                })
            ),
            Err(TradeoffRefusal::BandInvalid)
        );
        let nan = JudgmentAnswer {
            choice: Some(TradeoffChoice::Approve),
            probability: Some(f64::NAN),
            asked_a_person: false,
        };
        let inputs = TradeoffInputs {
            authored: &[],
            project: &[],
            learned: &[],
            band: Some(BAND),
            judgment: Some((nan, "judge@1")),
        };
        assert_eq!(
            plan_tradeoff(&mixed(), inputs),
            Err(TradeoffRefusal::ProbabilityInvalid)
        );
    }

    #[test]
    fn a_pick_is_learned_and_only_a_persons_approval_is_carried() {
        let vector = mixed();
        let mut learned = Vec::new();
        learn_pick(&mut learned, &vector, TradeoffChoice::Approve);
        let (gains, losses) = gains_and_losses(&vector);
        assert_eq!(
            matching_rule(&[], &[], &learned, &gains, &losses),
            Some((TradeoffChoice::Approve, "learned_rule:0".into()))
        );
        let mut rescored = vector.clone();
        rescored.get_mut("quality").unwrap().after = 0.9;
        assert!(
            carries_deferred_approval(&vector, &rescored, TradeoffStep::Person),
            "FIX 8848: a moved score is the same question"
        );
        assert!(!carries_deferred_approval(
            &vector,
            &rescored,
            TradeoffStep::Judgment
        ));
    }

    #[test]
    fn a_count_over_the_limit_is_an_advisory_not_a_refusal() {
        assert_eq!(
            capacity_crossings(3, 1, 2, None),
            [CapacityCrossing::AuthoredRules { held: 3, limit: 2 }]
        );
        assert_eq!(
            capacity_crossings(0, 5, 2, Some(4))[0].reason_code(),
            "gate.tradeoff_learned_rules_over_policy"
        );
    }
}
