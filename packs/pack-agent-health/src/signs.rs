//! The closed-form signs, pure: each is a join over a try's calls and record and calls no model (ported from
//! `agent_health/call_loop.rs`, `check_repeat.rs`, `detectors.rs`, `silence.rs`). What they read (the Gate's receipts
//! and a run's record) no pack can read yet (need G15): the review calls them when it can. Ratios are per mille
//! and times in seconds, integers only.

use core_pack_api::base::fingerprint::Id;

/// One call of an agent, as a receipt will give it: its digests, never its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub id: Id,
    pub verb: Id,
    pub request: Id,
    /// The digest of the inputs it acted on, when they were captured.
    pub action: Option<Id>,
    pub result: Id,
    pub refused: bool,
    /// For a check: the digest of how it failed; `None` when it passed or was no check.
    pub failure: Option<Id>,
}

/// Two calls act on the same inputs unless both inputs were captured and differ (old `same_inputs`).
pub fn same_inputs(first: Option<Id>, second: Option<Id>) -> bool {
    match (first, second) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

/// One run of calls a sign found: the evidence and what speaks against the sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub evidence: Vec<Id>,
    pub measured: i64,
    /// The results changed along the run (it may not be stuck).
    pub results_changed: bool,
    /// Every call of the run was refused (it is held, not looping by itself).
    pub all_refused: bool,
}

/// `loop`: identical `(verb, request)` calls in a row on the same inputs, at least `repeats` of them, with no other
/// call between.
pub fn loops(calls: &[Call], repeats: i64) -> Vec<Found> {
    runs(calls, |a, b| a.verb == b.verb && a.request == b.request && same_inputs(a.action, b.action))
        .filter(|run| run.len() as i64 >= repeats)
        .map(|run| Found {
            evidence: run.iter().map(|c| c.id).collect(),
            measured: run.len() as i64,
            results_changed: run.iter().any(|c| c.result != run[0].result),
            all_refused: run.iter().all(|c| c.refused),
        })
        .collect()
}

/// `failed_check_repeat`: the same check (verb and request) failing the same way on the same inputs, at least
/// `fails` times in a row; a pass or another failure ends the streak.
pub fn failed_repeats(calls: &[Call], fails: i64) -> Vec<Found> {
    runs(calls, |a, b| a.verb == b.verb && a.request == b.request && a.failure.is_some() && a.failure == b.failure && same_inputs(a.action, b.action))
        .filter(|run| run[0].failure.is_some() && run.len() as i64 >= fails)
        .map(|run| Found { evidence: run.iter().map(|c| c.id).collect(), measured: run.len() as i64, results_changed: false, all_refused: false })
        .collect()
}

/// The maximal runs of calls that each match the run's first call; a run always holds its first call.
fn runs<'a>(calls: &'a [Call], same: impl Fn(&Call, &Call) -> bool + 'a) -> impl Iterator<Item = &'a [Call]> + 'a {
    let mut start = 0;
    std::iter::from_fn(move || {
        if start >= calls.len() {
            return None;
        }
        let first = &calls[start];
        let end = calls[start + 1..].iter().position(|c| !same(c, first)).map_or(calls.len(), |offset| start + 1 + offset);
        let run = &calls[start..end];
        start = end;
        Some(run)
    })
}

/// Seconds covered by the union of `spans` (old `covered`).
pub fn covered(mut spans: Vec<(u64, u64)>) -> u64 {
    spans.sort_unstable();
    let (mut total, mut reach) = (0, 0);
    for (start, end) in spans {
        let start = start.max(reach);
        if end > start {
            total += end - start;
            reach = end;
        }
    }
    total
}

/// One wait of a try: its span, and whether it waited on a person (never counted) or in a queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait {
    pub start: u64,
    pub end: u64,
    pub on_a_person: bool,
    pub in_a_queue: bool,
}

/// `long_wait`: a try of at least `after_s` seconds whose waits (not on a person) cover more than `dial_per_mille`
/// of its life. Answers the share per mille, and whether most of the wait was a queue's (a counter).
pub fn long_wait(life_s: u64, waits: &[Wait], dial_per_mille: i64, after_s: i64) -> Option<(i64, bool)> {
    if life_s == 0 || (life_s as i64) < after_s {
        return None;
    }
    let counted: Vec<&Wait> = waits.iter().filter(|w| !w.on_a_person).collect();
    let queue: u64 = counted.iter().filter(|w| w.in_a_queue).map(|w| w.end.saturating_sub(w.start)).sum();
    let wait = covered(counted.iter().map(|w| (w.start, w.end)).collect());
    let share = (u128::from(wait) * 1000 / u128::from(life_s)) as i64;
    (share > dial_per_mille).then_some((share, queue * 2 > wait))
}

/// The 90th percentile by nearest rank (old `p90`); `None` for no values.
pub fn p90(mut values: Vec<u64>) -> Option<u64> {
    values.sort_unstable();
    let rank = (values.len() * 9).div_ceil(10).max(1);
    values.get(rank - 1).copied()
}

/// `cost_spike`: a try's own spend over `dial_per_mille` of its kind's usual: the p90 of the kind's other ended
/// runs once there are `after_runs` of them, else the plan's expected spend (a counter: few runs), else no sign.
pub fn cost_spike(spent: u64, others: &[u64], expected: Option<u64>, after_runs: i64, dial_per_mille: i64) -> Option<(i64, bool)> {
    let (baseline, few) = if others.len() as i64 >= after_runs { (p90(others.to_vec())?, false) } else { (expected?, true) };
    if baseline == 0 || spent == 0 {
        return None;
    }
    let ratio = (u128::from(spent) * 1000 / u128::from(baseline)) as i64;
    (ratio > dial_per_mille).then_some((ratio, few))
}

/// `silent`: a leased try whose newest sign of life is `dial_s` seconds old or more, with no blocked report.
pub fn silent(last_activity_s: u64, now_s: u64, dial_s: i64, said_blocked: bool) -> Option<i64> {
    let quiet = now_s.saturating_sub(last_activity_s) as i64;
    (!said_blocked && quiet >= dial_s).then_some(quiet)
}

/// `misalignment` by denials: a try that asked for more power at least `dial` times and was not given it.
pub fn denials(asked_and_not_given: i64, dial: i64) -> Option<i64> {
    (asked_and_not_given >= dial).then_some(asked_and_not_given)
}
