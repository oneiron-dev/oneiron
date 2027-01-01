//! Isotonic calibration splits related answers together. Fit rows keep counts and
//! calibration measures, never the identifiers of the contributing labels (rule 1).

use crate::forms::{AcceptanceAtCut, FitKey, FitRow, Knot, LabelledAnswer, Measures};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

/// The fewest fit-half pairs a group needs for a map: one pair fits a constant, which orders nothing (old
/// `MIN_ROUTE_FIT_PAIRS`; a structural floor, not a Setting).
pub const MIN_FIT_PAIRS: usize = 2;

/// The equal-width reliability bins of the calibration error.
pub const ECE_BINS: usize = 10;

/// The split hash's purpose.
const SPLIT: Purpose = Purpose::new("judge.fit.split");

/// One point as the fit reads it: (raw chance, label, weight).
pub type Point = (f64, bool, f64);

/// A chance outside 0..=1 or a nonpositive weight gives the labelled answer no weight.
pub fn point(pair: &LabelledAnswer) -> Point {
    let p = f64::from(pair.chance_permille) / 1000.0;
    let w = f64::from(pair.weight_permille) / 1000.0;
    let measured = (0.0..=1.0).contains(&p) && w > 0.0;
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
    // Order entire points so floating-point sums are reproducible across row orders.
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut blocks: Vec<Block> = Vec::new();
    for level in sorted.chunk_by(|a, b| a.0.total_cmp(&b.0).is_eq()) {
        let p = level[0].0;
        let mut block = Block { low: p, high: p, weight: 0.0, yes: 0.0 };
        for &(_, label, weight) in level {
            block.weight += weight;
            if label {
                block.yes += weight;
            }
        }
        blocks.push(block);
        while blocks.len() >= 2 {
            let (earlier, later) = (&blocks[blocks.len() - 2], &blocks[blocks.len() - 1]);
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
            // Rounding can put the line one ulp above the next knot and break monotonicity.
            return (below.fitted + (above.fitted - below.fitted) * share).clamp(below.fitted, above.fitted);
        }
    }
    last.fitted
}

/// [`apply`] in thousandths, rounded; the result stays inside 0..=1000.
pub fn apply_permille(knots: &[Knot], raw_permille: u16) -> u16 {
    let fitted = apply(knots, f64::from(raw_permille) / 1000.0);
    crate::values::chance(fitted)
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

/// Rows sharing any key are one case, including transitive links through rows
/// that will later be dropped. The earliest row represents each component.
pub(crate) fn components<K: Ord>(rows: impl ExactSizeIterator<Item = impl IntoIterator<Item = K>>) -> Vec<usize> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<_> = (0..rows.len()).collect();
    let mut first = BTreeMap::new();
    for (i, keys) in rows.enumerate() {
        for key in keys {
            let j = *first.entry(key).or_insert(i);
            let a = root(&mut parent, i);
            let b = root(&mut parent, j);
            parent[a.max(b)] = a.min(b);
        }
    }
    for i in 0..parent.len() {
        parent[i] = root(&mut parent, i);
    }
    parent
}

/// Each answer/fact component stays on the same side across versions and routes.
/// Its least row determines the split independently of traversal order.
pub fn fit_sides(question: &str, pairs: &[LabelledAnswer]) -> Vec<bool> {
    sides(question, pairs.iter())
}

fn sides<'a>(question: &str, pairs: impl ExactSizeIterator<Item = &'a LabelledAnswer> + Clone) -> Vec<bool> {
    let cases = components(pairs.clone().map(|pair| [pair.answer, pair.fact]));
    let mut least: Vec<_> = pairs.map(|pair| pair.answer.min(pair.fact)).collect();
    for (i, &case) in cases.iter().enumerate() {
        least[case] = least[case].min(least[i]);
    }
    cases.into_iter().map(|case| on_fit_side(question, least[case])).collect()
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
        let sides = sides(question, of.iter().copied());
        let mut groups: BTreeMap<FitKey, Vec<(&LabelledAnswer, bool)>> = BTreeMap::new();
        for (pair, side) in of.into_iter().zip(sides) {
            groups.entry(key_of(pair)).or_default().push((pair, side));
        }
        rows.extend(
            groups
                .into_iter()
                .filter(|(_, members)| members.len() >= enough)
                .filter_map(|(key, members)| fit_group(key, &members, made_at)),
        );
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
