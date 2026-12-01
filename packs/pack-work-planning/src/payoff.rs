// PORTED FROM crates/oneiron/src/team/payoff.rs @ fc850abbb26
//! The payoff table: a view over finished teams, one row per scope (the team's project, or the vault), task type,
//! pattern, pattern skill, model mix, shape and who decided, with its wins and losses (anchored outcomes only; the
//! rest are open), means over the teams that report each measure, and the coordination cost beside it as a
//! diagnostic. Confessions are control evidence beside the row, never a payoff input. Reading the teams and their
//! costs is the spine's; ranking the pattern skills on the planner card is the shared estimate ranking's (see
//! `PORTED.md`). The model mix is ported from `crates/oneiron-records/src/team/pattern.rs`.

use std::collections::{BTreeMap, BTreeSet};

use crate::team_shape::CoordinationPattern;

/// The exploration weight of the planner card's ranking (the Setting `plan.shape.explore`, per mille).
pub const PATTERN_EXPLORATION_PER_MILLE: i64 = 250;
/// The longest model mix kept as written; a longer one is `mix#` and its digest.
pub const MODEL_MIX_BYTES_MAX: usize = 256;

/// A team's models as one key: each once, sorted, joined by `+`; `unknown` for none; past
/// [`MODEL_MIX_BYTES_MAX`] bytes, `mix#` and `digest` of the joined text.
#[must_use]
pub fn model_mix(models: &[String], digest: &dyn Fn(&[u8]) -> String) -> String {
    let set: BTreeSet<&str> = models.iter().map(String::as_str).collect();
    let joined = set.into_iter().collect::<Vec<_>>().join("+");
    if joined.is_empty() {
        return "unknown".to_owned();
    }
    if joined.len() <= MODEL_MIX_BYTES_MAX {
        return joined;
    }
    format!("mix#{}", digest(joined.as_bytes()))
}

/// The coordination cost of one team: agent-seconds waiting by reason, the delays before a result was reused, the
/// count of duplicated work.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoordinationCost {
    pub wait_by_reason: Vec<(String, u64)>,
    pub reuse_delays_secs: Vec<u64>,
    pub duplicate_work: u64,
}

/// One finished or open team, as the spine read it.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamFacts {
    pub project: Option<String>,
    /// The task type's whole reference (node and tree version).
    pub type_ref: String,
    pub pattern: CoordinationPattern,
    pub pattern_skill: Option<String>,
    pub model_mix: String,
    pub shape_signature: String,
    pub decided_by: String,
    /// `None`: open.
    pub success: Option<bool>,
    pub spend: Option<f64>,
    pub elapsed_secs: u64,
    pub calls: Option<u64>,
    /// `(cells filled, cells total)`; a total of zero reports nothing.
    pub coverage: Option<(u32, u32)>,
    pub confessions: Option<u32>,
    pub cost: Option<CoordinationCost>,
}

/// One payoff row.
#[derive(Debug, Clone, PartialEq)]
pub struct PayoffRow {
    pub project: Option<String>,
    pub type_ref: String,
    pub pattern: CoordinationPattern,
    pub pattern_skill: Option<String>,
    pub model_mix: String,
    pub shape_signature: String,
    pub decided_by: String,
    pub teams: u64,
    pub wins: u64,
    pub losses: u64,
    pub mean_spend: Option<f64>,
    pub mean_elapsed_secs: f64,
    pub mean_calls: Option<f64>,
    pub mean_coverage: Option<f64>,
    pub confessions: u64,
    pub wait_by_reason: BTreeMap<String, u64>,
    pub mean_reuse_delay_secs: Option<f64>,
    pub duplicate_work: u64,
}

#[derive(Default)]
struct Sums {
    teams: u64,
    wins: u64,
    losses: u64,
    spend: (f64, u64),
    elapsed: f64,
    calls: (f64, u64),
    coverage: (f64, u64),
    confessions: u64,
    wait: BTreeMap<String, u64>,
    reuse: (f64, u64),
    duplicates: u64,
}

type RowKey = (Option<String>, String, CoordinationPattern, Option<String>, String, String, String);

