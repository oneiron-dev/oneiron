//! The plain fp32 reference of the fused cross-entropy forward: the same loss as the kernels kept in `components/`,
//! computed the obvious way on the CPU. Every logit of a row is made and kept, then the loss is taken from them.
//!
//! The loss of row `r` with target `t`: `ln(sum over v of exp(h_r . e_v)) - h_r . e_t`, where `h_r` is the row's
//! hidden state and `e_v` the output embedding of vocabulary entry `v`.

use crate::refusal::Refusal;

/// Rounds an fp32 value to bf16 (nearest, ties to even): the 16 bits a bf16 kernel input holds.
pub fn to_bf16(value: f32) -> u16 {
    let bits = value.to_bits();
    if value.is_nan() {
        return ((bits >> 16) as u16) | 0x0040;
    }
    let half_or_even = 0x7FFF + ((bits >> 16) & 1);
    (bits.wrapping_add(half_or_even) >> 16) as u16
}

/// Widens bf16 bits to the fp32 value they are (exact).
pub fn from_bf16(bits: u16) -> f32 {
    f32::from_bits(u32::from(bits) << 16)
}

/// The loss of every row.
///
/// `hidden` is `targets.len()` rows of `width` values, `embedding` is `vocab` rows of `width` values, both row by
/// row; `targets[r]` is the vocabulary entry row `r` should have named.
pub fn fused_cross_entropy(
    hidden: &[f32],
    embedding: &[f32],
    targets: &[u32],
    width: usize,
    vocab: usize,
) -> Result<Vec<f32>, Refusal> {
    if width == 0 || vocab == 0 {
        return Err(Refusal::Size {
            why: "a cross-entropy over no width or no vocabulary",
        });
    }
    if width.checked_mul(targets.len()) != Some(hidden.len()) {
        return Err(Refusal::Size {
            why: "the hidden states are not a row of the width per target",
        });
    }
    if width.checked_mul(vocab) != Some(embedding.len()) {
        return Err(Refusal::Size {
            why: "the embedding is not a row of the width per entry",
        });
    }
    if targets.iter().any(|target| *target as usize >= vocab) {
        return Err(Refusal::Size {
            why: "a target outside the vocabulary",
        });
    }
    let mut losses = Vec::with_capacity(targets.len());
    for (row, target) in hidden.chunks_exact(width).zip(targets) {
        let logits: Vec<f32> = embedding
            .chunks_exact(width)
            .map(|entry| row.iter().zip(entry).map(|(h, e)| h * e).sum())
            .collect();
        let top = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let sum: f32 = logits.iter().map(|logit| (logit - top).exp()).sum();
        losses.push(top + sum.ln() - logits[*target as usize]);
    }
    Ok(losses)
}
