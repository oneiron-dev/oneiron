// PORTED FROM crates/oneiron/src/skill_hub/bootstrap.rs @ fc850abbb26
//! The six shipped pattern skills, each bound to the shape it teaches: its "works well for" line and the seed
//! task types that line names (the old `skill_hub/bootstrap.rs`, the table `PATTERNS`, and the peers' skill
//! `team-peer`, which is new here). They are the seeds of the planner's team candidates; a better version of a
//! shape comes as a skill the pack `skills` admits, never as an edit of this table. The old table's default axis
//! (converge, or diverge for the rotation) is not carried: no rule of this pack reads it.

use crate::learned_rates::beta_mean;
use crate::pattern_binding::works_well_for_prior;
use crate::planner::{MeasuredRate, PatternCandidate};
use crate::team_shape::CoordinationPattern;
use std::collections::BTreeMap;

/// One shipped pattern skill: its name, the shape it teaches, its line, and the seed task types the line names.
/// Like the market's, the peers' line names no whole class of the task-type tree, so it seeds none.
pub const SHIPPED: [(&str, CoordinationPattern, &str, &[&str]); 6] = [
    ("team-ceo-decides", CoordinationPattern::CeoDecides, "most work; work with independent advice streams", &[]),
    ("team-committee", CoordinationPattern::Committee, "researching what exists; refining", &["research", "refine"]),
    ("team-vote", CoordinationPattern::Vote, "judging between finished options", &["judge"]),
    ("team-market", CoordinationPattern::Market, "checkable work at width: tests, holdouts, a pinned judge", &[]),
    ("team-rotation", CoordinationPattern::Rotation, "reframing, negotiation, open questions", &["negotiate"]),
    ("team-peer", CoordinationPattern::Peer, "near-identical local jobs at small width", &[]),
];

/// The shipped patterns as the planner's candidates for a need of the type `type_node`, with no record of their
/// own: on a type its line names, a pattern stands at the line's prior (`prior_mean_per_mille`, worth
/// `prior_runs` runs); on any other type at `otherwise` (the shipped prior). One rate for each seat model.
pub fn shipped_candidates(type_node: &str, models: &[String], prior_mean_per_mille: i64, prior_runs: i64, otherwise: MeasuredRate) -> Vec<PatternCandidate> {
    SHIPPED
        .iter()
        .map(|(skill, pattern, line, types)| {
            let rate = if types.contains(&type_node) {
                let prior = works_well_for_prior(line, prior_mean_per_mille, prior_runs);
                MeasuredRate { mean: beta_mean(prior.alpha, prior.beta), own_runs: 0.0, weight_runs: prior.weight_runs }
            } else {
                otherwise
            };
            PatternCandidate {
                skill: (*skill).to_owned(),
                pattern: *pattern,
                works_well_for: (*line).to_owned(),
                rates: models.iter().map(|model| (model.clone(), rate)).collect(),
                widths: BTreeMap::new(),
                borrowed_widths: BTreeMap::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shipped_pattern_stands_at_its_lines_prior_on_a_type_the_line_names_and_at_the_shipped_prior_elsewhere() {
        let otherwise = MeasuredRate { mean: 0.5, own_runs: 0.0, weight_runs: 2.0 };
        let models = vec!["stand-in-model".to_owned()];
        let on_judge = shipped_candidates("judge", &models, 650, 2, otherwise);
        assert_eq!(
            on_judge.iter().map(|candidate| candidate.skill.as_str()).collect::<Vec<_>>(),
            ["team-ceo-decides", "team-committee", "team-vote", "team-market", "team-rotation", "team-peer"]
        );
        let rate_of = |skill: &str| on_judge.iter().find(|candidate| candidate.skill == skill).expect("shipped").rates["stand-in-model"];
        assert!((rate_of("team-vote").mean - 0.65).abs() < 1e-12 && rate_of("team-vote").weight_runs == 2.0 && rate_of("team-vote").own_runs == 0.0);
        assert_eq!((rate_of("team-committee"), rate_of("team-market")), (otherwise, otherwise), "a line that does not name the type lends nothing");
        // Every shape of a team has one shipped pattern, and none teaches solo.
        let mut taught: Vec<CoordinationPattern> = SHIPPED.iter().map(|(_, pattern, ..)| *pattern).collect();
        taught.sort();
        assert_eq!(taught, CoordinationPattern::ALL[1..]);
        // The peers' skill, appended last, carries its line as written, at the rate handed in on every type (its
        // line names none, a type another line names included), and no outcome of its own.
        for type_node in ["judge", "research", "generate"] {
            let candidates = shipped_candidates(type_node, &models, 650, 2, otherwise);
            let peer = candidates.last().expect("the sixth shipped skill");
            assert_eq!(peer.skill, "team-peer");
            assert_eq!(peer.pattern, CoordinationPattern::Peer);
            assert_eq!(peer.works_well_for, "near-identical local jobs at small width");
            assert_eq!(peer.rates, BTreeMap::from([("stand-in-model".to_owned(), otherwise)]));
            assert!(peer.widths.is_empty() && peer.borrowed_widths.is_empty(), "no outcome");
        }
    }
}
