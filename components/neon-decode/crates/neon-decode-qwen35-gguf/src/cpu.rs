// SPDX-License-Identifier: Apache-2.0
//! Deterministic F32 CPU forward pass for plain Qwen3.5 GGUF models.
//!
//! This is the reference engine for Recipe G: it mirrors llama.cpp
//! b13468 (`ref-llama-b13468-qwen35.cpp` plus the ggml kernels it lowers
//! to) operation-for-operation, and matches the shared numeric contract
//! in `metal/qwen35_oracle.h` (the pure-C11 oracle for the Metal backend):
//! dot products accumulate sequentially in `f64` and round once to `f32`,
//! elementwise ops stay in `f32`, and no `mul_add` contraction is used.
//!
//! Layer wiring (per transformer block, matching `build_layer_attn` and
//! `build_layer_attn_linear` in the reference graph):
//!
//! * `x = x + attn(rms_norm(x, attn_norm))`, then
//!   `x = x + ffn(rms_norm(x, post_attention_norm))` (dense SwiGLU);
//! * final `rms_norm(x, output_norm)`, then the `output` projection, or
//!   the tied `token_embd` projection when no `output.weight` exists.
//! * RMSNorm weights are used as stored (no `+1` offset for qwen35):
//!   `y[i] = (x[i] * scale) * w[i]`, `scale = 1/sqrt(mean(x^2) + eps)`.
//!
//! Recurrent GDN layers (`Hp::recurrent`):
//!
//! * Projections from the normed input: `qkv_mixed` (`[q | k | v]`,
//!   `2*key_dim + inner` rows, `key_dim = state*groups`), gate `z`
//!   (`inner` rows), `beta_raw` / `alpha_raw` (`rank` rows each).
//!   Fused `attn_qkv_gate.weight` holds `[qkv_mixed | z]`; fused
//!   `ssm_beta_alpha.weight` / `ssm_beta_alpha_cat.weight` holds
//!   `[beta | alpha]`; split forms are `attn_qkv.weight` +
//!   `attn_gate.weight` (or `attn_z.weight`) and `ssm_beta.weight` +
//!   `ssm_alpha.weight`, exactly the forms `gguf.rs` accepts.
//! * `beta = sigmoid(beta_raw)`;
//!   `gate = softplus(alpha_raw + ssm_dt.bias) * ssm_a` where the stored
//!   `ssm_a` already holds `-exp(A_log)` (used directly, never logged);
//!   per-v-head decay is `exp(gate)`.
//! * Causal conv1d over `qkv_mixed` with `ssm_conv1d.weight`
//!   (GGML dims `[conv, conv_dim]`, tap 0 multiplies the oldest window
//!   element), then SiLU. The streaming history holds the previous
//!   `conv-1` inputs per channel in `[slot][channel]` order, oldest
//!   slot first (zero-filled at sequence start).
//! * `q`/`k` per k-head are L2-normalised with the b13468
//!   `build_gdn_l2_norm`: `scale(rms_norm(x, eps/n), 1/sqrt(n))`, i.e.
//!   `y[i] = (x[i] * s1) * s2` with `s1 = 1/sqrt(mean(x^2) + eps/n)` and
//!   `s2 = 1/sqrt(n)` -- overall `x / sqrt(sum(x^2) + eps)` (`eps` inside
//!   the sqrt), `n = state`. `v` is not normalised.
//! * Delta rule per v-head `hv`, with the k-head taken modulo the
//!   k-head count (`k_head = hv % groups`, the ggml kernel repeat):
//!   state layout is ggml storage order, `state[j*dk + i] = S[i][j]`
//!   (`j` over `dv = inner/rank` v-dim, `i` over `dk = state` k-dim).
//!   Order is decay first, then the delta update, then the output read:
//!   `S *= exp(gate)`; `delta[j] = (v[j] - sum_i S[i][j]*k[i]) * beta`;
//!   `S[i][j] += delta[j] * k[i]`; `out[j] = (sum_i S[i][j]*q[i]) * scale`
//!   with `scale = 1/sqrt(dv)` applied after the dot.
//! * Gated RMSNorm: `rms_norm(out, ssm_norm) * silu(z)` per v-head, then
//!   the `ssm_out` projection (`[inner, embd]`).
//!
//! Full-attention layers (GQA):
//!
//! * `attn_q.weight` is query+gate fused per head (rows
//!   `[q_h | gate_h]` per head, as in the real file), or a separate
//!   `attn_gate.weight` / `attn_z.weight` supplies the gate, or a fused
//!   `attn_qkv.weight` holds `[q+gate | k | v]` -- the forms `gguf.rs`
//!   accepts. Q/K per head get RMSNorm (`attn_q_norm` / `attn_k_norm`,
//!   no norm on V), then partial MRoPE: NEOX pairs `(i, i + rope_dim/2)`
//!   for `i < rope_dim/2`, dims at or past `rope_dim` untouched, angle
//!   `pos_axis * freq_base^(-2i/rope_dim)` advanced by repeated
//!   multiplication by `freq_base^(-2/rope_dim)`, sector
//!   `i % sum(sections)` selecting the axis (`pos` per axis). Text
//!   decode uses the token position on all four axes, which reduces to
//!   plain NEOX RoPE. Q-head `h` reads kv-head `h * kv_heads / heads`.
//! * Attention scale `1/sqrt(head_dim)`, softmax (max-subtracted) over
//!   all cached positions including the current token.
//! * KV cache is Q8_0, as in Recipe G: the cache stores the actual
//!   packed Q8_0 bytes per 32-element block (`[scale: u16 LE][qs: 32xi8]`,
//!   `d = amax/127`, stored `f16(d)` scale, `round-half-away(x/d)`
//!   clamped to `[-128, 127]`), exactly the `q35_q8_0_*` oracle path,
//!   and K/V are dequantised from those bytes at attention read.
//!   `forward` rejects a `head_dim` that is not a multiple of 32 (such
//!   shapes cannot be Q8_0 GGML rows).
//! * Hadamard rotation (`attn_rot`, on by default when the KV cache is
//!   quantized): when `head_dim % 64 == 0`, Q and K are rotated after
//!   RoPE (before K quantisation) in chunks of the largest power of two
//!   dividing `head_dim` (256 on the real file), V is rotated before V
//!   quantisation in 64-element blocks, and the attention output is
//!   rotated again in 64-element blocks (the orthonormal Sylvester
//!   transform is its own inverse) before the `sigmoid(gate)` multiply
//!   and `attn_output` projection. `head_dim = 32` (or any
//!   `head_dim % 64 != 0`) disables rotation everywhere. The transform
//!   is the butterfly form: stages `(u+v, u-v)` for `len = 1, 2, ...`,
//!   then one multiply by `1/sqrt(chunk)` per element.
//!
//! `forward` processes tokens sequentially at positions
//! `cache.pos, cache.pos+1, ...` and returns the logits after the last
//! token. Weights are dequantised row by row through `crate::quant`
//! (no whole-matrix materialisation and no weight cache), so this is a
//! correctness reference, not a speed engine: the worker runs
//! `crate::engine`, which the tests hold to the bits of this file. `CpuCache` state is only
//! mutated through `forward`; cloning it snapshots a continuation.

