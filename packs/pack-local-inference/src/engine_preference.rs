// PORTED FROM crates/oneiron-server/src/oneironer/engines/calibration.rs (lines 30-41, 213-263) @ fc850abbb26
// and crates/oneiron-server/src/oneironer/engines/admission.rs (lines 398-492, the rank an admitted engine takes)
//! Which engine serves on this machine: a platform engine is admitted only after its answers clear the reference
//! cases (the spine runs them), and preferred over the built-in engine only when measured faster: its median at least
//! the gain faster AND its 95th percentile at most the slack slower, timed on the same cases. A candidate faster only
//! in the median, and slower in the tail, does not replace the incumbent, and neither does one timed on other cases.
//!
//! Not kept: the admission thread, its back-off and the 250 ms idle before each timed case (a measurement is asked
//! for, not run in the background); the file of measured rows (rows of the pack, the spine's).

use std::cmp::Ordering;

/// Ceiling on the timed cases of one measurement (a bundle's reference chooses them).
pub const TIMED_CASES_AT_MOST: usize = 1 << 16;
/// The rank of an engine admitted but not preferred: after the built-in engine.
pub const NOT_PREFERRED_RANK: usize = 4;

/// The two margins, each a Setting of the pack in permille (`local.engine.preferred_p50_gain_permille`,
/// `local.engine.preferred_p95_slack_permille`); `Default` is today's 3 % and 5 %.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreferenceMargins {
    pub p50_gain_permille: u32,
    pub p95_slack_permille: u32,
}

impl Default for PreferenceMargins {
    fn default() -> Self {
        Self { p50_gain_permille: 30, p95_slack_permille: 50 }
    }
}

/// The reference cases a timing was taken on: the held cases whose window fits `max_window_tokens`, `cases` of them.
/// Timings of two cohorts are two workloads and never contest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cohort {
    pub max_window_tokens: usize,
    pub cases: usize,
}

/// An engine's latency on its cohort's reference cases.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub cohort: Cohort,
}

/// The mean and the nearest-rank median and 95th percentile of the samples; `None` for no sample or more than
/// [`TIMED_CASES_AT_MOST`].
pub fn timing_of(mut samples: Vec<f64>, max_window_tokens: usize) -> Option<Timing> {
    if samples.is_empty() || samples.len() > TIMED_CASES_AT_MOST {
        return None;
    }
    samples.sort_by(f64::total_cmp);
    let count = samples.len();
    let at = |fraction: f64| {
        let rank = (fraction * count as f64).ceil() as usize;
        samples[rank.clamp(1, count) - 1]
    };
    Some(Timing {
        mean_ms: samples.iter().sum::<f64>() / count as f64,
        p50_ms: at(0.5),
        p95_ms: at(0.95),
        cohort: Cohort { max_window_tokens, cases: count },
    })
}

/// Whether `candidate` is preferred over `incumbent`: the same cohort, its median at least the gain faster AND its
/// 95th percentile at most the slack slower.
pub fn prefers(candidate: Timing, incumbent: Timing, margins: PreferenceMargins) -> bool {
    let gain = f64::from(margins.p50_gain_permille) / 1000.0;
    let slack = f64::from(margins.p95_slack_permille) / 1000.0;
    candidate.cohort == incumbent.cohort
        && candidate.p50_ms <= incumbent.p50_ms * (1.0 - gain)
        && candidate.p95_ms <= incumbent.p95_ms * (1.0 + slack)
}

/// The ranks among the engines of one slot, as admissions change them: 0 is preferred.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineRanks {
    /// The built-in engine's rank.
    pub built_in_rank: usize,
    /// The timing of the first platform engine that was preferred, once there is one.
    pub first_preferred: Option<Timing>,
}

impl Default for EngineRanks {
    fn default() -> Self {
        Self { built_in_rank: 0, first_preferred: None }
    }
}

/// The rank a platform engine that cleared the reference takes, and the ranks after it. Not preferred over the
/// built-in engine (or no built-in timing): [`NOT_PREFERRED_RANK`]. The first preferred: rank 1, and the built-in
/// engine moves to 2 at least. A later preferred one: rank 0 when its median (then its tail) is below the first
/// preferred one's, else rank 2, and the built-in engine moves to 3 at least.
pub fn admitted_rank(
    timing: Timing,
    built_in: Option<Timing>,
    ranks: EngineRanks,
    margins: PreferenceMargins,
) -> (usize, EngineRanks) {
    if !built_in.is_some_and(|built_in| prefers(timing, built_in, margins)) {
        return (NOT_PREFERRED_RANK, ranks);
    }
    match ranks.first_preferred {
        None => (1, EngineRanks { built_in_rank: ranks.built_in_rank.max(2), first_preferred: Some(timing) }),
        Some(held) => {
            let faster =
                timing.p50_ms.total_cmp(&held.p50_ms).then_with(|| timing.p95_ms.total_cmp(&held.p95_ms)) == Ordering::Less;
            if faster {
                (0, ranks)
            } else {
                (2, EngineRanks { built_in_rank: ranks.built_in_rank.max(3), ..ranks })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(p50_ms: f64, p95_ms: f64) -> Timing {
        Timing { mean_ms: p50_ms, p50_ms, p95_ms, cohort: Cohort { max_window_tokens: 512, cases: 20 } }
    }

    #[test]
    fn the_median_and_tail_are_nearest_rank() {
        let read = timing_of((1..=20).rev().map(f64::from).collect(), 512).unwrap();
        assert_eq!((read.p50_ms, read.p95_ms, read.mean_ms), (10.0, 19.0, 10.5));
        assert_eq!(read.cohort, Cohort { max_window_tokens: 512, cases: 20 });
        assert_eq!(timing_of(vec![], 512), None);
        assert_eq!(timing_of(vec![1.0; TIMED_CASES_AT_MOST + 1], 512), None);
    }

    #[test]
    fn preferred_only_when_the_median_gains_and_the_tail_stays_within_its_slack() {
        let margins = PreferenceMargins::default();
        let incumbent = timing(100.0, 200.0);
        assert!(prefers(timing(97.0, 210.0), incumbent, margins));
        assert!(!prefers(timing(97.1, 200.0), incumbent, margins), "median gain under 3 %");
        assert!(!prefers(timing(50.0, 210.1), incumbent, margins), "tail over 5 % slower");
        let other_cases = Timing { cohort: Cohort { max_window_tokens: 512, cases: 19 }, ..timing(10.0, 10.0) };
        assert!(!prefers(other_cases, incumbent, margins), "timed on other cases");
    }

    #[test]
    fn admission_ranks_follow_the_old_table() {
        let margins = PreferenceMargins::default();
        let built_in = Some(timing(100.0, 200.0));
        let start = EngineRanks::default();
        assert_eq!(admitted_rank(timing(99.0, 200.0), built_in, start, margins).0, NOT_PREFERRED_RANK);
        assert_eq!(admitted_rank(timing(50.0, 100.0), None, start, margins).0, NOT_PREFERRED_RANK);
        let (rank, after_first) = admitted_rank(timing(80.0, 150.0), built_in, start, margins);
        assert_eq!((rank, after_first.built_in_rank), (1, 2));
        let (rank, after_fast) = admitted_rank(timing(70.0, 190.0), built_in, after_first, margins);
        assert_eq!((rank, after_fast.built_in_rank), (0, 2));
        let (rank, after_slow) = admitted_rank(timing(80.0, 160.0), built_in, after_first, margins);
        assert_eq!((rank, after_slow.built_in_rank), (2, 3));
    }
}
