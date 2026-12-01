// PORTED FROM crates/oneiron/src/edit_distance/attribution/worsening.rs @ fc850abbb26
// WorseningSignal, recent_change: PORTED FROM crates/oneiron/src/edit_distance/attribution/triage.rs @ fc850abbb26
//! A persistent failure, read from outcomes and estimates alone (FIX 7825): an edit cost that climbs past the spread
//! it held, a run of rejections in a row (Setting `attribution.triage.rejections_in_a_row`, 3 today), or a skill
//! under the reliability floor. A signal makes one triage question; nothing is blocked, held or refused by it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The most outcomes one check reads. A ceiling that keeps the process alive, not a policy.
pub const MAX_OUTCOMES_IN_ONE_CHECK: usize = 1 << 20;

/// Which persistent failure fired, with the numbers it fired on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorseningSignal {
    /// The edit cost's mean rose past the spread its earlier estimate held.
    EditCostClimbing { previous_mean: f64, previous_spread: f64, current_mean: f64, current_spread: f64 },
    /// The newest outcomes in one place were rejected `length` times in a row.
    RejectionRun { length: u32, newest: String },
    /// A skill's lower bound fell under the floor.
    ReliabilityFloor { executor: Option<String>, lower_bound: f32, floor: f32, crossed_at: u64 },
}

impl WorseningSignal {
    /// The signal's word, one part of its question's key.
    #[must_use]
    pub const fn word(&self) -> &'static str {
        match self {
            Self::EditCostClimbing { .. } => "edit_cost_climbing",
            Self::RejectionRun { .. } => "rejection_run",
            Self::ReliabilityFloor { .. } => "reliability_floor",
        }
    }
}

/// How a person settled one piece of work, as the outcomes of a subject hold it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Settled {
    Untouched,
    Amended,
    Rejected,
}

/// One outcome of a subject in one place: when, its piece of work, how it was settled, and the project it counts in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectOutcome<Project> {
    pub at: u64,
    pub receipt: String,
    pub settled: Settled,
    pub project: Option<Project>,
}

/// Why a check reads nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRefusal {
    /// More outcomes than [`MAX_OUTCOMES_IN_ONE_CHECK`].
    TooManyOutcomes,
}

/// Whether the edit cost climbs: the mean now is above the mean before by more than the spread it held before. No
/// slope is fitted.
#[must_use]
pub fn edit_cost_climbs(previous_mean: f64, previous_spread: f64, current_mean: f64) -> bool {
    current_mean - previous_mean > previous_spread
}

/// The run of rejections the outcome `trigger` closes, as `(length, newest)`, or `None`: only the trigger's own
/// project counts (two projects' rejections in one place are two runs, FIX 11627); the outcomes in order of
/// `(at, receipt)`; the newest ones rejected in a row, at least `in_a_row` of them (at least 1); and the trigger
/// inside the run (a check prompted by an outcome outside it says nothing new). An untouched or amended outcome ends
/// a run.
///
/// # Errors
///
/// [`CheckRefusal::TooManyOutcomes`].
pub fn rejection_run<Project: Eq>(
    mut outcomes: Vec<SubjectOutcome<Project>>,
    trigger: &str,
    in_a_row: i64,
) -> Result<Option<(u32, String)>, CheckRefusal> {
    if outcomes.len() > MAX_OUTCOMES_IN_ONE_CHECK {
        return Err(CheckRefusal::TooManyOutcomes);
    }
    let Some(project) = outcomes.iter().position(|o| o.receipt == trigger).map(|i| outcomes.swap_remove(i)) else {
        return Ok(None);
    };
    outcomes.retain(|o| o.project == project.project);
    outcomes.push(project);
    outcomes.sort_by(|a, b| (a.at, &a.receipt).cmp(&(b.at, &b.receipt)));
    let run: Vec<&SubjectOutcome<Project>> =
        outcomes.iter().rev().take_while(|o| o.settled == Settled::Rejected).collect();
    let Some(newest) = run.first() else {
        return Ok(None);
    };
    let needed = usize::try_from(in_a_row.max(1)).unwrap_or(usize::MAX);
    if run.len() < needed || !run.iter().any(|o| o.receipt == trigger) {
        return Ok(None);
    }
    Ok(Some((u32::try_from(run.len()).unwrap_or(u32::MAX), newest.receipt.clone())))
}

/// The newest change of a keyed value across pieces of work in order (a skill's version, an executor): the piece
/// where it differs from what the piece before held under the same key, as `(piece, before, after, at)`.
#[must_use]
pub fn recent_change<'a, I>(pieces: I) -> Option<(String, String, String, u64)>
where
    I: IntoIterator<Item = (&'a str, u64, Option<(String, String)>)>,
{
    let mut held: BTreeMap<String, String> = BTreeMap::new();
    let mut change = None;
    for (piece, at, value) in pieces {
        let Some((key, now)) = value else { continue };
        if let Some(before) = held.get(&key)
            && *before != now
        {
            change = Some((piece.to_owned(), before.clone(), now.clone(), at));
        }
        held.insert(key, now);
    }
    change
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(at: u64, receipt: &str, settled: Settled, project: Option<u8>) -> SubjectOutcome<u8> {
        SubjectOutcome { at, receipt: receipt.into(), settled, project }
    }

    /// FIX 7825: three rejections in a row make one triage question; an amended one ends the run.
    #[test]
    fn fix_7825_three_rejections_in_a_row_make_a_run_and_an_amendment_ends_it() {
        let outcomes = vec![
            out(1, "a", Settled::Rejected, None),
            out(2, "b", Settled::Amended, None),
            out(3, "c", Settled::Rejected, None),
            out(4, "d", Settled::Rejected, None),
            out(5, "e", Settled::Rejected, None),
        ];
        assert_eq!(rejection_run(outcomes.clone(), "e", 3), Ok(Some((3, "e".into()))));
        assert_eq!(rejection_run(outcomes.clone(), "e", 4), Ok(None));
        assert_eq!(rejection_run(outcomes.clone(), "a", 1), Ok(None), "the trigger is outside the run");
        assert_eq!(rejection_run(outcomes, "zz", 3), Ok(None));
    }

    /// FIX 11627: two projects' rejections in one place are two runs.
    #[test]
    fn fix_11627_a_run_counts_only_the_triggers_own_project() {
        let outcomes = vec![
            out(1, "a", Settled::Rejected, Some(1)),
            out(2, "b", Settled::Rejected, Some(2)),
            out(3, "c", Settled::Rejected, Some(1)),
        ];
        assert_eq!(rejection_run(outcomes.clone(), "c", 3), Ok(None));
        assert_eq!(rejection_run(outcomes, "c", 2), Ok(Some((2, "c".into()))));
    }

    #[test]
    fn a_climb_beats_the_spread_and_the_newest_change_is_found() {
        assert!(edit_cost_climbs(0.2, 0.1, 0.31));
        assert!(!edit_cost_climbs(0.2, 0.1, 0.3));
        let v = |k: &str, x: &str| Some((k.to_owned(), x.to_owned()));
        let change = recent_change([("p1", 1, v("s", "s@1")), ("p2", 2, None), ("p3", 3, v("s", "s@2")), ("p4", 4, v("s", "s@2"))]);
        assert_eq!(change, Some(("p3".into(), "s@1".into(), "s@2".into(), 3)));
        assert_eq!(WorseningSignal::RejectionRun { length: 3, newest: "e".into() }.word(), "rejection_run");
    }
}
