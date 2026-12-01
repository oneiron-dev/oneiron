// PORTED FROM crates/oneiron/src/compaction/driver/mod.rs @ fc850abbb26 (with driver/log.rs: the positioned begin)
//! Pressure, the watermark and one fold in flight. The margin law (owner comment `58474826`): `margin >= fold latency
//! x token velocity`, both MEASURED exponential moving averages; the only constants are the cold-start seeds, which
//! the first sample displaces, and the smoothing factor. The soft threshold is `max(budget - margin, ceil(budget /
//! 2))`. One fold is in flight for a log by construction (driver/mod.rs lines 609 to 615): a second crossing while
//! one flies is quiet, not a queue; once a fold lands, the watermark must advance before another begins.
//!
//! Pure: the law and the flight are values the caller keeps in its rows; the moment and the watermark are handed in.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The smoothing factor of both estimators: it tunes how fast they converge, never the margin.
const MARGIN_EMA_ALPHA: f64 = 0.3;
/// The share of the window an epoch summary may take when the agent's profile gives none.
pub const DEFAULT_SUMMARY_BUDGET_FRACTION: f64 = 0.25;
/// A floor against `margin >= budget`: no log is asked to fold at zero used tokens.
const COMPACT_AT_FLOOR_FRACTION: f64 = 0.5;

/// The overflow window a log lives in while a fold runs: the measured latency and velocity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MarginLaw {
    latency_ema_ms: f64,
    velocity_ema_tps: f64,
    latency_samples: u32,
    velocity_samples: u32,
}

impl Default for MarginLaw {
    fn default() -> Self {
        Self::new()
    }
}

impl MarginLaw {
    /// Cold-start latency seed, in milliseconds: a starting guess the first sample displaces, not a floor.
    pub const SEED_LATENCY_MS: f64 = 30_000.0;
    /// Cold-start velocity seed, in tokens per second.
    pub const SEED_VELOCITY_TPS: f64 = 50.0;

    #[must_use]
    pub const fn new() -> Self {
        Self {
            latency_ema_ms: Self::SEED_LATENCY_MS,
            velocity_ema_tps: Self::SEED_VELOCITY_TPS,
            latency_samples: 0,
            velocity_samples: 0,
        }
    }

    /// Feeds one measured fold latency (a landed fold's only; a failed one's is never fed).
    pub fn observe_latency(&mut self, latency: Duration) {
        let sample = latency.as_secs_f64() * 1_000.0;
        self.latency_ema_ms = blend(self.latency_ema_ms, sample, self.latency_samples);
        self.latency_samples = self.latency_samples.saturating_add(1);
    }

    /// Feeds the measured token velocity of the live log; a sample that is not finite or is negative is ignored.
    pub fn observe_velocity(&mut self, tokens_per_second: f64) {
        if !tokens_per_second.is_finite() || tokens_per_second < 0.0 {
            return;
        }
        self.velocity_ema_tps = blend(self.velocity_ema_tps, tokens_per_second, self.velocity_samples);
        self.velocity_samples = self.velocity_samples.saturating_add(1);
    }

    /// `margin = ceil(latency_ema x velocity_ema)`: the law, nothing else.
    #[must_use]
    pub fn margin_tokens(&self) -> u64 {
        ceil_non_negative(self.latency_ema_ms / 1_000.0 * self.velocity_ema_tps)
    }

    /// The latency average in milliseconds, rounded half-up.
    #[must_use]
    pub fn measured_latency_ms(&self) -> u64 {
        round_half_up(self.latency_ema_ms)
    }

    /// The velocity average in tokens per second, rounded half-up.
    #[must_use]
    pub fn measured_velocity_tps(&self) -> u64 {
        round_half_up(self.velocity_ema_tps)
    }

    /// The soft threshold of a window of `budget` tokens: `max(budget - margin, ceil(budget / 2))`.
    #[must_use]
    pub fn fold_at(&self, budget: u64) -> u64 {
        let floor = ceil_non_negative(budget as f64 * COMPACT_AT_FLOOR_FRACTION);
        budget.saturating_sub(self.margin_tokens()).max(floor)
    }

    /// Whether the fold in flight is losing the race against the live log, and by how much: DEGENERACY (`margin >=
    /// budget` with a measured velocity above zero: the law asks more room than the window has) or OVERRUN (`velocity
    /// x remaining_latency > headroom_tokens`). Emitting is the whole response; the log keeps taking turns.
    #[must_use]
    pub fn starvation(&self, budget: u64, remaining_latency: Duration, headroom_tokens: u64) -> Option<Starvation> {
        let velocity = self.velocity_ema_tps;
        let margin = self.margin_tokens();
        let degenerate = margin >= budget && velocity > 0.0;
        let projected = velocity * remaining_latency.as_secs_f64();
        let overrun = projected > headroom_tokens as f64;
        if !degenerate && !overrun {
            return None;
        }
        let deficit_tokens =
            if overrun { ceil_non_negative(projected - headroom_tokens as f64) } else { margin.saturating_sub(budget) };
        Some(Starvation {
            deficit_tokens,
            measured_latency_ms: self.measured_latency_ms(),
            measured_velocity_tps: self.measured_velocity_tps(),
        })
    }
}

