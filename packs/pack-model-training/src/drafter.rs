//! The drafter's evaluation, its pure part (ported from old `crates/oneiron-server/src/models/drafter_evaluator.rs`):
//! the evaluation's seed is fixed. The serving of a drafter, its activation and the way back to the stock drafter are
//! `local-inference`'s and `model-routing`'s; the loop that read every 5 s and its three 30-minute waits became the
//! one Setting `train.drafter.ready_deadline_secs`, and the most divergences followed is
//! `train.drafter.followed_divergences_max`; neither is set until somebody sets it: no deadline, and every
//! divergence is followed.

/// The seed every evaluation's calls carry (old `EVALUATION_SEED`): the same cases give the same answers.
pub const EVALUATION_SEED: u64 = 0x0D2A_F7E2;

use std::collections::{BTreeMap, BTreeSet};

pub const EXL3_DRAFTER_RUNTIME: &str = "exl3";
pub const MAX_LOAD_FILE_BYTES: usize = 255;

/// The target pinned by a drafter checkpoint. Token ids must mean the same thing on both sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrafterTarget {
    pub model: String,
    pub tokenizer: String,
    pub runtime: String,
}

/// No inferred tokenizer, even for the same model.
pub fn fits_target(
    drafter: &DrafterTarget,
    target_model: &str,
    target_tokenizer: Option<&str>,
) -> bool {
    drafter.runtime == EXL3_DRAFTER_RUNTIME
        && !drafter.model.is_empty()
        && !drafter.tokenizer.is_empty()
        && drafter.model == target_model
        && target_tokenizer == Some(drafter.tokenizer.as_str())
}

