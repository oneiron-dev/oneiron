// PORTED FROM crates/oneiron/src/pipeline/params.rs @ fc850abbb26
// lines 1 to 335 (the set, its table of ranges, its check), with the defaults of
// crates/oneiron/src/pipeline/types.rs (lines 33 to 117) and of the sound match in
// crates/oneiron-store/src/batch/phonetic_codes/npd.rs (lines 10 to 18).
//! The scoring numbers one ranked search reads, as one value: today's numbers are the default, a Setting may
//! hand another set, and a set outside the ranges below is refused, naming the first number refused.

use serde::{Deserialize, Serialize};

use crate::evidence_floors::{ANOMALOUS_REPEAT_RUN, MIN_VECTOR_SCORE_GAP_RATIO};
use crate::time_score::{ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS, RECENCY_DECAY_TAU_SECS, TEMPORAL_FLOOR};

/// The version of the formulas that read these numbers: a change to how a number is used, not to the
/// number, raises it; a run row names it beside the numbers in force.
pub const RANKING_FORMULA_VERSION: u32 = 1;

/// The scoring numbers of one ranked search.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankingNumbers {
    /// The proximity score of a row far from the window.
    pub temporal_floor: f64,
    /// The decay constant of recency, `exp(-age / tau)`, in seconds.
    pub recency_decay_tau_secs: f64,
    /// The weight of proximity for an anchor of now; it grows by up to `alpha_range` as the anchor ages.
    pub alpha_base: f64,
    pub alpha_range: f64,
    /// The time constant of that growth, in seconds.
    pub alpha_tau_secs: f64,
    /// The graph walk's teleport probability.
    pub ppr_damping: f32,
    /// A read by time narrowed by a scope widens to at most this multiple of the rows asked for ...
    pub temporal_widening_multiple: usize,
    /// ... and to at least this many rows.
    pub temporal_widening_floor: usize,
    /// A vector hit above this cosine with no word hit is a ghost, which the blend dampens.
    pub cosine_ghost_vector_threshold: f32,
    /// A space's list whose `(top - next) / top` lies under this is uniformly mediocre.
    pub context_pack_min_vector_score_gap_ratio: f32,
    /// A run of this many equal characters makes the question anomalous.
    pub context_pack_anomalous_repeat_run: usize,
    /// A sound key further than this normalized distance from the question's is no match ...
    pub phonetic_npd_threshold: f32,
    /// ... of the rest, those within this multiple of the nearest one's distance are kept ...
    pub phonetic_npd_keep_ratio: f32,
    /// ... nearest first, at most this many.
    pub phonetic_npd_cap: usize,
}

/// The value type of a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKind {
    Float,
    Integer,
}

/// The stage a number acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberStage {
    Time,
    Graph,
    Blend,
    Abstain,
    Sound,
}

/// The values one number may take: finite, and inside the bounds (an open side is `f64::MAX`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberRange {
    pub min: f64,
    pub max: f64,
    pub min_inclusive: bool,
    pub max_inclusive: bool,
}

impl NumberRange {
    const fn closed(min: f64, max: f64) -> Self {
        Self { min, max, min_inclusive: true, max_inclusive: true }
    }

    const fn positive() -> Self {
        Self { min: 0.0, max: f64::MAX, min_inclusive: false, max_inclusive: true }
    }

    const fn open(min: f64, max: f64) -> Self {
        Self { min, max, min_inclusive: false, max_inclusive: false }
    }

    pub fn contains(&self, value: f64) -> bool {
        let above_min = if self.min_inclusive { value >= self.min } else { value > self.min };
        let below_max = if self.max_inclusive { value <= self.max } else { value < self.max };
        value.is_finite() && above_min && below_max
    }
}

/// One number: its field name, type, range and stage. Every number is read when a question is ranked;
/// none is baked into an index.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberSpec {
    pub name: &'static str,
    pub kind: NumberKind,
    pub range: NumberRange,
    pub stage: NumberStage,
}

const fn spec(name: &'static str, kind: NumberKind, range: NumberRange, stage: NumberStage) -> NumberSpec {
    NumberSpec { name, kind, range, stage }
}

const NUMBER_COUNT: usize = 14;

