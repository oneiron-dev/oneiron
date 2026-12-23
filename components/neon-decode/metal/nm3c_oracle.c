/* SPDX-License-Identifier: Apache-2.0
 * Step 3c lm_head C99 oracles and deterministic fixtures (nm3c.h).
 *
 * Build with -ffp-contract=off: every fused operation below is an explicit
 * fmaf() call, mirroring the baseline Metal file operation for operation.
 *
 * Semantics (per tail m, independent of M and of neighbouring tails):
 *   Pass 1, per 256-row tile g and per SIMD group sg = 0..7 in ascending
 *   order, rows v = g*256 + sg*32 + local_r in ascending local_r:
 *     z = dot(row v, hidden m); Knuth-TwoSum compensated logsumexp push of
 *     z into the sg summary; if a label id of m equals v, out.logits[m,l] = z
 *     (written even when z is non-finite, exactly as the Metal Pass 1).
 *   The eight sg summaries merge in ascending sg order into the tile
 *   summary out.s[m*T+g] with the Metal lse_merge (a non-finite source sets
 *   the destination flag and preserves earlier fields; a destination flag
 *   already set freezes the destination fields).
 *   Pass 2, per m: scan tiles ascending for a faulty summary, else form the
 *   compensated total relative to the global tile max, lse = gmax+log(total),
 *   then out.lp[m,l] = logits[m,l]-lse in ascending label order, writing
 *   out.nf[m] = 1 and stopping at the first non-finite lp, else nf[m] = 0.
 *   On a Pass-2 fault found before the label loop, out.lp for that tail is
 *   left untouched (callers prefill results with 0xff).  out.logits entries
 *   for l >= counts[m], and out.lp entries for l >= counts[m] or for a
 *   faulted tail, are likewise left untouched.  Summaries are written for
 *   every (m, g) regardless of faults.
 *
 * Dot products (n_blocks = H/32; H need not be a multiple of 128):
 *   Baseline (wide = 0): lane l accumulates, for b = 0..n_blocks-1 ascending,
 *     fma(d_b * qs_b[l], x[b*32+l], lane_l), then the 16,8,4,2,1 XOR
 *     butterfly sum.  Bit-identical to step3c_lm_baseline.metal.
 *   Wide (wide != 0): steps of 4 blocks (128 dims).  In step s, lane l owns
 *     sub-block sb = l>>3 and offsets e0 = (l&7)*4 .. e0+3 of block
 *     b = 4*s+sb, accumulating fma((d_b*qs_b[e0+e]), x[b*32+e0+e], lane_l)
 *     for e = 0..3 ascending.  Blocks b >= n_blocks are skipped (their lanes
 *     contribute no FMA in that step), which handles H % 128 != 0.  The same
 *     XOR butterfly then reduces the lanes.  Wide, wide_b8, coop_b16 and
 *     coop_b32 all use this order and therefore share this oracle bitwise.
 *
 * nm_fp64 is an independent two-pass double reference (sequential dot,
 * max/sum-exp in double, no compensated FP32 machinery).  It returns 0 on
 * completion, fills only active labels of tails whose logits are all finite
 * (faulted tails, detected from the logits themselves, are left untouched),
 * and returns non-zero only for invalid arguments.
 *
 * Fixtures (nm_make, index 0..127): seeded by index only.  Weights are
 * per-row seeded q8_0 blocks with positive fp16 scales in [2^-11, ~2^-8.5]
 * and triangular integer codes (std ~42), so row logits are realistic
 * non-trivial rounded sums, not exact small-integer dyadic totals.  Hidden
 * rows are per-tail seeded uniforms in [-1,1) shaped by one of 9 patterns:
 * 0 normal, 1 zero, 2 signed zero, 3 outlier (two ~20-magnitude entries,
 * 1000x the base envelope 0.02), 4 cancellation
 * (sign-flipped pairs with a 2^-12 residual and paired equal weight codes),
 * 5 sparse (10% nonzero at 2x), 6 constant, 7 large (2x), 8 small (1/32x).
 * About 1/32 of weight blocks are zero-scale.  Label counts per tail are
 * either a uniform value or a mixed rotation, always drawn from
 * {0,1,3,16,64}; label ids rotate through random, boundary {0, V-1, V/2},
 * duplicate-single, sorted-ascending and sorted-descending modes.
 * Fault injection (fault[] is the expected nf flag): hidden NaN or Inf in
 * selected tails (tail 0 / last tail / every third tail), or a weight block
 * with Inf/NaN fp16 scale in one row (faults every tail).
 *
 * Case distribution (128 cases): V in {1,17} x50, {255,256,257} x43,
 * {513,1024} x35 (only the spec vocabulary sizes); H in {128,256,512,4096}
 * plus H % 128 != 0 tail cases {32,64,96,160} (8 cases, all multiples of
 * 32); K in {1,2,7,8,9,16,32,37}.  The long
 * H = 4096 shape is combined with V = 255/256/513 and K up to 8, and with
 * K = 37 at V = 1.  Sum over cases of V*K = 133636, of V*K*H ~= 64M, so the
 * 256-fiber simulator stays balanced.  nm_inv builds the canonical
 * V = 257, H = 128, labels = 3, all-finite prefix family: tail i (hidden,
 * count, ids, fault) depends only on i, and rev reverses the selected
 * prefix of tails.
 */
