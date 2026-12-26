//! The fit: how a raw chance becomes a fitted chance (PORT of the old
//! `crates/oneiron/src/llm/decision/questions/route_calibration.rs` and its folder: `isotonic.rs`, `metrics.rs`,
//! `split.rs`; `receipt_route.rs` is the route a labelled answer carries).
//!
//! Kept: pairs grouped by their key (question, version, route, model, policy), in the order a group's first pair is
//! read; each group split into a fit half and a check half by source case (pairs that share an answer or a fact are
//! one case; the side is a hash of the question and the case's least row); a weighted pool-adjacent-violators map on
//! the fit half; the raw and fitted calibration and the acceptance at each cut on the check half; a chance outside
//! 0..=1 or a weight that is not positive weighs nothing; a fit half with fewer than two contributing pairs is
//! refused. Changed: the row keeps the count of fit pairs, not their ids (rule 1: no key of a labelled row stays).

use crate::forms::{AcceptanceAtCut, FitKey, FitRow, Knot, LabelledAnswer, Measures};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

/// The fewest fit-half pairs a group needs for a map: one pair fits a constant, which orders nothing (old
/// `MIN_ROUTE_FIT_PAIRS`; a structural floor, not a Setting).
pub const MIN_FIT_PAIRS: usize = 2;

/// The equal-width reliability bins of the calibration error (old `ECE_BINS`).
pub const ECE_BINS: usize = 10;

/// The split hash's purpose (old `SPLIT_DOMAIN`).
const SPLIT: Purpose = Purpose::new("judge.fit.split");

/// One point as the fit reads it: (raw chance, label, weight).
pub type Point = (f64, bool, f64);

/// A labelled answer as a point. A chance outside 0..=1, or a weight that is not a finite positive number, weighs
/// nothing.
pub fn point(pair: &LabelledAnswer) -> Point {
    let p = f64::from(pair.chance_permille) / 1000.0;
    let w = f64::from(pair.weight_permille) / 1000.0;
    let measured = p.is_finite() && (0.0..=1.0).contains(&p) && w.is_finite() && w > 0.0;
    (p, pair.label, if measured { w } else { 0.0 })
}

fn contributing(points: impl Iterator<Item = Point>) -> Vec<Point> {
    points.filter(|&(_, _, w)| w > 0.0).collect()
}

/// The isotonic map of `points` as its knots: every point of one raw chance pools first, whatever the order; then
/// pool-adjacent-violators across the distinct chances. A point that weighs nothing is left out. Empty when nothing
/// weighs anything.
pub fn isotonic(points: &[Point]) -> Vec<Knot> {
    pool(contributing(points.iter().copied()))
}

fn pool(mut sorted: Vec<Point>) -> Vec<Knot> {
    struct Block {
        low: f64,
        high: f64,
        weight: f64,
        yes: f64,
    }
    // The whole point orders the sum, not only its chance: the same rows give the same knots, bit for bit, whatever
    // the order they were read in (rule 3 of the core page; the old code sorted by the chance alone).
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut levels: Vec<Block> = Vec::new();
    for (p, label, w) in sorted {
        let yes = if label { w } else { 0.0 };
        match levels.last_mut() {
            Some(last) if last.high.total_cmp(&p).is_eq() => {
                last.weight += w;
                last.yes += yes;
            }
            _ => levels.push(Block { low: p, high: p, weight: w, yes }),
        }
    }
    let mut blocks: Vec<Block> = Vec::new();
    for level in levels {
        blocks.push(level);
        while blocks.len() >= 2 {
            let (earlier, later) = (&blocks[blocks.len() - 2], &blocks[blocks.len() - 1]);
            // Cross-multiplied rates: both weights are positive.
            if earlier.yes * later.weight < later.yes * earlier.weight {
                break;
            }
            let later = blocks.pop().expect("two blocks");
            let earlier = blocks.last_mut().expect("one block left");
            earlier.high = later.high;
            earlier.weight += later.weight;
            earlier.yes += later.yes;
        }
    }
    let mut knots = Vec::with_capacity(blocks.len() * 2);
    for b in &blocks {
        let fitted = b.yes / b.weight;
        knots.push(Knot { raw: b.low, fitted });
        if b.high > b.low {
            knots.push(Knot { raw: b.high, fitted });
        }
    }
    knots
}

