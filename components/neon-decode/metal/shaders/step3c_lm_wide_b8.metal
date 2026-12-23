// SPDX-License-Identifier: Apache-2.0
// Neon Step 3c, 2026-12-20. Independent runtime library; common arithmetic
// and Pass 2 from the pinned Answer-4 sidecar. H is block aligned, <= 4096.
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
    ushort qs[16]; // packed signed code pairs, stride 34 bytes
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
    uint batch_m;     /* active rows in this pass */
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


// One cooperative vote per tail, including duplicate IDs. On the full
// three-label workload each tail enters capture on <= 3 / 1024 tiles.
inline void neon_vote(threadgroup uint *tg_has_label,
                      device const uint *counts, device const uint *ids,
                      uint batch, uint stride, uint base, uint sg, uint lane) {
    for (uint m = sg; m < batch; m += 8u) {
        uint hit = 0u;
        for (uint j = lane; j < counts[m]; j += 32u)
            hit |= uint(ids[m * stride + j] - base < 256u);
        uint hits = simd_sum(hit);
        if (lane == 0u) tg_has_label[m] = hits;
    }
}

inline NeonScoreTileSummary neon_empty() {
    NeonScoreTileSummary a = {-INFINITY, 0.0f, 0.0f, 0u};
    return a;
}

// Keep stores explicit across address spaces (the same 16-byte ABI as A).
inline void neon_put(threadgroup NeonScoreTileSummary *dst, NeonScoreTileSummary a) {
    dst->max_val = a.max_val;
    dst->sum_hi = a.sum_hi;
    dst->sum_lo = a.sum_lo;
    dst->non_finite = a.non_finite;
}
inline void neon_emit(device NeonScoreTileSummary *dst, NeonScoreTileSummary a) {
    dst->max_val = a.max_val;
    dst->sum_hi = a.sum_hi;
    dst->sum_lo = a.sum_lo;
    dst->non_finite = a.non_finite;
}

inline void neon_capture(threadgroup NeonScoreTileSummary *acc,
                         threadgroup const uint *tg_has_label,
                         device const uint *counts, device const uint *ids,
                         device float *logits, uint stride, uint m, uint v, float z) {
    NeonScoreTileSummary a = acc[m];
    neon_lse_push(a.max_val, a.sum_hi, a.sum_lo, a.non_finite, z);
    neon_put(acc + m, a);
    if (tg_has_label[m]) {
        uint start = m * stride;
        for (uint j = 0; j < counts[m]; ++j)
            if (ids[start+j] == v) logits[start+j] = z;
    }
}

inline NeonScoreTileSummary neon_merge_segment(NeonScoreTileSummary a, NeonScoreTileSummary b) {
    neon_lse_merge(a.max_val, a.sum_hi, a.sum_lo, a.non_finite,
                   b.max_val, b.sum_hi, b.sum_lo, b.non_finite);
    return a;
}

struct NeonFour { float x, y, z, w; };

// One sub-block per octet. Pair loads remain aligned even in odd 34-byte blocks.
inline NeonFour neon_codes(device const NeonBlockQ8_0 *weights,
                           uint v, uint V, uint nb, uint b0, uint lane) {
    NeonFour w = {};
    uint b = b0 + (lane >> 3u);
    if (v < V && b < nb) {
        device const NeonBlockQ8_0 *q = weights + v * nb + b;
        uint e0 = (lane & 7u) * 4u;
        float dh = neon_h2f(q->d);
        ushort w0 = q->qs[e0 >> 1u];
        ushort w1 = q->qs[(e0 >> 1u) + 1u];
        w.x = dh * float(as_type<int8_t>(uchar(w0 & 255u)));
        w.y = dh * float(as_type<int8_t>(uchar(w0 >> 8u)));
        w.z = dh * float(as_type<int8_t>(uchar(w1 & 255u)));
        w.w = dh * float(as_type<int8_t>(uchar(w1 >> 8u)));
    }
    return w;
}

