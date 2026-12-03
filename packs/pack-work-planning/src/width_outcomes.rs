// PORTED FROM crates/oneiron/src/agent_dispatch/planner_live/width_outcomes.rs @ fc850abbb26
//! The width evidence the planner weighs: each pattern skill's anchored team outcomes per width, from one read of
//! the team rows at one moment. Each outcome weighs what its skill's window fades it to at its age (the spine
//! computes that weight with the learning read's window); an open team is neither a win nor a loss. Own and
//! borrowed mass stay apart: a project's skill with no outcome of its own borrows the vault's, as mass, never as
//! own runs.

use std::collections::BTreeMap;

/// The weight of the vault's outcomes a project's skill with none of its own borrows: their faded mass as it is.
/// The spine hands it to `learned_rates::lend_widths` with the mass [`vault_backoff`] gives.
pub const VAULT_BACKOFF_WIDTH_WEIGHT: f64 = 1.0;

/// One finished team as the planner reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamOutcome {
    /// The project the team ran in; `None` at the vault.
    pub project: Option<String>,
    /// The task type's whole reference (node and tree version), compared whole.
    pub type_ref: String,
    /// The team's executor mix, as the planner card names it.
    pub executor_mix: String,
    pub pattern_skill: Option<String>,
    /// The shape's signature, `width|roles`.
    pub shape_signature: String,
    /// `None`: open, neither won nor lost.
    pub success: Option<bool>,
    /// Its weight once its skill's window faded it at its age; `None` when the card does not read that skill.
    pub faded_weight: Option<f64>,
}

/// Faded `(wins, losses)` per `(skill, width)`.
pub type WidthMass = BTreeMap<(String, u32), (f64, f64)>;

/// The faded mass per skill and width of the anchored outcomes at `type_ref` in `project`'s scope (`None`: the
/// vault's alone) on `executor_mix`. A skill the card does not read, an open team and a signature that names no
/// width are not folded.
#[must_use]
pub fn fold_width_outcomes(outcomes: &[TeamOutcome], project: Option<&str>, type_ref: &str, executor_mix: &str) -> WidthMass {
    let mut mass = WidthMass::new();
    for outcome in outcomes {
        let (Some(success), Some(skill), Some(weight)) = (outcome.success, &outcome.pattern_skill, outcome.faded_weight) else {
            continue;
        };
        if outcome.project.as_deref() != project || outcome.type_ref != type_ref || outcome.executor_mix != executor_mix {
            continue;
        }
        let Some(width) = shape_width(&outcome.shape_signature) else {
            continue;
        };
        let cell = mass.entry((skill.clone(), width)).or_default();
        if success {
            cell.0 += weight;
        } else {
            cell.1 += weight;
        }
    }
    mass
}

/// The vault's faded mass for each skill a project's own fold (`own`) holds no outcome of: the vault step of the
/// width backoff. Nothing for a run at the vault, whose own fold is the vault's.
#[must_use]
pub fn vault_backoff(outcomes: &[TeamOutcome], project: Option<&str>, type_ref: &str, executor_mix: &str, own: &WidthMass) -> WidthMass {
    if project.is_none() {
        return WidthMass::new();
    }
    let mut vault = fold_width_outcomes(outcomes, None, type_ref, executor_mix);
    let owned: std::collections::BTreeSet<&String> = own.keys().map(|(skill, _)| skill).collect();
    vault.retain(|(skill, _), _| !owned.contains(skill));
    vault
}

/// The width a shape's signature (`width|roles`) names.
#[must_use]
pub fn shape_width(signature: &str) -> Option<u32> {
    signature.split('|').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(project: Option<&str>, skill: &str, signature: &str, success: Option<bool>, weight: f64) -> TeamOutcome {
        TeamOutcome {
            project: project.map(str::to_owned),
            type_ref: "type-a@1".into(),
            executor_mix: "mix-1".into(),
            pattern_skill: Some(skill.into()),
            shape_signature: signature.into(),
            success,
            faded_weight: Some(weight),
        }
    }

    #[test]
    fn faded_outcomes_fold_per_skill_and_width_and_open_teams_do_not_count() {
        let outcomes = [
            outcome(None, "vote", "3|lead,member", Some(true), 1.0),
            outcome(None, "vote", "3|lead,member", Some(false), 0.5),
            outcome(None, "vote", "3|lead,member", None, 1.0),
            outcome(None, "vote", "x|lead", Some(true), 1.0),
            outcome(Some("p"), "vote", "3|lead", Some(true), 1.0),
            TeamOutcome { faded_weight: None, ..outcome(None, "market", "2|lead", Some(true), 1.0) },
        ];
        let mass = fold_width_outcomes(&outcomes, None, "type-a@1", "mix-1");
        assert_eq!(mass, WidthMass::from([(("vote".into(), 3), (1.0, 0.5))]));
        assert!(fold_width_outcomes(&outcomes, None, "type-a@2", "mix-1").is_empty());
        assert!(fold_width_outcomes(&outcomes, None, "type-a@1", "mix-2").is_empty());
    }

    #[test]
    fn a_project_borrows_the_vault_s_mass_only_for_skills_it_has_none_of() {
        let outcomes = [
            outcome(None, "vote", "3|r", Some(true), 1.0),
            outcome(None, "market", "2|r", Some(false), 0.25),
            outcome(Some("p"), "vote", "5|r", Some(true), 1.0),
        ];
        let own = fold_width_outcomes(&outcomes, Some("p"), "type-a@1", "mix-1");
        assert_eq!(own, WidthMass::from([(("vote".into(), 5), (1.0, 0.0))]));
        let lent = vault_backoff(&outcomes, Some("p"), "type-a@1", "mix-1", &own);
        assert_eq!(lent, WidthMass::from([(("market".into(), 2), (0.0, 0.25))]));
        assert!(vault_backoff(&outcomes, None, "type-a@1", "mix-1", &WidthMass::new()).is_empty());
        assert_eq!(shape_width("12|a|b"), Some(12));
        assert_eq!(shape_width(""), None);
    }
}