#include "nm3c.h"

#include <math.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

/* ---------- bit helpers and the baseline Metal math core ---------- */

static uint32_t f2u(float f) {
    uint32_t u;
    memcpy(&u, &f, sizeof(u));
    return u;
}
static float u2f(uint32_t u) {
    float f;
    memcpy(&f, &u, sizeof(f));
    return f;
}
static float magic_u(uint32_t v) {
    return u2f(0x4B000000u | v) - 8388608.0f;
}
static float n_h2f(uint16_t h) {
    uint32_t s = ((uint32_t)(h & 0x8000u)) << 16;
    uint32_t e = ((uint32_t)(h >> 10)) & 31u;
    uint32_t m = (uint32_t)(h & 0x3FFu);
    if (e == 0u) {
        float v = magic_u(m) * 5.9604644775390625e-08f;
        return u2f(f2u(v) | s);
    }
    if (e == 31u) return u2f(s | 0x7F800000u | (m << 13));
    return u2f(s | (((e + 112u) << 23)) | (m << 13));
}
static uint16_t n_f2h(float f) {
    uint32_t x = f2u(f);
    uint32_t s = (x >> 16) & 0x8000u;
    uint32_t a = x & 0x7FFFFFFFu;
    if (a >= 0x7F800000u) {
        return (uint16_t)(s | 0x7C00u | (a > 0x7F800000u ? 0x0200u : 0u));
    }
    if (a >= 0x477FF000u) return (uint16_t)(s | 0x7C00u);
    if (a < 0x38800000u) {
        uint32_t e, m, sh, hm, rem, hf;
        if (a < 0x33000000u) return (uint16_t)s;
        e = a >> 23;
        m = (a & 0x7FFFFFu) | 0x800000u;
        sh = 126u - e;
        hm = m >> sh;
        rem = m & ((1u << sh) - 1u);
        hf = 1u << (sh - 1u);
        if (rem > hf || (rem == hf && ((hm & 1u) != 0u))) hm++;
        return (uint16_t)(s | hm);
    }
    a = a + 0xFFFu + ((a >> 13) & 1u);
    a -= 0x38000000u;
    return (uint16_t)(s | (a >> 13));
}
static int n_finite(float x) {
    return (f2u(x) & 0x7F800000u) != 0x7F800000u;
}
static float n_exp(float x) {
    float t, n, r, p;
    uint32_t eb;
    if (!(x == x)) return x;
    if (x < -87.0f) return 0.0f;
    if (x > 88.0f) x = 88.0f;
    t = fmaf(x, 1.44269504f, 12582912.0f);
    n = t - 12582912.0f;
    eb = (f2u(t) - 0x4B400000u + 127u) << 23;
    r = fmaf(-n, 0.693145751953125f, x);
    r = fmaf(-n, 1.428606765330187e-06f, r);
    p = 1.98412698e-4f;
    p = fmaf(p, r, 1.38888889e-3f);
    p = fmaf(p, r, 8.33333333e-3f);
    p = fmaf(p, r, 4.16666667e-2f);
    p = fmaf(p, r, 1.66666667e-1f);
    p = fmaf(p, r, 0.5f);
    p = fmaf(p, r, 1.0f);
    p = fmaf(p, r, 1.0f);
    return p * u2f(eb);
}
static float n_rcp(float y) {
    float r = u2f(0x7EF311C3u - f2u(y));
    float e = fmaf(-y, r, 1.0f);
    r = fmaf(r, e, r);
    e = fmaf(-y, r, 1.0f);
    r = fmaf(r, e, r);
    e = fmaf(-y, r, 1.0f);
    r = fmaf(r, e, r);
    return r;
}
static float n_log(float x) {
    uint32_t bits = f2u(x);
    float e = (float)((int32_t)(bits >> 23) - 127);
    float m = u2f((bits & 0x007FFFFFu) | 0x3F800000u);
    float z = (m - 1.0f) * n_rcp(m + 1.0f);
    float z2 = z * z;
    float p = 0.06666666667f;
    p = fmaf(p, z2, 0.07692307692f);
    p = fmaf(p, z2, 0.09090909091f);
    p = fmaf(p, z2, 0.11111111111f);
    p = fmaf(p, z2, 0.14285714286f);
    p = fmaf(p, z2, 0.2f);
    p = fmaf(p, z2, 0.33333333333f);
    p = fmaf(p, z2, 1.0f);
    return fmaf(e, 0.69314718056f, (2.0f * z) * p);
}
static void two_sum(float a, float b, float *s, float *e) {
    float bb;
    *s = a + b;
    bb = *s - a;
    *e = (a - (*s - bb)) + (b - bb);
}
static void comp_add(float *hi, float *lo, float x) {
    float s, e, new_lo;
    two_sum(*hi, x, &s, &e);
    new_lo = *lo + e;
    two_sum(s, new_lo, hi, lo);
}
static void comp_scale(float *hi, float *lo, float factor) {
    float s, e;
    float nh = (*hi) * factor;
    float nl = (*lo) * factor;
    two_sum(nh, nl, &s, &e);
    *hi = s;
    *lo = e;
}
static void lse_push(float *m, float *hi, float *lo, uint32_t *nf, float z) {
    if (!n_finite(z)) {
        *nf = 1u;
        return;
    }
    if (*nf != 0u) return;
    if (z > *m) {
        if (n_finite(*m)) comp_scale(hi, lo, n_exp(*m - z));
        *m = z;
        comp_add(hi, lo, 1.0f);
    } else {
        comp_add(hi, lo, n_exp(z - *m));
    }
}
static void lse_merge(nm_summary *dst, const nm_summary *src) {
    if (src->non_finite != 0u) {
        dst->non_finite = 1u;
        return;
    }
    if (dst->non_finite != 0u || !n_finite(src->max_val)) return;
    if (!n_finite(dst->max_val)) {
        *dst = *src;
        return;
    }
    if (src->max_val > dst->max_val) {
        float f = n_exp(dst->max_val - src->max_val);
        comp_scale(&dst->sum_hi, &dst->sum_lo, f);
        dst->max_val = src->max_val;
        comp_add(&dst->sum_hi, &dst->sum_lo, src->sum_hi);
        comp_add(&dst->sum_hi, &dst->sum_lo, src->sum_lo);
    } else {
        float f = n_exp(src->max_val - dst->max_val);
        comp_add(&dst->sum_hi, &dst->sum_lo, src->sum_hi * f);
        comp_add(&dst->sum_hi, &dst->sum_lo, src->sum_lo * f);
    }
}
static float butterfly_sum(const float lanes_in[32]) {
    float s[32], t[32];
    uint32_t mask, i;
    memcpy(s, lanes_in, sizeof(s));
    for (mask = 16u; mask != 0u; mask >>= 1) {
        for (i = 0u; i < 32u; i++) t[i] = s[i] + s[i ^ mask];
        memcpy(s, t, sizeof(s));
    }
    return s[0];
}
static float dot_baseline(const nm_block *row, uint32_t n_blocks, const float *x) {
    float lanes[32];
    uint32_t b, lane;
    for (lane = 0u; lane < 32u; lane++) lanes[lane] = 0.0f;
    for (b = 0u; b < n_blocks; b++) {
        float d = n_h2f(row[b].d);
        const float *xb = x + (size_t)b * 32u;
        for (lane = 0u; lane < 32u; lane++) {
            float w = d * (float)row[b].qs[lane];
            lanes[lane] = fmaf(w, xb[lane], lanes[lane]);
        }
    }
    return butterfly_sum(lanes);
}
static float dot_wide(const nm_block *row, uint32_t n_blocks, const float *x) {
    float lanes[32];
    uint32_t lane, step;
    uint32_t steps = (n_blocks + 3u) / 4u;
    for (lane = 0u; lane < 32u; lane++) lanes[lane] = 0.0f;
    for (lane = 0u; lane < 32u; lane++) {
        uint32_t sb = lane >> 3;
        uint32_t e0 = (lane & 7u) * 4u;
        for (step = 0u; step < steps; step++) {
            uint32_t b = step * 4u + sb;
            float d;
            uint32_t e;
            if (b >= n_blocks) continue;
            d = n_h2f(row[b].d);
            for (e = 0u; e < 4u; e++) {
                float w = d * (float)row[b].qs[e0 + e];
                lanes[lane] = fmaf(w, x[(size_t)b * 32u + (e0 + e)], lanes[lane]);
            }
        }
    }
    return butterfly_sum(lanes);
}

