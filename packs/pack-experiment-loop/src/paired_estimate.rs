// PORTED FROM crates/oneiron/src/skill_optimize/eval_set/measurement/statistics.rs @ fc850abbb26
//! The paired, family-grouped estimator behind a measurement over a case set (FIX 574).
//!
//! "A set too small to judge shows as unknown." Scores are higher-is-better; a case's delta is candidate minus
//! incumbent; families are averaged equally and only families are resampled, never rows. Each number is a method
//! choice behind one named constant, pinned by [`MeasurementMethodPin`]. The resampling seed is an argument: the old
//! code hashed [`SEED_DOMAIN`] and the request's digest, which is the spine's to do with the core's hash.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Revision of the whole method; any change below bumps it.
pub const METHOD_REVISION: u32 = 1;
/// Family resamples drawn for the paired interval.
pub const BOOTSTRAP_RESAMPLES: u32 = 2_000;
/// Two-sided coverage of the paired interval.
pub const CI_LEVEL: f64 = 0.95;
/// Domain mixed with the request digest into the resampling seed.
pub const SEED_DOMAIN: &str = "eval-paired-bootstrap-v1";
/// Normal quantile of a two-sided 5% test, for the detectable effect only.
pub const DETECTABLE_Z_ALPHA: f64 = 1.96;
/// Normal quantile of 80% power, for the detectable effect only.
pub const DETECTABLE_Z_POWER: f64 = 0.84;
/// Fewest families an interval is drawn from; a larger declared policy minimum wins.
pub const MIN_INTERVAL_FAMILIES: u32 = 10;
/// Families one estimate reads, at most. A ceiling of this port: the bootstrap's work is resamples × families.
pub const ESTIMATE_FAMILIES_MAX: usize = 4_096;

/// The method a measurement was asked for and computed with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementMethodPin {
    pub revision: u32,
    pub within_family: String,
    pub across_families: String,
    pub resamples: u32,
    pub ci_level: f64,
    pub quantile: String,
    pub sampler: String,
    pub seed_domain: String,
    pub detectable_z_alpha: f64,
    pub detectable_z_power: f64,
    pub min_interval_families: u32,
}

impl MeasurementMethodPin {
    /// The method this build runs.
    pub fn current() -> Self {
        Self {
            revision: METHOD_REVISION,
            within_family: "mean_paired_delta".to_owned(),
            across_families: "equal_weight_mean".to_owned(),
            resamples: BOOTSTRAP_RESAMPLES,
            ci_level: CI_LEVEL,
            quantile: "linear_p_times_b_minus_one".to_owned(),
            sampler: "splitmix64_rejection".to_owned(),
            seed_domain: SEED_DOMAIN.to_owned(),
            detectable_z_alpha: DETECTABLE_Z_ALPHA,
            detectable_z_power: DETECTABLE_Z_POWER,
            min_interval_families: MIN_INTERVAL_FAMILIES,
        }
    }
}

/// One matched case, oriented higher-is-better.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PairedScores<'a> {
    pub family: [u8; 16],
    pub stratum: Option<&'a str>,
    pub incumbent: f64,
    pub candidate: f64,
    /// The incumbent asked again: its distance from `incumbent` is the retest noise.
    pub retest: f64,
}

/// One family's matched cases, reduced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FamilySummary {
    pub family: [u8; 16],
    pub cases: u32,
    pub mean_delta: f64,
    pub retest_noise: f64,
    pub slices: BTreeSet<String>,
}

/// Why no interval was drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstimateGap {
    TooFewFamilies,
    ZeroDeltaVariance,
    NonFinite,
    /// More than [`ESTIMATE_FAMILIES_MAX`] families (this port's ceiling).
    TooManyFamilies,
}

/// What the estimator found. Absent numbers stay absent, never zero.
#[derive(Debug, Clone, PartialEq)]
pub struct PairedEstimate {
    pub families: Vec<FamilySummary>,
    pub slice_families: BTreeMap<String, u32>,
    pub retest_noise: Option<f64>,
    pub mean_delta: Option<f64>,
    pub interval: Option<(f64, f64)>,
    pub detectable_effect: Option<f64>,
    pub gap: Option<EstimateGap>,
}

/// SplitMix64: small, version-stable, fixed by its seed alone.
struct SplitMix64(u64);