use crate::gguf::{Block, Hp, Model};
use crate::quant::{dequant, f16_to_f32, f32_to_f16, row_bytes, Q8_0_BLOCK_BYTES};
use crate::Result;

/// Per-sequence recurrent + KV state for [`forward`].
///
/// Lazily sized from the model hyperparameters on first use; reusing a
/// cache with a model whose dimensions differ is an error. Clone it to
/// branch a continuation from an earlier position.
#[derive(Clone, Debug, Default)]
pub struct CpuCache {
    /// Next token position to process.
    pos: usize,
    /// Hyperparameter fingerprint the state was sized for.
    fingerprint: Vec<usize>,
    /// Per recurrent layer: previous `conv-1` conv inputs in
    /// `[slot][channel]` order (oldest slot first); empty elsewhere.
    conv_hist: Vec<Vec<f32>>,
    /// Per recurrent layer: GDN state in ggml storage order,
    /// `state[vh][j*dk + i]`; empty elsewhere.
    gdn_state: Vec<Vec<f32>>,
    /// Per full-attention layer: packed rotated Q8_0 K bytes in
    /// `[token][kv_head][block][34]` order (`head_dim/32` blocks per
    /// token/head); empty elsewhere.
    kv_k: Vec<Vec<u8>>,
    /// Per full-attention layer: packed rotated Q8_0 V bytes, same
    /// layout (`value_dim/32` blocks per token/head); empty elsewhere.
    kv_v: Vec<Vec<u8>>,
}

/// Derived dimensions shared by the layer implementations.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dims {
    /// GDN value-head dim, `inner / rank` (equals `state` in valid models).
    pub(crate) head_v: usize,
    /// GDN q/k total dim, `state * groups`.
    pub(crate) key_dim: usize,
    /// GDN conv dim, `2*key_dim + inner`.
    pub(crate) conv_dim: usize,
    /// Full-attention q dim, `heads * head_dim`.
    pub(crate) q_dim: usize,
    /// Full-attention kv dim per tensor, `kv_heads * head_dim`.
    pub(crate) kv_dim: usize,
}

pub(crate) fn derived(hp: &Hp) -> Result<Dims> {
    if hp.layers == 0 || hp.embd == 0 || hp.ff == 0 {
        return Err("qwen35 layers/embd/ff must be nonzero".to_string());
    }
    if hp.heads == 0 || hp.kv_heads == 0 || hp.heads % hp.kv_heads != 0 {
        return Err("qwen35 head_count_kv must be nonzero and divide head_count".to_string());
    }
    if hp.head_dim == 0 || hp.head_dim != hp.value_dim {
        return Err("qwen35 key_length and value_length must match and be nonzero".to_string());
    }
    if hp.head_dim % 32 != 0 {
        return Err(format!("qwen35 head_dim {} is not a multiple of 32 (Q8_0 KV cache)", hp.head_dim));
    }
    if hp.groups == 0 || hp.rank == 0 || hp.state == 0 || hp.conv == 0 {
        return Err("qwen35 ssm group_count/time_step_rank/state_size/conv_kernel must be nonzero".to_string());
    }
    let inner_default = hp.rank.checked_mul(hp.state).ok_or_else(|| "gdn inner size overflow".to_string())?;
    if hp.inner != inner_default {
        return Err(format!("qwen35 ssm inner_size {} != time_step_rank * state_size ({inner_default})", hp.inner));
    }
    let head_v = hp.inner / hp.rank;
    let key_dim = hp.state.checked_mul(hp.groups).ok_or_else(|| "gdn key dim overflow".to_string())?;
    let conv_dim = key_dim.checked_mul(2).and_then(|v| v.checked_add(hp.inner)).ok_or_else(|| "gdn conv dim overflow".to_string())?;
    let q_dim = hp.heads.checked_mul(hp.head_dim).ok_or_else(|| "attention q dim overflow".to_string())?;
    let kv_dim = hp.kv_heads.checked_mul(hp.head_dim).ok_or_else(|| "attention kv dim overflow".to_string())?;
    Ok(Dims { head_v, key_dim, conv_dim, q_dim, kv_dim })
}

pub(crate) fn fingerprint(hp: &Hp) -> Vec<usize> {
    vec![
        hp.layers, hp.embd, hp.ff, hp.heads, hp.kv_heads, hp.head_dim, hp.value_dim,
        hp.interval, hp.rope_dim, hp.conv, hp.inner, hp.state, hp.rank, hp.groups,
        hp.vocab, hp.context, hp.sections[0], hp.sections[1], hp.sections[2],
        hp.sections[3], hp.eps.to_bits() as usize, hp.freq_base.to_bits() as usize,
    ]
}

fn ensure_cache(cache: &mut CpuCache, hp: &Hp, dims: &Dims) -> Result<()> {
    let fp = fingerprint(hp);
    if cache.fingerprint.is_empty() {
        if cache.pos != 0 {
            return Err("cache has a position but no initialized state".to_string());
        }
        cache.conv_hist = (0..hp.layers)
            .map(|i| {
                if hp.recurrent(i) {
                    vec![0.0f32; (hp.conv - 1) * dims.conv_dim]
                } else {
                    Vec::new()
                }
            })
            .collect();
        cache.gdn_state = (0..hp.layers)
            .map(|i| {
                if hp.recurrent(i) {
                    vec![0.0f32; hp.rank * hp.state * dims.head_v]
                } else {
                    Vec::new()
                }
            })
            .collect();
        cache.kv_k = (0..hp.layers).map(|_| Vec::new()).collect();
        cache.kv_v = (0..hp.layers).map(|_| Vec::new()).collect();
        cache.fingerprint = fp;
        return Ok(());
    }
    if cache.fingerprint != fp {
        return Err("cache was initialized for a different model shape".to_string());
    }
    if cache.conv_hist.len() != hp.layers
        || cache.gdn_state.len() != hp.layers
        || cache.kv_k.len() != hp.layers
        || cache.kv_v.len() != hp.layers
    {
        return Err("cache state is inconsistent with the model".to_string());
    }
    Ok(())
}

/// Sequential dot product accumulated in `f64`, rounded once to `f32`
/// (the oracle / scalar ggml reduction order).
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    debug_assert_eq!(a.len(), b.len());
    let mut acc = 0.0f64;
    for i in 0..a.len() {
        acc += a[i] as f64 * b[i] as f64;
    }
    acc as f32
}