/* ---------- C99 oracle entry points ---------- */

void nm_oracle(const nm_fixture *f, int wide, nm_result out) {
    uint32_t m, g, sg;
    uint32_t V, H, K, T, n_blocks;
    if (!f || !out.s || !out.logits || !out.lp || !out.nf) return;
    if (!f->w || !f->x || !f->counts || !f->ids) return;
    V = f->p.V;
    H = f->p.H;
    K = f->p.K;
    T = f->p.T;
    n_blocks = H / 32u;
    for (m = 0u; m < K; m++) {
        const float *xm = f->x + (size_t)m * (size_t)H;
        uint32_t lc = f->counts[m];
        float *lg = out.logits + (size_t)m * NM3C_LABELS;
        if (lc > NM3C_LABELS) lc = NM3C_LABELS;
        const uint32_t *ids = f->ids + (size_t)m * NM3C_LABELS;
        for (g = 0u; g < T; g++) {
            nm_summary tile;
            tile.max_val = -INFINITY;
            tile.sum_hi = 0.0f;
            tile.sum_lo = 0.0f;
            tile.non_finite = 0u;
            for (sg = 0u; sg < 8u; sg++) {
                float sm = -INFINITY, shi = 0.0f, slo = 0.0f;
                uint32_t snf = 0u, lr;
                uint32_t v_base = g * 256u + sg * 32u;
                for (lr = 0u; lr < 32u; lr++) {
                    uint32_t v = v_base + lr;
                    const nm_block *row;
                    float z;
                    uint32_t l;
                    if (v >= V) break;
                    row = f->w + (size_t)v * (size_t)n_blocks;
                    z = wide ? dot_wide(row, n_blocks, xm)
                             : dot_baseline(row, n_blocks, xm);
                    lse_push(&sm, &shi, &slo, &snf, z);
                    for (l = 0u; l < lc; l++) {
                        if (ids[l] == v) lg[l] = z;
                    }
                }
                {
                    nm_summary src;
                    src.max_val = sm;
                    src.sum_hi = shi;
                    src.sum_lo = slo;
                    src.non_finite = snf;
                    lse_merge(&tile, &src);
                }
            }
            out.s[(size_t)m * (size_t)T + (size_t)g] = tile;
        }
        /* Pass 2 for this tail. */
        {
            const nm_summary *ms = out.s + (size_t)m * (size_t)T;
            float g_max = -INFINITY;
            uint32_t bad = 0u, l;
            float sum_hi = 0.0f, sum_lo = 0.0f, total, lse;
            float *lp = out.lp + (size_t)m * NM3C_LABELS;
            for (g = 0u; g < T; g++) {
                if (ms[g].non_finite != 0u || !n_finite(ms[g].max_val) ||
                    !n_finite(ms[g].sum_hi)) {
                    bad = 1u;
                    break;
                }
                if (ms[g].max_val > g_max) g_max = ms[g].max_val;
            }
            if (bad || !n_finite(g_max)) {
                out.nf[m] = 1u;
                continue;
            }
            for (g = 0u; g < T; g++) {
                float factor = n_exp(ms[g].max_val - g_max);
                comp_add(&sum_hi, &sum_lo, ms[g].sum_hi * factor);
                comp_add(&sum_hi, &sum_lo, ms[g].sum_lo * factor);
            }
            total = sum_hi + sum_lo;
            if (!n_finite(total) || !(total > 0.0f)) {
                out.nf[m] = 1u;
                continue;
            }
            lse = g_max + n_log(total);
            if (!n_finite(lse)) {
                out.nf[m] = 1u;
                continue;
            }
            out.nf[m] = 0u;
            for (l = 0u; l < lc; l++) {
                float v = lg[l] - lse;
                if (!n_finite(v)) {
                    out.nf[m] = 1u;
                    break;
                }
                lp[l] = v;
            }
        }
    }
}

