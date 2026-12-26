//! Start asks one retrieval question. The probability throughout is P(yes).
use crate::{
    fit,
    forms::{AcceptanceAtCut, Knot, Measures},
    values::{AnswerContract, DecisionAnswer, DecisionClass, DecisionQuestion, Rung, StopCause},
    walk::{self, AbstainWhy, Policy, Reader, Walked},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const NAME: &str = "start.bears";
pub const REVISION: u32 = 1;

pub fn decide(
    enabled: bool,
    list: &[Rung],
    policy: &Policy,
    reader: &mut dyn Reader,
) -> Option<Walked> {
    if !enabled {
        return None;
    }
    let question = DecisionQuestion {
        name: NAME.into(),
        version: REVISION,
        text: "Does this line bear on this turn?".into(),
        class: DecisionClass::Retrieval,
        contract: AnswerContract::Noul,
        accept_type: false,
    };
    let mut decision = walk::walk(list, &question, policy, reader);
    // Even a reversible walk may have retained a first answer at the deadline.
    if decision.answered.is_some()
        && (decision.stop != StopCause::Done
            || !matches!(decision.answer, DecisionAnswer::Noul(_))
            || !matches!(decision.chance_permille, Some(0..=1000)))
    {
        decision.abstained = Some(if decision.stop == StopCause::Deadline {
            AbstainWhy::Late
        } else {
            AbstainWhy::RungRefused
        });
        decision.answer = DecisionAnswer::Abstain;
        decision.answered = None;
        decision.chance_permille = None;
    }
    Some(decision)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Tier {
    Title,
    Snippet,
    Whole,
}
use Tier::*;

pub fn tier(base: Tier, p: Option<u16>, cuts: Option<(u16, u16)>, in_band: bool) -> Tier {
    let (Some(p @ 0..=1000), Some((low, high))) = (p, cuts) else {
        return base;
    };
    if low >= high || high > 1000 {
        return base;
    }
    let target = if p < low {
        Title
    } else if p < high {
        Snippet
    } else {
        Whole
    };
    if in_band && matches!((base, target), (Title, Whole) | (Whole, Title)) {
        Snippet
    } else {
        target
    }
}

/// One row per independent case. Equal chances for different cases still count.
pub fn learn(cases: &[(u16, Option<Tier>)], min_cases: usize) -> Option<(u16, u16)> {
    let mut histogram = BTreeMap::new();
    let mut total = [0usize; 3];
    for &(p, label) in cases {
        if let Some(want) = label
            && p <= 1000
        {
            histogram.entry(p).or_insert([0usize; 3])[want as usize] += 1;
            total[want as usize] += 1;
        }
    }
    if total.contains(&0) || total.iter().sum::<usize>() < min_cases {
        return None;
    }
    // At each observed boundary keep the counts strictly below it. Skipping
    // the first value as low and using only later highs fills all buckets.
    let mut below = [0; 3];
    let mut boundaries = Vec::new();
    for (p, counts) in histogram {
        boundaries.push((p, below));
        for i in 0..3 {
            below[i] += counts[i];
        }
    }
    let mut best = None;
    for (i, &(low, a)) in boundaries.iter().enumerate().skip(1) {
        for &(high, b) in &boundaries[i + 1..] {
            let middle = b[0] - a[0] + (b[2] - a[2]);
            let top = 2 * (total[0] - b[0]) + (total[1] - b[1]);
            let error = a[1] + 2 * a[2] + middle + top;
            let over = total[0] - a[0] + (total[1] - b[1]);
            let key = (error, over, low, high);
            if best.is_none_or(|old| key < old) {
                best = Some(key);
            }
        }
    }
    best.map(|(_, _, low, high)| (low, high))
}

/// A route includes the endpoint revision, not just the role that selected it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Group {
    pub question: String,
    pub revision: u32,
    pub policy: u32,
    pub route: String,
    pub provider: String,
    pub model: String,
    pub version: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Label {
    pub bears: bool,
    pub sufficient: Tier,
    pub essential: bool,
    pub weight_permille: u16,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Service {
    pub cost: u64,
    pub delay_ms: u64,
    pub timeout: bool,
    pub unauthorized: bool,
}

/// Input in post-blend order within a turn. Both arms have exactly these
/// candidates, count gates and byte allowance (after reserving state).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Case {
    pub group: Group,
    pub at: u64,
    pub session: String,
    pub turn: String,
    pub fact: String,
    pub answer_id: String,
    pub label: Option<Label>,
    pub raw: Option<u16>,
    pub answer: Option<bool>,
    pub in_band: bool,
    pub base: Tier,
    pub admitted: bool,
    pub sizes: [Option<usize>; 3],
    pub budget: usize,
    pub baseline: Service,
    pub trial: Service,
}

impl Case {
    fn measured(&self) -> Option<u16> {
        self.raw.filter(|&p| {
            p <= 1000 && self.answer.is_some() && !self.trial.timeout && !self.trial.unauthorized
        })
    }
}

/// These dates are fixed before looking at labels. A later occurrence may
/// be dropped, but cannot move an earlier session into a different window.
#[derive(Clone, Copy, Debug)]
pub struct Windows {
    pub calibration_from: u64,
    pub blind_from: u64,
}

#[derive(Default)]
pub struct Split<'a> {
    pub train: Vec<&'a Case>,
    pub calibration: Vec<&'a Case>,
    pub blind: Vec<&'a Case>,
}

pub fn split(cases: &[Case], windows: Windows) -> BTreeMap<Group, Split<'_>> {
    let mut rows: Vec<_> = cases.iter().collect();
    rows.sort_by_key(|c| (c.at, &c.turn));
    let components = clusters(&rows, true);
    let mut sides = BTreeMap::new();
    let mut groups = BTreeMap::new();
    for (c, cluster) in rows.into_iter().zip(components) {
        let group = groups.entry(c.group.clone()).or_insert_with(Split::default);
        let side = if c.at < windows.calibration_from {
            0
        } else if c.at < windows.blind_from {
            1
        } else {
            2
        };
        if *sides.entry(cluster).or_insert(side) != side
            || c.session.is_empty()
            || c.turn.is_empty()
            || c.fact.is_empty()
            || c.answer_id.is_empty()
        {
            continue;
        }
        match side {
            0 => group.train.push(c),
            1 => group.calibration.push(c),
            _ => group.blind.push(c),
        }
    }
    groups
}