/// The chance `knots` fit `raw` to: the line between the two knots around it, the nearest end knot outside them, and
/// `raw` itself for a map with no knots.
pub fn apply(knots: &[Knot], raw: f64) -> f64 {
    let (Some(first), Some(last)) = (knots.first(), knots.last()) else {
        return raw;
    };
    if raw <= first.raw {
        return first.fitted;
    }
    for pair in knots.windows(2) {
        let (below, above) = (pair[0], pair[1]);
        if raw <= above.raw {
            let share = (raw - below.raw) / (above.raw - below.raw);
            // Held between its two knots: the rounding of the line could otherwise end a segment an ulp above the
            // knot the next one starts at, and the map would dip (a property test found it; the old code had it).
            return (below.fitted + (above.fitted - below.fitted) * share).clamp(below.fitted, above.fitted);
        }
    }
    last.fitted
}

/// [`apply`] in thousandths, rounded; the result stays inside 0..=1000.
pub fn apply_permille(knots: &[Knot], raw_permille: u16) -> u16 {
    let fitted = apply(knots, f64::from(raw_permille) / 1000.0);
    (fitted * 1000.0).round().clamp(0.0, 1000.0) as u16
}

/// The calibration of `rows`, each (P(label), label, weight). P = 1 belongs to the last bin; empty bins add nothing.
/// None when nothing weighs anything.
pub fn calibration(rows: impl IntoIterator<Item = Point>) -> Option<Measures> {
    let (mut total, mut squared) = (0.0, 0.0);
    let mut bins = [(0.0_f64, 0.0_f64); ECE_BINS];
    for (p, label, w) in rows {
        let yes = f64::from(u8::from(label));
        total += w;
        squared += w * (p - yes).powi(2);
        let index = ((p * ECE_BINS as f64) as usize).min(ECE_BINS - 1);
        bins[index].0 += w * p;
        bins[index].1 += w * yes;
    }
    if total <= 0.0 {
        return None;
    }
    let error = bins.iter().map(|&(predicted, actual)| (predicted - actual).abs()).sum::<f64>() / total;
    Some(Measures { brier_score: squared / total, calibration_error: error })
}

/// One check pair as the acceptance reads it: the fitted confidence in its own answer (none for an abstention),
/// whether it was right, and its weight.
pub struct Judged {
    pub confidence: Option<f64>,
    pub right: bool,
    pub weight: f64,
}

/// A check pair judged under `knots`: a yes/no answer's chance is P(yes) and its label the outcome; any other
/// answer's label says whether it held.
pub fn judged(knots: &[Knot], pair: &LabelledAnswer) -> Judged {
    let (p, label, weight) = point(pair);
    let fitted = apply(knots, p);
    let (confidence, right) = match pair.yes_no {
        Some(yes) => (Some(if yes { fitted } else { 1.0 - fitted }), yes == label),
        None => (Some(fitted), label),
    };
    Judged { confidence, right, weight }
}

/// Accepted error and coverage at each cut `knots` define: each distinct fitted level, ascending, beside the lowest
/// raw chance fitted to it. Empty when `judged` weighs nothing.
pub fn acceptance(knots: &[Knot], judged: &[Judged]) -> Vec<AcceptanceAtCut> {
    let total: f64 = judged.iter().map(|j| j.weight).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let mut cuts: Vec<Knot> = Vec::new();
    for knot in knots {
        if cuts.last().is_none_or(|held| held.fitted != knot.fitted) {
            cuts.push(*knot);
        }
    }
    cuts.into_iter()
        .map(|cut| {
            let (mut accepted, mut weight, mut wrong) = (0u32, 0.0, 0.0);
            for one in judged.iter().filter(|j| j.confidence.is_some_and(|c| c >= cut.fitted)) {
                accepted += 1;
                weight += one.weight;
                if !one.right {
                    wrong += one.weight;
                }
            }
            AcceptanceAtCut {
                cut: cut.fitted,
                raw: cut.raw,
                accepted,
                coverage: weight / total,
                accepted_error: (weight > 0.0).then_some(wrong / weight),
            }
        })
        .collect()
}