// Bank permutation: both 32 adjacent writers and 32 readers of any one
// component have distinct low five word-address bits. Zero-pad only the
// final short slab (H a multiple of 32); a missing octet owns no lanes.
inline void neon_stage(threadgroup float *slab, device const float *hidden,
                       uint tid, uint b0, uint h, uint batch, uint capacity) {
    uint d = tid & 127u;
    uint k = b0 * 32u + d;
    uint pos = (d & 3u) * 32u + ((d >> 2u) ^ ((d & 3u) * 8u));
    for (uint m = tid >> 7u; m < capacity; m += 2u) {
        slab[m * 128u + pos] = m < batch && k < h ? hidden[m * h + k] : 0.0f;
    }
}
inline NeonFour neon_x(threadgroup const float *row, uint lane) {
    NeonFour x = {row[lane], row[32u + (lane ^ 8u)],
                  row[64u + (lane ^ 16u)], row[96u + (lane ^ 24u)]};
    return x;
}
inline float neon_madd4(float a, NeonFour w, NeonFour x) {
    a = fma(w.x, x.x, a);
    a = fma(w.y, x.y, a);
    a = fma(w.z, x.z, a);
    return fma(w.w, x.w, a);
}

struct NeonDot1 { float d0; };
struct NeonRows1_4 { NeonDot1 r0, r1, r2, r3; };
inline void neon_fma1_4(thread NeonRows1_4 &a, threadgroup const float *slab, uint lane,
                          NeonFour w0, NeonFour w1, NeonFour w2, NeonFour w3) {
    NeonFour x0 = neon_x(slab + 0u, lane);
    a.r0.d0 = neon_madd4(a.r0.d0, w0, x0);
    a.r1.d0 = neon_madd4(a.r1.d0, w1, x0);
    a.r2.d0 = neon_madd4(a.r2.d0, w2, x0);
    a.r3.d0 = neon_madd4(a.r3.d0, w3, x0);
}
// Butterfly broadcasts the same finite result to every lane. Let lane m
// own tail m, so the ordered compensated updates run in parallel.
inline void neon_push1(NeonDot1 a, threadgroup NeonScoreTileSummary *acc,
                       threadgroup const uint *hits, device const uint *counts,
                       device const uint *ids, device float *logits,
                       constant NeonScoreLmHeadParams &p, uint m0, uint lane, uint v) {
    if (v >= p.vocab_size || m0 >= p.batch_m) return;
    float z = neon_simd32_butterfly_sum(a.d0);
    if (lane < 1u && m0 + lane < p.batch_m)
        neon_capture(acc, hits, counts, ids, logits, p.max_labels, m0 + lane, v, z);
}

[[max_total_threads_per_threadgroup(256)]]
kernel void neon_wide_b1(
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
    NEON_TG NeonScoreTileSummary sg_acc[8][1];
    NEON_TG uint tg_has_label[1];
    NEON_TG float slab[1 * 128];
    const uint base = tg_id * 256u;
    const uint v0 = base + 32u * sg_id;
    const uint nb = p.hidden_dim / 32u;
    neon_vote(tg_has_label, label_counts, label_ids, p.batch_m, p.max_labels, base, sg_id, lane);
    if (lane < p.batch_m) neon_put(sg_acc[sg_id] + lane, neon_empty());
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint local_r = 0; local_r < 32u && base + local_r < p.vocab_size; local_r += 4u) {
        uint v = v0 + local_r;
        NeonRows1_4 a = {};
        for (uint b0 = 0u; b0 < nb; b0 += 4u) {
            neon_stage(slab, hidden, tid, b0, p.hidden_dim, p.batch_m, 1u);
            NeonFour w0 = neon_codes(weights, v + 0u, p.vocab_size, nb, b0, lane);
            NeonFour w1 = neon_codes(weights, v + 1u, p.vocab_size, nb, b0, lane);
            NeonFour w2 = neon_codes(weights, v + 2u, p.vocab_size, nb, b0, lane);
            NeonFour w3 = neon_codes(weights, v + 3u, p.vocab_size, nb, b0, lane);
            threadgroup_barrier(mem_flags::mem_threadgroup);
            if (b0 + (lane >> 3u) < nb) neon_fma1_4(a, slab, lane, w0, w1, w2, w3);
            threadgroup_barrier(mem_flags::mem_threadgroup);
        }
        neon_push1(a.r0, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 0u);
        neon_push1(a.r1, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 1u);
        neon_push1(a.r2, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 2u);
        neon_push1(a.r3, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 3u);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < p.batch_m) {
        NeonScoreTileSummary a = neon_empty();
        for (uint s = 0; s < 8u; ++s) a = neon_merge_segment(a, sg_acc[s][tid]);
        neon_emit(summaries + tid * p.num_tiles + tg_id, a);
    }
}

