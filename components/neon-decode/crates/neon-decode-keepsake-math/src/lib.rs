// SPDX-License-Identifier: Apache-2.0
//! Hot F32 arithmetic kernels for the CPU keepsake forward pass.
//!
//! Kept in a zero-dependency workspace member so `[profile.release-hot]` can
//! compile only this arithmetic at `opt-level = 3` while the rest of the
//! worker binary stays at `opt-level = "z"`. Public entrypoints are marked
//! `#[inline(never)]` so fat LTO does not inline them into `minsize` callers.
//!
//! The functions in this file are the scalar definitions. [`simd`] computes
//! the same bits several rows at a time and is what the worker runs.

pub mod simd;

#[inline]
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sum = 0.0f32;
    for (&x, &y) in a.iter().zip(b.iter()) {
        sum += x * y;
    }
    sum
}

/// Row-major F32 matrix-vector product `out[r] = dot(weight[r], input)`.
///
/// Accumulates four output rows simultaneously to expose ILP and reuse
/// `input`, while keeping every row's left-to-right IEEE-754 addition order
/// bit-identical to scalar `dot`.
#[inline(never)]
pub fn matvec(weight: &[f32], input: &[f32], out: &mut [f32]) -> Result<(), String> {
    let cols = input.len();
    if cols == 0 || weight.len() % cols != 0 {
        return Err("matvec shape mismatch".to_string());
    }
    let rows = weight.len() / cols;
    if out.len() != rows {
        return Err("matvec shape mismatch".to_string());
    }
    let mut r = 0usize;
    while r + 4 <= rows {
        let base = r * cols;
        let r0 = &weight[base..base + cols];
        let r1 = &weight[base + cols..base + 2 * cols];
        let r2 = &weight[base + 2 * cols..base + 3 * cols];
        let r3 = &weight[base + 3 * cols..base + 4 * cols];
        let (mut s0, mut s1, mut s2, mut s3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for j in 0..cols {
            let x = input[j];
            s0 += r0[j] * x;
            s1 += r1[j] * x;
            s2 += r2[j] * x;
            s3 += r3[j] * x;
        }
        out[r] = s0;
        out[r + 1] = s1;
        out[r + 2] = s2;
        out[r + 3] = s3;
        r += 4;
    }
    while r < rows {
        let base = r * cols;
        out[r] = dot(&weight[base..base + cols], input);
        r += 1;
    }
    Ok(())
}

#[inline(never)]
pub fn rms_norm(out: &mut [f32], x: &[f32], weight: &[f32], eps: f32) -> Result<(), String> {
    if x.is_empty() || out.len() != x.len() || weight.len() != x.len() {
        return Err("RMSNorm shape mismatch".to_string());
    }
    let mut sum = 0.0f32;
    for &value in x {
        sum += value * value;
    }
    let mean = sum / x.len() as f32;
    let inv = 1.0 / (mean + eps).sqrt();
    for i in 0..x.len() {
        out[i] = x[i] * inv * weight[i];
    }
    Ok(())
}

#[inline(never)]
pub fn apply_rope(
    vec: &mut [f32],
    heads: usize,
    head_dim: usize,
    rope_dim: usize,
    cos: &[f32],
    sin: &[f32],
) {
    let pairs = rope_dim / 2;
    for head in 0..heads {
        let base = head * head_dim;
        for j in 0..pairs {
            let i = base + 2 * j;
            let a = vec[i];
            let b = vec[i + 1];
            vec[i] = a * cos[j] - b * sin[j];
            vec[i + 1] = a * sin[j] + b * cos[j];
        }
    }
}

#[inline]
fn softmax(scores: &mut [f32]) {
    if scores.is_empty() {
        return;
    }
    let mut max = f32::NEG_INFINITY;
    for &value in scores.iter() {
        if value > max {
            max = value;
        }
    }
    let mut sum = 0.0f32;
    for value in scores.iter_mut() {
        *value = (*value - max).exp();
        sum += *value;
    }
    let inv = 1.0 / sum;
    for value in scores.iter_mut() {
        *value *= inv;
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub fn attention_step(
    q: &[f32],
    k_cache: &[f32],
    v_cache: &[f32],
    scores: &mut [f32],
    attn: &mut [f32],
    n_head: usize,
    n_kv_head: usize,
    head_dim: usize,
    kv_dim: usize,
    attn_scale: f32,
    pos: usize,
) {
    let group = n_head / n_kv_head;
    for head in 0..n_head {
        let kv_head = head / group;
        let q_start = head * head_dim;
        let q_slice = &q[q_start..q_start + head_dim];
        for t in 0..=pos {
            let k_start = t * kv_dim + kv_head * head_dim;
            let k_slice = &k_cache[k_start..k_start + head_dim];
            scores[t] = dot(q_slice, k_slice) * attn_scale;
        }
        softmax(&mut scores[..=pos]);
        let attn_start = head * head_dim;
        let out_slice = &mut attn[attn_start..attn_start + head_dim];
        out_slice.fill(0.0);
        for t in 0..=pos {
            let prob = scores[t];
            let v_start = t * kv_dim + kv_head * head_dim;
            let v_slice = &v_cache[v_start..v_start + head_dim];
            for i in 0..head_dim {
                out_slice[i] += prob * v_slice[i];
            }
        }
    }
}

#[inline(never)]
pub fn swiglu_mul(gate: &mut [f32], up: &[f32]) {
    for (g, &u) in gate.iter_mut().zip(up.iter()) {
        *g = (*g / (1.0 + (-*g).exp())) * u;
    }
}

#[inline(never)]
pub fn add_assign(dst: &mut [f32], src: &[f32]) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d += s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matvec_4row_is_bit_identical_to_scalar_dot() {
        for &(rows, cols) in &[(1, 1), (3, 7), (4, 16), (5, 17), (13, 128), (64, 512)] {
            let mut s = 0x1234_5678_9abc_def0u64 ^ ((rows as u64) << 16) ^ (cols as u64);
            let mut next = || {
                s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = s;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                (((z ^ (z >> 31)) >> 11) as f64 / 9007199254740992.0 * 2.0 - 1.0) as f32
            };
            let w: Vec<f32> = (0..rows * cols).map(|_| next()).collect();
            let x: Vec<f32> = (0..cols).map(|_| next()).collect();
            let mut out = vec![0.0f32; rows];
            matvec(&w, &x, &mut out).unwrap();
            for r in 0..rows {
                let expected = dot(&w[r * cols..(r + 1) * cols], &x);
                assert_eq!(out[r].to_bits(), expected.to_bits(), "row {r} ({rows}x{cols})");
            }
        }
    }

    #[test]
    fn norm_rope_swiglu_and_add_work() {
        let mut out = [0.0f32; 4];
        rms_norm(&mut out, &[1.0, -1.0, 1.0, -1.0], &[2.0; 4], 0.0).unwrap();
        for (a, b) in out.iter().zip([2.0, -2.0, 2.0, -2.0]) {
            assert!((a - b).abs() < 1e-6);
        }
        let mut v = [1.0f32, 0.0, 0.0, 1.0];
        apply_rope(&mut v, 1, 4, 4, &[0.0, 1.0], &[1.0, 0.0]);
        assert!((v[0] - 0.0).abs() < 1e-6 && (v[1] - 1.0).abs() < 1e-6);
        assert!((v[2] - 0.0).abs() < 1e-6 && (v[3] - 1.0).abs() < 1e-6);
        let mut g = [0.0f32, 2.0];
        swiglu_mul(&mut g, &[3.0, 1.0]);
        assert!((g[0] - 0.0).abs() < 1e-6);
        assert!((g[1] - (2.0 / (1.0 + (-2.0f32).exp()))).abs() < 1e-6);
        add_assign(&mut g, &[1.0, -1.0]);
        assert!((g[0] - 1.0).abs() < 1e-6);
    }
}