static double dot_fp64(const nm_block *row, uint32_t n_blocks, const float *x) {
    double acc = 0.0;
    uint32_t b, j;
    for (b = 0u; b < n_blocks; b++) {
        double d = (double)n_h2f(row[b].d);
        const float *xb = x + (size_t)b * 32u;
        for (j = 0u; j < 32u; j++) {
            acc += d * (double)row[b].qs[j] * (double)xb[j];
        }
    }
    return acc;
}
int nm_fp64(const nm_fixture *f, double *lp) {
    uint32_t m, v, l;
    uint32_t V, H, K, n_blocks;
    if (!f || !lp || !f->w || !f->x || !f->counts || !f->ids) return 1;
    V = f->p.V;
    H = f->p.H;
    K = f->p.K;
    if (V == 0u || K == 0u || K > NM3C_MAX_K || (H % 32u) != 0u) return 1;
    n_blocks = H / 32u;
    for (m = 0u; m < K; m++) {
        if (f->counts[m] > NM3C_LABELS) return 1;
    }
    for (m = 0u; m < K; m++) {
        const float *xm = f->x + (size_t)m * (size_t)H;
        const uint32_t *ids = f->ids + (size_t)m * NM3C_LABELS;
        uint32_t lc = f->counts[m];
        double lab[NM3C_LABELS];
        double staged[NM3C_LABELS];
        double mx = -INFINITY, sum = 0.0, lse;
        int bad = 0;
        for (l = 0u; l < NM3C_LABELS; l++) lab[l] = 0.0;
        for (v = 0u; v < V && !bad; v++) {
            double z = dot_fp64(f->w + (size_t)v * (size_t)n_blocks, n_blocks, xm);
            if (!isfinite(z)) {
                bad = 1;
                break;
            }
            if (z > mx) mx = z;
            for (l = 0u; l < lc; l++) {
                if (ids[l] == v) lab[l] = z;
            }
        }
        if (bad) continue;
        for (v = 0u; v < V; v++) {
            double z = dot_fp64(f->w + (size_t)v * (size_t)n_blocks, n_blocks, xm);
            sum += exp(z - mx);
        }
        if (!isfinite(sum) || !(sum > 0.0) || !isfinite(mx)) continue;
        lse = mx + log(sum);
        if (!isfinite(lse)) continue;
        for (l = 0u; l < lc; l++) {
            double r = lab[l] - lse;
            if (!isfinite(r)) {
                bad = 1;
                break;
            }
            staged[l] = r;
        }
        if (!bad) {
            for (l = 0u; l < lc; l++) {
                lp[(size_t)m * NM3C_LABELS + (size_t)l] = staged[l];
            }
        }
    }
    return 0;
}