/// Each pair's side, in pair order: true on the fit half. Pairs that share an answer or a fact are one case; a case's
/// side is the low bit of the first byte of the hash of the question and the case's least row, so the variants of one
/// case, in every group, fall on one side.
pub fn fit_sides(question: &str, pairs: &[LabelledAnswer]) -> Vec<bool> {
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    let mut parent: Vec<usize> = (0..pairs.len()).collect();
    let mut named: BTreeMap<Id, usize> = BTreeMap::new();
    for (index, pair) in pairs.iter().enumerate() {
        for row in [pair.answer, pair.fact] {
            match named.get(&row) {
                Some(&first) => {
                    let (a, b) = (root(&mut parent, index), root(&mut parent, first));
                    if a != b {
                        parent[a.max(b)] = a.min(b);
                    }
                }
                None => {
                    named.insert(row, index);
                }
            }
        }
    }
    let mut least: BTreeMap<usize, Id> = BTreeMap::new();
    for (row, first) in &named {
        let case = root(&mut parent, *first);
        least.entry(case).or_insert(*row);
    }
    (0..pairs.len())
        .map(|index| {
            let case = root(&mut parent, index);
            least.get(&case).is_some_and(|row| on_fit_side(question, *row))
        })
        .collect()
}

fn on_fit_side(question: &str, row: Id) -> bool {
    Id::of(SPLIT, &[question.as_bytes(), row.as_bytes()]).as_bytes()[0] & 1 == 0
}

/// The key a labelled answer is fitted under.
pub fn key_of(pair: &LabelledAnswer) -> FitKey {
    FitKey { question: pair.question.clone(), version: pair.version, route: pair.route, model: pair.model, policy: pair.policy }
}

/// One group's row, or none when too few pairs contribute to its fit half.
pub fn fit_group(key: FitKey, members: &[(&LabelledAnswer, bool)], made_at: Moment) -> Option<FitRow> {
    let fit = contributing(members.iter().filter(|(_, f)| *f).map(|(p, _)| point(p)));
    let fit_pairs = fit.len();
    if fit_pairs < MIN_FIT_PAIRS {
        return None;
    }
    let knots = pool(fit);
    if knots.is_empty() {
        return None;
    }
    let check: Vec<_> = members.iter().filter(|(_, f)| !*f).map(|(p, _)| *p).collect();
    let raw = calibration(check.iter().map(|p| point(p)));
    let fitted = calibration(check.iter().map(|p| {
        let (chance, label, w) = point(p);
        (apply(&knots, chance), label, w)
    }));
    let judged: Vec<Judged> = check.iter().map(|p| judged(&knots, p)).collect();
    let acceptance = acceptance(&knots, &judged);
    Some(FitRow {
        key,
        knots,
        fit_pairs: u32::try_from(fit_pairs).unwrap_or(u32::MAX),
        check_pairs: u32::try_from(check.len()).unwrap_or(u32::MAX),
        raw,
        fitted,
        acceptance,
        made_at,
    })
}

/// Every fit of `pairs` (labelled answers of any questions, of ONE place): grouped by key, each question split on its
/// own, a group fitted only when THAT GROUP (one question, version, route, model and policy) has `enough` pairs
/// (the job hands in [`MIN_FIT_PAIRS`]): a thin route never borrows the count of a full one. The answer is in key
/// order.
pub fn fit_all(pairs: &[LabelledAnswer], enough: usize, made_at: Moment) -> Vec<FitRow> {
    let mut by_question: BTreeMap<&str, Vec<&LabelledAnswer>> = BTreeMap::new();
    for pair in pairs {
        by_question.entry(pair.question.as_str()).or_default().push(pair);
    }
    let mut rows = Vec::new();
    for (question, of) in by_question {
        let owned: Vec<LabelledAnswer> = of.iter().map(|p| (*p).clone()).collect();
        let sides = fit_sides(question, &owned);
        let mut groups: BTreeMap<FitKey, Vec<(&LabelledAnswer, bool)>> = BTreeMap::new();
        for (pair, side) in owned.iter().zip(sides) {
            groups.entry(key_of(pair)).or_default().push((pair, side));
        }
        rows.extend(groups.into_iter().filter(|(_, members)| members.len() >= enough).filter_map(|(key, members)| fit_group(key, &members, made_at)));
    }
    rows
}

/// The chance the walk answers with: the raw chance while `judge.fit.use` is false or no fit stands for the answer's
/// key; the fitted chance otherwise (CHOICE[fit-shadow]: a fit is made and shown, and used only when an Owner sets
/// `judge.fit.use`). A fitted chance lets no guarded act through: the core asks for a guarded effect whatever the
/// chance (sentence 9 is the core's).
pub fn chance_in_use(fit_use: bool, fit: Option<&FitRow>, raw_permille: u16) -> u16 {
    match fit {
        Some(row) if fit_use => apply_permille(&row.knots, raw_permille),
        _ => raw_permille,
    }
}