/// A load-set member is a single ASCII filename, not a path or a hidden file.
pub fn plain_load_file(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_LOAD_FILE_BYTES
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && !name.contains("..")
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// One side of the same held-out turn. Higher scores mean better agreement with the target.
#[derive(Clone, Debug, PartialEq)]
pub struct DrafterCase {
    pub case_id: String,
    pub source_family: String,
    pub accepted_tokens: f64,
    pub quality_score: f64,
    pub divergences: u32,
    pub unknown: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrafterEvalConfig {
    /// `train.drafter.followed_divergences_max`, per turn; unset follows every divergence.
    pub followed_divergences_max: Option<u32>,
    pub not_worse_margin: f64,
    pub min_families: usize,
}

impl Default for DrafterEvalConfig {
    fn default() -> Self {
        Self {
            followed_divergences_max: None,
            not_worse_margin: 0.0,
            min_families: 2,
        }
    }
}

/// Gain and quality are paired, candidate minus incumbent. Divergences are the candidate's.
#[derive(Clone, Debug, PartialEq)]
pub struct DrafterMetrics {
    pub cases: u64,
    pub families: u64,
    pub mean_accepted_gain: f64,
    pub accepted_gain_noise: f64,
    pub quality_low: f64,
    pub divergences_seen: u64,
    pub divergences_followed: u64,
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DrafterVerdict {
    Better(DrafterMetrics),
    NotBetter(DrafterMetrics),
    Unknown { reason: String },
}

#[derive(Default)]
struct Family {
    cases: u64,
    accepted: f64,
    quality: f64,
}

/// Mean and standard error over independent sources, not individual turns. Needs two sources.
fn mean_and_noise(means: &[f64]) -> (f64, f64) {
    let n = means.len() as f64;
    let mean = means.iter().sum::<f64>() / n;
    let squares: f64 = means.iter().map(|x| (x - mean).powi(2)).sum();
    (mean, (squares / (n - 1.0) / n).sqrt())
}

/// Pair before averaging: even a family with many turns gets just one vote. NOT-WORSE = A
/// admits the lower quality bound at the margin; the gain must strictly clear twice its noise.
pub fn evaluate_drafter_pair(
    incumbent: &[DrafterCase],
    candidate: &[DrafterCase],
    config: &DrafterEvalConfig,
) -> DrafterVerdict {
    let unknown = |reason: &str| DrafterVerdict::Unknown {
        reason: reason.into(),
    };
    if incumbent.is_empty() || incumbent.len() != candidate.len() {
        return unknown("need the same non-empty set of held-out turns");
    }
    if !config.not_worse_margin.is_finite() || config.not_worse_margin < 0.0 {
        return unknown("the not-worse margin must be finite and non-negative");
    }
    let mut ids = BTreeSet::new();
    let mut groups = BTreeMap::<&str, Family>::new();
    let (mut seen, mut followed) = (0, 0);
    for (inc, cand) in incumbent.iter().zip(candidate) {
        if inc.case_id != cand.case_id
            || inc.source_family != cand.source_family
            || inc.case_id.is_empty()
            || inc.source_family.is_empty()
            || !ids.insert(&inc.case_id)
        {
            return unknown("need unique case ids paired in order within the same source family");
        }
        let accepted = cand.accepted_tokens - inc.accepted_tokens;
        let quality = cand.quality_score - inc.quality_score;
        if inc.unknown || cand.unknown || !accepted.is_finite() || !quality.is_finite() {
            return unknown("a turn has no known finite paired score");
        }
        let family = groups.entry(&inc.source_family).or_default();
        family.cases += 1;
        family.accepted += accepted;
        family.quality += quality;
        let divergences = cand.divergences;
        let capped = config
            .followed_divergences_max
            .map_or(divergences, |cap| divergences.min(cap));
        seen += u64::from(divergences);
        followed += u64::from(capped);
    }
    if groups.len() < config.min_families.max(2) {
        return unknown("too few independent source families");
    }
    let (accepted, quality): (Vec<_>, Vec<_>) = groups
        .values()
        .map(|family| {
            let n = family.cases as f64;
            (family.accepted / n, family.quality / n)
        })
        .unzip();
    let (mean_accepted_gain, accepted_gain_noise) = mean_and_noise(&accepted);
    let (mean_quality, quality_noise) = mean_and_noise(&quality);
    let quality_low = mean_quality - 2.0 * quality_noise;
    if !mean_accepted_gain.is_finite()
        || !accepted_gain_noise.is_finite()
        || !quality_low.is_finite()
    {
        return unknown("the family statistics are not finite");
    }
    let metrics = DrafterMetrics {
        cases: candidate.len() as u64,
        families: groups.len() as u64,
        mean_accepted_gain,
        accepted_gain_noise,
        quality_low,
        divergences_seen: seen,
        divergences_followed: followed,
        seed: EVALUATION_SEED,
    };
    if quality_low >= -config.not_worse_margin
        && mean_accepted_gain > 0.0
        && mean_accepted_gain > 2.0 * accepted_gain_noise
    {
        DrafterVerdict::Better(metrics)
    } else {
        DrafterVerdict::NotBetter(metrics)
    }
}

/// OF-577 distinguishes a switch to an existing candidate from either kind of training.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OfferKind {
    #[default]
    Switch,
    TrainOnOneiron,
    SelfTrain,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OfferPlace {
    #[default]
    LocalVault,
    NamedConnector {
        connector: String,
        destination: String,
    },
}

/// `None` means unpriced, not free. A free component must be quoted as `Some(0.0)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OfferCostInput {
    pub incumbent_monthly_usd: Option<f64>,
    pub candidate_monthly_usd: Option<f64>,
    pub pilot_cost_usd: Option<f64>,
    pub migration_cost_usd: Option<f64>,
    pub reembed_cost_usd: Option<f64>,
    pub candidate_tokenizer_projected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfferEvidence {
    pub training_rows: u64,
    pub held_out_rows: u64,
    pub source_families: u64,
    pub period_days: u32,
    pub unknown_cases: u64,
    pub verdict_better: bool,
    pub verdict_not_worse: bool,
}

/// Auto-approval is opt-in. A score by itself is not a paired verdict.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OfferInput {
    pub seat: String,
    pub kind: OfferKind,
    pub place: OfferPlace,
    pub cost: OfferCostInput,
    pub evidence: OfferEvidence,
    pub incumbent_score: Option<f64>,
    pub candidate_score: Option<f64>,
    pub requires_new_download: bool,
    pub auto_approve_enabled: bool,
}

/// What keeping the current seat costs and how it scored, even when one is unknown.
#[derive(Clone, Debug, PartialEq)]
pub struct OfferBaseline {
    pub monthly_usd: Option<f64>,
    pub score: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OfferSummary {
    pub seat: String,
    pub kind: OfferKind,
    pub place: OfferPlace,
    pub training_rows: u64,
    pub held_out_rows: u64,
    pub source_families: u64,
    pub period_days: u32,
    pub do_nothing_baseline: OfferBaseline,
    pub one_off_cost_usd: Option<f64>,
    pub candidate_monthly_usd: Option<f64>,
    pub monthly_saving_usd: Option<f64>,
    pub payback_months: Option<f64>,
    pub can_auto_approve: bool,
}

fn cost(usd: Option<f64>) -> Option<f64> {
    usd.filter(|v| v.is_finite() && *v >= 0.0)
}

fn one_off(quote: &OfferCostInput) -> Option<f64> {
    let pilot = cost(quote.pilot_cost_usd)?;
    let migration = cost(quote.migration_cost_usd)?;
    let reembed = cost(quote.reembed_cost_usd)?;
    cost(Some(pilot + migration + reembed))
}

/// OF-577: project both monthly bills for the same work before comparing. Only a positive
/// saving pays back a one-off cost. Training and an unpriced switch always need a person.
pub fn summarize_offer(input: &OfferInput) -> OfferSummary {
    let quote = &input.cost;
    let evidence = &input.evidence;
    let monthly_usd = cost(quote.incumbent_monthly_usd);
    let candidate_monthly_usd = cost(quote.candidate_monthly_usd);
    let one_off_cost_usd = one_off(quote);
    let monthly_saving_usd = monthly_usd
        .zip(candidate_monthly_usd)
        .filter(|_| quote.candidate_tokenizer_projected)
        .map(|(before, after)| before - after);
    let payback_months = one_off_cost_usd
        .zip(monthly_saving_usd)
        .filter(|(_, saving)| *saving > 0.0)
        .and_then(|(outlay, saving)| cost(Some(outlay / saving)));
    let can_auto_approve = input.kind == OfferKind::Switch
        && input.auto_approve_enabled
        && !input.requires_new_download
        && evidence.unknown_cases == 0
        && evidence.held_out_rows > 0
        && evidence.source_families >= 2
        && evidence.verdict_not_worse
        && one_off_cost_usd.is_some()
        && monthly_saving_usd.is_some_and(|saving| saving >= 0.0);
    OfferSummary {
        seat: input.seat.clone(),
        kind: input.kind,
        place: input.place.clone(),
        training_rows: evidence.training_rows,
        held_out_rows: evidence.held_out_rows,
        source_families: evidence.source_families,
        period_days: evidence.period_days,
        do_nothing_baseline: OfferBaseline {
            monthly_usd,
            score: input.incumbent_score.filter(|score| score.is_finite()),
        },
        one_off_cost_usd,
        candidate_monthly_usd,
        monthly_saving_usd,
        payback_months,
        can_auto_approve,
    }
}