/// In the order of the fields.
pub static RANKING_NUMBER_SPECS: [NumberSpec; NUMBER_COUNT] = [
    // The proximity blend divides by `1 - floor`.
    spec("temporal_floor", NumberKind::Float, NumberRange { min: 0.0, max: 1.0, min_inclusive: true, max_inclusive: false }, NumberStage::Time),
    spec("recency_decay_tau_secs", NumberKind::Float, NumberRange::positive(), NumberStage::Time),
    spec("alpha_base", NumberKind::Float, NumberRange::closed(0.0, 1.0), NumberStage::Time),
    spec("alpha_range", NumberKind::Float, NumberRange::closed(0.0, 1.0), NumberStage::Time),
    spec("alpha_tau_secs", NumberKind::Float, NumberRange::positive(), NumberStage::Time),
    spec("ppr_damping", NumberKind::Float, NumberRange::open(0.0, 1.0), NumberStage::Graph),
    spec("temporal_widening_multiple", NumberKind::Integer, NumberRange::closed(1.0, f64::MAX), NumberStage::Time),
    spec("temporal_widening_floor", NumberKind::Integer, NumberRange::closed(0.0, f64::MAX), NumberStage::Time),
    spec("cosine_ghost_vector_threshold", NumberKind::Float, NumberRange::closed(-1.0, 1.0), NumberStage::Blend),
    spec("context_pack_min_vector_score_gap_ratio", NumberKind::Float, NumberRange::closed(0.0, 1.0), NumberStage::Abstain),
    // A run of one would make every question anomalous.
    spec("context_pack_anomalous_repeat_run", NumberKind::Integer, NumberRange::closed(2.0, f64::MAX), NumberStage::Abstain),
    spec("phonetic_npd_threshold", NumberKind::Float, NumberRange::closed(0.0, f64::MAX), NumberStage::Sound),
    // Under 1 the nearest match itself would be dropped.
    spec("phonetic_npd_keep_ratio", NumberKind::Float, NumberRange::closed(1.0, f64::MAX), NumberStage::Sound),
    spec("phonetic_npd_cap", NumberKind::Integer, NumberRange::closed(1.0, f64::MAX), NumberStage::Sound),
];

/// A set refused: the first number outside its range, or a proximity weight that could pass 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NumbersRefused {
    OutOfRange { name: &'static str, value: f64 },
    ProximityWeightAboveOne { sum: f64 },
}

impl Default for RankingNumbers {
    fn default() -> Self {
        Self::shipped()
    }
}

impl RankingNumbers {
    /// Today's numbers.
    pub const fn shipped() -> Self {
        Self {
            temporal_floor: TEMPORAL_FLOOR,
            recency_decay_tau_secs: RECENCY_DECAY_TAU_SECS,
            alpha_base: ALPHA_BASE,
            alpha_range: ALPHA_RANGE,
            alpha_tau_secs: ALPHA_TAU_SECS,
            ppr_damping: 0.15,
            temporal_widening_multiple: 8,
            temporal_widening_floor: 4_000,
            cosine_ghost_vector_threshold: 0.3,
            context_pack_min_vector_score_gap_ratio: MIN_VECTOR_SCORE_GAP_RATIO,
            context_pack_anomalous_repeat_run: ANOMALOUS_REPEAT_RUN,
            phonetic_npd_threshold: 0.2,
            phonetic_npd_keep_ratio: 1.2,
            phonetic_npd_cap: 10,
        }
    }

    /// The numbers in the order of `RANKING_NUMBER_SPECS`; integers compared as `f64`, their bounds far
    /// below where that rounds.
    fn values(&self) -> [f64; NUMBER_COUNT] {
        [
            self.temporal_floor,
            self.recency_decay_tau_secs,
            self.alpha_base,
            self.alpha_range,
            self.alpha_tau_secs,
            f64::from(self.ppr_damping),
            self.temporal_widening_multiple as f64,
            self.temporal_widening_floor as f64,
            f64::from(self.cosine_ghost_vector_threshold),
            f64::from(self.context_pack_min_vector_score_gap_ratio),
            self.context_pack_anomalous_repeat_run as f64,
            f64::from(self.phonetic_npd_threshold),
            f64::from(self.phonetic_npd_keep_ratio),
            self.phonetic_npd_cap as f64,
        ]
    }

