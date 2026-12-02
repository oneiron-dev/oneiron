// PORTED FROM crates/oneiron/src/skill_attribution/judge.rs @ fc850abbb26
// positive_finding: PORTED FROM crates/oneiron/src/skill_attribution/positive.rs @ fc850abbb26
//! The deterministic tier of the judge, asked before the model tier (design: "a rule tier first, then the model
//! tier through the one typed path"). It routes BLAME only: a try that succeeded attributes nothing here; crediting a
//! win is the reliability estimate's work.
//!
//! | ended | followed the skill | skill covered the step | label |
//! |---|---|---|---|
//! | failed | ignored | any | `execution_lapse` |
//! | failed | partly | any | abstain: the partial work is the model tier's |
//! | failed | departed with a reason | any | its resolved cause: lapse, defect or discovery (the last two need a skill); else abstain |
//! | failed | yes | yes | `skill_defect` |
//! | failed | yes | no | `discovery` |
//! | failed | no (with no stated state) | any | `execution_lapse` |
//! | succeeded | | | abstain |
//! | a fact unsettled | | | abstain |

use crate::labels::{DeviationCause, FollowedState, HunkAnswer, OutcomeLabel, RoutingFacts, TryEnded};

/// The rule tier's name and version, as a judgment's pin names the judge that answered.
pub const RULE_TIER_PIN: &str = "rule-attribution@1";

/// The rule tier's label for `facts`, or `None` to abstain (the model tier's case).
#[must_use]
pub fn rule_label(facts: &RoutingFacts) -> Option<OutcomeLabel> {
    if facts.ended != Some(TryEnded::Failed) {
        return None;
    }
    match &facts.followed_state {
        Some(FollowedState::Ignored) => return Some(OutcomeLabel::ExecutionLapse),
        Some(FollowedState::DeviatedWithReason { cause, .. }) => {
            return match cause {
                Some(DeviationCause::ExecutorError) => Some(OutcomeLabel::ExecutionLapse),
                Some(DeviationCause::IncorrectInstruction) if facts.has_skill => Some(OutcomeLabel::SkillDefect),
                Some(DeviationCause::MissingInstruction) if facts.has_skill => Some(OutcomeLabel::Discovery),
                _ => None,
            };
        }
        Some(FollowedState::Followed) => {}
        Some(FollowedState::Partly) => return None,
        None => {
            if !facts.followed_skill? {
                return Some(OutcomeLabel::ExecutionLapse);
            }
        }
    }
    // The remaining labels charge the SKILL: with no skill in what the run loaded, charging the agent instead would
    // be made up, so the tier abstains.
    let skill_covered_step = facts.skill_covered_step?;
    if !facts.has_skill {
        return None;
    }
    Some(if skill_covered_step { OutcomeLabel::SkillDefect } else { OutcomeLabel::Discovery })
}

/// The rule tier's answers for an outcome cut into `regions` regions (at least one): its one label, certain, on
/// every region; `None` when it abstains.
#[must_use]
pub fn rule_answers(facts: &RoutingFacts, regions: usize) -> Option<Vec<HunkAnswer>> {
    rule_label(facts).map(|label| vec![HunkAnswer::certain(label); regions.max(1)])
}

/// What a SUCCEEDED try that rode a skill teaches that skill, if anything: a departure with a stated reason that
/// worked, or a step the skill did not cover that worked. A success alone, a load, or a skill ignored teaches
/// nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PositiveFinding {
    DeviationWorked { reason: String },
    UncoveredStepWorked,
}

