// SPDX-License-Identifier: Apache-2.0
// Answer 4 timing sidecar only. Q8_0 folded tile and deterministic
// compensated logprobs, with binary16 storage decoded by bits and the
// same explicit FP32 math policy as SDPA. Each pass covers <= 8 tails.
#ifndef NEON_MSL_CPU_SIM
#include <metal_stdlib>
using namespace metal;
#define NEON_TG threadgroup
// no a*b+c contraction: every fused op in this file is an explicit fma()
#pragma clang fp contract(off)
#endif

inline float neon_magic_u(uint v) { return as_type<float>(0x4B000000u | v) - 8388608.0f; }
inline float neon_h2f(uint h) {
    uint s = (h & 0x8000u) << 16, e = (h >> 10) & 31u, m = h & 0x3ffu;
    if (e == 0u) {
        float v = neon_magic_u(m) * 5.9604644775390625e-08f;
        return as_type<float>(as_type<uint>(v) | s);
    }
    if (e == 31u) return as_type<float>(s | 0x7f800000u | (m << 13));
    return as_type<float>(s | ((e + 112u) << 23) | (m << 13));
}
inline float neon_exp(float x) {
    if (!(x == x)) return x;
    if (x < -87.0f) return 0.0f;
    if (x > 88.0f) x = 88.0f;
    float t = fma(x, 1.44269504f, 12582912.0f);
    float n = t - 12582912.0f;
    uint eb = (as_type<uint>(t) - 0x4B400000u + 127u) << 23;
    float r = fma(-n, 0.693145751953125f, x);
    r = fma(-n, 1.428606765330187e-06f, r);
    float p = 1.98412698e-4f;
    p = fma(p, r, 1.38888889e-3f);
    p = fma(p, r, 8.33333333e-3f);
    p = fma(p, r, 4.16666667e-2f);
    p = fma(p, r, 1.66666667e-1f);
    p = fma(p, r, 0.5f);
    p = fma(p, r, 1.0f);
    p = fma(p, r, 1.0f);
    return p * as_type<float>(eb);
}
inline float neon_rcp(float y) {
    float r = as_type<float>(0x7EF311C3u - as_type<uint>(y));
    float e = fma(-y, r, 1.0f); r = fma(r, e, r);
    e = fma(-y, r, 1.0f); r = fma(r, e, r);
    e = fma(-y, r, 1.0f); r = fma(r, e, r);
    return r;
}
inline bool neon_finite(float x) {
    return (as_type<uint>(x) & 0x7f800000u) != 0x7f800000u;
}
// For total >= 1: extract exponent and use log(m) = 2 atanh((m-1)/(m+1));
// m in [1,2), hence |z| <= 1/3. No platform logarithm or division.
inline float neon_log(float x) {
    uint bits = as_type<uint>(x);
    float e = float((bits >> 23u) - 127u);
    float m = as_type<float>((bits & 0x007fffffu) | 0x3f800000u);
    float z = (m - 1.0f) * neon_rcp(m + 1.0f), z2 = z * z;
    float p = 0.06666666667f;
    p = fma(p, z2, 0.07692307692f);
    p = fma(p, z2, 0.09090909091f);
    p = fma(p, z2, 0.11111111111f);
    p = fma(p, z2, 0.14285714286f);
    p = fma(p, z2, 0.2f);
    p = fma(p, z2, 0.33333333333f);
    p = fma(p, z2, 1.0f);
    return fma(e, 0.69314718056f, (2.0f * z) * p);
}

constant uint NEON_SCORE_TILE_V          = 256u;
constant uint NEON_SCORE_MAX_BATCH_M     = 8u;
constant uint NEON_SCORE_SUBGROUPS       = 8u;
constant uint NEON_SCORE_ROWS_PER_SG     = 32u;

struct NeonBlockQ8_0 {
    ushort d;
    int8_t qs[32];
};

struct NeonScoreTileSummary {
    float max_val;
    float sum_hi;
    float sum_lo;
    uint  non_finite;
};

struct NeonScoreLmHeadParams {
    uint vocab_size;
    uint hidden_dim;
    uint batch_m;     /* 1..8 active rows in this pass */
    uint num_tiles;   /* ceil(vocab_size / 256) */
    uint max_labels;  /* NEON_SCORE_MAX_LABELS_TAIL (64) */
};

/* Explicit 32-lane IEEE-754 butterfly reduction (deterministic across all GPU families). */
inline float neon_simd32_butterfly_sum(float v) {
    v += simd_shuffle_xor(v, 16);
    v += simd_shuffle_xor(v, 8);
    v += simd_shuffle_xor(v, 4);
    v += simd_shuffle_xor(v, 2);
    v += simd_shuffle_xor(v, 1);
    return v;
}