pub(crate) fn sigmoid(x: f32) -> f32 {
    1.0f32 / (1.0 + (-x).exp())
}

pub(crate) fn silu(x: f32) -> f32 {
    x / (1.0 + (-x).exp())
}

pub(crate) fn softplus(x: f32) -> f32 {
    if x >= 20.0 {
        x
    } else {
        x.exp().ln_1p()
    }
}

/// RMSNorm with weight: `(x * scale) * w` per element, sum in `f64`.
pub(crate) fn rms_norm(x: &[f32], w: &[f32], eps: f32) -> Vec<f32> {
    debug_assert_eq!(x.len(), w.len());
    if x.is_empty() {
        return Vec::new();
    }
    let mut sum = 0.0f64;
    for &v in x {
        sum += (v * v) as f64;
    }
    let mean = (sum / x.len() as f64) as f32;
    let scale = 1.0f32 / (mean + eps).sqrt();
    x.iter().zip(w.iter()).map(|(&v, &wi)| (v * scale) * wi).collect()
}

/// GDN L2 norm in place: `scale(rms_norm(x, eps/n), 1/sqrt(n))`.
pub(crate) fn l2_norm(x: &mut [f32], eps: f32) {
    if x.is_empty() {
        return;
    }
    let mut sum = 0.0f64;
    for &v in x.iter() {
        sum += (v * v) as f64;
    }
    let n = x.len() as f32;
    let mean = (sum / x.len() as f64) as f32;
    let s1 = 1.0f32 / (mean + eps / n).sqrt();
    let s2 = 1.0f32 / n.sqrt();
    for v in x.iter_mut() {
        *v = (*v * s1) * s2;
    }
}

/// Gated RMSNorm: `rms_norm(x, w) * silu(z)` per element.
pub(crate) fn gated_rms_norm(x: &[f32], w: &[f32], z: &[f32], eps: f32) -> Vec<f32> {
    debug_assert_eq!(x.len(), w.len());
    debug_assert_eq!(x.len(), z.len());
    if x.is_empty() {
        return Vec::new();
    }
    let mut sum = 0.0f64;
    for &v in x {
        sum += (v * v) as f64;
    }
    let mean = (sum / x.len() as f64) as f32;
    let scale = 1.0f32 / (mean + eps).sqrt();
    x.iter()
        .zip(w.iter())
        .zip(z.iter())
        .map(|((&v, &wi), &zi)| ((v * scale) * wi) * silu(zi))
        .collect()
}

/// Largest power-of-two chunk dividing `head_dim` for Q/K rotation,
/// or 0 when rotation is disabled (`head_dim % 64 != 0`).
pub(crate) fn hadamard_chunk_k(head_dim: usize) -> usize {
    if head_dim == 0 || head_dim % 64 != 0 {
        return 0;
    }
    let mut c = 64usize;
    while head_dim % (2 * c) == 0 {
        c *= 2;
    }
    c
}

/// V / attention-output rotation chunk: 64 when `head_dim % 64 == 0`,
/// else 0 (rotation disabled, e.g. `head_dim = 32`).
pub(crate) fn hadamard_chunk_v(head_dim: usize) -> usize {
    if head_dim == 0 || head_dim % 64 != 0 {
        0
    } else {
        64
    }
}

/// Orthonormal Sylvester Hadamard transform, in place, chunk by chunk
/// over `x`. Butterfly stages `(u+v, u-v)`, then one `1/sqrt(chunk)`
/// multiply per element. `chunk == 0` (or a non-power-of-two chunk
/// that does not divide the length) is a no-op.
pub(crate) fn hadamard_apply(x: &mut [f32], chunk: usize) {
    if chunk == 0 || (chunk & (chunk - 1)) != 0 || x.len() % chunk != 0 {
        return;
    }
    let s = 1.0f32 / (chunk as f32).sqrt();
    for base in (0..x.len()).step_by(chunk) {
        let a = &mut x[base..base + chunk];
        let mut len = 1usize;
        while len < chunk {
            let mut i = 0usize;
            while i < chunk {
                for j in 0..len {
                    let u = a[i + j];
                    let v = a[i + j + len];
                    a[i + j] = u + v;
                    a[i + j + len] = u - v;
                }
                i += 2 * len;
            }
            len <<= 1;
        }
        for v in a.iter_mut() {
            *v *= s;
        }
    }
}

/// Partial MRoPE (NEOX) in place over the first `n_dims` elements of
/// each vector in `x` (one head). Pair `i` rotates
/// `(x[i], x[i + n_dims/2])`; the axis for pair `i` is selected by
/// sector `i % sum(sections)` against the cumulative pair sections
/// `sections = [t, h, w, e]`, and every axis angle advances by
/// `freq_base^(-2/n_dims)` per pair (repeated multiplication), starting
/// at the per-axis position in `pos`. Dims at or past `n_dims` are
/// untouched. Text decode passes the token position on all axes.
pub(crate) fn mrope_neox(x: &mut [f32], pos: [f32; 4], sections: [usize; 4], n_dims_in: usize, freq_base: f32) {
    let mut n_dims = n_dims_in.min(x.len());
    if n_dims % 2 == 1 {
        n_dims -= 1;
    }
    if n_dims == 0 || !(freq_base > 0.0) {
        return;
    }
    let pairs = n_dims / 2;
    let sect_sum_raw: usize = sections.iter().sum();
    let (eff, sect_sum) = if sect_sum_raw == 0 {
        ([pairs, 0, 0, 0], pairs)
    } else {
        (sections, sect_sum_raw)
    };
    let cum_w = eff[0] + eff[1];
    let cum_e = cum_w + eff[2];
    let theta_scale = freq_base.powf(-2.0f32 / n_dims as f32);
    let mut th = pos;
    for pair in 0..pairs {
        let sector = pair % sect_sum;
        let theta = if sector < eff[0] {
            th[0]
        } else if sector < cum_w {
            th[1]
        } else if sector < cum_e {
            th[2]
        } else {
            th[3]
        };
        let (cs, sn) = (theta.cos(), theta.sin());
        let x0 = x[pair];
        let x1 = x[pair + pairs];
        x[pair] = x0 * cs - x1 * sn;
        x[pair + pairs] = x0 * sn + x1 * cs;
        for t in th.iter_mut() {
            *t *= theta_scale;
        }
    }
}

/// K-head index for a GDN v-head: modulo repeat (`hv % n_k_heads`).
pub(crate) fn gdn_k_head(v_head: usize, n_k_heads: usize) -> usize {
    if n_k_heads == 0 {
        0
    } else {
        v_head % n_k_heads
    }
}

/// KV-head index for a full-attention q-head (contiguous GQA groups).
pub(crate) fn attn_kv_head(q_head: usize, heads: usize, kv_heads: usize) -> usize {
    if heads == 0 {
        0
    } else {
        q_head * kv_heads / heads
    }
}