struct NeonDot2 { float d0, d1; };
struct NeonRows2_4 { NeonDot2 r0, r1, r2, r3; };
inline void neon_fma2_4(thread NeonRows2_4 &a, threadgroup const float *slab, uint lane,
                          NeonFour w0, NeonFour w1, NeonFour w2, NeonFour w3) {
    NeonFour x0 = neon_x(slab + 0u, lane);
    a.r0.d0 = neon_madd4(a.r0.d0, w0, x0);
    a.r1.d0 = neon_madd4(a.r1.d0, w1, x0);
    a.r2.d0 = neon_madd4(a.r2.d0, w2, x0);
    a.r3.d0 = neon_madd4(a.r3.d0, w3, x0);
    NeonFour x1 = neon_x(slab + 128u, lane);
    a.r0.d1 = neon_madd4(a.r0.d1, w0, x1);
    a.r1.d1 = neon_madd4(a.r1.d1, w1, x1);
    a.r2.d1 = neon_madd4(a.r2.d1, w2, x1);
    a.r3.d1 = neon_madd4(a.r3.d1, w3, x1);
}
// Butterfly broadcasts the same finite result to every lane. Let lane m
// own tail m, so the ordered compensated updates run in parallel.
inline void neon_push2(NeonDot2 a, threadgroup NeonScoreTileSummary *acc,
                       threadgroup const uint *hits, device const uint *counts,
                       device const uint *ids, device float *logits,
                       constant NeonScoreLmHeadParams &p, uint m0, uint lane, uint v) {
    if (v >= p.vocab_size || m0 >= p.batch_m) return;
    float z = neon_simd32_butterfly_sum(a.d0);
    float z1 = neon_simd32_butterfly_sum(a.d1);
    if (lane == 1u) z = z1;
    if (lane < 2u && m0 + lane < p.batch_m)
        neon_capture(acc, hits, counts, ids, logits, p.max_labels, m0 + lane, v, z);
}

[[max_total_threads_per_threadgroup(256)]]
kernel void neon_wide_b2(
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
    NEON_TG NeonScoreTileSummary sg_acc[8][2];
    NEON_TG uint tg_has_label[2];
    NEON_TG float slab[2 * 128];
    const uint base = tg_id * 256u;
    const uint v0 = base + 32u * sg_id;
    const uint nb = p.hidden_dim / 32u;
    neon_vote(tg_has_label, label_counts, label_ids, p.batch_m, p.max_labels, base, sg_id, lane);
    if (lane < p.batch_m) neon_put(sg_acc[sg_id] + lane, neon_empty());
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint local_r = 0; local_r < 32u && base + local_r < p.vocab_size; local_r += 4u) {
        uint v = v0 + local_r;
        NeonRows2_4 a = {};
        for (uint b0 = 0u; b0 < nb; b0 += 4u) {
            neon_stage(slab, hidden, tid, b0, p.hidden_dim, p.batch_m, 2u);
            NeonFour w0 = neon_codes(weights, v + 0u, p.vocab_size, nb, b0, lane);
            NeonFour w1 = neon_codes(weights, v + 1u, p.vocab_size, nb, b0, lane);
            NeonFour w2 = neon_codes(weights, v + 2u, p.vocab_size, nb, b0, lane);
            NeonFour w3 = neon_codes(weights, v + 3u, p.vocab_size, nb, b0, lane);
            threadgroup_barrier(mem_flags::mem_threadgroup);
            if (b0 + (lane >> 3u) < nb) neon_fma2_4(a, slab, lane, w0, w1, w2, w3);
            threadgroup_barrier(mem_flags::mem_threadgroup);
        }
        neon_push2(a.r0, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 0u);
        neon_push2(a.r1, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 1u);
        neon_push2(a.r2, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 2u);
        neon_push2(a.r3, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 3u);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < p.batch_m) {
        NeonScoreTileSummary a = neon_empty();
        for (uint s = 0; s < 8u; ++s) a = neon_merge_segment(a, sg_acc[s][tid]);
        neon_emit(summaries + tid * p.num_tiles + tg_id, a);
    }
}