/* ---------- deterministic fixture generation ---------- */

static uint32_t rng_next(uint32_t *s) {
    uint32_t x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = x;
    return x;
}
static float rng_m1_1(uint32_t *s) {
    uint32_t u = rng_next(s);
    return (float)(int32_t)(u >> 8) * 0x1p-23f - 1.0f;
}
static uint32_t rng_below(uint32_t *s, uint32_t n) {
    return n ? (rng_next(s) % n) : 0u;
}

#define PAT_NORMAL 0u
#define PAT_ZERO 1u
#define PAT_SZERO 2u
#define PAT_OUTLIER 3u
#define PAT_CANCEL 4u
#define PAT_SPARSE 5u
#define PAT_CONST 6u
#define PAT_LARGE 7u
#define PAT_SMALL 8u

#define FAULT_NONE 0u
#define FAULT_H_NAN 1u
#define FAULT_H_INF 2u
#define FAULT_W_INF 3u
#define FAULT_W_NAN 4u

typedef struct {
    uint32_t V, H, K, pattern;
    uint32_t label_base, mixed_counts, label_shift, id_mode;
    uint32_t fault_type, fault_sel, seed;
    int rev;
} build_spec;

static int tail_is_fault(const build_spec *sp, uint32_t t) {
    if (sp->fault_type == FAULT_W_INF || sp->fault_type == FAULT_W_NAN) return 1;
    if (sp->fault_type != FAULT_H_NAN && sp->fault_type != FAULT_H_INF) return 0;
    switch (sp->fault_sel) {
        case 0u: return t == 0u;
        case 1u: return sp->K > 0u && t == sp->K - 1u;
        case 2u: return (t % 3u) == 0u;
        case 3u: return (t % 3u) == 1u;
        default: return (t % 2u) == 0u;
    }
}

static void sort_ids(uint32_t *ids, uint32_t n, int descending) {
    uint32_t i, j;
    for (i = 1u; i < n; i++) {
        uint32_t key = ids[i];
        j = i;
        while (j > 0u && (descending ? (ids[j - 1u] < key) : (ids[j - 1u] > key))) {
            ids[j] = ids[j - 1u];
            j--;
        }
        ids[j] = key;
    }
}