/// One GDN recurrent step for one v-head. State layout is ggml storage
/// order: `state[j*dk + i]` (`j` v-dim, `i` k-dim). Decay is applied
/// first, then `delta[j] = (v[j] - sum_i state[i][j]*k[i]) * beta`,
/// `state[i][j] += delta[j] * k[i]`, and
/// `out[j] = (sum_i state_new[i][j]*q[i]) * scale`.
pub(crate) fn gdn_step(state: &mut [f32], q: &[f32], k: &[f32], v: &[f32], decay: f32, beta: f32, scale: f32, out: &mut [f32]) {
    let dk = q.len();
    let dv = v.len();
    debug_assert_eq!(state.len(), dk * dv);
    debug_assert_eq!(k.len(), dk);
    debug_assert_eq!(out.len(), dv);
    for s in state.iter_mut() {
        *s *= decay;
    }
    for j in 0..dv {
        let sum = dot(&state[j * dk..(j + 1) * dk], k);
        let delta = (v[j] - sum) * beta;
        for i in 0..dk {
            state[j * dk + i] += delta * k[i];
        }
    }
    for j in 0..dv {
        out[j] = dot(&state[j * dk..(j + 1) * dk], q) * scale;
    }
}

/// GDN decay factor for one v-head: `exp(softplus(alpha + dt) * a)`.
pub(crate) fn gdn_decay(alpha: f32, dt_bias: f32, a: f32) -> f32 {
    (softplus(alpha + dt_bias) * a).exp()
}

/// Causal conv1d for one streaming step (raw sum, no SiLU).
/// `hist` holds the previous `ksize-1` inputs in `[slot][channel]`
/// order, oldest slot first; `weight[c*ksize + j]` with tap `j = 0`
/// multiplying the oldest window element. Missing history reads as 0.
pub(crate) fn conv1d_step(in_c: &[f32], hist: &[f32], weight: &[f32], channels: usize, ksize: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; channels];
    if ksize == 0 || channels == 0 {
        return out;
    }
    for c in 0..channels {
        let mut sum = 0.0f32;
        for j in 0..ksize - 1 {
            let xv = hist.get(j * channels + c).copied().unwrap_or(0.0);
            sum += xv * weight[c * ksize + j];
        }
        sum += in_c[c] * weight[c * ksize + (ksize - 1)];
        out[c] = sum;
    }
    out
}

/// Push the current conv input into the `[slot][channel]` history
/// (oldest first), shifting older slots out.
pub(crate) fn conv1d_hist_push(hist: &mut [f32], in_c: &[f32], channels: usize, ksize: usize) {
    if ksize <= 1 || channels == 0 {
        return;
    }
    let slots = ksize - 1;
    if hist.len() < slots * channels || in_c.len() < channels {
        return;
    }
    if slots > 1 {
        hist.copy_within(channels..slots * channels, 0);
    }
    hist[(slots - 1) * channels..slots * channels].copy_from_slice(&in_c[..channels]);
}

/// Quantise one head row (`n % 32 == 0`) into packed Q8_0 bytes, per
/// 32-element block: `d = amax/127`, stored `f16(d)` scale (LE), codes
/// `round-half-away(x / d)` clamped to `[-128, 127]`. Mirrors
/// `q35_q8_0_quantize_row`. Returns an empty vec if `n % 32 != 0`
/// (callers in `forward` reject such head dims up front).
pub(crate) fn quantize_q8_0_row(x: &[f32]) -> Vec<u8> {
    if x.len() % 32 != 0 {
        return Vec::new();
    }
    let mut out = vec![0u8; x.len() / 32 * Q8_0_BLOCK_BYTES];
    for (bi, block) in x.chunks(32).enumerate() {
        let mut amax = 0.0f32;
        for &v in block {
            let a = v.abs();
            if a > amax {
                amax = a;
            }
        }
        let d = amax / 127.0f32;
        let id = if d != 0.0 { 1.0f32 / d } else { 0.0f32 };
        let dst = &mut out[bi * Q8_0_BLOCK_BYTES..(bi + 1) * Q8_0_BLOCK_BYTES];
        dst[..2].copy_from_slice(&f32_to_f16(d).to_le_bytes());
        for (j, &v) in block.iter().enumerate() {
            let r = (v * id).round();
            let q = if r > 127.0 {
                127i8
            } else if r < -128.0 {
                -128i8
            } else {
                r as i8
            };
            dst[2 + j] = q as u8;
        }
    }
    out
}

/// Dequantise packed Q8_0 bytes (`n/32` blocks) into `dst` (`n` values)
/// using each block's stored `f16` scale. Mirrors `q35_q8_0_dequant_row`.
#[cfg(test)]
pub(crate) fn dequantize_q8_0_row(src: &[u8], dst: &mut [f32]) {
    debug_assert_eq!(src.len(), dst.len() / 32 * Q8_0_BLOCK_BYTES);
    for (bi, block) in dst.chunks_mut(32).enumerate() {
        if bi * Q8_0_BLOCK_BYTES + Q8_0_BLOCK_BYTES > src.len() {
            break;
        }
        let blk = &src[bi * Q8_0_BLOCK_BYTES..(bi + 1) * Q8_0_BLOCK_BYTES];
        let scale = f16_to_f32(u16::from_le_bytes([blk[0], blk[1]]));
        for (j, v) in block.iter_mut().enumerate() {
            *v = blk[2 + j] as i8 as f32 * scale;
        }
    }
}

/// `dot(q, dequant(blocks))` over packed Q8_0 bytes: per element
/// `dq = qs * scale` in `f32`, accumulated in `f64` sequentially.
/// Mirrors `q35_q8_0_dot`.
pub(crate) fn q8_0_dot(q: &[f32], blocks: &[u8]) -> f32 {
    let mut acc = 0.0f64;
    for (bi, qb) in q.chunks(32).enumerate() {
        let base = bi * Q8_0_BLOCK_BYTES;
        if base + Q8_0_BLOCK_BYTES > blocks.len() {
            break;
        }
        let blk = &blocks[base..base + Q8_0_BLOCK_BYTES];
        let scale = f16_to_f32(u16::from_le_bytes([blk[0], blk[1]]));
        for (j, &qv) in qb.iter().enumerate() {
            let dq = blk[2 + j] as i8 as f32 * scale;
            acc += qv as f64 * dq as f64;
        }
    }
    acc as f32
}

/// Softmax with max subtraction; sequential `f32` accumulation.
pub(crate) fn softmax(src: &[f32]) -> Vec<f32> {
    if src.is_empty() {
        return Vec::new();
    }
    let mut mx = src[0];
    for &v in &src[1..] {
        if v > mx {
            mx = v;
        }
    }
    let mut out = vec![0.0f32; src.len()];
    let mut sum = 0.0f32;
    for (i, &v) in src.iter().enumerate() {
        out[i] = (v - mx).exp();
        sum += out[i];
    }
    for v in out.iter_mut() {
        *v /= sum;
    }
    out
}

