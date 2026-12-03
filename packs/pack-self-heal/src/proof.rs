// PORTED FROM crates/oneiron/src/self_heal/issue_evidence.rs @ fc850abbb26
//! Proof by clean windows. A repair is proved on evidence, never on silence, elapsed time, approval alone or counts:
//! at least `heal.proof.clean_windows` complete clean windows of fresh runs after the repair took effect, each under
//! the finding's recipe and key at that revision, none sharing a run with the finding's own windows, with another, or
//! with a window an earlier resolution cited, and no positive judgment after the repair. A finding after a repair
//! took effect is a new issue naming the one it recurs after. The job that proves proposes no repair.

use crate::diagnostic::{Refused, ReplayCoordinate};
use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};
use std::collections::{BTreeMap, BTreeSet};

/// The purpose of an observed window's replay hash.
pub const OBSERVED_WINDOW_PURPOSE: Purpose = Purpose::new("heal.proof.window");
/// The purpose of one observed run's replay hash.
pub const OBSERVED_RUN_PURPOSE: Purpose = Purpose::new("heal.proof.run");

/// One run of an observed window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedRun {
    pub run: Id,
    /// The hash of its whole record as the rule read it.
    pub replay: Id,
    pub started_at: u64,
}

/// One complete judgment of a window, clean or not, as a finding's evidence keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowJudgment {
    /// The judgment's own digest (the id of the fact that keeps it).
    pub digest: Id,
    pub positive: bool,
    pub recipe: Id,
    pub recurrence_key: Id,
    /// The revision the window's runs prove they ran under, if they prove one.
    pub revision: Option<String>,
    /// Its runs, oldest first.
    pub runs: Vec<ObservedRun>,
}

/// The runs of a window as observed: each with its record's hash, and the window's coordinate (the hash over every
/// record in order, the last run as the run coordinate).
pub fn observed_window(runs: &[(Id, u64, &[u8])]) -> (Vec<ObservedRun>, ReplayCoordinate) {
    let mut window = Fingerprinter::new(OBSERVED_WINDOW_PURPOSE);
    let observed = runs
        .iter()
        .map(|(run, started_at, bytes)| {
            window.part(bytes);
            ObservedRun {
                run: *run,
                replay: Id::of(OBSERVED_RUN_PURPOSE, &[bytes]),
                started_at: *started_at,
            }
        })
        .collect();
    let coordinate = ReplayCoordinate {
        content_hash: *window.finish().as_bytes(),
        run_ref: runs.last().map(|(run, ..)| run.to_hex()),
        checkpoint_ref: None,
    };
    (observed, coordinate)
}

/// What the finding being proved holds: its own windows' runs, its recipe and its recurrence key.
#[derive(Clone, Copy, Debug)]
pub struct ProvedFinding<'a> {
    pub own_runs: &'a [Id],
    pub recipe: Id,
    pub recurrence_key: Id,
}

/// The judgments that prove the repair at `revision`, as indices into `judgments`, oldest first, with runs from
/// `counts_from` on. Empty while fewer than `needed` (the Setting `heal.proof.clean_windows`), or when a positive
/// judgment has a run from `counts_from` on: the finding recurred. `cited` are the digests of the judgments earlier
/// resolutions cited; their runs are used. Refused when `needed` is below 1.
pub fn clean_windows(
    finding: ProvedFinding<'_>,
    judgments: &[WindowJudgment],
    cited: &[Id],
    revision: &str,
    counts_from: u64,
    needed: i64,
) -> Result<Vec<usize>, Refused> {
    let needed = usize::try_from(needed)
        .ok()
        .filter(|n| *n >= 1)
        .ok_or(Refused("heal.proof.clean_windows must be at least 1"))?;
    let fresh = |j: &WindowJudgment| j.runs.iter().any(|r| r.started_at >= counts_from);
    if judgments.iter().any(|j| j.positive && fresh(j)) {
        return Ok(Vec::new());
    }
    let cited: BTreeSet<Id> = cited.iter().copied().collect();
    let mut used: BTreeSet<Id> = finding.own_runs.iter().copied().collect();
    for judgment in judgments.iter().filter(|j| cited.contains(&j.digest)) {
        used.extend(judgment.runs.iter().map(|r| r.run));
    }
    let mut candidates: Vec<usize> = (0..judgments.len())
        .filter(|i| {
            let j = &judgments[*i];
            !j.positive
                && j.recipe == finding.recipe
                && j.recurrence_key == finding.recurrence_key
                && j.revision.as_deref() == Some(revision)
                && !j.runs.is_empty()
                && j.runs.iter().all(|r| r.started_at >= counts_from)
        })
        .collect();
    candidates.sort_by_key(|i| {
        (
            judgments[*i].runs.first().map(|r| r.started_at),
            judgments[*i].digest,
        )
    });
    let mut clean = Vec::new();
    for i in candidates {
        if judgments[i].runs.iter().any(|r| used.contains(&r.run)) {
            continue;
        }
        used.extend(judgments[i].runs.iter().map(|r| r.run));
        clean.push(i);
    }
    if clean.len() < needed {
        clean.clear();
    }
    Ok(clean)
}