/* Knuth TwoSum error-free compensated fp32 addition (~48-bit mantissa without fp64). */
inline void neon_two_sum(float a, float b, thread float &s, thread float &e) {
    s = a + b;
    float bb = s - a;
    e = (a - (s - bb)) + (b - bb);
}

inline void neon_comp_add(thread float &hi, thread float &lo, float x) {
    float s, e;
    neon_two_sum(hi, x, s, e);
    float new_lo = lo + e;
    neon_two_sum(s, new_lo, hi, lo);
}

inline void neon_comp_scale(thread float &hi, thread float &lo, float factor) {
    float nh = hi * factor;
    float nl = lo * factor;
    neon_two_sum(nh, nl, hi, lo);
}

inline void neon_lse_push(thread float &m, thread float &hi, thread float &lo, thread uint &nf, float z) {
    if (!neon_finite(z)) {
        nf = 1u;
        return;
    }
    if (nf != 0u) {
        return;
    }
    if (z > m) {
        if (neon_finite(m)) {
            neon_comp_scale(hi, lo, neon_exp(m - z));
        }
        m = z;
        neon_comp_add(hi, lo, 1.0f);
    } else {
        neon_comp_add(hi, lo, neon_exp(z - m));
    }
}

inline void neon_lse_merge(
    thread float &m_dst, thread float &hi_dst, thread float &lo_dst, thread uint &nf_dst,
    float m_src, float hi_src, float lo_src, uint nf_src
) {
    if (nf_src != 0u) {
        nf_dst = 1u;
        return;
    }
    if (nf_dst != 0u || !neon_finite(m_src)) {
        return;
    }
    if (!neon_finite(m_dst)) {
        m_dst = m_src;
        hi_dst = hi_src;
        lo_dst = lo_src;
        return;
    }
    if (m_src > m_dst) {
        float f = neon_exp(m_dst - m_src);
        neon_comp_scale(hi_dst, lo_dst, f);
        m_dst = m_src;
        neon_comp_add(hi_dst, lo_dst, hi_src);
        neon_comp_add(hi_dst, lo_dst, lo_src);
    } else {
        float f = neon_exp(m_src - m_dst);
        neon_comp_add(hi_dst, lo_dst, hi_src * f);
        neon_comp_add(hi_dst, lo_dst, lo_src * f);
    }
}

/*
 * Pass 1B: Folded row-invariant GGML Q8_0 lm_head tile kernel.
 */