/// Decode attention for one q-head over a packed Q8_0 KV cache.
/// `k_cache` / `v_cache` are `[token][kv_head][block][34]` bytes;
/// scores are `q8_0_dot(q, k_t) * scale`, output is the
/// probability-weighted sum of dequantised V rows accumulated in `f32`
/// in token order. Mirrors `q35_attn_decode_q8`.
pub(crate) fn attn_decode_head(q: &[f32], k_cache: &[u8], v_cache: &[u8], seq_len: usize, kv_heads: usize, kv_head: usize, head_dim: usize, value_dim: usize, scale: f32) -> Vec<f32> {
    let k_per_token = head_dim / 32 * Q8_0_BLOCK_BYTES;
    let v_per_token = value_dim / 32 * Q8_0_BLOCK_BYTES;
    let mut scores = vec![0.0f32; seq_len];
    for t in 0..seq_len {
        let base = (t * kv_heads + kv_head) * k_per_token;
        scores[t] = q8_0_dot(q, &k_cache[base..base + k_per_token]) * scale;
    }
    let probs = softmax(&scores);
    let mut out = vec![0.0f32; value_dim];
    for d in 0..value_dim {
        let mut acc = 0.0f32;
        let blk_off = (d / 32) * Q8_0_BLOCK_BYTES;
        let within = d % 32;
        for t in 0..seq_len {
            let base = (t * kv_heads + kv_head) * v_per_token + blk_off;
            let blk = &v_cache[base..base + Q8_0_BLOCK_BYTES];
            let scale_b = f16_to_f32(u16::from_le_bytes([blk[0], blk[1]]));
            let v = blk[2 + within] as i8 as f32 * scale_b;
            acc += probs[t] * v;
        }
        out[d] = acc;
    }
    out
}

/// `y[r] = dot(dequant(row r of W), x)`, dequantising one GGML row at a
/// time. `W` must have GGML dims `[expect_in, expect_out]`.
fn linear(model: &Model, data: &[u8], candidates: &[String], x: &[f32], expect_in: usize, expect_out: usize, what: &str) -> Result<Vec<f32>> {
    if x.len() != expect_in {
        return Err(format!("{what}: input length {} != {expect_in}", x.len()));
    }
    let (name, t) = model.tensor(candidates, what)?;
    t.check_dims(name, &[expect_in, expect_out])?;
    let rb = row_bytes(t.kind, expect_in)?;
    let bytes = t.bytes(data)?;
    let expected = rb.checked_mul(expect_out).ok_or_else(|| "tensor byte size overflow".to_string())?;
    if bytes.len() != expected {
        return Err(format!("tensor {name} has {} bytes, expected {expected}", bytes.len()));
    }
    let mut out = vec![0.0f32; expect_out];
    let mut row = vec![0.0f32; expect_in];
    for r in 0..expect_out {
        dequant(t.kind, &bytes[r * rb..(r + 1) * rb], &mut row)?;
        out[r] = dot(&row, x);
    }
    Ok(out)
}

/// Dequantise a whole 1-D tensor (norm weights, biases) of expected length.
pub(crate) fn vec_weight(model: &Model, data: &[u8], candidates: &[String], expect_len: usize, what: &str) -> Result<Vec<f32>> {
    vec_weight_dims(model, data, candidates, &[expect_len], what)
}

/// Dequantise a tensor with expected GGML dims, flattened in storage order.
pub(crate) fn vec_weight_dims(model: &Model, data: &[u8], candidates: &[String], expect_dims: &[usize], what: &str) -> Result<Vec<f32>> {
    let (name, t) = model.tensor(candidates, what)?;
    t.check_dims(name, expect_dims)?;
    let mut len = 1usize;
    for &d in expect_dims {
        len = len.checked_mul(d).ok_or_else(|| "tensor element count overflow".to_string())?;
    }
    let bytes = t.bytes(data)?;
    let mut out = vec![0.0f32; len];
    dequant(t.kind, bytes, &mut out)?;
    Ok(out)
}

fn embedding(model: &Model, data: &[u8], id: u32, hp: &Hp) -> Result<Vec<f32>> {
    let name = "token_embd.weight";
    let t = model.tensors.get(name).ok_or_else(|| format!("missing tensor {name}"))?;
    if t.dims.len() != 2 || t.dims[0] != hp.embd {
        return Err(format!("tensor {name} dims {:?}, expected [{}, vocab]", t.dims, hp.embd));
    }
    let vocab_rows = t.dims[1];
    if id as usize >= vocab_rows {
        return Err(format!("token id {id} out of range for embedding table with {vocab_rows} rows"));
    }
    let rb = row_bytes(t.kind, hp.embd)?;
    let bytes = t.bytes(data)?;
    let start = (id as usize).checked_mul(rb).ok_or_else(|| "embedding offset overflow".to_string())?;
    if start + rb > bytes.len() {
        return Err(format!("tensor {name} is truncated for token id {id}"));
    }
    let mut out = vec![0.0f32; hp.embd];
    dequant(t.kind, &bytes[start..start + rb], &mut out)?;
    Ok(out)
}