struct NeonDot4 { float d0, d1, d2, d3; };
struct NeonRows4_4 { NeonDot4 r0, r1, r2, r3; };
inline void neon_fma4_4(thread NeonRows4_4 &a, threadgroup const float *slab, uint lane,
                          NeonFour w0, NeonFour w1, NeonFour w2, NeonFour w3) {
    NeonFour x0 = neon_x(slab + 0u, lane);
    a.r0.d0 = neon_madd4(a.r0.d0, w0, x0);
    a.r1.d0 = neon_madd4(a.r1.d0, w1, x0);
    a.r2.d0 = neon_madd4(a.r2.d0, w2, x0);
    a.r3.d0 = neon_madd4(a.r3.d0, w3, x0);
    NeonFour x1 = neon_x(slab + 128u, lane);
    a.r0.d1 = neon_madd4(a.r0.d1, w0, x1);
    a.r1.d1 = neon_madd4(a.r1.d1, w1, x1);
    a.r2.d1 = neon_madd4(a.r2.d1, w2, x1);
    a.r3.d1 = neon_madd4(a.r3.d1, w3, x1);
    NeonFour x2 = neon_x(slab + 256u, lane);
    a.r0.d2 = neon_madd4(a.r0.d2, w0, x2);
    a.r1.d2 = neon_madd4(a.r1.d2, w1, x2);
    a.r2.d2 = neon_madd4(a.r2.d2, w2, x2);
    a.r3.d2 = neon_madd4(a.r3.d2, w3, x2);
    NeonFour x3 = neon_x(slab + 384u, lane);
    a.r0.d3 = neon_madd4(a.r0.d3, w0, x3);
    a.r1.d3 = neon_madd4(a.r1.d3, w1, x3);
    a.r2.d3 = neon_madd4(a.r2.d3, w2, x3);
    a.r3.d3 = neon_madd4(a.r3.d3, w3, x3);
}
// Butterfly broadcasts the same finite result to every lane. Let lane m
// own tail m, so the ordered compensated updates run in parallel.
inline void neon_push4(NeonDot4 a, threadgroup NeonScoreTileSummary *acc,
                       threadgroup const uint *hits, device const uint *counts,
                       device const uint *ids, device float *logits,
                       constant NeonScoreLmHeadParams &p, uint m0, uint lane, uint v) {
    if (v >= p.vocab_size || m0 >= p.batch_m) return;
    float z = neon_simd32_butterfly_sum(a.d0);
    float z1 = neon_simd32_butterfly_sum(a.d1);
    if (lane == 1u) z = z1;
    float z2 = neon_simd32_butterfly_sum(a.d2);
    if (lane == 2u) z = z2;
    float z3 = neon_simd32_butterfly_sum(a.d3);
    if (lane == 3u) z = z3;
    if (lane < 4u && m0 + lane < p.batch_m)
        neon_capture(acc, hits, counts, ids, logits, p.max_labels, m0 + lane, v, z);
}

