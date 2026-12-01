// PORTED FROM crates/oneiron/src/team/pattern.rs @ fc850abbb26
//! A pattern skill's binding: the shape it teaches, its "works well for" line and the task nodes it names. The line
//! is a sentence, not a document (the Setting `plan.pattern.line_bytes_max`, today 512); the nodes are taken each
//! once. The line is the skill's weak prior for those nodes until runs outweigh it: a Beta at the mean the line
//! stands for (`plan.shape.prior_mean`, per mille), worth `plan.shape.prior_runs` runs. That the skill is a workflow
//! skill and that each node is a node of the tree in force are read by the spine.

use std::collections::BTreeSet;

/// The longest line the planner reads from a pattern file today (`plan.pattern.line_bytes_max`).
pub const LINE_BYTES_MAX_DEFAULT: i64 = 512;

/// Why a binding was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingRefusal {
    LineTooLong,
}

impl BindingRefusal {
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::LineTooLong => "a works-well-for line is a sentence, not a document",
        }
    }
}

/// The task nodes of a binding, each once and sorted, after the line's bound (`line_bytes_max`).
///
/// # Errors
///
/// [`BindingRefusal::LineTooLong`] for a line longer than `line_bytes_max` bytes.
pub fn checked_binding_nodes<'a>(works_well_for: &str, nodes: &'a [String], line_bytes_max: i64) -> Result<BTreeSet<&'a str>, BindingRefusal> {
    if i64::try_from(works_well_for.len()).unwrap_or(i64::MAX) > line_bytes_max {
        return Err(BindingRefusal::LineTooLong);
    }
    Ok(nodes.iter().map(String::as_str).collect())
}

/// The prior a "works well for" line stands for on a matching node.
#[derive(Debug, Clone, PartialEq)]
pub struct WorksWellForPrior {
    pub alpha: f64,
    pub beta: f64,
    pub weight_runs: f64,
    /// `works well for: <line>`.
    pub from: String,
}

/// The line's prior: a Beta at `prior_mean_per_mille` worth `prior_runs` runs.
#[allow(clippy::cast_precision_loss)]
#[must_use]
pub fn works_well_for_prior(works_well_for: &str, prior_mean_per_mille: i64, prior_runs: i64) -> WorksWellForPrior {
    let mean = prior_mean_per_mille as f64 / 1000.0;
    WorksWellForPrior { alpha: mean, beta: 1.0 - mean, weight_runs: prior_runs as f64, from: format!("works well for: {works_well_for}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_past_the_bound_is_refused_and_nodes_are_taken_once() {
        let nodes = vec!["b".to_owned(), "a".to_owned(), "b".to_owned()];
        assert_eq!(checked_binding_nodes("judging", &nodes, LINE_BYTES_MAX_DEFAULT).unwrap(), BTreeSet::from(["a", "b"]));
        assert_eq!(checked_binding_nodes(&"x".repeat(512), &nodes, 512).map(|n| n.len()), Ok(2));
        assert_eq!(checked_binding_nodes(&"x".repeat(513), &nodes, 512), Err(BindingRefusal::LineTooLong));
    }

    #[test]
    fn the_prior_is_today_s_two_runs_at_sixty_five_hundredths() {
        let prior = works_well_for_prior("judging finished options", 650, 2);
        assert!((prior.alpha - 0.65).abs() < 1e-12 && (prior.beta - 0.35).abs() < 1e-12);
        assert_eq!((prior.weight_runs, prior.from.as_str()), (2.0, "works well for: judging finished options"));
    }
}
