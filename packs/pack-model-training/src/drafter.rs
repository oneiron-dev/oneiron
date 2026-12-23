//! The drafter's evaluation, its pure part (ported from old `crates/oneiron-server/src/models/drafter_evaluator.rs`):
//! a drafted answer is compared with the target model's own answer pass by pass, and a difference counts as a tie
//! only where the two tokens are the target's own top two within the tolerance. The evaluation's seed is fixed. The
//! serving of a drafter, its activation and the way back to the stock drafter are `local-inference`'s and
//! `model-routing`'s; the loop that read every 5 s and its three 30-minute waits became the one Setting
//! `train.drafter.ready_deadline_secs`, and the most divergences followed is `train.drafter.followed_divergences_max`;
//! neither is set until somebody sets it: no deadline, and every divergence is followed.

/// The seed every evaluation's calls carry (old `EVALUATION_SEED`): the same cases give the same answers.
pub const EVALUATION_SEED: u64 = 0x0D2A_F7E2;

/// One pass of one answer: its phase and the token ids it produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    pub phase: String,
    pub ids: Vec<u32>,
}

/// Where a drafted answer first differs from the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Divergence {
    None,
    /// At this pass's position.
    At { pass: usize, position: usize },
    /// Their passes differ in phase, count or length with no token between them: no tie accounts for it.
    Shape,
}

/// The first place the drafted passes differ from the reference (old `first_divergence`, rule for rule).
pub fn first_divergence(reference: &[Pass], drafted: &[Pass]) -> Divergence {
    for (pass, (left, right)) in reference.iter().zip(drafted).enumerate() {
        if left.phase != right.phase {
            return Divergence::Shape;
        }
        if let Some(position) = left.ids.iter().zip(&right.ids).position(|(a, b)| a != b) {
            return Divergence::At { pass, position };
        }
        if left.ids.len() != right.ids.len() {
            return Divergence::Shape;
        }
    }
    if reference.len() == drafted.len() { Divergence::None } else { Divergence::Shape }
}

/// Whether the reference token and the drafted one are the target alone's top two, `top` = (id, logit, id, logit),
/// within `epsilon` of each other (old `allowed_tie`). An epsilon that is not a number allows none.
pub fn allowed_tie(top: (u32, f64, u32, f64), reference: u32, drafted: u32, epsilon: f64) -> bool {
    let (first, first_logit, second, second_logit) = top;
    reference != drafted
        && ((first == reference && second == drafted) || (first == drafted && second == reference))
        && (first_logit - second_logit).abs() <= epsilon
}