fn gdn_layer(model: &Model, data: &[u8], cache: &mut CpuCache, hp: &Hp, dims: &Dims, il: usize, normed: &[f32]) -> Result<Vec<f32>> {
    let block = Block(il);
    let embd = hp.embd;
    let inner = hp.inner;
    let rank = hp.rank;
    let dk = hp.state;
    let dv = dims.head_v;

    let (qkv_mixed, z) = {
        let fused_candidates = block.qkvz();
        if model.has_any(&fused_candidates) {
            let fused = linear(model, data, &fused_candidates, normed, embd, dims.conv_dim + inner, "gdn fused qkvz")?;
            (fused[..dims.conv_dim].to_vec(), fused[dims.conv_dim..].to_vec())
        } else {
            let qkv = linear(model, data, &[block.name("attn_qkv.weight")], normed, embd, dims.conv_dim, "gdn qkv")?;
            let gate_c = block.gate();
            let z = linear(model, data, &gate_c, normed, embd, inner, "gdn z (attn_gate)")?;
            (qkv, z)
        }
    };

    let (beta_raw, alpha_raw) = {
        let fused_candidates = block.beta_alpha();
        if model.has_any(&fused_candidates) {
            let ba = linear(model, data, &fused_candidates, normed, embd, 2 * rank, "gdn fused beta_alpha")?;
            (ba[..rank].to_vec(), ba[rank..].to_vec())
        } else {
            let beta = linear(model, data, &[block.name("ssm_beta.weight")], normed, embd, rank, "gdn beta")?;
            let alpha = linear(model, data, &[block.name("ssm_alpha.weight")], normed, embd, rank, "gdn alpha")?;
            (beta, alpha)
        }
    };

    let dt = vec_weight(model, data, &[block.name("ssm_dt.bias")], rank, "gdn ssm_dt bias")?;
    let a_w = vec_weight(model, data, &block.ssm_a(), rank, "gdn ssm_a")?;
    let beta: Vec<f32> = beta_raw.iter().map(|&b| sigmoid(b)).collect();
    let decay: Vec<f32> = alpha_raw
        .iter()
        .zip(dt.iter())
        .zip(a_w.iter())
        .map(|((&al, &db), &av)| gdn_decay(al, db, av))
        .collect();

    let conv_w = vec_weight_dims(
        model,
        data,
        &[block.name("ssm_conv1d.weight")],
        &[hp.conv, dims.conv_dim],
        "gdn ssm_conv1d",
    )?;
    let ssm_norm_w = vec_weight(model, data, &[block.name("ssm_norm.weight")], hp.state, "gdn ssm_norm")?;

    let hist = &mut cache.conv_hist[il];
    let state = &mut cache.gdn_state[il];
    let conv_raw = conv1d_step(&qkv_mixed, hist, &conv_w, dims.conv_dim, hp.conv);
    let conv_silu: Vec<f32> = conv_raw.iter().map(|&v| silu(v)).collect();
    conv1d_hist_push(hist, &qkv_mixed, dims.conv_dim, hp.conv);

    let scale = 1.0f32 / (dv as f32).sqrt();
    let mut gated = vec![0.0f32; inner];
    for hv in 0..rank {
        let kh = gdn_k_head(hv, hp.groups);
        let mut q_h: Vec<f32> = conv_silu[kh * dk..(kh + 1) * dk].to_vec();
        let mut k_h: Vec<f32> = conv_silu[dims.key_dim + kh * dk..dims.key_dim + (kh + 1) * dk].to_vec();
        l2_norm(&mut q_h, hp.eps);
        l2_norm(&mut k_h, hp.eps);
        let v_base = 2 * dims.key_dim + hv * dv;
        let v_h = &conv_silu[v_base..v_base + dv];
        let seg = hv * dk * dv;
        let mut out_h = vec![0.0f32; dv];
        gdn_step(&mut state[seg..seg + dk * dv], &q_h, &k_h, v_h, decay[hv], beta[hv], scale, &mut out_h);
        let g = gated_rms_norm(&out_h, &ssm_norm_w, &z[hv * dv..(hv + 1) * dv], hp.eps);
        gated[hv * dv..(hv + 1) * dv].copy_from_slice(&g);
    }

    linear(model, data, &[block.name("ssm_out.weight")], &gated, inner, embd, "gdn ssm_out")
}

fn attention_layer(model: &Model, data: &[u8], cache: &mut CpuCache, hp: &Hp, dims: &Dims, il: usize, normed: &[f32], pos: usize) -> Result<Vec<f32>> {
    let block = Block(il);
    let embd = hp.embd;
    let hd = hp.head_dim;
    let vd = hp.value_dim;
    let qgate_rows = 2 * dims.q_dim;

    let split_query = |packed: &[f32]| {
        let mut q = Vec::with_capacity(dims.q_dim);
        let mut gate = Vec::with_capacity(dims.q_dim);
        for head in packed.chunks_exact(2 * hd) {
            q.extend_from_slice(&head[..hd]);
            gate.extend_from_slice(&head[hd..]);
        }
        (q, gate)
    };
    let qkv = block.name("attn_qkv.weight");
    let (q_heads_raw, gate_heads, k_raw, v_raw) = if model.tensors.contains_key(&qkv) {
        let fused = linear(model, data, &[qkv], normed, embd, qgate_rows + 2 * dims.kv_dim, "attention fused qkv")?;
        let (q, gate) = split_query(&fused[..qgate_rows]);
        let (k, v) = fused[qgate_rows..].split_at(dims.kv_dim);
        (q, gate, k.to_vec(), v.to_vec())
    } else {
        let gates = block.gate();
        let query = [block.name("attn_q.weight")];
        let (q, gate) = if model.has_any(&gates) {
            let q = linear(model, data, &query, normed, embd, dims.q_dim, "attention q")?;
            let gate = linear(model, data, &gates, normed, embd, dims.q_dim, "attention gate")?;
            (q, gate)
        } else {
            let packed = linear(model, data, &query, normed, embd, qgate_rows, "attention q (with fused gate)")?;
            split_query(&packed)
        };
        let k = linear(model, data, &[block.name("attn_k.weight")], normed, embd, dims.kv_dim, "attention k")?;
        let v = linear(model, data, &[block.name("attn_v.weight")], normed, embd, dims.kv_dim, "attention v")?;
        (q, gate, k, v)
    };

    let q_norm_w = vec_weight(model, data, &[block.name("attn_q_norm.weight")], hd, "attention q norm")?;
    let k_norm_w = vec_weight(model, data, &[block.name("attn_k_norm.weight")], hd, "attention k norm")?;
    let pos4 = [pos as f32; 4];
    let chunk_k = hadamard_chunk_k(hd);
    let chunk_v = hadamard_chunk_v(vd);

    let mut q_rot = vec![0.0f32; dims.q_dim];
    for h in 0..hp.heads {
        let mut q_h = rms_norm(&q_heads_raw[h * hd..(h + 1) * hd], &q_norm_w, hp.eps);
        mrope_neox(&mut q_h, pos4, hp.sections, hp.rope_dim, hp.freq_base);
        hadamard_apply(&mut q_h, chunk_k);
        q_rot[h * hd..(h + 1) * hd].copy_from_slice(&q_h);
    }

    let k_head_bytes = hd / 32 * Q8_0_BLOCK_BYTES;
    let mut k_store = vec![0u8; hp.kv_heads * k_head_bytes];
    for kh in 0..hp.kv_heads {
        let mut k_h = rms_norm(&k_raw[kh * hd..(kh + 1) * hd], &k_norm_w, hp.eps);
        mrope_neox(&mut k_h, pos4, hp.sections, hp.rope_dim, hp.freq_base);
        hadamard_apply(&mut k_h, chunk_k);
        k_store[kh * k_head_bytes..(kh + 1) * k_head_bytes].copy_from_slice(&quantize_q8_0_row(&k_h));
    }

    let v_head_bytes = vd / 32 * Q8_0_BLOCK_BYTES;
    let mut v_store = vec![0u8; hp.kv_heads * v_head_bytes];
    for kh in 0..hp.kv_heads {
        let mut v_h: Vec<f32> = v_raw[kh * vd..(kh + 1) * vd].to_vec();
        hadamard_apply(&mut v_h, chunk_v);
        v_store[kh * v_head_bytes..(kh + 1) * v_head_bytes].copy_from_slice(&quantize_q8_0_row(&v_h));
    }

    cache.kv_k[il].extend_from_slice(&k_store);
    cache.kv_v[il].extend_from_slice(&v_store);
    let kv_stride_k = hp.kv_heads * k_head_bytes;
    if kv_stride_k == 0 || cache.kv_k[il].len() % kv_stride_k != 0 {
        return Err(format!("kv cache for layer {il} is misaligned"));
    }
    let seq_len = cache.kv_k[il].len() / kv_stride_k;

    let scale = 1.0f32 / (hd as f32).sqrt();
    let mut attn_flat = vec![0.0f32; hp.heads * vd];
    for h in 0..hp.heads {
        let kh = attn_kv_head(h, hp.heads, hp.kv_heads);
        let q_h = &q_rot[h * hd..(h + 1) * hd];
        let mut out_h = attn_decode_head(q_h, &cache.kv_k[il], &cache.kv_v[il], seq_len, hp.kv_heads, kh, hd, vd, scale);
        hadamard_apply(&mut out_h, chunk_v);
        for d in 0..vd.min(hd) {
            out_h[d] *= sigmoid(gate_heads[h * hd + d]);
        }
        attn_flat[h * vd..(h + 1) * vd].copy_from_slice(&out_h);
    }

    let wo_candidates = block.attn_output();
    linear(model, data, &wo_candidates, &attn_flat, hp.heads * vd, embd, "attention output")
}