// Transitive closure matters: a dropped answer can itself name another fact.
fn clusters(rows: &[&Case], sessions: bool) -> Vec<usize> {
    fn root(parents: &mut [usize], mut i: usize) -> usize {
        while i != parents[i] {
            parents[i] = parents[parents[i]];
            i = parents[i];
        }
        i
    }
    let mut parents: Vec<_> = (0..rows.len()).collect();
    let mut first = BTreeMap::new();
    for (i, c) in rows.iter().enumerate() {
        for (kind, key) in [
            (0, &c.fact),
            (0, &c.answer_id),
            (1, &c.session),
            (2, &c.turn),
        ] {
            if key.is_empty() || (kind > 0 && !sessions) {
                continue;
            }
            let j = *first.entry((kind, key)).or_insert(i);
            let a = root(&mut parents, i);
            let b = root(&mut parents, j);
            parents[a.max(b)] = a.min(b);
        }
    }
    (0..rows.len()).map(|i| root(&mut parents, i)).collect()
}

// Labels, unlike replay candidates, vote once per connected component.
fn independent<'a>(rows: &[&'a Case]) -> Vec<(&'a Case, Label, u16)> {
    let mut seen = BTreeSet::new();
    let mut votes = Vec::new();
    for (&c, cluster) in rows.iter().zip(clusters(rows, false)) {
        let (Some(label), Some(p)) = (c.label, c.measured()) else {
            continue;
        };
        if label.weight_permille > 0 && seen.insert(cluster) {
            votes.push((c, label, p));
        }
    }
    votes
}