impl SplitMix64 {
    fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniform index below `n` (n > 0), rejecting the biased low tail.
    fn below(&mut self, n: u64) -> u64 {
        let threshold = n.wrapping_neg() % n;
        loop {
            let draw = self.draw();
            if draw >= threshold {
                return draw % n;
            }
        }
    }
}

fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let value = values.iter().sum::<f64>() / values.len() as f64;
    value.is_finite().then_some(value)
}

/// Linear interpolation at `p * (len - 1)` over sorted values.
fn quantile(sorted: &[f64], p: f64) -> Option<f64> {
    let last = sorted.len().checked_sub(1)?;
    let h = p * last as f64;
    let low = h.floor();
    let below = *sorted.get(low as usize)?;
    let above = *sorted.get(h.ceil() as usize)?;
    Some(below + (h - low) * (above - below))
}

fn summarise(cases: &[PairedScores<'_>]) -> Option<Vec<FamilySummary>> {
    #[derive(Default)]
    struct Sum {
        cases: u32,
        delta: f64,
        noise: f64,
        slices: BTreeSet<String>,
    }
    let mut by_family: BTreeMap<[u8; 16], Sum> = BTreeMap::new();
    for case in cases {
        let delta = case.candidate - case.incumbent;
        let noise = (case.incumbent - case.retest).abs();
        if !delta.is_finite() || !noise.is_finite() {
            return None;
        }
        let sum = by_family.entry(case.family).or_default();
        sum.cases = sum.cases.saturating_add(1);
        sum.delta += delta;
        sum.noise += noise;
        sum.slices.extend(case.stratum.map(str::to_owned));
    }
    by_family
        .into_iter()
        .map(|(family, sum)| {
            let count = f64::from(sum.cases);
            let summary = FamilySummary {
                family,
                cases: sum.cases,
                mean_delta: sum.delta / count,
                retest_noise: sum.noise / count,
                slices: sum.slices,
            };
            (summary.mean_delta.is_finite() && summary.retest_noise.is_finite()).then_some(summary)
        })
        .collect()
}

/// Families per required floor slice; a required slice with none counts zero.
fn slice_families(
    summaries: &[FamilySummary],
    required: &BTreeSet<String>,
) -> BTreeMap<String, u32> {
    let mut counts: BTreeMap<String, u32> =
        required.iter().map(|slice| (slice.clone(), 0)).collect();
    for slice in summaries.iter().flat_map(|summary| &summary.slices) {
        if let Some(count) = counts.get_mut(slice) {
            *count += 1;
        }
    }
    counts
}

/// The family bootstrap of the equal-weight mean delta.
fn bootstrap(deltas: &[f64], seed: u64) -> Option<(f64, f64)> {
    let n = u64::try_from(deltas.len()).ok()?;
    let mut draws = SplitMix64(seed);
    let mut means = Vec::with_capacity(BOOTSTRAP_RESAMPLES as usize);
    for _ in 0..BOOTSTRAP_RESAMPLES {
        let mut total = 0.0;
        for _ in 0..n {
            total += *deltas.get(usize::try_from(draws.below(n)).ok()?)?;
        }
        means.push(total / n as f64);
    }
    means.sort_by(f64::total_cmp);
    let tail = (1.0 - CI_LEVEL) / 2.0;
    let (low, high) = (quantile(&means, tail)?, quantile(&means, 1.0 - tail)?);
    (low.is_finite() && high.is_finite() && low <= high).then_some((low, high))
}

/// `(z_a + z_p) * SE` with the family-level standard error: display data, never the margin.
fn detectable_effect(deltas: &[f64], center: f64) -> Option<f64> {
    let count = deltas.len() as f64;
    let spread = deltas
        .iter()
        .map(|delta| (delta - center).powi(2))
        .sum::<f64>()
        / (count - 1.0);
    let effect = (DETECTABLE_Z_ALPHA + DETECTABLE_Z_POWER) * (spread / count).sqrt();
    effect.is_finite().then_some(effect)
}

/// The paired delta of a complete matched case set. Below `max(MIN_INTERVAL_FAMILIES, policy_min_families)`
/// families (and at least 2), with a non-finite number, or with no spread in family deltas, the interval and the
/// effect stay `None` with the gap named. `resample_seed` is fixed before any score exists.
pub fn estimate(
    cases: &[PairedScores<'_>],
    required_slices: &BTreeSet<String>,
    policy_min_families: u32,
    resample_seed: u64,
) -> PairedEstimate {
    let unknown = |gap, families: Vec<FamilySummary>| PairedEstimate {
        slice_families: slice_families(&families, required_slices),
        families,
        retest_noise: None,
        mean_delta: None,
        interval: None,
        detectable_effect: None,
        gap: Some(gap),
    };
    let Some(summaries) = summarise(cases) else {
        return unknown(EstimateGap::NonFinite, Vec::new());
    };
    if summaries.len() > ESTIMATE_FAMILIES_MAX {
        return unknown(EstimateGap::TooManyFamilies, Vec::new());
    }
    let deltas: Vec<f64> = summaries.iter().map(|family| family.mean_delta).collect();
    let noises: Vec<f64> = summaries.iter().map(|family| family.retest_noise).collect();
    let mean_delta = mean(&deltas);
    let floor = MIN_INTERVAL_FAMILIES.max(policy_min_families) as usize;
    let (mut gap, mut interval, mut effect) = (None, None, None);
    if deltas.len() < floor.max(2) {
        gap = Some(EstimateGap::TooFewFamilies);
    } else if let Some(center) = mean_delta {
        if deltas
            .iter()
            .all(|delta| (delta - center).abs() <= f64::EPSILON)
        {
            gap = Some(EstimateGap::ZeroDeltaVariance);
        } else {
            interval = bootstrap(&deltas, resample_seed);
            effect = detectable_effect(&deltas, center);
            if interval.is_none() || effect.is_none() {
                gap = Some(EstimateGap::NonFinite);
            }
        }
    } else {
        gap = Some(EstimateGap::NonFinite);
    }
    PairedEstimate {
        slice_families: slice_families(&summaries, required_slices),
        retest_noise: mean(&noises),
        mean_delta,
        interval: interval.filter(|_| effect.is_some()),
        detectable_effect: effect.filter(|_| interval.is_some()),
        gap,
        families: summaries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(family: u8, delta: f64) -> PairedScores<'static> {
        PairedScores {
            family: [family; 16],
            stratum: Some("short"),
            incumbent: 0.5,
            candidate: 0.5 + delta,
            retest: 0.45,
        }
    }

    #[test]
    fn a_set_too_small_to_judge_shows_as_unknown() {
        let cases: Vec<_> = (0..9)
            .map(|f| case(f, 0.1 + f64::from(f) / 100.0))
            .collect();
        let estimate = estimate(&cases, &BTreeSet::new(), 0, 7);
        assert_eq!(
            (estimate.gap, estimate.interval),
            (Some(EstimateGap::TooFewFamilies), None)
        );
        assert!(
            estimate.mean_delta.is_some(),
            "the mean is shown; the interval is not"
        );
    }

    #[test]
    fn families_weigh_equally_and_the_interval_is_fixed_by_its_seed() {
        let mut cases: Vec<_> = (0..12).map(|f| case(f, f64::from(f) / 100.0)).collect();
        cases.extend((0..50).map(|_| case(0, 0.0)));
        let first = estimate(
            &cases,
            &["short".to_owned(), "long".to_owned()].into(),
            0,
            7,
        );
        assert_eq!(first.families.len(), 12);
        assert!(
            (first.mean_delta.unwrap() - 0.055).abs() < 1e-12,
            "fifty rows of one family weigh as one family"
        );
        let (low, high) = first.interval.unwrap();
        assert!(low < 0.055 && 0.055 < high);
        assert_eq!(
            first.interval,
            estimate(&cases, &BTreeSet::new(), 0, 7).interval
        );
        assert_eq!(
            first.slice_families,
            BTreeMap::from([("long".to_owned(), 0), ("short".to_owned(), 12)])
        );
        assert!((first.retest_noise.unwrap() - 0.05).abs() < 1e-12);
    }

    #[test]
    fn no_spread_and_a_nan_name_their_gaps() {
        let flat: Vec<_> = (0..12).map(|f| case(f, 0.1)).collect();
        assert_eq!(
            estimate(&flat, &BTreeSet::new(), 0, 7).gap,
            Some(EstimateGap::ZeroDeltaVariance)
        );
        let mut broken = flat.clone();
        broken[0].candidate = f64::NAN;
        assert_eq!(
            estimate(&broken, &BTreeSet::new(), 0, 7).gap,
            Some(EstimateGap::NonFinite)
        );
        assert_eq!(
            estimate(&flat, &BTreeSet::new(), 20, 7).gap,
            Some(EstimateGap::TooFewFamilies),
            "a larger policy minimum wins"
        );
    }
}