/// The signal raised instead of pausing the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Starvation {
    pub deficit_tokens: u64,
    pub measured_latency_ms: u64,
    pub measured_velocity_tps: u64,
}

/// The tokens one epoch summary may take: the profile's summaries share of the window (`DEFAULT_SUMMARY_BUDGET_FRACTION`
/// when it gives none), rounded half-up, and at least one token, as a landed fold carries prose. Half-up, not
/// ceiling: a stored `f32` share of `0.4` widens to `0.4000000059` and its ceiling would answer 401 of 1000.
#[must_use]
pub fn summary_token_budget(window_budget: u64, summaries_share: Option<f32>) -> u64 {
    let fraction = summaries_share.map_or(DEFAULT_SUMMARY_BUDGET_FRACTION, f64::from);
    round_half_up(window_budget as f64 * fraction).max(1)
}

/// The point a fold runs to. `key` is the exact position inside one moment (`None` is after every key of that
/// moment); `turn` the last step a log that numbers its own steps covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watermark<K> {
    pub at: u64,
    pub key: Option<K>,
    pub turn: Option<u64>,
}

impl<K: Ord + Copy> Watermark<K> {
    /// Whether this point is after `prior`: by turn when both number their steps, else by moment, then by key, where
    /// `None` is after every key of its moment (not `Option`'s order).
    #[must_use]
    pub fn is_after(self, prior: Self) -> bool {
        if let (Some(current), Some(previous)) = (self.turn, prior.turn) {
            return current > previous;
        }
        if self.at != prior.at {
            return self.at > prior.at;
        }
        match (self.key, prior.key) {
            (Some(current), Some(previous)) => current > previous,
            (None, Some(_)) => true,
            _ => false,
        }
    }
}

/// What an observation tells the log to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldDirective<K> {
    /// The soft threshold was crossed (or the agent asked): fold the span up to `watermark` now, while the log keeps
    /// working. Given at most once per crossing.
    Begin { watermark: Watermark<K> },
    Quiet,
}

/// One log's flight: idle or one fold in flight, and the watermark the last landed fold covered (only a landing
/// moves it; a failed or abandoned fold does not).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldFlight<K> {
    pub in_flight: Option<Watermark<K>>,
    pub landed: Option<Watermark<K>>,
}

impl<K> Default for FoldFlight<K> {
    fn default() -> Self {
        Self { in_flight: None, landed: None }
    }
}

impl<K: Ord + Copy> FoldFlight<K> {
    /// One threshold, one watermark read, one transition: at `used_tokens` of at least `fold_at`, with none in flight
    /// and a watermark (read only then) after the last landed one, a fold begins.
    pub fn observe(&mut self, used_tokens: u64, fold_at: u64, watermark: impl FnOnce() -> Watermark<K>) -> FoldDirective<K> {
        if self.in_flight.is_some() || used_tokens < fold_at {
            return FoldDirective::Quiet;
        }
        self.begin(watermark())
    }

    /// The agent's own breakpoint for a log that numbers its steps: the same transition a crossing makes, at any
    /// size. Quiet when one is in flight, when the watermark names no step, or when it is not after the last landed.
    pub fn begin_positioned(&mut self, watermark: Watermark<K>) -> FoldDirective<K> {
        if self.in_flight.is_some() || watermark.turn.is_none() {
            return FoldDirective::Quiet;
        }
        self.begin(watermark)
    }

    fn begin(&mut self, watermark: Watermark<K>) -> FoldDirective<K> {
        if self.landed.is_some_and(|landed| !watermark.is_after(landed)) {
            return FoldDirective::Quiet;
        }
        self.in_flight = Some(watermark);
        FoldDirective::Begin { watermark }
    }

    /// The fold in flight landed: the watermark advances to it and the log is idle.
    pub fn land(&mut self) {
        if let Some(watermark) = self.in_flight.take() {
            self.landed = Some(watermark);
        }
    }

    /// The fold failed or was given up: idle again without moving the watermark, so the next crossing begins anew.
    pub fn abandon(&mut self) {
        self.in_flight = None;
    }
}

/// The first sample displaces the seed outright; later samples blend.
fn blend(current: f64, sample: f64, prior_samples: u32) -> f64 {
    if prior_samples == 0 { sample } else { MARGIN_EMA_ALPHA.mul_add(sample, (1.0 - MARGIN_EMA_ALPHA) * current) }
}

fn round_half_up(value: f64) -> u64 {
    let rounded = value.round();
    if rounded.is_finite() && rounded > 0.0 { rounded as u64 } else { 0 }
}