type Vote<'a> = (&'a Case, Label, u16);
fn points(votes: &[Vote<'_>]) -> Vec<fit::Point> {
    votes
        .iter()
        .map(|(_, l, p)| {
            (
                f64::from(*p) / 1000.,
                l.bears,
                f64::from(l.weight_permille) / 1000.,
            )
        })
        .collect()
}

#[derive(Debug)]
pub struct Calibration {
    pub cases: usize,
    pub raw: Option<Measures>,
    pub fitted: Option<Measures>,
    pub acceptance: Vec<AcceptanceAtCut>,
    pub supported: bool,
}

fn check(votes: &[Vote<'_>], knots: &[Knot], minimum: usize) -> Calibration {
    let raw = points(votes);
    let fitted: Vec<_> = raw
        .iter()
        .map(|&(p, y, w)| (fit::apply(knots, p), y, w))
        .collect();
    let judged: Vec<_> = votes
        .iter()
        .zip(&fitted)
        .map(|((case, _, _), &(p, y, w))| fit::Judged {
            confidence: case.answer.map(|yes| if yes { p } else { 1. - p }),
            right: case.answer == Some(y),
            weight: w,
        })
        .collect();
    let supported = votes.len() >= minimum
        && [Title, Snippet, Whole]
            .iter()
            .all(|t| votes.iter().any(|(_, l, _)| l.sufficient == *t))
        && [false, true].iter().all(|y| {
            votes.iter().any(|(_, l, _)| l.bears == *y)
                && votes.iter().any(|(c, _, _)| c.answer == Some(*y))
        });
    Calibration {
        cases: votes.len(),
        raw: fit::calibration(raw),
        fitted: fit::calibration(fitted),
        acceptance: fit::acceptance(knots, &judged),
        supported,
    }
}

#[derive(Debug, Default, Clone)]
pub struct Metrics {
    pub correct: usize,
    pub labelled: usize,
    pub omitted_essential: usize,
    pub cost: u128,
    pub latency_p95_ms: u64,
    pub bytes: Vec<usize>,
    pub abstentions: usize,
    pub timeouts: usize,
    pub unauthorized: usize,
}
impl Metrics {
    pub fn accuracy(&self) -> Option<f64> {
        (self.labelled > 0).then(|| self.correct as f64 / self.labelled as f64)
    }
}

fn replay(rows: &[&Case], model: Option<&Model>) -> Metrics {
    let mut result = Metrics::default();
    let mut turns = BTreeMap::new();
    for &c in rows {
        let (remaining, delay) = turns.entry(&c.turn).or_insert((c.budget, 0u64));
        let service = if model.is_some() { c.trial } else { c.baseline };
        *delay = delay.saturating_add(service.delay_ms);
        result.cost += u128::from(service.cost);
        result.timeouts += usize::from(service.timeout);
        result.unauthorized += usize::from(service.unauthorized);
        let raw = c.measured();
        result.abstentions += usize::from(model.is_some() && raw.is_none());
        let target = model.map_or(c.base, |m| {
            tier(c.base, raw.map(|p| m.apply(p)), Some(m.cuts), c.in_band)
        });
        let shown = [Whole, Snippet, Title].into_iter().find(|&t| {
            c.admitted
                && !service.unauthorized
                && t <= target
                && (t == target || (model.is_some() && raw.is_some()))
                && c.sizes[t as usize].is_some_and(|n| n <= *remaining)
        });
        let size = shown.and_then(|t| c.sizes[t as usize]).unwrap_or(0);
        *remaining -= size;
        result.bytes.push(size);
        if let Some(l) = c.label.filter(|l| l.weight_permille > 0) {
            result.labelled += 1;
            result.correct += usize::from(shown == Some(l.sufficient));
            result.omitted_essential += usize::from(l.essential && shown < Some(l.sufficient));
        }
    }
    result.bytes.sort_unstable();
    let mut times: Vec<_> = turns.into_values().map(|(_, delay)| delay).collect();
    times.sort_unstable();
    if !times.is_empty() {
        result.latency_p95_ms = times[(95 * times.len()).div_ceil(100) - 1];
    }
    result
}

#[derive(Clone, Debug, Serialize)]
struct Model {
    knots: Vec<Knot>,
    cuts: (u16, u16),
}
impl Model {
    fn apply(&self, p: u16) -> u16 {
        fit::apply_permille(&self.knots, p)
    }
}

#[derive(Debug)]
pub struct Report {
    pub group: Group,
    pub train_cases: usize,
    pub calibration: Calibration,
    pub blind: Calibration,
    pub cuts: Option<(u16, u16)>,
    pub baseline: Metrics,
    pub trial: Metrics,
    pub authorization_failures: usize,
}

/// Compare absolute counts on the very same blind set. Never average away
/// a regression in a smaller group.
pub fn recommend(reports: &[Report]) -> bool {
    let mut better = false;
    for r in reports {
        let (a, b) = (&r.baseline, &r.trial);
        if r.cuts.is_none()
            || r.authorization_failures > 0
            || a.unauthorized + b.unauthorized > 0
            || a.labelled == 0
            || a.labelled != b.labelled
            || b.correct < a.correct
            || b.omitted_essential > a.omitted_essential
            || b.cost > a.cost
            || b.timeouts > a.timeouts
        {
            return false;
        }
        for check in [&r.calibration, &r.blind] {
            let (Some(raw), Some(fitted)) = (check.raw, check.fitted) else {
                return false;
            };
            if !check.supported
                || fitted.brier_score > raw.brier_score
                || fitted.calibration_error > raw.calibration_error
                || !check.acceptance.iter().any(|a| a.accepted > 0)
            {
                return false;
            }
        }
        better |=
            b.correct > a.correct || b.omitted_essential < a.omitted_essential || b.cost < a.cost;
    }
    better
}

/// There is no decoder or public constructor for a promoted map. A setting
/// can select a checked revision; it cannot assert that the checks passed.
#[derive(Debug, Serialize)]
pub struct Accepted {
    models: BTreeMap<Group, Model>,
    minimum: usize,
    calibration_from: u64,
    blind_from: u64,
}
impl Accepted {
    pub fn predict(&self, group: &Group, minimum: usize, p: u16) -> Option<(u16, (u16, u16))> {
        let model = self.models.get(group)?;
        (self.minimum >= minimum && p <= 1000).then(|| (model.apply(p), model.cuts))
    }
}

pub fn evaluate(
    cases: &[Case],
    windows: Windows,
    minimum: usize,
) -> (Vec<Report>, Option<Accepted>) {
    let mut reports = Vec::new();
    let mut models = BTreeMap::new();
    for (group, s) in split(cases, windows) {
        let train = independent(&s.train);
        let knots = fit::isotonic(&points(&train));
        let calibration = independent(&s.calibration);
        let cuts = (train.len() >= fit::MIN_FIT_PAIRS && !knots.is_empty())
            .then(|| {
                learn(
                    &calibration
                        .iter()
                        .map(|(_, label, p)| {
                            (fit::apply_permille(&knots, *p), Some(label.sufficient))
                        })
                        .collect::<Vec<_>>(),
                    minimum,
                )
            })
            .flatten();
        let model = cuts.map(|cuts| Model {
            knots: knots.clone(),
            cuts,
        });
        let blind = independent(&s.blind);
        let authorization_failures = s
            .train
            .iter()
            .chain(&s.calibration)
            .chain(&s.blind)
            .filter(|c| c.trial.unauthorized || c.baseline.unauthorized)
            .count();
        reports.push(Report {
            group: group.clone(),
            train_cases: train.len(),
            calibration: check(&calibration, &knots, minimum),
            blind: check(&blind, &knots, minimum),
            cuts,
            baseline: replay(&s.blind, None),
            trial: replay(&s.blind, model.as_ref()),
            authorization_failures,
        });
        if let Some(model) = model {
            models.insert(group, model);
        }
    }
    let accepted = recommend(&reports).then_some(Accepted {
        models,
        minimum,
        calibration_from: windows.calibration_from,
        blind_from: windows.blind_from,
    });
    (reports, accepted)
}