fn ffn_layer(model: &Model, data: &[u8], hp: &Hp, il: usize, x: &[f32]) -> Result<Vec<f32>> {
    let block = Block(il);
    let gate = linear(model, data, &[block.name("ffn_gate.weight")], x, hp.embd, hp.ff, "ffn gate")?;
    let up = linear(model, data, &[block.name("ffn_up.weight")], x, hp.embd, hp.ff, "ffn up")?;
    let hidden: Vec<f32> = gate.iter().zip(up.iter()).map(|(&g, &u)| silu(g) * u).collect();
    linear(model, data, &[block.name("ffn_down.weight")], &hidden, hp.ff, hp.embd, "ffn down")
}

fn step_hidden(model: &Model, data: &[u8], cache: &mut CpuCache, hp: &Hp, dims: &Dims, id: u32, pos: usize) -> Result<Vec<f32>> {
    let mut x = embedding(model, data, id, hp)?;
    for il in 0..hp.layers {
        let block = Block(il);
        let attn_norm_w = vec_weight(model, data, &[block.name("attn_norm.weight")], hp.embd, "attn norm")?;
        let normed = rms_norm(&x, &attn_norm_w, hp.eps);
        let attn_out = if hp.recurrent(il) {
            gdn_layer(model, data, cache, hp, dims, il, &normed)?
        } else {
            attention_layer(model, data, cache, hp, dims, il, &normed, pos)?
        };
        for (a, b) in x.iter_mut().zip(attn_out.iter()) {
            *a += *b;
        }

        let post_candidates = block.post_norm();
        let post_w = vec_weight(model, data, &post_candidates, hp.embd, "post-attention norm")?;
        let post = rms_norm(&x, &post_w, hp.eps);
        let ffn_out = ffn_layer(model, data, hp, il, &post)?;
        for (a, b) in x.iter_mut().zip(ffn_out.iter()) {
            *a += *b;
        }
    }
    let out_norm_w = vec_weight(model, data, &["output_norm.weight".to_string()], hp.embd, "output norm")?;
    Ok(rms_norm(&x, &out_norm_w, hp.eps))
}

/// Run `ids` through the model starting at `cache.pos`, advancing the
/// cache by one position per token, and return the logits after the
/// last token. An empty `ids` slice is an error and leaves the cache
/// untouched.
pub fn forward(model: &Model, data: &[u8], cache: &mut CpuCache, ids: &[u32]) -> Result<Vec<f32>> {
    if ids.is_empty() {
        return Err("forward called with no token ids".to_string());
    }
    let hp = &model.hp;
    let dims = derived(hp)?;
    if cache.pos.checked_add(ids.len()).is_none_or(|end| end > hp.context)
        || ids.iter().any(|&id| id as usize >= hp.vocab) {
        return Err("qwen35 token or context out of range".into());
    }
    ensure_cache(cache, hp, &dims)?;

    let mut hidden: Vec<f32> = Vec::new();
    for &id in ids {
        let pos = cache.pos;
        hidden = step_hidden(model, data, cache, hp, &dims, id, pos)?;
        cache.pos += 1;
    }

    let out_name = if model.tensors.contains_key("output.weight") {
        "output.weight"
    } else {
        "token_embd.weight"
    };
    let vocab = if hp.vocab > 0 {
        hp.vocab
    } else {
        model
            .tensors
            .get(out_name)
            .and_then(|t| if t.dims.len() == 2 { Some(t.dims[1]) } else { None })
            .ok_or_else(|| "cannot determine vocabulary size for output projection".to_string())?
    };
    linear(model, data, &[out_name.to_string()], &hidden, hp.embd, vocab, "output head")
}