fn ceil_non_negative(value: f64) -> u64 {
    let ceiled = value.ceil();
    // The cast saturates positive overflow, including infinity, to u64::MAX.
    if ceiled > 0.0 { ceiled as u64 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(at: u64, key: Option<u32>, turn: Option<u64>) -> Watermark<u32> {
        Watermark { at, key, turn }
    }

    #[test]
    fn the_first_sample_displaces_the_seed_and_later_ones_blend() {
        let mut law = MarginLaw::new();
        assert_eq!(law.margin_tokens(), 1_500, "30 s at 50 tokens a second");
        law.observe_latency(Duration::from_millis(500));
        assert_eq!(law.measured_latency_ms(), 500);
        law.observe_latency(Duration::from_millis(1_500));
        assert_eq!(law.measured_latency_ms(), 800);
        law.observe_velocity(f64::NAN);
        law.observe_velocity(-1.0);
        assert_eq!(law.measured_velocity_tps(), 50, "a sample that is not finite or is negative is ignored");
        law.observe_velocity(10.0);
        assert_eq!(law.margin_tokens(), 8);
    }

    #[test]
    fn the_soft_threshold_is_budget_less_margin_never_under_half() {
        let mut law = MarginLaw::new();
        law.observe_latency(Duration::from_secs(1));
        law.observe_velocity(100.0);
        assert_eq!(law.fold_at(1_000), 900);
        law.observe_velocity(100_000.0);
        assert_eq!(law.fold_at(1_001), 501, "the floor against margin >= budget");
    }

    #[test]
    fn starvation_names_an_overrun_or_a_degenerate_margin() {
        let mut law = MarginLaw::new();
        law.observe_latency(Duration::from_secs(1));
        law.observe_velocity(100.0);
        assert_eq!(law.starvation(1_000, Duration::from_secs(2), 500), None);
        let overrun = law.starvation(1_000, Duration::from_secs(10), 500).expect("overrun");
        assert_eq!(overrun.deficit_tokens, 500);
        let degenerate = law.starvation(50, Duration::ZERO, 500).expect("degenerate");
        assert_eq!(degenerate.deficit_tokens, 50);
    }

    #[test]
    fn the_summary_budget_rounds_half_up_and_is_at_least_one() {
        assert_eq!(summary_token_budget(1_000, Some(0.4)), 400);
        assert_eq!(summary_token_budget(1_000, None), 250);
        assert_eq!(summary_token_budget(1_000, Some(0.0)), 1);
    }

    #[test]
    fn a_watermark_with_no_key_is_after_every_key_of_its_moment() {
        assert!(mark(5, None, None).is_after(mark(5, Some(9), None)));
        assert!(!mark(5, Some(9), None).is_after(mark(5, None, None)));
        assert!(mark(5, Some(9), None).is_after(mark(5, Some(3), None)));
        assert!(mark(6, Some(1), None).is_after(mark(5, None, None)));
        assert!(mark(1, None, Some(4)).is_after(mark(9, None, Some(3))), "numbered steps compare by step");
    }

    #[test]
    fn one_fold_in_flight_and_the_watermark_must_advance_after_a_landing() {
        let mut flight = FoldFlight::default();
        assert_eq!(flight.observe(10, 100, || mark(1, None, None)), FoldDirective::Quiet);
        let begin = flight.observe(100, 100, || mark(1, None, None));
        assert_eq!(begin, FoldDirective::Begin { watermark: mark(1, None, None) });
        assert_eq!(flight.observe(500, 100, || mark(2, None, None)), FoldDirective::Quiet, "a second crossing is quiet");
        flight.land();
        assert_eq!(flight.observe(500, 100, || mark(1, None, None)), FoldDirective::Quiet, "no fold at the same point");
        assert!(matches!(flight.observe(500, 100, || mark(2, None, None)), FoldDirective::Begin { .. }));
    }

    #[test]
    fn an_abandoned_fold_moves_no_watermark_and_the_next_crossing_begins_again() {
        let mut flight = FoldFlight::default();
        assert!(matches!(flight.observe(100, 100, || mark(1, None, None)), FoldDirective::Begin { .. }));
        flight.abandon();
        assert_eq!(flight.landed, None);
        assert!(matches!(flight.observe(100, 100, || mark(1, None, None)), FoldDirective::Begin { .. }));
    }

    #[test]
    fn the_agents_own_breakpoint_needs_a_numbered_step() {
        let mut flight = FoldFlight::default();
        assert_eq!(flight.begin_positioned(mark(1, None, None)), FoldDirective::Quiet);
        assert!(matches!(flight.begin_positioned(mark(1, None, Some(3))), FoldDirective::Begin { .. }));
        flight.land();
        assert_eq!(flight.begin_positioned(mark(9, None, Some(3))), FoldDirective::Quiet);
    }

    #[test]
    fn the_law_and_the_flight_survive_their_stored_form() {
        let mut law = MarginLaw::new();
        law.observe_velocity(12.5);
        let bytes = postcard::to_allocvec(&law).expect("encode");
        assert_eq!(postcard::from_bytes::<MarginLaw>(&bytes).expect("decode"), law);
    }
}