[[max_total_threads_per_threadgroup(256)]]
kernel void neon_wide_b4(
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
    NEON_TG NeonScoreTileSummary sg_acc[8][4];
    NEON_TG uint tg_has_label[4];
    NEON_TG float slab[4 * 128];
    const uint base = tg_id * 256u;
    const uint v0 = base + 32u * sg_id;
    const uint nb = p.hidden_dim / 32u;
    neon_vote(tg_has_label, label_counts, label_ids, p.batch_m, p.max_labels, base, sg_id, lane);
    if (lane < p.batch_m) neon_put(sg_acc[sg_id] + lane, neon_empty());
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint local_r = 0; local_r < 32u && base + local_r < p.vocab_size; local_r += 4u) {
        uint v = v0 + local_r;
        NeonRows4_4 a = {};
        for (uint b0 = 0u; b0 < nb; b0 += 4u) {
            neon_stage(slab, hidden, tid, b0, p.hidden_dim, p.batch_m, 4u);
            NeonFour w0 = neon_codes(weights, v + 0u, p.vocab_size, nb, b0, lane);
            NeonFour w1 = neon_codes(weights, v + 1u, p.vocab_size, nb, b0, lane);
            NeonFour w2 = neon_codes(weights, v + 2u, p.vocab_size, nb, b0, lane);
            NeonFour w3 = neon_codes(weights, v + 3u, p.vocab_size, nb, b0, lane);
            threadgroup_barrier(mem_flags::mem_threadgroup);
            if (b0 + (lane >> 3u) < nb) neon_fma4_4(a, slab, lane, w0, w1, w2, w3);
            threadgroup_barrier(mem_flags::mem_threadgroup);
        }
        neon_push4(a.r0, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 0u);
        neon_push4(a.r1, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 1u);
        neon_push4(a.r2, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 2u);
        neon_push4(a.r3, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 3u);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < p.batch_m) {
        NeonScoreTileSummary a = neon_empty();
        for (uint s = 0; s < 8u; ++s) a = neon_merge_segment(a, sg_acc[s][tid]);
        neon_emit(summaries + tid * p.num_tiles + tg_id, a);
    }
}

struct NeonDot8 { float d0, d1, d2, d3, d4, d5, d6, d7; };
struct NeonRows8_4 { NeonDot8 r0, r1, r2, r3; };
inline void neon_fma8_4(thread NeonRows8_4 &a, threadgroup const float *slab, uint lane,
                          NeonFour w0, NeonFour w1, NeonFour w2, NeonFour w3) {
    NeonFour x0 = neon_x(slab + 0u, lane);
    a.r0.d0 = neon_madd4(a.r0.d0, w0, x0);
    a.r1.d0 = neon_madd4(a.r1.d0, w1, x0);
    a.r2.d0 = neon_madd4(a.r2.d0, w2, x0);
    a.r3.d0 = neon_madd4(a.r3.d0, w3, x0);
    NeonFour x1 = neon_x(slab + 128u, lane);
    a.r0.d1 = neon_madd4(a.r0.d1, w0, x1);
    a.r1.d1 = neon_madd4(a.r1.d1, w1, x1);
    a.r2.d1 = neon_madd4(a.r2.d1, w2, x1);
    a.r3.d1 = neon_madd4(a.r3.d1, w3, x1);
    NeonFour x2 = neon_x(slab + 256u, lane);
    a.r0.d2 = neon_madd4(a.r0.d2, w0, x2);
    a.r1.d2 = neon_madd4(a.r1.d2, w1, x2);
    a.r2.d2 = neon_madd4(a.r2.d2, w2, x2);
    a.r3.d2 = neon_madd4(a.r3.d2, w3, x2);
    NeonFour x3 = neon_x(slab + 384u, lane);
    a.r0.d3 = neon_madd4(a.r0.d3, w0, x3);
    a.r1.d3 = neon_madd4(a.r1.d3, w1, x3);
    a.r2.d3 = neon_madd4(a.r2.d3, w2, x3);
    a.r3.d3 = neon_madd4(a.r3.d3, w3, x3);
    NeonFour x4 = neon_x(slab + 512u, lane);
    a.r0.d4 = neon_madd4(a.r0.d4, w0, x4);
    a.r1.d4 = neon_madd4(a.r1.d4, w1, x4);
    a.r2.d4 = neon_madd4(a.r2.d4, w2, x4);
    a.r3.d4 = neon_madd4(a.r3.d4, w3, x4);
    NeonFour x5 = neon_x(slab + 640u, lane);
    a.r0.d5 = neon_madd4(a.r0.d5, w0, x5);
    a.r1.d5 = neon_madd4(a.r1.d5, w1, x5);
    a.r2.d5 = neon_madd4(a.r2.d5, w2, x5);
    a.r3.d5 = neon_madd4(a.r3.d5, w3, x5);
    NeonFour x6 = neon_x(slab + 768u, lane);
    a.r0.d6 = neon_madd4(a.r0.d6, w0, x6);
    a.r1.d6 = neon_madd4(a.r1.d6, w1, x6);
    a.r2.d6 = neon_madd4(a.r2.d6, w2, x6);
    a.r3.d6 = neon_madd4(a.r3.d6, w3, x6);
    NeonFour x7 = neon_x(slab + 896u, lane);
    a.r0.d7 = neon_madd4(a.r0.d7, w0, x7);
    a.r1.d7 = neon_madd4(a.r1.d7, w1, x7);
    a.r2.d7 = neon_madd4(a.r2.d7, w2, x7);
    a.r3.d7 = neon_madd4(a.r3.d7, w3, x7);
}
// Butterfly broadcasts the same finite result to every lane. Let lane m
// own tail m, so the ordered compensated updates run in parallel.
inline void neon_push8(NeonDot8 a, threadgroup NeonScoreTileSummary *acc,
                       threadgroup const uint *hits, device const uint *counts,
                       device const uint *ids, device float *logits,
                       constant NeonScoreLmHeadParams &p, uint m0, uint lane, uint v) {
    if (v >= p.vocab_size || m0 >= p.batch_m) return;
    float z = neon_simd32_butterfly_sum(a.d0);
    float z1 = neon_simd32_butterfly_sum(a.d1);
    if (lane == 1u) z = z1;
    float z2 = neon_simd32_butterfly_sum(a.d2);
    if (lane == 2u) z = z2;
    float z3 = neon_simd32_butterfly_sum(a.d3);
    if (lane == 3u) z = z3;
    float z4 = neon_simd32_butterfly_sum(a.d4);
    if (lane == 4u) z = z4;
    float z5 = neon_simd32_butterfly_sum(a.d5);
    if (lane == 5u) z = z5;
    float z6 = neon_simd32_butterfly_sum(a.d6);
    if (lane == 6u) z = z6;
    float z7 = neon_simd32_butterfly_sum(a.d7);
    if (lane == 7u) z = z7;
    if (lane < 8u && m0 + lane < p.batch_m)
        neon_capture(acc, hits, counts, ids, logits, p.max_labels, m0 + lane, v, z);
}