static int build_fixture(nm_fixture *f, const build_spec *sp) {
    uint32_t V = sp->V, H = sp->H, K = sp->K;
    uint32_t nb = H / 32u;
    uint32_t v, t, b, j, l;
    static const uint32_t mixed_cycle[5] = {0u, 1u, 3u, 16u, 64u};
    static const float const_tab[5] = {-0.75f, -0.25f, 0.375f, 0.625f, 1.0f};
    memset(f, 0, sizeof(*f));
    if (V == 0u || H == 0u || (H % 32u) != 0u || K == 0u || K > NM3C_MAX_K) return 1;
    f->p.V = V;
    f->p.H = H;
    f->p.K = K;
    f->p.T = (V + 255u) / 256u;
    f->p.L = NM3C_LABELS;
    f->w = (nm_block *)calloc((size_t)V * (size_t)nb, sizeof(nm_block));
    f->x = (float *)calloc((size_t)K * (size_t)H, sizeof(float));
    f->counts = (uint32_t *)calloc(K, sizeof(uint32_t));
    f->ids = (uint32_t *)calloc((size_t)K * NM3C_LABELS, sizeof(uint32_t));
    f->fault = (uint32_t *)calloc(K, sizeof(uint32_t));
    if (!f->w || !f->x || !f->counts || !f->ids || !f->fault) {
        nm_free(f);
        return 1;
    }
    /* Weights: per-row seeded, independent of K and tail order. */
    for (v = 0u; v < V; v++) {
        uint32_t s = sp->seed ^ (v * 0x9E3779B9u) ^ 0xA341316Cu;
        if (s == 0u) s = 0x1234567u;
        for (b = 0u; b < nb; b++) {
            nm_block *blk = &f->w[(size_t)v * (size_t)nb + (size_t)b];
            if ((rng_next(&s) % 32u) == 0u) {
                blk->d = 0u;
                for (j = 0u; j < 32u; j++) blk->qs[j] = 0;
                continue;
            }
            {
                uint32_t steps = 256u + (rng_next(&s) % 1536u);
                float scale = (float)steps * 0x1p-19f;
                blk->d = n_f2h(scale);
            }
            for (j = 0u; j < 32u; j++) {
                int q;
                if (sp->pattern == PAT_CANCEL && (j & 1u) != 0u) {
                    blk->qs[j] = blk->qs[j - 1u];
                    continue;
                }
                q = (int)(rng_next(&s) % 129u) - 64;
                q += (int)(rng_next(&s) % 65u) - 32;
                if (q > 127) q = 127;
                if (q < -127) q = -127;
                blk->qs[j] = (int8_t)q;
            }
        }
    }
    /* Hidden rows, counts, ids, faults: per-tail seeded canonical tails. */
    for (t = 0u; t < K; t++) {
        uint32_t ts = sp->seed ^ ((t + 1u) * 0x85EBCA6Bu) ^ 0x27D4EB2Fu;
        uint32_t ls = sp->seed ^ ((t + 1u) * 0xC2B2AE35u) ^ 0x165667B1u;
        uint32_t lc, dup = 0u, p0 = 0u, p1 = 0u, i;
        float *xrow = f->x + (size_t)t * (size_t)H;
        float prev = 0.0f;
        if (ts == 0u) ts = 0x2545F491u;
        if (ls == 0u) ls = 0x9E3779B9u;
        lc = sp->mixed_counts ? mixed_cycle[(t + sp->label_shift) % 5u]
                               : sp->label_base;
        if (lc > NM3C_LABELS) lc = NM3C_LABELS;
        f->counts[t] = lc;
        if (sp->pattern == PAT_OUTLIER) {
            p0 = rng_below(&ts, H);
            p1 = (H > 1u) ? ((p0 + 1u + rng_below(&ts, H - 1u)) % H) : p0;
        }
        if (sp->id_mode == 2u) dup = rng_below(&ls, V);
        for (l = 0u; l < lc; l++) {
            uint32_t id;
            switch (sp->id_mode) {
                case 1u:
                    if (l == 0u) id = 0u;
                    else if (l == 1u) id = V - 1u;
                    else if (l == 2u) id = V / 2u;
                    else id = rng_below(&ls, V);
                    break;
                case 2u:
                    id = dup;
                    break;
                default:
                    id = rng_below(&ls, V);
                    break;
            }
            f->ids[(size_t)t * NM3C_LABELS + (size_t)l] = id;
        }
        if (sp->id_mode == 3u) {
            sort_ids(f->ids + (size_t)t * NM3C_LABELS, lc, 0);
        } else if (sp->id_mode == 4u) {
            sort_ids(f->ids + (size_t)t * NM3C_LABELS, lc, 1);
        }
        for (i = 0u; i < H; i++) {
            float u = rng_m1_1(&ts);
            float xv;
            switch (sp->pattern) {
                case PAT_ZERO:
                    xv = 0.0f;
                    break;
                case PAT_SZERO:
                    xv = (rng_next(&ts) & 1u) ? -0.0f : 0.0f;
                    break;
                case PAT_OUTLIER:
                    xv = u * 0.02f;
                    if (i == p0) xv = 20.0f;
                    else if (i == p1) xv = -20.0f;
                    break;
                case PAT_CANCEL:
                    if ((i & 1u) == 0u) {
                        prev = u;
                        xv = u;
                    } else {
                        xv = -prev + rng_m1_1(&ts) * 0x1p-12f;
                    }
                    break;
                case PAT_SPARSE:
                    xv = (rng_below(&ts, 10u) == 0u) ? (u * 2.0f) : 0.0f;
                    break;
                case PAT_CONST:
                    xv = const_tab[t % 5u];
                    break;
                case PAT_LARGE:
                    xv = u * 2.0f;
                    break;
                case PAT_SMALL:
                    xv = u * 0.03125f;
                    break;
                default:
                    xv = u;
                    break;
            }
            xrow[i] = xv;
        }
        f->fault[t] = tail_is_fault(sp, t) ? 1u : 0u;
        if (f->fault[t] && sp->fault_type == FAULT_H_NAN) {
            xrow[(t * 131u + 17u) % H] = u2f(0x7FC00000u);
        } else if (f->fault[t] && sp->fault_type == FAULT_H_INF) {
            xrow[(t * 137u + 29u) % H] = (t & 1u) ? -INFINITY : INFINITY;
        }
    }
    if (sp->fault_type == FAULT_W_INF) {
        f->w[(size_t)(V - 1u) * (size_t)nb + (size_t)(nb - 1u)].d = 0x7C00u;
    } else if (sp->fault_type == FAULT_W_NAN) {
        f->w[(size_t)(V / 2u) * (size_t)nb].d = 0x7E00u;
    }
    if (sp->rev && K > 1u) {
        float *tmp_x = (float *)malloc((size_t)H * sizeof(float));
        uint32_t *tmp_ids = (uint32_t *)malloc((size_t)NM3C_LABELS * sizeof(uint32_t));
        uint32_t a;
        if (!tmp_x || !tmp_ids) {
            free(tmp_x);
            free(tmp_ids);
            nm_free(f);
            return 1;
        }
        for (a = 0u; a < K / 2u; a++) {
            uint32_t c = K - 1u - a;
            uint32_t tu;
            memcpy(tmp_x, f->x + (size_t)a * (size_t)H, (size_t)H * sizeof(float));
            memcpy(f->x + (size_t)a * (size_t)H, f->x + (size_t)c * (size_t)H,
                   (size_t)H * sizeof(float));
            memcpy(f->x + (size_t)c * (size_t)H, tmp_x, (size_t)H * sizeof(float));
            memcpy(tmp_ids, f->ids + (size_t)a * NM3C_LABELS,
                   (size_t)NM3C_LABELS * sizeof(uint32_t));
            memcpy(f->ids + (size_t)a * NM3C_LABELS, f->ids + (size_t)c * NM3C_LABELS,
                   (size_t)NM3C_LABELS * sizeof(uint32_t));
            memcpy(f->ids + (size_t)c * NM3C_LABELS, tmp_ids,
                   (size_t)NM3C_LABELS * sizeof(uint32_t));
            tu = f->counts[a];
            f->counts[a] = f->counts[c];
            f->counts[c] = tu;
            tu = f->fault[a];
            f->fault[a] = f->fault[c];
            f->fault[c] = tu;
        }
        free(tmp_x);
        free(tmp_ids);
    }
    return 0;
}

