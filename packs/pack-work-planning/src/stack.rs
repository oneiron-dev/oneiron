// PORTED FROM crates/oneiron/src/team/stack.rs @ fc850abbb26
//! A stack compares sibling branches at equal budget: a sub-project may run another pattern than its parent, and a
//! node with children picks among their refereed results. Each node is scored against its alternatives, never the
//! whole stack at once. The losers are archived, not destroyed: this names the winner and the losers.

/// One child branch's refereed result: what it spent in the parent's unit, and the node referee's score.
#[derive(Debug, Clone, PartialEq)]
pub struct BranchResult {
    pub project: String,
    pub spend: f64,
    pub score: f64,
}

/// The node's decision.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeComparison {
    pub winner: String,
    /// Branches to roll back and archive, best first.
    pub losers: Vec<String>,
    /// The budget every compared branch ran at.
    pub budget: f64,
}

/// Why branches were not compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackRefusal {
    FewerThanTwoBranches,
    ToleranceNotAShare,
    NotFinite,
    UnequalBudgets,
}

impl StackRefusal {
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::FewerThanTwoBranches => "a node compares at least two branches",
            Self::ToleranceNotAShare => "a budget tolerance is a non-negative share",
            Self::NotFinite => "branch spend and score are finite",
            Self::UnequalBudgets => "siblings are compared at equal budget; rerun the short branch",
        }
    }
}

/// Compares siblings at equal budget: a branch whose spend is short of the largest by more than `tolerance` (a
/// share, such as 0.05) is refused rather than scored against richer siblings. Ties go to the smaller project id.
///
/// # Errors
///
/// Fewer than two branches, a negative or non-finite tolerance, a negative or non-finite number, or unequal budgets.
pub fn compare_at_equal_budget(branches: &[BranchResult], tolerance: f64) -> Result<NodeComparison, StackRefusal> {
    if branches.len() < 2 {
        return Err(StackRefusal::FewerThanTwoBranches);
    }
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(StackRefusal::ToleranceNotAShare);
    }
    if branches.iter().any(|b| !b.spend.is_finite() || b.spend < 0.0 || !b.score.is_finite()) {
        return Err(StackRefusal::NotFinite);
    }
    let budget = branches.iter().map(|b| b.spend).fold(0.0_f64, f64::max);
    if branches.iter().any(|b| budget - b.spend > budget * tolerance) {
        return Err(StackRefusal::UnequalBudgets);
    }
    let mut ranked: Vec<&BranchResult> = branches.iter().collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.project.cmp(&b.project)));
    Ok(NodeComparison {
        winner: ranked[0].project.clone(),
        losers: ranked[1..].iter().map(|b| b.project.clone()).collect(),
        budget,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(project: &str, spend: f64, score: f64) -> BranchResult {
        BranchResult { project: project.into(), spend, score }
    }

    #[test]
    fn the_best_score_at_equal_budget_wins_and_ties_go_to_the_smaller_id() {
        let picked = compare_at_equal_budget(&[branch("b", 100.0, 0.7), branch("a", 97.0, 0.7), branch("c", 100.0, 0.9)], 0.05).unwrap();
        assert_eq!((picked.winner.as_str(), picked.losers.clone(), picked.budget), ("c", vec!["a".to_owned(), "b".to_owned()], 100.0));
    }

    #[test]
    fn a_short_branch_a_lone_branch_and_bad_numbers_are_refused() {
        assert_eq!(compare_at_equal_budget(&[branch("a", 1.0, 1.0)], 0.0), Err(StackRefusal::FewerThanTwoBranches));
        let two = [branch("a", 100.0, 1.0), branch("b", 90.0, 1.0)];
        assert_eq!(compare_at_equal_budget(&two, 0.05), Err(StackRefusal::UnequalBudgets));
        assert!(compare_at_equal_budget(&two, 0.10).is_ok());
        assert_eq!(compare_at_equal_budget(&two, -0.1), Err(StackRefusal::ToleranceNotAShare));
        assert_eq!(compare_at_equal_budget(&two, f64::NAN), Err(StackRefusal::ToleranceNotAShare));
        assert_eq!(compare_at_equal_budget(&[branch("a", -1.0, 1.0), branch("b", 1.0, 1.0)], 0.1), Err(StackRefusal::NotFinite));
        assert_eq!(compare_at_equal_budget(&[branch("a", 1.0, f64::INFINITY), branch("b", 1.0, 1.0)], 0.1), Err(StackRefusal::NotFinite));
    }
}