/// The payoff rows of `teams`, sorted by their key; each team's cost is summed when it has one.
#[allow(clippy::cast_precision_loss)]
#[must_use]
pub fn payoff_rows(teams: &[TeamFacts]) -> Vec<PayoffRow> {
    let mut rows: BTreeMap<RowKey, Sums> = BTreeMap::new();
    for team in teams {
        let key = (
            team.project.clone(),
            team.type_ref.clone(),
            team.pattern,
            team.pattern_skill.clone(),
            team.model_mix.clone(),
            team.shape_signature.clone(),
            team.decided_by.clone(),
        );
        let sums = rows.entry(key).or_default();
        sums.teams = sums.teams.saturating_add(1);
        match team.success {
            Some(true) => sums.wins = sums.wins.saturating_add(1),
            Some(false) => sums.losses = sums.losses.saturating_add(1),
            None => {}
        }
        if let Some(spend) = team.spend {
            sums.spend = (sums.spend.0 + spend, sums.spend.1 + 1);
        }
        sums.elapsed += team.elapsed_secs as f64;
        if let Some(calls) = team.calls {
            sums.calls = (sums.calls.0 + calls as f64, sums.calls.1 + 1);
        }
        if let Some((filled, total)) = team.coverage
            && total > 0
        {
            sums.coverage = (sums.coverage.0 + f64::from(filled) / f64::from(total), sums.coverage.1 + 1);
        }
        sums.confessions = sums.confessions.saturating_add(team.confessions.map_or(0, u64::from));
        if let Some(cost) = &team.cost {
            for (reason, secs) in &cost.wait_by_reason {
                let wait = sums.wait.entry(reason.clone()).or_insert(0);
                *wait = wait.saturating_add(*secs);
            }
            for delay in &cost.reuse_delays_secs {
                sums.reuse = (sums.reuse.0 + *delay as f64, sums.reuse.1 + 1);
            }
            sums.duplicates = sums.duplicates.saturating_add(cost.duplicate_work);
        }
    }
    let mean = |(sum, n): (f64, u64)| (n > 0).then(|| sum / n as f64);
    rows.into_iter()
        .map(|((project, type_ref, pattern, pattern_skill, model_mix, shape_signature, decided_by), sums)| PayoffRow {
            project,
            type_ref,
            pattern,
            pattern_skill,
            model_mix,
            shape_signature,
            decided_by,
            teams: sums.teams,
            wins: sums.wins,
            losses: sums.losses,
            mean_spend: mean(sums.spend),
            mean_elapsed_secs: sums.elapsed / sums.teams.max(1) as f64,
            mean_calls: mean(sums.calls),
            mean_coverage: mean(sums.coverage),
            confessions: sums.confessions,
            wait_by_reason: sums.wait,
            mean_reuse_delay_secs: mean(sums.reuse),
            duplicate_work: sums.duplicates,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(success: Option<bool>, spend: Option<f64>, coverage: Option<(u32, u32)>) -> TeamFacts {
        TeamFacts {
            project: None,
            type_ref: "type-a@1".into(),
            pattern: CoordinationPattern::Vote,
            pattern_skill: Some("skill-vote".into()),
            model_mix: "m-a+m-b".into(),
            shape_signature: "3|lead".into(),
            decided_by: "vote".into(),
            success,
            spend,
            elapsed_secs: 10,
            calls: None,
            coverage,
            confessions: Some(1),
            cost: None,
        }
    }

    #[test]
    fn a_row_counts_anchored_outcomes_and_means_over_teams_that_report() {
        let cost = CoordinationCost { wait_by_reason: vec![("lock".into(), 5)], reuse_delays_secs: vec![4, 6], duplicate_work: 2 };
        let teams = [
            team(Some(true), Some(4.0), Some((1, 2))),
            team(Some(false), None, Some((3, 0))),
            TeamFacts { cost: Some(cost), elapsed_secs: 40, ..team(None, Some(8.0), None) },
            TeamFacts { project: Some("p".into()), ..team(Some(true), None, None) },
        ];
        let rows = payoff_rows(&teams);
        assert_eq!(rows.len(), 2);
        let vault = &rows[0];
        assert_eq!((vault.project.clone(), vault.teams, vault.wins, vault.losses), (None, 3, 1, 1));
        assert_eq!((vault.mean_spend, vault.mean_elapsed_secs, vault.mean_calls, vault.mean_coverage), (Some(6.0), 20.0, None, Some(0.5)));
        assert_eq!((vault.confessions, vault.mean_reuse_delay_secs, vault.duplicate_work), (3, Some(5.0), 2));
        assert_eq!(vault.wait_by_reason, BTreeMap::from([("lock".to_owned(), 5)]));
        assert_eq!(rows[1].project.as_deref(), Some("p"));
    }

    #[test]
    fn a_model_mix_is_sorted_once_each_and_a_long_one_is_its_digest() {
        let digest = |bytes: &[u8]| format!("{}", bytes.len());
        assert_eq!(model_mix(&["m-b".into(), "m-a".into(), "m-b".into()], &digest), "m-a+m-b");
        assert_eq!(model_mix(&[], &digest), "unknown");
        assert_eq!(model_mix(&["x".repeat(MODEL_MIX_BYTES_MAX + 1)], &digest), "mix#257");
    }
}