static build_spec spec_at(unsigned index) {
    build_spec sp;
    memset(&sp, 0, sizeof(sp));
    sp.seed = 0x4E4D3343u ^ ((uint32_t)index + 1u) * 0x9E3779B9u;
    if (sp.seed == 0u) sp.seed = 0x1234567u;
    if (index < 48u) {
        uint32_t i = index;
        static const uint32_t hs[8] = {128u, 256u, 512u, 64u, 128u, 4096u, 32u, 96u};
        static const uint32_t ks[8] = {1u, 2u, 7u, 8u, 9u, 16u, 32u, 37u};
        static const uint32_t labs[8] = {1u, 3u, 16u, 64u, 0u, 3u, 16u, 1u};
        sp.V = (i & 1u) ? 17u : 1u;
        sp.H = hs[i % 8u];
        if (i >= 12u && sp.H < 128u) sp.H = 128u;
        sp.K = ks[i % 8u];
        if (sp.H == 4096u) sp.K = 1u + ((i / 8u) % 2u);
        sp.pattern = i % 9u;
        sp.label_base = labs[i % 8u];
        sp.mixed_counts = (i % 4u == 3u) ? 1u : 0u;
        sp.label_shift = i % 5u;
        sp.id_mode = (i + i / 8u) % 5u;
        if (i % 12u == 11u) {
            sp.fault_type = 1u + ((i / 12u) % 2u);
            sp.fault_sel = (i / 12u) % 3u;
        }
    } else if (index < 88u) {
        uint32_t i = index - 48u;
        static const uint32_t vs[4] = {255u, 256u, 257u, 256u};
        static const uint32_t hs[5] = {128u, 256u, 512u, 128u, 256u};
        static const uint32_t k512[4] = {1u, 2u, 7u, 8u};
        static const uint32_t kgen[6] = {1u, 2u, 7u, 16u, 1u, 2u};
        static const uint32_t labs[6] = {3u, 16u, 1u, 64u, 0u, 16u};
        sp.V = vs[i % 4u];
        if (i % 10u == 9u) sp.H = 4096u;
        else if (i % 13u == 12u) sp.H = 96u;
        else sp.H = hs[i % 5u];
        if (sp.H == 4096u) sp.K = (i % 3u == 0u) ? 1u : 2u;
        else if (sp.H == 512u) sp.K = k512[i % 4u];
        else sp.K = kgen[(i * 5u + 2u) % 6u];
        sp.pattern = (i + 3u) % 9u;
        sp.label_base = labs[i % 6u];
        sp.mixed_counts = (i % 5u == 4u) ? 1u : 0u;
        sp.label_shift = (i + 1u) % 5u;
        sp.id_mode = (i + 1u) % 5u;
        if (i % 13u == 6u) {
            sp.fault_type = 1u + ((i / 13u) % 2u);
            sp.fault_sel = (i / 13u) % 3u;
        }
        if (i == 19u) {
            sp.fault_type = FAULT_W_INF;
            sp.fault_sel = 0u;
        }
    } else if (index < 120u) {
        uint32_t i = index - 88u;
        static const uint32_t vs[4] = {513u, 1024u, 1024u, 513u};
        static const uint32_t hs[5] = {128u, 256u, 128u, 512u, 256u};
        static const uint32_t k128[5] = {1u, 7u, 2u, 8u, 1u};
        static const uint32_t labs[6] = {64u, 3u, 16u, 1u, 3u, 0u};
        sp.V = vs[i % 4u];
        if (i % 8u == 7u) sp.H = 4096u;
        else sp.H = hs[i % 5u];
        if (sp.H == 4096u) sp.K = 1u + ((i / 8u) % 2u);
        else if (sp.H == 512u) sp.K = 1u + (i % 2u);
        else if (sp.H == 256u) sp.K = (i % 4u == 0u) ? 7u : ((i & 1u) ? 2u : 1u);
        else sp.K = k128[i % 5u];
        sp.pattern = (i + 5u) % 9u;
        sp.label_base = labs[i % 6u];
        sp.mixed_counts = (i % 4u == 2u) ? 1u : 0u;
        sp.label_shift = (i + 2u) % 5u;
        sp.id_mode = (i + 2u) % 5u;
        if (i % 10u == 4u) {
            sp.fault_type = 1u + ((i / 10u) % 2u);
            sp.fault_sel = (i / 10u) % 3u;
        }
        if (i == 24u) {
            sp.fault_type = FAULT_W_NAN;
            sp.fault_sel = 0u;
        }
    } else {
        static const build_spec tail_specs[8] = {
            /* V, H, K, pattern, label_base, mixed, label_shift, id_mode, fault, sel */
            {1u, 4096u, 37u, 0u, 64u, 0u, 0u, 0u, 0u, 0u, 0u, 0},
            {17u, 4096u, 16u, 4u, 16u, 0u, 0u, 1u, 0u, 0u, 0u, 0},
            {255u, 4096u, 7u, 3u, 3u, 0u, 0u, 0u, 0u, 0u, 0u, 0},
            {256u, 4096u, 8u, 0u, 16u, 0u, 0u, 3u, 0u, 0u, 0u, 0},
            {1024u, 512u, 2u, 0u, 3u, 0u, 0u, 0u, 0u, 0u, 0u, 0},
            {1024u, 128u, 16u, 8u, 64u, 1u, 2u, 4u, 0u, 0u, 0u, 0},
            {513u, 160u, 9u, 4u, 1u, 0u, 0u, 1u, 0u, 0u, 0u, 0},
            {257u, 128u, 37u, 0u, 3u, 0u, 0u, 0u, 0u, 0u, 0u, 0}
        };
        sp = tail_specs[index - 120u];
        sp.seed = 0x4E4D3343u ^ ((uint32_t)index + 1u) * 0x9E3779B9u;
        if ((uint32_t)index == 127u) sp.seed = 0x13579BDFu;
    }
    sp.rev = 0;
    return sp;
}

