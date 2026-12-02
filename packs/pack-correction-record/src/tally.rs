//! The tally and the streak, pure: values in, values out. PORT of the old `routing/` fold with `routing/prior.rs`
//! (the carried prior) and of `graduation/posterior.rs` (the streak's lower bound).

use crate::forms::{CarriedPrior, Settled, Streak, Tally};
use crate::measure::{MEASURE_VERSION, posterior_lower_bound_per_mille};
use core_pack_api::base::fingerprint::{Id, Purpose};

/// The purpose of a model's id in an answer: the fingerprint of its pin, so that a tally carries no text.
pub const PURPOSE_MODEL: Purpose = Purpose::new("correction.model");

/// The id a tally names a model by: the fingerprint of its pin.
pub fn model_id(model_pin: &str) -> Id {
    Id::of(PURPOSE_MODEL, &[model_pin.as_bytes()])
}

/// The weight of a carried prior, in runs (old `CARRIED_PRIOR_RUNS`).
pub const CARRIED_PRIOR_RUNS: u64 = 2;

/// One settled record as the tally reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub settled: Settled,
    /// The model that drafted it; empty: not known.
    pub model_pin: String,
    /// (measure version, moved weight, size per mille) of changed work.
    pub size_per_mille: Option<(u32, u32, u32)>,
    /// The recording clock of its settlement.
    pub at: u64,
}

/// The changed runs of one model under one measure: their count, the sum of their sizes and the latest moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Head {
    runs: u64,
    size_sum: u64,
    last_at: u64,
}

fn heads(runs: &[Run], moved_per_mille: u32) -> std::collections::BTreeMap<&str, Head> {
    let mut heads = std::collections::BTreeMap::<&str, Head>::new();
    for run in runs {
        if let Some((MEASURE_VERSION, moved, size)) = run.size_per_mille
            && moved == moved_per_mille
        {
            let head = heads.entry(run.model_pin.as_str()).or_default();
            head.runs += 1;
            head.size_sum += u64::from(size);
            head.last_at = head.last_at.max(run.at);
        }
    }
    heads
}

/// The carried prior of a model with fewer own runs than the weight: the most recent OTHER known model's mean, with
/// a weight of at most [`CARRIED_PRIOR_RUNS`]; none once its own runs reach the weight. Ties of the moment go to the
/// smaller name, so the same rows give the same prior.
fn carried_prior(model: &str, own_runs: u64, heads: &std::collections::BTreeMap<&str, Head>) -> Option<(CarriedPrior, u64)> {
    if own_runs >= CARRIED_PRIOR_RUNS || model.is_empty() {
        return None;
    }
    let (from, source) = heads
        .iter()
        .filter(|(peer, head)| **peer != model && !peer.is_empty() && head.runs > 0)
        .max_by(|(left_name, left), (right_name, right)| left.last_at.cmp(&right.last_at).then_with(|| right_name.cmp(left_name)))?;
    let weight_runs = source.runs.min(CARRIED_PRIOR_RUNS);
    if own_runs >= weight_runs {
        return None;
    }
    let mean = source.size_sum / source.runs;
    let prior = CarriedPrior { from_model: model_id(from), mean_size_per_mille: u32::try_from(mean).unwrap_or(1000), weight_runs, untested: true };
    Some((prior, mean))
}

/// The tally of a subject: three counts (task outcomes beside the cost, never blended into it: FIX 7828) and the
/// mean size of its changed work under the measure in force (own runs, with the carried prior's weight when it has
/// one). A changed run measured with another weight or version is left out of the mean and counted; with no run and
/// no prior there is no mean (absent, never 0). `model`: the subject's model; `None` takes every model and carries
/// no prior.
pub fn tally_of(runs: &[Run], model: Option<&str>, moved_per_mille: u32) -> Tally {
    let mine: Vec<&Run> = runs.iter().filter(|r| model.is_none_or(|m| r.model_pin == m)).collect();
    let count = |s: Settled| mine.iter().filter(|r| r.settled == s).count() as u64;
    let all_heads = heads(runs, moved_per_mille);
    let own = match model {
        Some(m) => all_heads.get(m).copied().unwrap_or_default(),
        None => all_heads.values().fold(Head::default(), |a, h| Head { runs: a.runs + h.runs, size_sum: a.size_sum + h.size_sum, last_at: a.last_at.max(h.last_at) }),
    };
    let carried = model.and_then(|m| carried_prior(m, own.runs, &all_heads));
    let (prior_runs, prior_sum) = carried.as_ref().map_or((0, 0), |(p, mean)| (p.weight_runs, p.weight_runs * mean));
    let weight = own.runs + prior_runs;
    let mean = (own.size_sum + prior_sum).checked_div(weight).map(|mean| u32::try_from(mean).unwrap_or(1000));
    let in_force = |r: &Run| matches!(r.size_per_mille, Some((MEASURE_VERSION, moved, _)) if moved == moved_per_mille);
    Tally {
        untouched: count(Settled::Untouched),
        changed: count(Settled::Changed),
        rejected: count(Settled::Rejected),
        mean_size_per_mille: mean,
        left_out_of_mean: mine.iter().filter(|r| r.settled == Settled::Changed && !in_force(r)).count() as u64,
        measure_version: MEASURE_VERSION,
        carried: carried.map(|(p, _)| p),
    }
}

/// The streak of settlements given newest first: untouched in a row from the newest, every correction drawn, and the
/// lower bound of the posterior (wins: the current streak; losses: every change and rejection, which a new streak
/// does not wipe out).
pub fn streak_of(newest_first: &[Settled]) -> Streak {
    let in_a_row = newest_first.iter().take_while(|s| **s == Settled::Untouched).count();
    let corrections = newest_first.iter().filter(|s| **s != Settled::Untouched).count();
    let wins = u32::try_from(in_a_row).unwrap_or(u32::MAX);
    let losses = u32::try_from(corrections).unwrap_or(u32::MAX);
    Streak { untouched_in_a_row: wins, corrections: losses, lower_bound_per_mille: posterior_lower_bound_per_mille(wins, losses) }
}