    /// Refuses a set with a number outside its range or not finite, or whose proximity weight could pass 1
    /// (`alpha_base + alpha_range > 1`), naming the first refused.
    pub fn checked(self) -> Result<Self, NumbersRefused> {
        for (spec, value) in RANKING_NUMBER_SPECS.iter().zip(self.values()) {
            if !spec.range.contains(value) {
                return Err(NumbersRefused::OutOfRange { name: spec.name, value });
            }
        }
        let sum = self.alpha_base + self.alpha_range;
        if sum > 1.0 {
            return Err(NumbersRefused::ProximityWeightAboveOne { sum });
        }
        Ok(self)
    }

    /// The rows a read by time narrowed by a scope may widen to for `requested` rows: at most
    /// `temporal_widening_multiple` times them, and at least `temporal_widening_floor`.
    pub fn temporal_widening_bound(&self, requested: usize) -> usize {
        requested
            .saturating_mul(self.temporal_widening_multiple)
            .max(self.temporal_widening_floor)
    }

    /// The rows a read by time asks for: `requested` when no scope widens it (or none were asked for);
    /// else as many as the vault holds, counted up to the bound, never fewer than asked nor past the bound.
    pub fn temporal_widened_request(&self, requested: usize, scope_widens: bool, rows_counted_to_bound: usize) -> usize {
        if !scope_widens || requested == 0 {
            return requested;
        }
        requested.max(rows_counted_to_bound).min(self.temporal_widening_bound(requested))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todays_numbers_pass_their_own_check() {
        assert_eq!(RankingNumbers::shipped().checked(), Ok(RankingNumbers::shipped()));
        assert_eq!(RANKING_NUMBER_SPECS.len(), NUMBER_COUNT);
    }

    #[test]
    fn a_number_outside_its_range_is_refused_by_name() {
        let refused = |numbers: RankingNumbers| numbers.checked().err();
        let shipped = RankingNumbers::shipped();
        assert_eq!(refused(RankingNumbers { temporal_floor: 1.0, ..shipped }), Some(NumbersRefused::OutOfRange { name: "temporal_floor", value: 1.0 }));
        assert_eq!(refused(RankingNumbers { ppr_damping: 0.0, ..shipped }), Some(NumbersRefused::OutOfRange { name: "ppr_damping", value: 0.0 }));
        assert_eq!(refused(RankingNumbers { context_pack_anomalous_repeat_run: 1, ..shipped }), Some(NumbersRefused::OutOfRange { name: "context_pack_anomalous_repeat_run", value: 1.0 }));
        assert_eq!(refused(RankingNumbers { phonetic_npd_keep_ratio: 0.9, ..shipped }).map(|_| ()), Some(()));
        assert!(matches!(refused(RankingNumbers { recency_decay_tau_secs: f64::NAN, ..shipped }), Some(NumbersRefused::OutOfRange { name: "recency_decay_tau_secs", .. })));
        assert_eq!(refused(RankingNumbers { alpha_base: 0.8, alpha_range: 0.3, ..shipped }).map(|_| ()), Some(()));
    }

    #[test]
    fn a_set_reads_back_as_written_and_a_cut_set_is_refused() {
        let mut bytes = postcard::to_allocvec(&RankingNumbers::shipped()).expect("encode");
        let read: RankingNumbers = postcard::from_bytes(&bytes).expect("decode");
        assert_eq!(read, RankingNumbers::shipped());
        bytes.truncate(bytes.len() - 1);
        assert!(postcard::from_bytes::<RankingNumbers>(&bytes).is_err());
    }

    #[test]
    fn a_scoped_read_by_time_widens_by_the_multiple_and_to_the_floor() {
        let numbers = RankingNumbers::shipped();
        assert_eq!(numbers.temporal_widening_bound(10), 4_000);
        assert_eq!(numbers.temporal_widening_bound(1_000), 8_000);
        assert_eq!(numbers.temporal_widening_bound(usize::MAX), usize::MAX);
        assert_eq!(numbers.temporal_widened_request(10, false, 9_000), 10);
        assert_eq!(numbers.temporal_widened_request(0, true, 9_000), 0);
        assert_eq!(numbers.temporal_widened_request(10, true, 9_000), 4_000);
        assert_eq!(numbers.temporal_widened_request(10, true, 25), 25);
    }
}
