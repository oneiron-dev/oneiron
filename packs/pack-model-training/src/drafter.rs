//! The drafter's evaluation, its pure part (ported from old `crates/oneiron-server/src/models/drafter_evaluator.rs`):
//! the evaluation's seed is fixed. The serving of a drafter, its activation and the way back to the stock drafter are
//! `local-inference`'s and `model-routing`'s; the loop that read every 5 s and its three 30-minute waits became the
//! one Setting `train.drafter.ready_deadline_secs`, and the most divergences followed is
//! `train.drafter.followed_divergences_max`; neither is set until somebody sets it: no deadline, and every
//! divergence is followed.

/// The seed every evaluation's calls carry (old `EVALUATION_SEED`): the same cases give the same answers.
pub const EVALUATION_SEED: u64 = 0x0D2A_F7E2;