int nm_make(nm_fixture *f, unsigned index) {
    build_spec sp;
    if (!f) return 1;
    memset(f, 0, sizeof(*f));
    if (index >= NM3C_CASES) return 1;
    sp = spec_at(index);
    if (build_fixture(f, &sp)) return 1;
    if (index == 124u) {
        /* Storage-edge probe: all 256 signed bytes at normal scales in
         * one row, then subnormal scales and both zeros in another. */
        uint32_t b, j;
        for (b = 0u; b < 8u; ++b) {
            f->w[b].d = 0x1000u;
            for (j = 0u; j < 32u; ++j)
                f->w[b].qs[j] = (int8_t)((int)(32u*b+j)-128);
        }
        f->w[16].d = 0x0001u;
        f->w[17].d = 0x03ffu;
        f->w[18].d = 0x8000u;
        f->w[19].d = 0u;
        f->ids[0] = 0u;
        f->ids[1] = 1u;
        f->ids[2] = sp.V-1u;
    }
    return 0;
}

int nm_inv(nm_fixture *f, unsigned K, int rev) {
    build_spec sp;
    if (!f) return 1;
    memset(f, 0, sizeof(*f));
    if (K == 0u || K > NM3C_MAX_K) return 1;
    memset(&sp, 0, sizeof(sp));
    sp.V = 257u;
    sp.H = 128u;
    sp.K = K;
    sp.pattern = PAT_NORMAL;
    sp.label_base = 3u;
    sp.mixed_counts = 0u;
    sp.id_mode = 0u;
    sp.fault_type = FAULT_NONE;
    sp.seed = 0x4E4D3343u;
    sp.rev = rev ? 1 : 0;
    return build_fixture(f, &sp);
}

void nm_free(nm_fixture *f) {
    if (!f) return;
    free(f->w);
    free(f->x);
    free(f->counts);
    free(f->ids);
    free(f->fault);
    memset(f, 0, sizeof(*f));
}