[[max_total_threads_per_threadgroup(256)]]
kernel void neon_wide_b8(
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
    NEON_TG NeonScoreTileSummary sg_acc[8][8];
    NEON_TG uint tg_has_label[8];
    NEON_TG float slab[8 * 128];
    const uint base = tg_id * 256u;
    const uint v0 = base + 32u * sg_id;
    const uint nb = p.hidden_dim / 32u;
    neon_vote(tg_has_label, label_counts, label_ids, p.batch_m, p.max_labels, base, sg_id, lane);
    if (lane < p.batch_m) neon_put(sg_acc[sg_id] + lane, neon_empty());
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint local_r = 0; local_r < 32u && base + local_r < p.vocab_size; local_r += 4u) {
        uint v = v0 + local_r;
        NeonRows8_4 a = {};
        for (uint b0 = 0u; b0 < nb; b0 += 4u) {
            neon_stage(slab, hidden, tid, b0, p.hidden_dim, p.batch_m, 8u);
            NeonFour w0 = neon_codes(weights, v + 0u, p.vocab_size, nb, b0, lane);
            NeonFour w1 = neon_codes(weights, v + 1u, p.vocab_size, nb, b0, lane);
            NeonFour w2 = neon_codes(weights, v + 2u, p.vocab_size, nb, b0, lane);
            NeonFour w3 = neon_codes(weights, v + 3u, p.vocab_size, nb, b0, lane);
            threadgroup_barrier(mem_flags::mem_threadgroup);
            if (b0 + (lane >> 3u) < nb) neon_fma8_4(a, slab, lane, w0, w1, w2, w3);
            threadgroup_barrier(mem_flags::mem_threadgroup);
        }
        neon_push8(a.r0, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 0u);
        neon_push8(a.r1, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 1u);
        neon_push8(a.r2, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 2u);
        neon_push8(a.r3, sg_acc[sg_id], tg_has_label, label_counts, label_ids,
                    label_logits, p, 0u, lane, v + 3u);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < p.batch_m) {
        NeonScoreTileSummary a = neon_empty();
        for (uint s = 0; s < 8u; ++s) a = neon_merge_segment(a, sg_acc[s][tid]);
        neon_emit(summaries + tid * p.num_tiles + tg_id, a);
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