kernel void neon_score_lm_head_q8_0_tile(
    device const NeonBlockQ8_0   *weights      [[buffer(0)]],
    device const float           *hidden       [[buffer(1)]],
    device const uint            *label_counts [[buffer(2)]],
    device const uint            *label_ids    [[buffer(3)]],
    device NeonScoreTileSummary  *summaries    [[buffer(4)]],
    device float                 *label_logits [[buffer(5)]],
    constant NeonScoreLmHeadParams &p          [[buffer(6)]],
    uint tg_id                                 [[threadgroup_position_in_grid]],
    uint tid                                   [[thread_index_in_threadgroup]],
    uint sg_id                                 [[simdgroup_index_in_threadgroup]],
    uint lane                                  [[thread_index_in_simdgroup]]
) {
    NEON_TG NeonScoreTileSummary sg_out[NEON_SCORE_MAX_BATCH_M][NEON_SCORE_SUBGROUPS];

    const uint n_blocks = p.hidden_dim / 32u;
    const uint v_sg_base = tg_id * NEON_SCORE_TILE_V + sg_id * NEON_SCORE_ROWS_PER_SG;
    const uint batch_m = p.batch_m < NEON_SCORE_MAX_BATCH_M ? p.batch_m : NEON_SCORE_MAX_BATCH_M;

    float m_acc[NEON_SCORE_MAX_BATCH_M];
    float hi_acc[NEON_SCORE_MAX_BATCH_M];
    float lo_acc[NEON_SCORE_MAX_BATCH_M];
    uint  nf_acc[NEON_SCORE_MAX_BATCH_M];

    for (uint m = 0u; m < NEON_SCORE_MAX_BATCH_M; ++m) {
        m_acc[m]  = -INFINITY;
        hi_acc[m] = 0.0f;
        lo_acc[m] = 0.0f;
        nf_acc[m] = 0u;
    }

    for (uint local_r = 0u; local_r < NEON_SCORE_ROWS_PER_SG; ++local_r) {
        uint v = v_sg_base + local_r;
        if (v >= p.vocab_size) {
            break;
        }
        device const NeonBlockQ8_0 *row = weights + (ulong)v * (ulong)n_blocks;
        float dot_lane[NEON_SCORE_MAX_BATCH_M];
        for (uint m = 0u; m < NEON_SCORE_MAX_BATCH_M; ++m) {
            dot_lane[m] = 0.0f;
        }

        for (uint b = 0u; b < n_blocks; ++b) {
            float d = neon_h2f(row[b].d);
            float w = d * float(row[b].qs[lane]);
            uint k_idx = b * 32u + lane;
            for (uint m = 0u; m < batch_m; ++m) {
                float xm = hidden[(ulong)m * (ulong)p.hidden_dim + (ulong)k_idx];
                dot_lane[m] = fma(w, xm, dot_lane[m]);
            }
        }

        for (uint m = 0u; m < batch_m; ++m) {
            float z = neon_simd32_butterfly_sum(dot_lane[m]);
            if (lane == 0u) {
                neon_lse_push(m_acc[m], hi_acc[m], lo_acc[m], nf_acc[m], z);
                uint lc = label_counts[m];
                uint base_l = m * p.max_labels;
                for (uint l = 0u; l < lc; ++l) {
                    if (label_ids[base_l + l] == v) {
                        label_logits[base_l + l] = z;
                    }
                }
            }
        }
    }

    if (lane == 0u) {
        for (uint m = 0u; m < batch_m; ++m) {
            sg_out[m][sg_id].max_val    = m_acc[m];
            sg_out[m][sg_id].sum_hi     = hi_acc[m];
            sg_out[m][sg_id].sum_lo     = lo_acc[m];
            sg_out[m][sg_id].non_finite = nf_acc[m];
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);

    if (tid < batch_m) {
        uint m = tid;
        float tm = -INFINITY;
        float thi = 0.0f;
        float tlo = 0.0f;
        uint  tnf = 0u;
        for (uint sg = 0u; sg < NEON_SCORE_SUBGROUPS; ++sg) {
            NeonScoreTileSummary s = sg_out[m][sg];
            neon_lse_merge(tm, thi, tlo, tnf, s.max_val, s.sum_hi, s.sum_lo, s.non_finite);
        }
        ulong idx = (ulong)m * (ulong)p.num_tiles + (ulong)tg_id;
        summaries[idx].max_val    = tm;
        summaries[idx].sum_hi     = thi;
        summaries[idx].sum_lo     = tlo;
        summaries[idx].non_finite = tnf;
    }
}

/*
 * Pass 2: Deterministic ascending tile reduction per tail m in 0..batch_m-1.
 * Grid: (batch_m, 1, 1) threadgroups x (1, 1, 1) thread.
 * Strict single-thread ascending order guarantees bit-identical logsumexp across K=1/8/32.
 */
kernel void neon_score_reduce_logprobs(
    device const NeonScoreTileSummary *summaries    [[buffer(0)]], /* [batch_m, num_tiles] */
    device const uint                 *label_counts [[buffer(1)]], /* [batch_m] */
    device const float                *label_logits [[buffer(2)]], /* [batch_m, max_labels] */
    device float                      *out_logprobs [[buffer(3)]], /* [batch_m, max_labels] */
    device uint                       *out_nf_flags [[buffer(4)]], /* [batch_m] */
    constant NeonScoreLmHeadParams    &p            [[buffer(5)]],
    uint m                                          [[threadgroup_position_in_grid]]
) {
    if (m >= p.batch_m) {
        return;
    }
    device const NeonScoreTileSummary *ms = summaries + (ulong)m * (ulong)p.num_tiles;
    float g_max = -INFINITY;
    uint nf = 0u;
    for (uint g = 0u; g < p.num_tiles; ++g) {
        NeonScoreTileSummary s = ms[g];
        if (s.non_finite != 0u || !neon_finite(s.max_val) || !neon_finite(s.sum_hi)) {
            nf = 1u;
            break;
        }
        if (s.max_val > g_max) {
            g_max = s.max_val;
        }
    }
    if (nf != 0u || !neon_finite(g_max)) {
        out_nf_flags[m] = 1u;
        return;
    }

    float sum_hi = 0.0f;
    float sum_lo = 0.0f;
    for (uint g = 0u; g < p.num_tiles; ++g) {
        NeonScoreTileSummary s = ms[g];
        float factor = neon_exp(s.max_val - g_max);
        neon_comp_add(sum_hi, sum_lo, s.sum_hi * factor);
        neon_comp_add(sum_hi, sum_lo, s.sum_lo * factor);
    }
    float total = sum_hi + sum_lo;
    if (!neon_finite(total) || total <= 0.0f) {
        out_nf_flags[m] = 1u;
        return;
    }
    float lse = g_max + neon_log(total);
    if (!neon_finite(lse)) {
        out_nf_flags[m] = 1u;
        return;
    }

    uint lc = label_counts[m];
    ulong base_l = (ulong)m * (ulong)p.max_labels;
    for (uint l = 0u; l < lc; ++l) {
        float lp = label_logits[base_l + l] - lse;
        if (!neon_finite(lp)) {
            out_nf_flags[m] = 1u;
            return;
        }
        out_logprobs[base_l + l] = lp;
    }
    out_nf_flags[m] = 0u;
}