/// The first second whose runs count as fresh: from the repair's own stamp, else from the second after the pass that
/// first proved it, else (a pass that is the first to prove it) from the second after `now`; and always after the
/// finding was raised.
pub fn counts_from(
    stamp: Option<u64>,
    first_proved_at: Option<u64>,
    raised_at: u64,
    now: u64,
) -> u64 {
    let start = stamp
        .or_else(|| first_proved_at.map(|at| at.saturating_add(1)))
        .unwrap_or_else(|| now.saturating_add(1));
    start.max(raised_at.saturating_add(1))
}

/// A person's answer to a proposal: approved or not, its decision's id, when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Review {
    pub proposal: Id,
    pub approved: bool,
    pub decision: Id,
    pub at: u64,
}

/// The latest answer to each proposal, by (time, decision): one pass over the answers.
pub fn latest_reviews(reviews: &[Review]) -> BTreeMap<Id, Review> {
    let mut latest: BTreeMap<Id, Review> = BTreeMap::new();
    for review in reviews {
        let newer = latest
            .get(&review.proposal)
            .is_none_or(|kept| (review.at, review.decision) > (kept.at, kept.decision));
        if newer {
            latest.insert(review.proposal, *review);
        }
    }
    latest
}

/// A proposed resolution: its proposal and the second its windows' runs counted from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposedResolution {
    pub proposal: Id,
    pub counts_from: u64,
}

/// Where the runs of an approved resolution counted from, the earliest if several were approved.
pub fn resolved_from(
    resolutions: &[ProposedResolution],
    latest: &BTreeMap<Id, Review>,
) -> Option<u64> {
    resolutions
        .iter()
        .filter(|r| latest.get(&r.proposal).is_some_and(|v| v.approved))
        .map(|r| r.counts_from)
        .min()
}

/// Open: no resolution approved, and no later finding recurs after it.
pub fn is_open(
    resolutions: &[ProposedResolution],
    latest: &BTreeMap<Id, Review>,
    recurred: bool,
) -> bool {
    resolved_from(resolutions, latest).is_none() && !recurred
}

/// A resolution still waits for its answer: nothing more is proposed while one does.
pub fn resolution_waiting(
    resolutions: &[ProposedResolution],
    latest: &BTreeMap<Id, Review>,
) -> bool {
    resolutions
        .iter()
        .any(|r| !latest.contains_key(&r.proposal))
}

/// An earlier finding under the same key: when it was raised, its id, and the second its approved resolution or
/// proved repair took effect from, if one did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarlierFinding {
    pub raised_at: u64,
    pub finding: Id,
    pub effective_from: Option<u64>,
}

