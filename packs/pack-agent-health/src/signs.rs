//! The closed-form signs, pure: each is a join over a try's calls and record and calls no model (ported from
//! `agent_health/call_loop.rs`, `run_loop.rs`, `check_repeat.rs`, `duplicate.rs`, `detectors.rs`, `silence.rs`). What they read (the Gate's receipts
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
    /// A call that waits (on tasks, on orders): a repeated wait is a wait, not a loop (old `run_loop.rs`).
    pub waits: bool,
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
        .filter(|run| run.len() as i64 >= repeats && !run[0].waits)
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

/// One action a try ran, by the digest of its captured inputs (a call whose inputs were not captured is never equal
/// to another, so it is not listed), and when the try first ran it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ran {
    pub at: u64,
    pub try_id: Id,
    pub action: Id,
}

/// What a try's team says of a repeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Team {
    /// The team could not be told: it may have planned it.
    CannotTell,
    /// No team.
    Alone,
    /// A team, and whether its pattern runs members on the same work by design (a committee, a vote, a market).
    In { team: Id, plans_redundancy: bool },
}

/// What a second try repeating a first one's action was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    PlannedCheck,
    Redundant,
    Unknown,
}

/// The pairs `(first, second, what)`: for each action, every try that ran it after the first one to run it (ordered
/// by when, then by the try), each pair once (old `digest_duplicates` and `kind`).
pub fn repeats(ran: &[Ran], team: impl Fn(Id) -> Team) -> Vec<(Id, Id, Repeat)> {
    let mut by_action: std::collections::BTreeMap<Id, Vec<Ran>> = std::collections::BTreeMap::new();
    for r in ran {
        by_action.entry(r.action).or_default().push(*r);
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for mut runs in by_action.into_values().filter(|runs| runs.len() > 1) {
        runs.sort_unstable();
        let first = runs[0].try_id;
        for second in runs[1..].iter().map(|r| r.try_id).filter(|&s| s != first) {
            if !seen.insert((first, second)) {
                continue;
            }
            let what = match (team(first), team(second)) {
                (Team::CannotTell, _) | (_, Team::CannotTell) => Repeat::Unknown,
                (Team::In { team: a, plans_redundancy: true }, Team::In { team: b, .. }) if a == b => Repeat::PlannedCheck,
                _ => Repeat::Redundant,
            };
            out.push((first, second, what));
        }
    }
    out
}

/// `duplicate_work`: a try that redundantly repeated others' actions, with the tries it repeated, unless it was cheap
/// (it spent under `min_cost`, when that is more than 0 and its spend is known).
pub fn duplicates(pairs: &[(Id, Id, Repeat)], spent: impl Fn(Id) -> Option<u64>, min_cost: i64) -> Vec<Found> {
    let mut repeated: std::collections::BTreeMap<Id, Vec<Id>> = std::collections::BTreeMap::new();
    for &(first, second, what) in pairs {
        if what == Repeat::Redundant {
            repeated.entry(second).or_default().push(first);
        }
    }
    repeated
        .into_iter()
        .filter(|(second, _)| !(min_cost > 0 && spent(*second).is_some_and(|s| (s as i64) < min_cost)))
        .map(|(second, firsts)| Found { measured: firsts.len() as i64, evidence: std::iter::once(second).chain(firsts).collect(), results_changed: false, all_refused: false })
        .collect()
}

/// One attempt to work on a task, not an inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskStart {
    pub task: Id,
    pub receipt: Id,
    /// The (task, Done result) proved still closing at this start, not at review time.
    pub standing_done: Option<(Id, Id)>,
}

/// `(task, Done result, start receipt)` in order of the first qualifying start per receipt.
pub fn after_done(starts: &[TaskStart]) -> Vec<(Id, Id, Id)> {
    let mut seen = std::collections::BTreeSet::new();
    starts
        .iter()
        .filter_map(|start| {
            let (task, result) = start.standing_done?;
            let receipt = start.receipt;
            (task == start.task && seen.insert(receipt)).then_some((task, result, receipt))
        })
        .collect()
}
