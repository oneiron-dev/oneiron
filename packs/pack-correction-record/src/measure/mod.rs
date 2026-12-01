//! The measure of a change: pure code, values in and values out. PORT of the old
//! `crates/oneiron/src/edit_distance/delta/schema.rs` (`OpsSummary`, `d_norm`, the measure's version) and of the
//! old `graduation/posterior.rs` (the streak's lower bound); the text lane is a COPY ([`text_diff`]).

pub mod text_diff;

use crate::forms::{Counts, Lane, Measured};

/// The version of the measure's code. It moves only when a lane's counting changes; each record names it, and a new
/// measure rewrites no old record. 1: the first measure of this pack (the old engine's "2.0.0" text lane).
pub const MEASURE_VERSION: u32 = 1;

/// The ratified tenth: a moved unit charges `2 · MOVE_DISCOUNT` where the delete-plus-insert it stands for charges 2.
/// The text lane chooses its direction with it; the record's size uses the weight in force
/// (`correction.measure.moved`), which the record names.
pub const MOVE_DISCOUNT: f32 = 0.1;

/// The edit mass behind a measure, in the unit its lane counts. `moved` is the discount channel: a producer that
/// detects a move records the relocated units here and leaves them out of `ins` and `del`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpsSummary {
    pub ins: u32,
    pub del: u32,
    pub kept: u32,
    pub moved: u32,
    /// The producer hit its own cost cap: the counts are an upper bound.
    pub approx: bool,
}

impl OpsSummary {
    /// `clamp(edit_mass / (len_before + len_after), 0, 1)` at the ratified tenth. The denominator SUMS the lengths (a
    /// full replacement scores exactly 1); a zero-length window scores 0.
    #[must_use]
    pub fn d_norm(self, len_before: u32, len_after: u32) -> f32 {
        let window = len_before.saturating_add(len_after);
        if window == 0 {
            return 0.0;
        }
        let relocated = f64::from(2.0 * MOVE_DISCOUNT) * f64::from(self.moved);
        let mass = f64::from(self.ins) + f64::from(self.del) + relocated;
        (mass / f64::from(window)).clamp(0.0, 1.0) as f32
    }
}

/// The size of a change per mille at a moved weight per mille (what one moved unit costs against one added or
/// removed unit; today 200, the old `2 · MOVE_DISCOUNT`), in whole numbers:
/// `clamp(((ins + del) · 1000 + weight · moved) / (len_before + len_after), 0, 1000)`. A zero window is 0.
#[must_use]
pub fn size_per_mille(ops: OpsSummary, len_before: u32, len_after: u32, moved_per_mille: u32) -> u32 {
    let window = u64::from(len_before) + u64::from(len_after);
    if window == 0 {
        return 0;
    }
    let mass = (u64::from(ops.ins) + u64::from(ops.del)) * 1000 + u64::from(moved_per_mille) * u64::from(ops.moved);
    u32::try_from((mass / window).min(1000)).unwrap_or(1000)
}

/// Shared with the text lane's counts.
pub(crate) fn u32_saturating(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// The text lane: two texts, measured in characters of their whitespace-collapsed words.
#[must_use]
pub fn measure_texts(before: &str, after: &str, moved_per_mille: u32) -> Measured {
    let diff = text_diff::myers_line_diff(before, after);
    let ops = diff.ops;
    Measured {
        lane: Lane::TextDiff,
        counts: Counts { added: ops.ins, removed: ops.del, kept: ops.kept, moved: ops.moved, approx: ops.approx },
        size_per_mille: size_per_mille(ops, diff.len_before, diff.len_after, moved_per_mille),
        measure_version: MEASURE_VERSION,
        moved_per_mille,
    }
}

/// One-sided 95% normal quantile over the Beta standard deviation (old `graduation/posterior.rs`).
const POSTERIOR_GUARD_Z: f64 = 1.645;
/// The uniform Beta(1, 1) prior: no subject is born trusted, and none is born suspect.
const POSTERIOR_PRIOR: f64 = 1.0;

/// The lower bound of the Beta posterior, per mille, for `wins` untouched in a row against `losses` corrections ever
/// drawn (old `posterior_lower_bound`, clamped to `[0, 1]`, read in whole per mille).
#[must_use]
pub fn posterior_lower_bound_per_mille(wins: u32, losses: u32) -> u32 {
    let alpha = POSTERIOR_PRIOR + f64::from(wins);
    let beta = POSTERIOR_PRIOR + f64::from(losses);
    let total = alpha + beta;
    let std_dev = (alpha * beta / (total * total * (total + 1.0))).sqrt();
    let bound = (alpha / total - POSTERIOR_GUARD_Z * std_dev).clamp(0.0, 1.0);
    (bound * 1000.0).floor() as u32
}