/// The finding a new positive judgment recurs after: of the earlier findings under its key, the latest raised (then
/// the greatest id) whose repair or resolution took effect by the judgment's first run. `None` when none had: a
/// finding before any repair is another finding.
pub fn recurrence_of(judgment_runs: &[ObservedRun], earlier: &[EarlierFinding]) -> Option<Id> {
    let first = judgment_runs.iter().map(|r| r.started_at).min()?;
    earlier
        .iter()
        .filter(|e| e.effective_from.is_some_and(|from| first >= from))
        .max_by_key(|e| (e.raised_at, e.finding))
        .map(|e| e.finding)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("heal.test.proof");

    fn id(n: u64) -> Id {
        Id::of(P, &[&n.to_le_bytes()])
    }

    fn run(n: u64, at: u64) -> ObservedRun {
        ObservedRun {
            run: id(n),
            replay: id(1000 + n),
            started_at: at,
        }
    }

    fn judgment(digest: u64, positive: bool, runs: Vec<ObservedRun>) -> WindowJudgment {
        WindowJudgment {
            digest: id(digest),
            positive,
            recipe: id(50),
            recurrence_key: id(60),
            revision: Some("r2".into()),
            runs,
        }
    }

    fn finding<'a>(own: &'a [Id]) -> ProvedFinding<'a> {
        ProvedFinding {
            own_runs: own,
            recipe: id(50),
            recurrence_key: id(60),
        }
    }

    #[test]
    fn fresh_clean_windows_prove_the_repair_and_stale_or_foreign_ones_do_not() {
        let own = [id(1)];
        let judgments = vec![
            judgment(900, false, vec![run(1, 20)]), // shares the finding's own run
            judgment(901, false, vec![run(2, 9)]),  // stale: before counts_from
            WindowJudgment {
                recipe: id(51),
                ..judgment(902, false, vec![run(3, 20)])
            }, // another recipe
            WindowJudgment {
                revision: Some("r1".into()),
                ..judgment(903, false, vec![run(4, 20)])
            },
            judgment(904, false, vec![run(5, 30)]),
            judgment(905, false, vec![run(6, 25), run(5, 26)]), // shares run 5 with a later-sorted one
            judgment(906, false, vec![]),                       // empty
        ];
        assert_eq!(
            clean_windows(finding(&own), &judgments, &[], "r2", 10, 1).unwrap(),
            vec![5]
        );
        assert_eq!(
            clean_windows(finding(&own), &judgments, &[], "r2", 10, 2).unwrap(),
            Vec::<usize>::new()
        );
        assert_eq!(
            clean_windows(finding(&own), &judgments, &[id(905)], "r2", 10, 1).unwrap(),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn a_positive_judgment_after_the_repair_means_it_recurred() {
        let judgments = vec![
            judgment(1, false, vec![run(2, 20)]),
            judgment(2, true, vec![run(3, 5), run(4, 15)]),
        ];
        assert!(
            clean_windows(finding(&[]), &judgments, &[], "r2", 10, 1)
                .unwrap()
                .is_empty()
        );
        let before = vec![
            judgment(1, false, vec![run(2, 20)]),
            judgment(2, true, vec![run(3, 5)]),
        ];
        assert_eq!(
            clean_windows(finding(&[]), &before, &[], "r2", 10, 1).unwrap(),
            vec![0]
        );
    }

    #[test]
    fn the_count_of_clean_windows_comes_from_its_setting_and_is_at_least_one() {
        let judgments = vec![judgment(1, false, vec![run(2, 20)])];
        assert_eq!(
            clean_windows(finding(&[]), &judgments, &[], "r2", 10, 0),
            Err(Refused("heal.proof.clean_windows must be at least 1"))
        );
    }

    #[test]
    fn runs_count_from_the_stamp_else_after_the_first_proof_else_after_now_and_after_raising() {
        assert_eq!(counts_from(Some(100), Some(50), 10, 7), 100);
        assert_eq!(counts_from(None, Some(50), 10, 7), 51);
        assert_eq!(counts_from(None, None, 10, 70), 71);
        assert_eq!(counts_from(Some(5), None, 10, 70), 11);
    }

    #[test]
    fn the_latest_answer_decides_and_an_unanswered_resolution_waits() {
        let reviews = [
            Review {
                proposal: id(1),
                approved: true,
                decision: id(10),
                at: 5,
            },
            Review {
                proposal: id(1),
                approved: false,
                decision: id(11),
                at: 6,
            },
            Review {
                proposal: id(2),
                approved: true,
                decision: id(12),
                at: 6,
            },
        ];
        let latest = latest_reviews(&reviews);
        assert!(!latest[&id(1)].approved);
        let resolutions = [
            ProposedResolution {
                proposal: id(1),
                counts_from: 3,
            },
            ProposedResolution {
                proposal: id(2),
                counts_from: 9,
            },
        ];
        assert_eq!(resolved_from(&resolutions, &latest), Some(9));
        assert!(!is_open(&resolutions, &latest, false));
        assert!(is_open(&resolutions[..1], &latest, false));
        assert!(!is_open(&resolutions[..1], &latest, true));
        assert!(resolution_waiting(
            &[ProposedResolution {
                proposal: id(3),
                counts_from: 1
            }],
            &latest
        ));
    }

    #[test]
    fn a_finding_recurs_after_the_latest_repaired_one_only() {
        let earlier = [
            EarlierFinding {
                raised_at: 1,
                finding: id(1),
                effective_from: Some(10),
            },
            EarlierFinding {
                raised_at: 2,
                finding: id(2),
                effective_from: Some(40),
            },
            EarlierFinding {
                raised_at: 3,
                finding: id(3),
                effective_from: None,
            },
        ];
        assert_eq!(recurrence_of(&[run(9, 20)], &earlier), Some(id(1)));
        assert_eq!(recurrence_of(&[run(9, 40)], &earlier), Some(id(2)));
        assert_eq!(recurrence_of(&[run(9, 5)], &earlier), None);
        assert_eq!(recurrence_of(&[], &earlier), None);
    }

    #[test]
    fn an_observed_window_names_its_last_run() {
        let (runs, at) = observed_window(&[(id(1), 3, b"one"), (id(2), 4, b"two")]);
        assert_eq!(runs.len(), 2);
        assert_eq!(at.run_ref, Some(id(2).to_hex()));
        assert_ne!(runs[0].replay, runs[1].replay);
    }

    proptest! {
        #[test]
        fn chosen_windows_never_share_a_run_and_are_all_fresh(
            spec in proptest::collection::vec((proptest::collection::vec((0u64..12, 0u64..40), 1..4), any::<bool>()), 0..12),
            from in 0u64..30
        ) {
            let judgments: Vec<_> = spec.iter().enumerate()
                .map(|(i, (runs, positive))| judgment(i as u64, *positive, runs.iter().map(|(n, at)| run(*n, *at)).collect()))
                .collect();
            let chosen = clean_windows(finding(&[]), &judgments, &[], "r2", from, 1).unwrap();
            let mut seen: BTreeSet<Id> = BTreeSet::new();
            for i in chosen {
                prop_assert!(!judgments[i].positive);
                prop_assert!(judgments[i].runs.iter().all(|r| r.started_at >= from));
                let own: BTreeSet<Id> = judgments[i].runs.iter().map(|r| r.run).collect();
                prop_assert!(seen.is_disjoint(&own), "two chosen windows share a run");
                seen.extend(own);
            }
        }
    }
}