/// The finding of a try, by the rule above.
#[must_use]
pub fn positive_finding(facts: &RoutingFacts) -> Option<PositiveFinding> {
    if facts.ended != Some(TryEnded::Succeeded) || !facts.has_skill {
        return None;
    }
    match &facts.followed_state {
        Some(FollowedState::DeviatedWithReason { reason, .. }) if !reason.trim().is_empty() => {
            return Some(PositiveFinding::DeviationWorked { reason: reason.clone() });
        }
        Some(FollowedState::Ignored) => return None,
        _ => {}
    }
    (facts.skill_covered_step == Some(false)).then_some(PositiveFinding::UncoveredStepWorked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(has_skill: bool) -> RoutingFacts {
        RoutingFacts { ended: Some(TryEnded::Failed), has_skill, ..RoutingFacts::default() }
    }

    #[test]
    fn the_rule_table_routes_blame_and_abstains_where_a_fact_is_unsettled() {
        let mut facts = failed(true);
        assert_eq!(rule_label(&facts), None, "followed is unsettled");
        facts.followed_skill = Some(false);
        assert_eq!(rule_label(&facts), Some(OutcomeLabel::ExecutionLapse));
        facts.followed_skill = Some(true);
        assert_eq!(rule_label(&facts), None, "covered is unsettled");
        facts.skill_covered_step = Some(true);
        assert_eq!(rule_label(&facts), Some(OutcomeLabel::SkillDefect));
        facts.skill_covered_step = Some(false);
        assert_eq!(rule_label(&facts), Some(OutcomeLabel::Discovery));
        facts.has_skill = false;
        assert_eq!(rule_label(&facts), None, "no skill to charge");
        facts.followed_state = Some(FollowedState::Partly);
        assert_eq!(rule_label(&facts), None);
        facts.followed_state = Some(FollowedState::Ignored);
        assert_eq!(rule_label(&facts), Some(OutcomeLabel::ExecutionLapse));
    }

    #[test]
    fn a_success_attributes_nothing_and_a_departure_routes_by_its_cause() {
        let mut facts = failed(true);
        facts.ended = Some(TryEnded::Succeeded);
        facts.followed_skill = Some(false);
        assert_eq!(rule_label(&facts), None);
        let departed = |cause, has_skill| RoutingFacts {
            followed_state: Some(FollowedState::DeviatedWithReason { reason: "r".into(), cause }),
            ..failed(has_skill)
        };
        assert_eq!(rule_label(&departed(Some(DeviationCause::ExecutorError), false)), Some(OutcomeLabel::ExecutionLapse));
        assert_eq!(rule_label(&departed(Some(DeviationCause::IncorrectInstruction), true)), Some(OutcomeLabel::SkillDefect));
        assert_eq!(rule_label(&departed(Some(DeviationCause::MissingInstruction), true)), Some(OutcomeLabel::Discovery));
        assert_eq!(rule_label(&departed(Some(DeviationCause::MissingInstruction), false)), None);
        assert_eq!(rule_label(&departed(None, true)), None);
        assert_eq!(rule_answers(&departed(Some(DeviationCause::ExecutorError), true), 0).map(|a| a.len()), Some(1));
    }

    #[test]
    fn a_success_teaches_only_a_departure_that_worked_or_an_uncovered_step() {
        let won = RoutingFacts { ended: Some(TryEnded::Succeeded), has_skill: true, ..RoutingFacts::default() };
        assert_eq!(positive_finding(&won), None, "a success alone teaches nothing");
        let uncovered = RoutingFacts { skill_covered_step: Some(false), ..won.clone() };
        assert_eq!(positive_finding(&uncovered), Some(PositiveFinding::UncoveredStepWorked));
        let ignored = RoutingFacts { followed_state: Some(FollowedState::Ignored), ..uncovered.clone() };
        assert_eq!(positive_finding(&ignored), None);
        let departed = |reason: &str| RoutingFacts {
            followed_state: Some(FollowedState::DeviatedWithReason { reason: reason.into(), cause: None }),
            ..won.clone()
        };
        assert_eq!(positive_finding(&departed("x")), Some(PositiveFinding::DeviationWorked { reason: "x".into() }));
        assert_eq!(positive_finding(&departed("  ")), None);
        assert_eq!(positive_finding(&RoutingFacts { has_skill: false, ..uncovered }), None);
    }
}