#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: &[f32], want: &[f32], eps: f32) {
        assert_eq!(got.len(), want.len());
        for (i, (&x, &y)) in got.iter().zip(want).enumerate() {
            assert!((x - y).abs() <= eps, "value {i}: {x} vs {y}");
        }
    }

    #[test]
    fn gates_and_normalization_keep_epsilon_under_the_root() {
        assert_eq!((sigmoid(0.), silu(0.)), (0.5, 0.));
        for (x, y) in [(1., 0.731_058_6), (-1., 0.268_941_4)] {
            close(&[sigmoid(x), silu(x)], &[y, x * y], 1e-6);
        }
        close(
            &[0., 20., 30.].map(softplus),
            &[std::f32::consts::LN_2, 20., 30.],
            1e-6,
        );
        assert!((0.0..1e-7).contains(&softplus(-20.)));
        for (w, eps) in [([1.; 4], 0.), ([2., 1., 0.5, 1.], 0.), ([1.; 4], 2.5)] {
            let x = [1., 2., 3., 4.];
            let y = std::array::from_fn::<_, 4, _>(|i| x[i] * w[i] / (7.5f32 + eps).sqrt());
            close(&rms_norm(&x, &w, eps), &y, 1e-6);
        }
        let gated = gated_rms_norm(&[1., 2.], &[1., 2.], &[0., 1.], 0.);
        close(&gated, &[0., 1.849_448_2], 1e-6);
        for (mut x, eps, y) in [
            ([3., 4.], 0., [0.6, 0.8]),
            ([1., 0.], 3., [0.5, 0.]),
            ([0.; 2], 1e-6, [0.; 2]),
        ] {
            l2_norm(&mut x, eps);
            close(&x, &y, 1e-7);
        }
        let mut x = [2., 0., 0., 0.];
        l2_norm(&mut x, 0.);
        assert_eq!(x, [1., 0., 0., 0.]);
    }

    #[test]
    fn convolution_history_and_decay_before_delta_update() {
        let taps = [1., 0., -1., 0.5, 0.5, 0.5];
        let mut hist = [1., 10., 2., 20.];
        let now = [3., 30.];
        assert_eq!(conv1d_step(&now, &[0.; 4], &taps, 2, 3), [-3., 15.]);
        assert_eq!(conv1d_step(&now, &hist, &taps, 2, 3), [-2., 30.]);
        conv1d_hist_push(&mut hist, &now, 2, 3);
        assert_eq!(hist, [2., 20., 3., 30.]);
        assert_eq!(conv1d_step(&[4., 5.], &[], &[2., -1.], 2, 1), [8., -5.]);

        assert!((gdn_decay(0., 0., -1.) - 0.5).abs() < 1e-6);
        let (mut state, mut out) = ([0.; 4], [0.; 2]);
        let axis = &[1., 0.];
        let scale = 1. / 2f32.sqrt();
        for (v, decay, beta, a, b) in [
            ([2., 3.], 0.5, 0.5, 1., 1.5),
            ([2., 3.], 0.5, 0.5, 1.25, 1.875),
            ([9., 9.], 1., 0., 1.25, 1.875),
        ] {
            gdn_step(&mut state, axis, axis, &v, decay, beta, scale, &mut out);
            assert_eq!(state, [a, 0., b, 0.]);
            close(&out, &[a * scale, b * scale], 1e-6);
        }
    }

    #[test]
    fn repeated_heads_and_orthogonal_hadamard_blocks() {
        assert!((0..32).map(|i| gdn_k_head(i, 16)).eq((0..16).chain(0..16)));
        let groups = (0..4).flat_map(|i| [i; 4]);
        assert!((0..16).map(|i| attn_kv_head(i, 16, 4)).eq(groups));
        let mut x = [1., 2., 3., 4.];
        hadamard_apply(&mut x, 4);
        assert_eq!(x, [5., -1., -2., 0.]);
        hadamard_apply(&mut x, 4);
        assert_eq!(x, [1., 2., 3., 4.]);
        for (n, k, v) in [
            (0, 0, 0),
            (32, 0, 0),
            (64, 64, 64),
            (96, 0, 0),
            (128, 128, 64),
            (192, 64, 64),
            (256, 256, 64),
        ] {
            assert_eq!((hadamard_chunk_k(n), hadamard_chunk_v(n)), (k, v));
            let orig: Vec<_> = (0..n)
                .map(|i| {
                    if n == 32 {
                        i as f32 - 16.
                    } else {
                        (i * 37 % 11) as f32 - 5.
                    }
                })
                .collect();
            for width in [k, v] {
                let mut y = orig.clone();
                hadamard_apply(&mut y, width);
                if width == 0 {
                    assert_eq!(y, orig);
                    continue;
                }
                let energy = |v: &[f32]| v.iter().map(|&x| x * x).sum::<f32>();
                assert!((energy(&orig) - energy(&y)).abs() < 1e-3);
                hadamard_apply(&mut y, width);
                close(&y, &orig, 1e-4);
            }
        }
    }

    #[test]
    fn neox_uses_global_pair_exponents_and_only_rotates_the_prefix() {
        let axes = [1., 2., 3., 4.];
        let text = [2., 0.2, 0.02, 0.002];
        let spatial = [1., 0.1, 0.02, 0.003];
        let full = std::array::from_fn::<_, 12, _>(|i| (i + 1) as f32);
        let sparse = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0.];
        for (src, pos, angles) in [
            (full, [2.; 4], text),
            (sparse, axes, spatial),
            (full, axes, spatial),
        ] {
            let mut y = src;
            mrope_neox(&mut y, pos, [2, 1, 1, 0], 8, 10_000.);
            for (i, angle) in angles.into_iter().enumerate() {
                let (sin, cos) = f32::sin_cos(angle);
                let (a, b) = (src[i], src[i + 4]);
                close(
                    &[y[i], y[i + 4]],
                    &[a * cos - b * sin, a * sin + b * cos],
                    if a == 0. && b == 0. { 0. } else { 1e-6 },
                );
            }
            assert_eq!(y[8..], src[8..]);
        }
    }

    #[test]
    fn grouped_attention_reads_the_correct_packed_head_per_token() {
        close(&softmax(&[0., 0.]), &[0.5, 0.5], 1e-7);
        close(&softmax(&[5.]), &[1.], 1e-7);
        // The sentinel at 31 fixes the Q8 scale at exactly one.
        let row = |a, b| {
            let mut x = [0.; 32];
            x[0] = a;
            x[1] = b;
            x[31] = 127.;
            x
        };
        let pack = |rows: &[[f32; 32]]| {
            rows.iter()
                .flat_map(|v| quantize_q8_0_row(v))
                .collect::<Vec<_>>()
        };
        let (a, b) = (row(127., 0.), row(0., 127.));
        let mut q = [0.; 32];
        q[0] = 1.;
        let values = [row(10., 20.), row(30., 40.), row(50., 60.), row(70., 80.)];
        let run = |keys: &[_], ids: &[usize], heads, head, scale| {
            let v: Vec<_> = ids.iter().map(|&i| values[i]).collect();
            attn_decode_head(
                &q,
                &pack(keys),
                &pack(&v),
                keys.len() / heads,
                heads,
                head,
                32,
                32,
                scale,
            )
        };
        close(&run(&[a], &[0], 1, 0, 0.5), &values[0], 1e-6);
        let first = run(&[a, b], &[0, 1], 1, 0, 1. / 127.);
        let second = run(&[a, b, b, a], &[0, 2, 1, 3], 2, 1, 1. / 127.);
        close(&first, &row(15.378_83, 25.378_83), 1e-4);
        close(&second, &row(64.621_17, 74.621_17), 1e-4);
    }

    #[test]
    fn packed_q8_round_trip_and_dot() {
        let mut x = [0.; 32];
        x[..3].copy_from_slice(&[12.7, 1.27, -12.7]);
        let bytes = quantize_q8_0_row(&x);
        assert_eq!(bytes.len(), 34);
        assert_eq!(bytes[..5], [0x66, 0x2e, 127, 13, (-127i8) as u8]);
        let mut back = [0.; 32];
        dequantize_q8_0_row(&bytes, &mut back);
        close(&back[..3], &[12.6969, 1.29968, -12.6969], 1e-3);
        assert_eq!(back[3..], [0.; 29]);
        for i in 0..32 {
            let mut basis = [0.; 32];
            basis[i] = 1.;
            assert_eq!(q8_0_dot(&basis, &bytes), back[i]);
        }
        assert_eq!(quantize_q8_0_row(&[0.; 32]), [0; 34]);
        assert!(quantize_q8_0_row(&[1., 2.]).is_empty());
    }
}
