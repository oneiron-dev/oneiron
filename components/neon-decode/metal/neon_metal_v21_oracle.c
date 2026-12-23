/* SPDX-License-Identifier: Apache-2.0
 * neon-decode Metal Kernel Pack v21 -- C99 reference oracles (clean-room).
 * Two kinds of oracle per kernel family:
 *   mirror: the exact IEEE-754 operation sequence the MSL kernels perform (lane partition,
 *           fma chains, xor butterfly, fixed split order). GPU and simulated MSL must match BITWISE.
 *   naive:  straightforward double-precision math (SDPA) or full-vocab scan (PlaneHead).
 * Build: cc -std=c99 -Wall -Wextra -Werror -pedantic -O2 -ffp-contract=off
 */
#include "neon_metal_v21_abi.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>

#define NOID 0xffffffffu

static uint32_t f2u(float f) { uint32_t u; memcpy(&u, &f, 4); return u; }
static float u2f(uint32_t u) { float f; memcpy(&f, &u, 4); return f; }
static uint16_t rd16(const uint8_t *p) { return (uint16_t)(p[0] | (p[1] << 8)); }
static void wr16(uint8_t *p, uint16_t v) { p[0] = (uint8_t)(v & 0xffu); p[1] = (uint8_t)(v >> 8); }
static float fabs_bits(float v) { return u2f(f2u(v) & 0x7fffffffu); }

/* ------------------------------------------------------------------ math (== MSL) */
float nm21_bf16(uint16_t b) { return u2f((uint32_t)b << 16); }
float nm21_magic_u(uint32_t v) { return u2f(0x4B000000u | v) - 8388608.0f; }
float nm21_h2f(uint16_t h) {
    uint32_t s = (uint32_t)(h & 0x8000u) << 16, e = (h >> 10) & 31u, m = h & 0x3ffu;
    if (e == 0) { float v = nm21_magic_u(m) * 5.9604644775390625e-08f; return u2f(f2u(v) | s); }
    if (e == 31) return u2f(s | 0x7f800000u | (m << 13));
    return u2f(s | ((e + 112u) << 23) | (m << 13));
}
uint16_t nm21_f2h(float f) {
    uint32_t x = f2u(f), s = (x >> 16) & 0x8000u, a = x & 0x7fffffffu;
    if (a >= 0x7f800000u) return (uint16_t)(s | 0x7c00u | (a > 0x7f800000u ? 0x200u : 0u));
    if (a >= 0x477ff000u) return (uint16_t)(s | 0x7c00u);
    if (a < 0x38800000u) {
        uint32_t e, m, sh, hm, rem, hf;
        if (a < 0x33000000u) return (uint16_t)s;
        e = a >> 23; m = (a & 0x7fffffu) | 0x800000u; sh = 126u - e;
        hm = m >> sh; rem = m & ((1u << sh) - 1u); hf = 1u << (sh - 1u);
        if (rem > hf || (rem == hf && (hm & 1u))) hm++;
        return (uint16_t)(s | hm);
    }
    a = a + 0xfffu + ((a >> 13) & 1u);
    a -= 0x38000000u;
    return (uint16_t)(s | (a >> 13));
}
float nm21_exp(float x) {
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
float nm21_rcp(float y) {
    float r = u2f(0x7EF311C3u - f2u(y)), e;
    e = fmaf(-y, r, 1.0f); r = fmaf(r, e, r);
    e = fmaf(-y, r, 1.0f); r = fmaf(r, e, r);
    e = fmaf(-y, r, 1.0f); r = fmaf(r, e, r);
    return r;
}
float nm21_sigmoid(float x) { float t = -x; if (t > 80.0f) t = 80.0f; return nm21_rcp(1.0f + nm21_exp(t)); }
float nm21_sqrt_up(float s) {
    float h, y, t;
    if (!(s > 1.1754944e-38f)) return s > 0.0f ? 1.0e-18f : 0.0f;
    h = 0.5f * s;
    y = u2f(0x5F3759DFu - (f2u(s) >> 1));
    t = y * y; t = fmaf(-h, t, 1.5f); y = y * t;
    t = y * y; t = fmaf(-h, t, 1.5f); y = y * t;
    t = y * y; t = fmaf(-h, t, 1.5f); y = y * t;
    t = s * y;
    return t * 1.0078125f;
}
float nm21_rne_small(float v) { return (v + 12582912.0f) - 12582912.0f; }
uint32_t nm21_rank_bits(uint32_t v) {
    if ((v & 0x7fffffffu) == 0u) return 0x80000000u;
    return (v & 0x80000000u) ? ~v : (v ^ 0x80000000u);
}
static int ahead(uint32_t id, uint32_t v, uint32_t oid, uint32_t ov) {
    uint32_t k = nm21_rank_bits(v), o = nm21_rank_bits(ov);
    return oid == NOID || k > o || (k == o && id < oid);
}
void nm21_offer(nm21_top *t, uint32_t id, uint32_t v) {
    if (id == NOID) return;
    if ((v & 0x7f800000u) == 0x7f800000u) { t->error = 1u; return; }
    if (ahead(id, v, t->a, t->x)) { t->b = t->a; t->y = t->x; t->a = id; t->x = v; }
    else if (ahead(id, v, t->b, t->y)) { t->b = id; t->y = v; }
}
static nm21_top top_empty(void) { nm21_top t; t.a = NOID; t.x = 0; t.b = NOID; t.y = 0; t.error = 0; return t; }
static void top_merge(nm21_top *t, const nm21_top *r) { t->error |= r->error; nm21_offer(t, r->a, r->x); nm21_offer(t, r->b, r->y); }
static nm21_pick top_pick(const nm21_top *t) {
    nm21_pick p; p.best_id = t->a; p.best_logit = u2f(t->x); p.runner_up_logit = u2f(t->y); p.error = t->error; return p;
}
nm21_pick nm21_argmax(const float *logits, uint32_t n) {
    nm21_top t = top_empty();
    uint32_t i;
    for (i = 0; i < n; i++) nm21_offer(&t, i, f2u(logits[i]));
    return top_pick(&t);
}
static float bfly(float *p) {
    unsigned off, l;
    float t[32];
    for (off = 16; off; off >>= 1) {
        for (l = 0; l < 32; l++) t[l] = p[l] + p[l ^ off];
        memcpy(p, t, sizeof(t));
    }
    return p[0];
}
static float bfly16(float *p) {
    unsigned off, l;
    float t[16];
    for (off = 8; off; off >>= 1) {
        for (l = 0; l < 16; l++) t[l] = p[l] + p[l ^ off];
        memcpy(p, t, sizeof(t));
    }
    return p[0];
}
static float sum8(const float *x) { float s = x[0]; int j; for (j = 1; j < 8; j++) s = s + x[j]; return s; }

/* =================================================================== 1. split-K SDPA */
size_t nm21_kv_row_bytes(uint32_t mode, uint32_t D) { return mode == NM21_KV_Q8_0 ? (size_t)D / 32u * NM21_Q8_BLOCK : (size_t)D * 2u; }

static float q8_code(float x, float id) {
    float r = nm21_rne_small(x * id);
    if (r > 127.0f) r = 127.0f;
    if (r < -127.0f) r = -127.0f;
    return r;
}
void nm21_q8_quant_block(const float *x, uint16_t *d16, int8_t *q, float *deq) {
    float a = 0.0f, dh, id;
    int i;
    for (i = 0; i < 32; i++) { float v = fabs_bits(x[i]); if (v > a) a = v; }
    *d16 = nm21_f2h(a * 0.007874015718698502f);
    dh = nm21_h2f(*d16);
    id = dh > 0.0f ? nm21_rcp(dh) : 0.0f;
    for (i = 0; i < 32; i++) {
        float c = q8_code(x[i], id);
        uint32_t byte = (f2u(c + 12582912.0f) - 0x4B400000u) & 0xffu;
        q[i] = (int8_t)(byte >= 128u ? (int)byte - 256 : (int)byte);
        deq[i] = dh * c;
    }
}

/* dequantised cached row (D values) */
static void kv_cached_row(uint32_t mode, uint32_t D, const uint8_t *cache, size_t R, float *f) {
    uint32_t d;
    if (mode == NM21_KV_FP16) {
        const uint8_t *row = cache + R * (size_t)D * 2u;
        for (d = 0; d < D; d++) f[d] = nm21_h2f(rd16(row + 2u * d));
    } else {
        const uint8_t *row = cache + R * nm21_kv_row_bytes(mode, D);
        for (d = 0; d < D; d++) {
            const uint8_t *blk = row + (d / 32u) * NM21_Q8_BLOCK;
            f[d] = nm21_h2f(rd16(blk)) * (float)(int8_t)blk[2u + (d & 31u)];
        }
    }
}
static void kv_new_row(uint32_t mode, uint32_t D, const float *src, float *f) {
    uint32_t d, b;
    if (mode == NM21_KV_FP16) { for (d = 0; d < D; d++) f[d] = nm21_h2f(nm21_f2h(src[d])); return; }
    for (b = 0; b < D / 32u; b++) { uint16_t d16; int8_t qq[32]; nm21_q8_quant_block(src + 32u * b, &d16, qq, f + 32u * b); }
}
static size_t kv_row_index(const nm21_split_params *p, const uint32_t *pt, uint32_t t, uint32_t kvh) {
    return ((size_t)pt[t / NM21_PAGE] * p->Hkv + kvh) * NM21_PAGE + (t % NM21_PAGE);
}
static void kv_write(const nm21_split_params *p, const float *k_new, const float *v_new, uint8_t *kc, uint8_t *vc,
                     const uint32_t *pt, uint32_t kvh) {
    uint32_t D = p->D, j, d, b, kv;
    size_t rb = nm21_kv_row_bytes(p->kv_mode, D);
    for (j = 0; j < p->L; j++) {
        size_t R = kv_row_index(p, pt, p->base + j, kvh);
        for (kv = 0; kv < 2; kv++) {
            const float *src = (kv ? v_new : k_new) + ((size_t)j * p->Hkv + kvh) * D;
            uint8_t *row = (kv ? vc : kc) + R * rb;
            if (p->kv_mode == NM21_KV_FP16) { for (d = 0; d < D; d++) wr16(row + 2u * d, nm21_f2h(src[d])); }
            else
                for (b = 0; b < D / 32u; b++) {
                    uint16_t d16; int8_t qq[32]; float deq[32];
                    nm21_q8_quant_block(src + 32u * b, &d16, qq, deq);
                    wr16(row + b * NM21_Q8_BLOCK, d16);
                    for (d = 0; d < 32; d++) row[b * NM21_Q8_BLOCK + 2u + d] = (uint8_t)qq[d];
                }
        }
    }
}

#define SMAXD 256
/* v22: 4 heads at L=1 fit in the v21 16-slot footprint. */
static uint32_t slot(uint32_t hpt, uint32_t hh, uint32_t l) {
    return hpt == 4u ? hh : hh * 8u + l;
}

/* The reduction is identical for the two orders. */
static void reduce_splits(const nm21_split_params *p, const float *gate, const float *pm,
                          const float *pl, const float *pacc, float *out) {
    uint32_t hp, sp, NHP = p->Hq / p->hpt, S = p->S;
    for (hp = 0; hp < NHP; hp++) {
        uint32_t h0 = hp * p->hpt, hh, l, d;
        size_t P0 = (size_t)hp * S;
        for (hh = 0; hh < p->hpt; hh++)
            for (l = 0; l < p->L; l++) {
                uint32_t pr = slot(p->hpt, hh, l);
                float M = pm[P0 * NM21_PR + pr], f[NM21_SMAX], Ls = 0.0f, rs;
                for (sp = 1; sp < S; sp++) { float v = pm[(P0 + sp) * NM21_PR + pr]; if (v > M) M = v; }
                for (sp = 0; sp < S; sp++) {
                    float ms = pm[(P0 + sp) * NM21_PR + pr], lv = pl[(P0 + sp) * NM21_PR + pr];
                    f[sp] = ms == -INFINITY ? 0.0f : nm21_exp(ms - M);
                    Ls = sp == 0 ? lv * f[sp] : fmaf(lv, f[sp], Ls);
                }
                rs = nm21_rcp(Ls);
                for (d = 0; d < p->D; d++) {
                    size_t oi = ((size_t)l * p->Hq + h0 + hh) * p->D + d;
                    float A = pacc[(P0 * NM21_PR + pr) * p->D + d] * f[0], y;
                    for (sp = 1; sp < S; sp++) A = fmaf(pacc[((P0 + sp) * NM21_PR + pr) * p->D + d], f[sp], A);
                    y = A * rs;
                    if (p->use_gate) y = y * nm21_sigmoid(gate[oi]);
                    out[oi] = y;
                }
            }
    }
}

void nm21_sdpa_splitk(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                      const float *gate, uint8_t *kc, uint8_t *vc, const uint32_t *pt,
                      float *pm, float *pl, float *pacc, float *out) {
    uint32_t G = p->Hq / p->Hkv, D = p->D, DPL = D / 32u, S = p->S, T = p->base + p->L, hp, sp, NHP = p->Hq / p->hpt;
    uint32_t npg = (T + 15u) / 16u, pps = (npg + S - 1u) / S;
    static float m[8][NM21_PR], s[8][NM21_PR], o[8][NM21_PR][SMAXD], acc[NM21_PR][SMAXD];
    static float kf[SMAXD], vf[SMAXD];
    /* KV writes happen first in program order of split 0; other readers never touch those rows */
    for (hp = 0; hp < NHP; hp++) { uint32_t h0 = hp * p->hpt; if (h0 % G == 0) kv_write(p, k_new, v_new, kc, vc, pt, h0 / G); }
    if (p->write_only) return;
    for (hp = 0; hp < NHP; hp++)
        for (sp = 0; sp < S; sp++) {
            uint32_t h0 = hp * p->hpt, kvh = h0 / G, ta = sp * pps * 16u, tb = (sp + 1u) * pps * 16u, g, t, pr, d, hh, l, ln, j;
            size_t P = ((size_t)hp * S + sp) * NM21_PR;
            if (ta > T) ta = T;
            if (tb > T) tb = T;
            for (g = 0; g < 8; g++) {
                for (pr = 0; pr < NM21_PR; pr++) { m[g][pr] = -INFINITY; s[g][pr] = 0.0f; for (d = 0; d < D; d++) o[g][pr][d] = 0.0f; }
                for (t = ta + g; t < tb; t += 8) {
                    if (t < p->base) {
                        size_t R = kv_row_index(p, pt, t, kvh);
                        kv_cached_row(p->kv_mode, D, kc, R, kf); kv_cached_row(p->kv_mode, D, vc, R, vf);
                    } else {
                        size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                        kv_new_row(p->kv_mode, D, k_new + src, kf); kv_new_row(p->kv_mode, D, v_new + src, vf);
                    }
                    for (hh = 0; hh < p->hpt; hh++)
                        for (l = 0; l < p->L; l++) {
                            const float *qr = q + ((size_t)l * p->Hq + h0 + hh) * D;
                            float part[32], sc, pv;
                            if (t > p->base + l) continue;
                            pr = slot(p->hpt, hh, l);
                            for (ln = 0; ln < 32; ln++) {
                                uint32_t d0 = ln * DPL;
                                part[ln] = qr[d0] * kf[d0];
                                for (j = 1; j < DPL; j++) part[ln] = fmaf(qr[d0 + j], kf[d0 + j], part[ln]);
                            }
                            sc = bfly(part) * p->scale;
                            if (sc > m[g][pr]) {
                                float c = nm21_exp(m[g][pr] - sc);
                                m[g][pr] = sc; s[g][pr] = s[g][pr] * c;
                                for (d = 0; d < D; d++) o[g][pr][d] = o[g][pr][d] * c;
                                pv = 1.0f;
                            } else pv = nm21_exp(sc - m[g][pr]);
                            s[g][pr] = s[g][pr] + pv;
                            for (d = 0; d < D; d++) o[g][pr][d] = fmaf(pv, vf[d], o[g][pr][d]);
                        }
                }
            }
            for (hh = 0; hh < p->hpt; hh++)
                for (l = 0; l < p->L; l++) {
                    float M, f[8], S2;
                    pr = slot(p->hpt, hh, l);
                    M = m[0][pr];
                    for (g = 1; g < 8; g++) if (m[g][pr] > M) M = m[g][pr];
                    for (g = 0; g < 8; g++) f[g] = m[g][pr] == -INFINITY ? 0.0f : nm21_exp(m[g][pr] - M);
                    for (d = 0; d < D; d++) {
                        acc[pr][d] = o[0][pr][d] * f[0];
                        for (g = 1; g < 8; g++) acc[pr][d] = fmaf(o[g][pr][d], f[g], acc[pr][d]);
                        pacc[(P + pr) * D + d] = acc[pr][d];
                    }
                    S2 = s[0][pr] * f[0];
                    for (g = 1; g < 8; g++) S2 = fmaf(s[g][pr], f[g], S2);
                    pm[P + pr] = M; pl[P + pr] = S2;
                }
        }
    reduce_splits(p, gate, pm, pl, pacc, out);
}

/* v22 Order mirror. One causal block per logical page. Cache conversion and the
 * lane dot are common to both orders. XOR(16,8,4,2) over bit-reversed
 * row indices adds adjacent pairs first. The W=1 path keeps eight numerator
 * stripes, two consecutive rows per SG, and sums them in order at the end. */
void nm22_sdpa_coop_g4_oracle(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                             const float *gate, uint8_t *kc, uint8_t *vc, const uint32_t *pt,
                             float *pm, float *pl, float *pacc, float *out) {
    uint32_t G = p->Hq / p->Hkv, D = p->D, dpl = D / 32u, T = p->base + p->L;
    uint32_t npg = (T + 15u) / 16u, pps = (npg + p->S - 1u) / p->S;
    uint32_t kvh, h, l, sp;
    for (kvh = 0; kvh < p->Hkv; ++kvh) kv_write(p, k_new, v_new, kc, vc, pt, kvh);
    if (p->write_only) return;
    for (h = 0; h < p->Hq; ++h) {
        kvh = h / G;
        for (l = 0; l < p->L; ++l) {
            const float *qr = q + ((size_t)l * p->Hq + h) * D;
            uint32_t end = p->base + l + 1u;
            for (sp = 0; sp < p->S; ++sp) {
                uint32_t pg, d, a = sp * pps, b = a + pps;
                size_t i = ((size_t)(h / p->hpt) * p->S + sp) * NM21_PR + slot(p->hpt, h % p->hpt, l);
                float m = -INFINITY, s = 0.0f, o[8][SMAXD] = {{0}};
                uint32_t g, ng = p->L == 1u ? 8u : 1u;
                for (pg = a; pg < b && pg * 16u < T; ++pg) {
                    float sc[16], k[SMAXD], v[16][SMAXD], mx = m, alpha;
                    uint32_t r, n = end > pg * 16u ? end - pg * 16u : 0u;
                    if (n > 16u) n = 16u;
                    for (r = 0; r < n; ++r) {
                        uint32_t t = pg * 16u + r, lane, j;
                        float dot[32];
                        if (t < p->base) {
                            size_t R = kv_row_index(p, pt, t, kvh);
                            kv_cached_row(p->kv_mode, D, kc, R, k);
                            kv_cached_row(p->kv_mode, D, vc, R, v[r]);
                        } else {
                            size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                            kv_new_row(p->kv_mode, D, k_new + src, k);
                            kv_new_row(p->kv_mode, D, v_new + src, v[r]);
                        }
                        for (lane = 0; lane < 32u; ++lane) {
                            d = lane * dpl;
                            dot[lane] = qr[d] * k[d];
                            for (j = 1; j < dpl; ++j) dot[lane] = fmaf(qr[d+j], k[d+j], dot[lane]);
                        }
                        sc[r] = bfly(dot) * p->scale + 0.0f; /* canonical +0 for page max */
                        if (sc[r] > mx) mx = sc[r];
                    }
                    /* A masked slot has weight zero. Match its V bits too:
                     * a zero-weight FMA can still affect the sign of zero. */
                    for (r = n; r < 16u; ++r) {
                        uint32_t t = pg * 16u + r;
                        if (t < T) {
                            size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                            kv_new_row(p->kv_mode, D, v_new + src, v[r]);
                        } else memset(v[r], 0, D * sizeof(float));
                    }
                    alpha = m == -INFINITY ? 0.0f : nm21_exp(m - mx);
                    m = mx;
                    for (g = 0; g < ng; ++g)
                        for (d = 0; d < D; ++d) o[g][d] = o[g][d] * alpha;
                    for (r = 0; r < 16u; ++r) {
                        float pv = r < n ? nm21_exp(sc[r] - mx) : 0.0f;
                        sc[r] = pv;
                        g = ng == 1u ? 0u : r / 2u;
                        for (d = 0; d < D; ++d) o[g][d] = fmaf(pv, v[r][d], o[g][d]);
                    }
                    for (n = 1; n < 16u; n *= 2u)
                        for (r = 0; r < 16u; r += n * 2u) sc[r] = sc[r] + sc[r+n];
                    s = s * alpha + sc[0];
                }
                pm[i] = m; pl[i] = s;
                for (g = 1; g < ng; ++g)
                    for (d = 0; d < D; ++d) o[0][d] = o[0][d] + o[g][d];
                memcpy(pacc + i * D, o[0], D * sizeof(float));
            }
        }
    }
    reduce_splits(p, gate, pm, pl, pacc, out);
}

/* v23 W=1 regpage mirror (L==1 specialist, v23_w1_regpage.metal).
 * Same signature and cache/partial layout as nm22_sdpa_coop_g4_oracle and
 * the same per-page math as coop, but each of the 8 SIMD groups owns whole
 * pages: sg processes pg = pg0 + sg, pg += 8 within this split's page
 * range, streaming K then V for that page with no TG staging. Each SG
 * keeps its own (m, s, o) accumulator folded by the coop page step
 * (alpha rescale, exp weights, pairwise pv sum). At split end the 8 SG
 * accumulators combine in fixed increasing order g = 0..7: M = max m_g,
 * f_g = m_g == -INFINITY ? 0 : exp(m_g - M), acc = o_0*f_0 then
 * acc = fma(o_g, f_g, acc), S2 = s_0*f_0 then fma(s_g, f_g, S2), published
 * as pm/pl/pacc. Pass 2 then reduces splits with the shared reduce_splits.
 * Precondition: L == 1 (the specialist's domain). On L != 1 this returns
 * early without touching cache, partials or output. */
void nm23_sdpa_w1_regpage_oracle(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                             const float *gate, uint8_t *kc, uint8_t *vc, const uint32_t *pt,
                             float *pm, float *pl, float *pacc, float *out) {
    uint32_t G = p->Hq / p->Hkv, D = p->D, dpl = D / 32u, T = p->base + p->L;
    uint32_t npg = (T + 15u) / 16u, pps = (npg + p->S - 1u) / p->S;
    uint32_t kvh, h, sp;
    if (p->L != 1u) return;   /* precondition L==1: invalid call touches nothing */
    for (kvh = 0; kvh < p->Hkv; ++kvh) kv_write(p, k_new, v_new, kc, vc, pt, kvh);
    if (p->write_only) return;
    for (h = 0; h < p->Hq; ++h) {
        kvh = h / G;
        {
            const float *qr = q + ((size_t)h) * D;   /* l == 0 */
            uint32_t end = p->base + 1u;
            for (sp = 0; sp < p->S; ++sp) {
                uint32_t pg, d, a = sp * pps, b = a + pps, sg;
                size_t i = ((size_t)(h / p->hpt) * p->S + sp) * NM21_PR + slot(p->hpt, h % p->hpt, 0u);
                float msg[8], ssg[8], og[8][SMAXD], M, f[8], S2;
                memset(og, 0, sizeof(og));
                for (sg = 0; sg < 8u; ++sg) {
                    float m = -INFINITY, s = 0.0f;
                    float *o = og[sg];
                    for (pg = a + sg; pg < b && pg * 16u < T; pg += 8u) {
                        float sc[16], mx = m, alpha;
                        uint32_t r, n = end > pg * 16u ? end - pg * 16u : 0u;
                        if (n > 16u) n = 16u;
                        for (r = 0; r < n; ++r) {
                            uint32_t t = pg * 16u + r, lane, j;
                            float dot[32], k[SMAXD];
                            if (t < p->base) {
                                size_t R = kv_row_index(p, pt, t, kvh);
                                kv_cached_row(p->kv_mode, D, kc, R, k);
                            } else {
                                size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                                kv_new_row(p->kv_mode, D, k_new + src, k);
                            }
                            for (lane = 0; lane < 32u; ++lane) {
                                d = lane * dpl;
                                dot[lane] = qr[d] * k[d];
                                for (j = 1; j < dpl; ++j) dot[lane] = fmaf(qr[d+j], k[d+j], dot[lane]);
                            }
                            sc[r] = bfly(dot) * p->scale + 0.0f; /* canonical +0 for page max */
                            if (sc[r] > mx) mx = sc[r];
                        }
                        alpha = m == -INFINITY ? 0.0f : nm21_exp(m - mx);
                        m = mx;
                        for (d = 0; d < D; ++d) o[d] = o[d] * alpha;
                        for (r = 0; r < 16u; ++r) {
                            float pv = r < n ? nm21_exp(sc[r] - mx) : 0.0f;
                            uint32_t t = pg * 16u + r;
                            float v[SMAXD];
                            sc[r] = pv;
                            if (r < n) {
                                if (t < p->base) {
                                    size_t R = kv_row_index(p, pt, t, kvh);
                                    kv_cached_row(p->kv_mode, D, vc, R, v);
                                } else {
                                    size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                                    kv_new_row(p->kv_mode, D, v_new + src, v);
                                }
                            } else if (t < T) {
                                /* masked slot inside T (unreachable at L==1, kept as in coop):
                                 * load its real V bits so a zero-weight FMA matches. */
                                size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                                kv_new_row(p->kv_mode, D, v_new + src, v);
                            } else memset(v, 0, D * sizeof(float));
                            for (d = 0; d < D; ++d) o[d] = fmaf(pv, v[d], o[d]);
                        }
                        for (n = 1; n < 16u; n *= 2u)
                            for (r = 0; r < 16u; r += n * 2u) sc[r] = sc[r] + sc[r+n];
                        s = s * alpha + sc[0];
                    }
                    msg[sg] = m; ssg[sg] = s;
                }
                M = msg[0];
                for (sg = 1; sg < 8u; ++sg) if (msg[sg] > M) M = msg[sg];
                for (sg = 0; sg < 8u; ++sg) f[sg] = msg[sg] == -INFINITY ? 0.0f : nm21_exp(msg[sg] - M);
                for (d = 0; d < D; ++d) {
                    float acc = og[0][d] * f[0];
                    for (sg = 1; sg < 8u; ++sg) acc = fmaf(og[sg][d], f[sg], acc);
                    pacc[i * D + d] = acc;
                }
                S2 = ssg[0] * f[0];
                for (sg = 1; sg < 8u; ++sg) S2 = fmaf(ssg[sg], f[sg], S2);
                pm[i] = M; pl[i] = S2;
            }
        }
    }
    reduce_splits(p, gate, pm, pl, pacc, out);
}

/* v24 16-lane half-warp coop mirror (v24_coop_hw16_128 / v24_coop_hw16_256,
 * the _l8 kernels; L > 1 dispatched domain).
 * Same signature, cache conversion (kv_write/kv_cached_row/kv_new_row),
 * partial layout (pm/pl/pacc via slot()) and pass-2 reduce_splits order as
 * nm22_sdpa_coop_g4_oracle. Per (h, l, split) there is one accumulator
 * (m, s, o), updated page by page exactly as the single-accumulator path
 * of coop (ng == 1), with these hw16 differences:
 *   dot: sublane s (lane & 15) owns the contiguous chunk of D/16 elements
 *        starting at s * (D/16); its partial is built left to right with
 *        scalar fmaf starting from +0.0f (not a leading multiply).
 *   fold: xor stages 8, 4, 2, 1 (16-lane bfly16 over the 16 partials, no
 *        replica lane and no finish step) leave token rev4(sub) on
 *        sublane sub. bfly16 returns the p[0] tree, which is exactly the
 *        sublane-0 tree; other sublanes hold operand-commuted trees
 *        (IEEE addition is commutative bitwise for the finite scores
 *        here, and the final multiply by scale plus +0.0f canonicalises
 *        any signed zero).
 *   page: sc = dot * scale + 0.0f for valid tokens, -INFINITY for masked
 *        tokens; page max over valid sc and the previous m; alpha rescale
 *        of o (plain multiply) and of s; pv = exp(sc - max) or 0. The pv
 *        sum is the pairwise adjacent tree below (levels 1, 2, 4, 8 over
 *        rows 0..15), which is the same tree the xor 8, 4, 2, 1 butterfly
 *        over rev4-ordered sublanes produces (xor 8 pairs adjacent rows
 *        first), and s = s * alpha + sum.
 *   V: rows are accumulated in ascending order r = 0..15 with
 *        o[d] = fmaf(pv[r], v[r][d], o[d]), after the alpha rescale.
 *        A masked slot loads the same V bits as coop (real new-token V
 *        when t < T, zeros otherwise) because a zero-weight fma can
 *        still affect the sign of zero. No 8-stripe split is used.
 * The _l8 kernels are only dispatched for L > 1 (hpt == 4 fixtures are
 * L == 1). This function defines the single-accumulator order above for
 * any valid (h, l); callers must only compare it with the hw16 kernels
 * on their L > 1 domain. */
void nm24_sdpa_coop_hw16_oracle(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                             const float *gate, uint8_t *kc, uint8_t *vc, const uint32_t *pt,
                             float *pm, float *pl, float *pacc, float *out) {
    uint32_t G = p->Hq / p->Hkv, D = p->D, dpl = D / 16u, T = p->base + p->L;
    uint32_t npg = (T + 15u) / 16u, pps = (npg + p->S - 1u) / p->S;
    uint32_t kvh, h, l, sp;
    for (kvh = 0; kvh < p->Hkv; ++kvh) kv_write(p, k_new, v_new, kc, vc, pt, kvh);
    if (p->write_only) return;
    for (h = 0; h < p->Hq; ++h) {
        kvh = h / G;
        for (l = 0; l < p->L; ++l) {
            const float *qr = q + ((size_t)l * p->Hq + h) * D;
            uint32_t end = p->base + l + 1u;
            for (sp = 0; sp < p->S; ++sp) {
                uint32_t pg, d, a = sp * pps, b = a + pps;
                size_t i = ((size_t)(h / p->hpt) * p->S + sp) * NM21_PR + slot(p->hpt, h % p->hpt, l);
                float m = -INFINITY, s = 0.0f, o[SMAXD] = {0};
                for (pg = a; pg < b && pg * 16u < T; ++pg) {
                    float sc[16], k[SMAXD], v[16][SMAXD], mx = m, alpha;
                    uint32_t r, n = end > pg * 16u ? end - pg * 16u : 0u;
                    if (n > 16u) n = 16u;
                    for (r = 0; r < n; ++r) {
                        uint32_t t = pg * 16u + r, lane, j;
                        float dot[16];
                        if (t < p->base) {
                            size_t R = kv_row_index(p, pt, t, kvh);
                            kv_cached_row(p->kv_mode, D, kc, R, k);
                            kv_cached_row(p->kv_mode, D, vc, R, v[r]);
                        } else {
                            size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                            kv_new_row(p->kv_mode, D, k_new + src, k);
                            kv_new_row(p->kv_mode, D, v_new + src, v[r]);
                        }
                        for (lane = 0; lane < 16u; ++lane) {
                            d = lane * dpl;
                            dot[lane] = 0.0f;
                            for (j = 0; j < dpl; ++j) dot[lane] = fmaf(qr[d+j], k[d+j], dot[lane]);
                        }
                        sc[r] = bfly16(dot) * p->scale + 0.0f; /* canonical +0 for page max */
                        if (sc[r] > mx) mx = sc[r];
                    }
                    /* A masked slot has weight zero. Match its V bits too:
                     * a zero-weight FMA can still affect the sign of zero. */
                    for (r = n; r < 16u; ++r) {
                        uint32_t t = pg * 16u + r;
                        if (t < T) {
                            size_t src = ((size_t)(t - p->base) * p->Hkv + kvh) * D;
                            kv_new_row(p->kv_mode, D, v_new + src, v[r]);
                        } else memset(v[r], 0, D * sizeof(float));
                    }
                    alpha = m == -INFINITY ? 0.0f : nm21_exp(m - mx);
                    m = mx;
                    for (d = 0; d < D; ++d) o[d] = o[d] * alpha;
                    for (r = 0; r < 16u; ++r) {
                        float pv = r < n ? nm21_exp(sc[r] - mx) : 0.0f;
                        sc[r] = pv;
                        for (d = 0; d < D; ++d) o[d] = fmaf(pv, v[r][d], o[d]);
                    }
                    for (n = 1; n < 16u; n *= 2u)
                        for (r = 0; r < 16u; r += n * 2u) sc[r] = sc[r] + sc[r+n];
                    s = s * alpha + sc[0];
                }
                pm[i] = m; pl[i] = s;
                memcpy(pacc + i * D, o, D * sizeof(float));
            }
        }
    }
    reduce_splits(p, gate, pm, pl, pacc, out);
}

void nm21_sdpa_naive(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                     const float *gate, const uint8_t *kc, const uint8_t *vc, const uint32_t *pt, double *out) {
    uint32_t G = p->Hq / p->Hkv, D = p->D, l, h, t, d;
    float *kr = malloc((size_t)D * 4), *vr = malloc((size_t)D * 4);
    if (!kr || !vr) { free(kr); free(vr); return; }
    for (l = 0; l < p->L; l++)
        for (h = 0; h < p->Hq; h++) {
            uint32_t kvh = h / G, T = p->base + l + 1;
            double mx = -INFINITY, sum = 0, acc[SMAXD], *sc = malloc(T * sizeof(double));
            if (!sc) break;
            for (d = 0; d < D; d++) acc[d] = 0;
            for (t = 0; t < T; t++) {
                double dot = 0;
                if (t < p->base) kv_cached_row(p->kv_mode, D, kc, kv_row_index(p, pt, t, kvh), kr);
                else kv_new_row(p->kv_mode, D, k_new + ((size_t)(t - p->base) * p->Hkv + kvh) * D, kr);
                for (d = 0; d < D; d++) dot += (double)q[((size_t)l * p->Hq + h) * D + d] * kr[d];
                sc[t] = dot * p->scale; if (sc[t] > mx) mx = sc[t];
            }
            for (t = 0; t < T; t++) {
                double e = exp(sc[t] - mx);
                sum += e;
                if (t < p->base) kv_cached_row(p->kv_mode, D, vc, kv_row_index(p, pt, t, kvh), vr);
                else kv_new_row(p->kv_mode, D, v_new + ((size_t)(t - p->base) * p->Hkv + kvh) * D, vr);
                for (d = 0; d < D; d++) acc[d] += e * vr[d];
            }
            for (d = 0; d < D; d++) {
                size_t oi = ((size_t)l * p->Hq + h) * D + d;
                double y = acc[d] / sum;
                if (p->use_gate) y *= 1.0 / (1.0 + exp(-(double)gate[oi]));
                out[oi] = y;
            }
            free(sc);
        }
    free(kr); free(vr);
}

/* v2 single-pass mirror (reads only; caches hold fp16 halves) */
void nm21_sdpa_v2ref(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                     const float *gate, const uint16_t *k_cache, const uint16_t *v_cache, const uint32_t *pt, float *out) {
    uint32_t G = p->Hq / p->Hkv, D = p->D, DPL = D / 32, T = p->base + p->L, tg, j, d;
    static float m[8][NM21_PR], s[8][NM21_PR], o[8][NM21_PR][SMAXD];
    for (tg = 0; tg < p->Hq / p->hpt; tg++) {
        uint32_t h0 = tg * p->hpt, kvh = h0 / G, g, t, pr, l, hh, ln, np = p->hpt * p->L;
        for (g = 0; g < 8; g++) {
            for (pr = 0; pr < np; pr++) { m[g][pr] = -INFINITY; s[g][pr] = 0.0f; for (d = 0; d < D; d++) o[g][pr][d] = 0.0f; }
            for (t = g; t < T; t += 8) {
                float kf2[SMAXD], vf2[SMAXD];
                for (d = 0; d < D; d++) {
                    if (t < p->base) { size_t ix = kv_row_index(p, pt, t, kvh) * D + d; kf2[d] = nm21_h2f(k_cache[ix]); vf2[d] = nm21_h2f(v_cache[ix]); }
                    else {
                        size_t ix = ((size_t)(t - p->base) * p->Hkv + kvh) * D + d;
                        kf2[d] = nm21_h2f(nm21_f2h(k_new[ix])); vf2[d] = nm21_h2f(nm21_f2h(v_new[ix]));
                    }
                }
                for (hh = 0; hh < p->hpt; hh++)
                    for (l = 0; l < p->L; l++) {
                        const float *qr = q + ((size_t)l * p->Hq + h0 + hh) * D;
                        float part[32], sc, pv;
                        pr = hh * p->L + l;
                        if (t > p->base + l) continue;
                        for (ln = 0; ln < 32; ln++) {
                            uint32_t d0 = ln * DPL;
                            part[ln] = qr[d0] * kf2[d0];
                            for (j = 1; j < DPL; j++) part[ln] = fmaf(qr[d0 + j], kf2[d0 + j], part[ln]);
                        }
                        sc = bfly(part) * p->scale;
                        if (sc > m[g][pr]) {
                            float c = nm21_exp(m[g][pr] - sc);
                            m[g][pr] = sc; s[g][pr] = s[g][pr] * c;
                            for (d = 0; d < D; d++) o[g][pr][d] = o[g][pr][d] * c;
                            pv = 1.0f;
                        } else pv = nm21_exp(sc - m[g][pr]);
                        s[g][pr] = s[g][pr] + pv;
                        for (d = 0; d < D; d++) o[g][pr][d] = fmaf(pv, vf2[d], o[g][pr][d]);
                    }
            }
        }
        for (hh = 0; hh < p->hpt; hh++)
            for (l = 0; l < p->L; l++) {
                float M, f[8], S, rs;
                pr = hh * p->L + l;
                M = m[0][pr];
                for (g = 1; g < 8; g++) if (m[g][pr] > M) M = m[g][pr];
                for (g = 0; g < 8; g++) f[g] = nm21_exp(m[g][pr] - M);
                S = s[0][pr] * f[0];
                for (g = 1; g < 8; g++) S = fmaf(s[g][pr], f[g], S);
                rs = nm21_rcp(S);
                for (d = 0; d < D; d++) {
                    size_t oi = ((size_t)l * p->Hq + h0 + hh) * D + d;
                    float a = o[0][pr][d] * f[0], y;
                    for (g = 1; g < 8; g++) a = fmaf(o[g][pr][d], f[g], a);
                    y = a * rs;
                    if (p->use_gate) y = y * nm21_sigmoid(gate[oi]);
                    out[oi] = y;
                }
            }
    }
}

/* ============================================================ 2. outlier-split PlaneHead */
static double gamma_k(uint32_t K) { double d = (double)(K + 128u) * ldexp(1.0, -24); return d / (1.0 - d); }
static float round_up_f(double v) {
    double w = v * (1.0 + ldexp(1.0, -20));
    float f = (float)w;
    if ((double)f < w) f = nextafterf(f, INFINITY);
    return f;
}
uint32_t nm21_olo_words(uint32_t kind, uint32_t T) { return kind == NM21_PLANE_Q6 ? T / 16u : T / 8u; }

void nm21_planes_free(nm21_planes *p) {
    if (!p) return;
    free(p->up); free(p->lo); free(p->sb); free(p->d); free(p->ochan); free(p->omask); free(p->olo); free(p->erow2);
    memset(p, 0, sizeof(*p));
}
static int outlier_setup(nm21_planes *o, uint32_t kind, uint32_t V, uint32_t K, const uint32_t *ochan, uint32_t T) {
    uint32_t i, ow = nm21_olo_words(kind, T);
    if (V < 2 || V > NM21_MAX_VOCAB || !K || K % 64u || T > 64u || T % 16u) return NM21_INVALID;
    for (i = 0; i < T; i++) if (ochan[i] >= K || (i && ochan[i] <= ochan[i - 1])) return NM21_INVALID;
    o->kind = kind; o->V = V; o->K = K; o->T = T;
    o->ochan = calloc(T ? T : 1, 4); o->omask = calloc(K / 32u, 4);
    o->olo = calloc((size_t)V * (ow ? ow : 1), 4); o->erow2 = calloc((size_t)2 * V, 4);
    if (!o->ochan || !o->omask || !o->olo || !o->erow2) return NM21_ALLOC;
    for (i = 0; i < T; i++) { o->ochan[i] = ochan[i]; o->omask[ochan[i] / 32u] |= 1u << (ochan[i] % 32u); }
    return NM21_OK;
}
static int in_mask(const nm21_planes *o, uint32_t k) { return (int)((o->omask[k / 32u] >> (k % 32u)) & 1u); }

int nm21_q6_pack(const uint8_t *q, const uint16_t *s_bf16, const uint16_t *b_bf16, uint32_t V, uint32_t K,
                 const uint32_t *ochan, uint32_t T, nm21_planes *o) {
    uint32_t v, k, i, G = K / 64u, ow;
    int rc;
    memset(o, 0, sizeof(*o));
    if ((rc = outlier_setup(o, NM21_PLANE_Q6, V, K, ochan, T)) != NM21_OK) { nm21_planes_free(o); return rc; }
    ow = nm21_olo_words(NM21_PLANE_Q6, T);
    o->up = calloc((size_t)V * K / 2, 1); o->lo = calloc((size_t)V * K / 4, 1); o->sb = calloc((size_t)V * G, 4);
    if (!o->up || !o->lo || !o->sb) { nm21_planes_free(o); return NM21_ALLOC; }
    for (v = 0; v < V; v++) {
        const uint8_t *qr = q + (size_t)v * K;
        double rres = 0, rout = 0, sq2 = 0, b2 = 0, su2 = 0, of2 = 0, A;
        for (k = 0; k < K; k++) {
            uint32_t g = k / 64u, u = qr[k] >> 2, l = qr[k] & 3u;
            double s = nm21_bf16(s_bf16[(size_t)v * G + g]), b = nm21_bf16(b_bf16[(size_t)v * G + g]);
            double r = s * ((double)l - 1.5), off = b + 1.5 * s;
            if (qr[k] > 63) { nm21_planes_free(o); return NM21_INVALID; }
            o->up[((size_t)v * K + k) / 2] |= (uint8_t)(u << (4 * (k & 1u)));
            o->lo[((size_t)v * K + k) / 4] |= (uint8_t)(l << (2 * (k & 3u)));
            if (in_mask(o, k)) rout += r * r; else rres += r * r;
            sq2 += (s * qr[k]) * (s * qr[k]); b2 += b * b;
            su2 += (4.0 * s * u) * (4.0 * s * u); of2 += off * off;
        }
        for (i = 0; i < T; i++) o->olo[(size_t)v * ow + i / 16u] |= (uint32_t)(qr[o->ochan[i]] & 3u) << (2u * (i % 16u));
        for (k = 0; k < G; k++) o->sb[(size_t)v * G + k] = (uint32_t)s_bf16[(size_t)v * G + k] | ((uint32_t)b_bf16[(size_t)v * G + k] << 16);
        A = sqrt(sq2) + sqrt(b2) + sqrt(su2) + sqrt(of2) + sqrt(rout);
        o->erow2[2 * (size_t)v] = round_up_f(sqrt(rres));
        o->erow2[2 * (size_t)v + 1] = round_up_f(gamma_k(K) * A);
        if ((float)A > o->amax) o->amax = round_up_f(A);
    }
    return NM21_OK;
}

int nm21_q8_pack(const uint8_t *blocks, uint32_t V, uint32_t K, const uint32_t *ochan, uint32_t T, nm21_planes *o) {
    uint32_t v, k, i, G = K / 32u, ow;
    int rc;
    memset(o, 0, sizeof(*o));
    if ((rc = outlier_setup(o, NM21_PLANE_Q8, V, K, ochan, T)) != NM21_OK) { nm21_planes_free(o); return rc; }
    ow = nm21_olo_words(NM21_PLANE_Q8, T);
    o->up = calloc((size_t)V * K / 2, 1); o->lo = calloc((size_t)V * K / 2, 1); o->d = calloc((size_t)V * G, 2);
    if (!o->up || !o->lo || !o->d) { nm21_planes_free(o); return NM21_ALLOC; }
    for (v = 0; v < V; v++) {
        double rres = 0, rout = 0, sq2 = 0, su2 = 0, of2 = 0, A;
        for (k = 0; k < K; k++) {
            const uint8_t *blk = blocks + ((size_t)v * G + k / 32u) * 34u;
            uint32_t t = (uint32_t)((int)(int8_t)blk[2 + (k & 31u)] + 128), u = t >> 4, l = t & 15u;
            double d = nm21_h2f(rd16(blk)), qv = (double)t - 128.0, r = d * ((double)l - 7.5);
            if (!(k & 31u)) o->d[(size_t)v * G + k / 32u] = rd16(blk);
            o->up[((size_t)v * K + k) / 2] |= (uint8_t)(u << (4 * (k & 1u)));
            o->lo[((size_t)v * K + k) / 2] |= (uint8_t)(l << (4 * (k & 1u)));
            if (in_mask(o, k)) rout += r * r; else rres += r * r;
            sq2 += (d * qv) * (d * qv);
            su2 += (16.0 * d * u) * (16.0 * d * u); of2 += (120.5 * d) * (120.5 * d);
        }
        for (i = 0; i < T; i++) {
            uint32_t c = o->ochan[i];
            const uint8_t *blk = blocks + ((size_t)v * G + c / 32u) * 34u;
            uint32_t t = (uint32_t)((int)(int8_t)blk[2 + (c & 31u)] + 128);
            o->olo[(size_t)v * ow + i / 8u] |= (t & 15u) << (4u * (i % 8u));
        }
        A = sqrt(sq2) + sqrt(su2) + sqrt(of2) + sqrt(rout);
        o->erow2[2 * (size_t)v] = round_up_f(sqrt(rres));
        o->erow2[2 * (size_t)v + 1] = round_up_f(gamma_k(K) * A);
        if ((float)A > o->amax) o->amax = round_up_f(A);
    }
    return NM21_OK;
}

/* exact reference arithmetic order (== v2): lane l of step k0 owns elements k0+8l..k0+8l+7 */
static float q6_exact_core(const uint8_t *qv, const nm21_planes *p, uint32_t row, const uint16_t *s_src,
                           const uint16_t *b_src, uint32_t K, const float *x) {
    float part[32];
    uint32_t k0, l, j;
    memset(part, 0, sizeof(part));
    for (k0 = 0; k0 < K; k0 += NM21_STEP)
        for (l = 0; l < 32; l++) {
            uint32_t e = k0 + 8u * l, g = e / 64u;
            float s, b, dq, qf[8];
            if (e >= K) continue;
            for (j = 0; j < 8; j++) {
                uint32_t qq;
                if (qv) qq = qv[e + j];
                else {
                    size_t idx = (size_t)row * K + e + j;
                    qq = 4u * ((p->up[idx / 2] >> (4 * (idx & 1u))) & 15u) + ((p->lo[idx / 4] >> (2 * (idx & 3u))) & 3u);
                }
                qf[j] = (float)qq;
            }
            if (qv) { s = nm21_bf16(s_src[g]); b = nm21_bf16(b_src[g]); }
            else { uint32_t w = p->sb[(size_t)row * (K / 64u) + g]; s = nm21_bf16((uint16_t)(w & 0xffffu)); b = nm21_bf16((uint16_t)(w >> 16)); }
            dq = qf[0] * x[e];
            for (j = 1; j < 8; j++) dq = fmaf(qf[j], x[e + j], dq);
            part[l] = fmaf(s, dq, part[l]);
            part[l] = fmaf(b, sum8(x + e), part[l]);
        }
    return bfly(part);
}
float nm21_q6_logit_src(const uint8_t *q, const uint16_t *s, const uint16_t *b, uint32_t K, uint32_t row, const float *x) {
    return q6_exact_core(q + (size_t)row * K, NULL, row, s + (size_t)row * (K / 64u), b + (size_t)row * (K / 64u), K, x);
}
static float q8_exact_core(const uint8_t *blocks, const nm21_planes *p, uint32_t row, uint32_t K, const float *x) {
    float part[32];
    uint32_t k0, l, j;
    memset(part, 0, sizeof(part));
    for (k0 = 0; k0 < K; k0 += NM21_STEP)
        for (l = 0; l < 32; l++) {
            uint32_t e = k0 + 8u * l, g = e / 32u;
            float d, dq, qf[8];
            if (e >= K) continue;
            for (j = 0; j < 8; j++) {
                int qq;
                if (blocks) qq = (int)(int8_t)blocks[((size_t)row * (K / 32u) + g) * 34u + 2u + ((e + j) & 31u)];
                else {
                    size_t idx = (size_t)row * K + e + j;
                    qq = (int)(16u * ((p->up[idx / 2] >> (4 * (idx & 1u))) & 15u) + ((p->lo[idx / 2] >> (4 * (idx & 1u))) & 15u)) - 128;
                }
                qf[j] = (float)qq;
            }
            d = nm21_h2f(blocks ? rd16(blocks + ((size_t)row * (K / 32u) + g) * 34u) : p->d[(size_t)row * (K / 32u) + g]);
            dq = qf[0] * x[e];
            for (j = 1; j < 8; j++) dq = fmaf(qf[j], x[e + j], dq);
            part[l] = fmaf(d, dq, part[l]);
        }
    return bfly(part);
}
float nm21_q8_logit_src(const uint8_t *blocks, uint32_t K, uint32_t row, const float *x) { return q8_exact_core(blocks, NULL, row, K, x); }
float nm21_plane_logit_exact(const nm21_planes *p, uint32_t row, const float *x) {
    return p->kind == NM21_PLANE_Q6 ? q6_exact_core(NULL, p, row, NULL, NULL, p->K, x) : q8_exact_core(NULL, p, row, p->K, x);
}

/* pass-1 surrogate + exact outlier residual, lane order of neon_out_surrogate */
static float out_surrogate(const nm21_planes *p, uint32_t row, const float *x, const float *xs, const float *sx8) {
    static const uint32_t mask[4] = {0x000fu, 0x00f0u, 0x0f00u, 0xf000u};
    float part[32];
    uint32_t K = p->K, T = p->T, ow = nm21_olo_words(p->kind, T), k0, l, h, j, i;
    memset(part, 0, sizeof(part));
    for (k0 = 0; k0 < K; k0 += NM21_STEP)
        for (l = 0; l < 32; l++) {
            uint32_t e = k0 + 8u * l;
            const uint8_t *up;
            float dU = 0.0f, sc, off;
            int first = 1;
            if (e >= K) continue;
            up = p->up + ((size_t)row * K + e) / 2;
            for (h = 0; h < 2; h++) {
                uint32_t w16 = rd16(up + 2 * h);
                for (j = 0; j < 4; j++) {
                    float mm = nm21_magic_u(w16 & mask[j]);
                    if (first) { dU = mm * xs[e + 4 * h + j]; first = 0; }
                    else dU = fmaf(mm, xs[e + 4 * h + j], dU);
                }
            }
            if (p->kind == NM21_PLANE_Q6) {
                uint32_t w = p->sb[(size_t)row * (K / 64u) + e / 64u];
                float s = nm21_bf16((uint16_t)(w & 0xffffu)), b = nm21_bf16((uint16_t)(w >> 16));
                sc = s * 4.0f; off = fmaf(1.5f, s, b);
            } else {
                float d = nm21_h2f(p->d[(size_t)row * (K / 32u) + e / 32u]);
                sc = d * 16.0f; off = d * -120.5f;
            }
            part[l] = fmaf(sc, dU, part[l]);
            part[l] = fmaf(off, sx8[e / 8u], part[l]);
        }
    for (l = 0; l < 32; l++)
        for (i = l; i < T; i += 32) {
            uint32_t c = p->ochan[i];
            float r;
            if (p->kind == NM21_PLANE_Q6) {
                uint32_t lw = p->olo[(size_t)row * ow + i / 16u], sbw = p->sb[(size_t)row * (K / 64u) + c / 64u];
                r = nm21_bf16((uint16_t)(sbw & 0xffffu)) * (nm21_magic_u((lw >> (2u * (i & 15u))) & 3u) - 1.5f);
            } else {
                uint32_t lw = p->olo[(size_t)row * ow + i / 8u];
                r = nm21_h2f(p->d[(size_t)row * (K / 32u) + c / 32u]) * (nm21_magic_u((lw >> (4u * (i & 7u))) & 15u) - 7.5f);
            }
            part[l] = fmaf(r, x[c], part[l]);
        }
    return bfly(part);
}
static float out_ub(float P, float eres, float efp, float xn, float xr) {
    float t = fmaf(fabs_bits(P), 9.5367431640625e-07f, 1.0e-30f);
    t = fmaf(efp, xn, t);
    t = fmaf(eres, xr, t);
    return P + t;
}
static int nonfinite_bits(float f) { return (f2u(f) & 0x7f800000u) == 0x7f800000u; }

static int hint_ok(const uint32_t *hints, uint32_t i, uint32_t V) {
    uint32_t j;
    if (hints[i] >= V) return 0;
    for (j = 0; j < i; j++) if (hints[j] == hints[i]) return 0;
    return 1;
}
/* prep kernel mirror */
static void out_prep(const nm21_planes *p, const float *x, float *xs, float *sx8, nm21_out_pos *pos,
                     uint32_t forced_all, const uint32_t *hints, uint32_t nh) {
    static const float pre[4] = {1.0f, 0.0625f, 0.00390625f, 0.000244140625f};
    float ts[256], tr[256], tot, rt;
    uint32_t K = p->K, t, k, sg, bad = 0, i;
    for (t = 0; t < 256; t++) {
        float ss = 0.0f, sr = 0.0f;
        for (k = t; k < K; k += 256) {
            ss = fmaf(x[k], x[k], ss);
            if (!in_mask(p, k)) sr = fmaf(x[k], x[k], sr);
            bad |= (uint32_t)nonfinite_bits(x[k]);
        }
        ts[t] = ss; tr[t] = sr;
    }
    for (sg = 0; sg < 8; sg++) { bfly(ts + 32 * sg); bfly(tr + 32 * sg); }
    tot = ts[0]; rt = tr[0];
    for (sg = 1; sg < 8; sg++) { tot = tot + ts[32 * sg]; rt = rt + tr[32 * sg]; }
    for (k = 0; k < K; k++) xs[k] = x[k] * pre[k & 3u];
    for (k = 0; k < K / 8u; k++) sx8[k] = sum8(x + 8 * k);
    pos->xnorm = nm21_sqrt_up(tot);
    pos->xres = nm21_sqrt_up(rt);
    pos->pad = 0;
    if (!(tot < 3.0e38f) || !(pos->xnorm < 1.8446744e19f) || !(pos->xnorm * p->amax < 1.2676506e30f)) bad = 1;
    pos->forced = (bad || forced_all) ? 1u : 0u;
    pos->bar1 = pos->bar2 = -INFINITY;
    if (forced_all) nh = 0;
    if (nh && !pos->forced) {
        nm21_top tt = top_empty();
        for (i = 0; i < nh; i++) if (hint_ok(hints, i, p->V)) nm21_offer(&tt, hints[i], f2u(nm21_plane_logit_exact(p, hints[i], x)));
        if (tt.error == 0 && tt.b != NOID) { pos->bar1 = u2f(tt.x); pos->bar2 = u2f(tt.y); }
    }
}
static uint32_t ub_key(float ub) { return ub != ub ? nm21_rank_bits(0x7f800000u) : nm21_rank_bits(f2u(ub)); }
static int seed_ahead(uint32_t id, uint32_t key, const nm21_seed *s) { return s->id == NOID || key > s->key || (key == s->key && id < s->id); }
static void seed_offer(nm21_seed *list, uint32_t id, uint32_t key) {
    int i, j;
    if (id == NOID) return;
    for (i = 0; i < (int)NM21_PH_SEEDS; i++)
        if (seed_ahead(id, key, &list[i])) {
            for (j = (int)NM21_PH_SEEDS - 1; j > i; j--) list[j] = list[j - 1];
            list[i].id = id; list[i].key = key;
            return;
        }
}
static size_t row_full_bytes(const nm21_planes *p) {
    return p->kind == NM21_PLANE_Q6 ? (size_t)p->K / 2 + p->K / 4 + 4 * (p->K / 64) : (size_t)p->K + 2 * (p->K / 32);
}
static size_t row_lower_bytes(const nm21_planes *p) { return p->kind == NM21_PLANE_Q6 ? (size_t)p->K / 4 : (size_t)p->K / 2; }
static size_t row_upper_bytes(const nm21_planes *p) {
    size_t meta = p->kind == NM21_PLANE_Q6 ? 4 * (p->K / 64) : 2 * (p->K / 32);
    return (size_t)p->K / 2 + meta + 8 + 4 * nm21_olo_words(p->kind, p->T);
}

int nm21_plane_head(const nm21_planes *p, const float *x, uint32_t W, uint32_t mode, const uint32_t *hints, uint32_t nhint,
                    nm21_pick *picks, nm21_plane_stats *st, nm21_head_trace *tr) {
    uint32_t V = p->V, K = p->K, ntiles = (V + NM21_PH_TILE - 1) / NM21_PH_TILE, w, v, tile, i;
    float *xs, *sx8, *ub, *tmax;
    nm21_seed *seeds;
    nm21_top *tiles;
    uint32_t *tsurv;
    nm21_out_pos pos[NM21_WMAX];
    nm21_plane_stats S;
    if (!p || !x || !picks || W < 1 || W > NM21_WMAX || mode > NM21_HEAD_FULL || nhint > NM21_MAX_HINT) return NM21_INVALID;
    if (mode == NM21_HEAD_W1_FUSED && W != 1) return NM21_INVALID;
    if (mode != NM21_HEAD_W1_FUSED) nhint = 0;
    memset(&S, 0, sizeof(S));
    xs = malloc((size_t)W * K * 4); sx8 = malloc((size_t)W * (K / 8) * 4);
    ub = malloc((size_t)W * V * 4); tmax = malloc((size_t)W * ntiles * 4);
    seeds = malloc((size_t)W * ntiles * NM21_PH_SEEDS * sizeof(nm21_seed));
    tiles = malloc((size_t)W * ntiles * sizeof(nm21_top)); tsurv = malloc((size_t)ntiles * 4);
    if (!xs || !sx8 || !ub || !tmax || !seeds || !tiles || !tsurv) {
        free(xs); free(sx8); free(ub); free(tmax); free(seeds); free(tiles); free(tsurv); return NM21_ALLOC;
    }
    for (w = 0; w < W; w++)
        out_prep(p, x + (size_t)w * K, xs + (size_t)w * K, sx8 + (size_t)w * (K / 8), &pos[w], mode == NM21_HEAD_FULL,
                 hints, w == 0 ? nhint : 0);
    S.tiles_total = ntiles;
    if (mode == NM21_HEAD_W1_FUSED) {
        float theta = pos[0].bar2;
        for (tile = 0; tile < ntiles; tile++) {
            nm21_top tt = top_empty();
            nm21_seed sd[NM21_PH_SEEDS];
            float tm = -INFINITY;
            uint32_t cnt = 0, r0 = tile * NM21_PH_TILE, r1 = r0 + NM21_PH_TILE < V ? r0 + NM21_PH_TILE : V;
            for (i = 0; i < NM21_PH_SEEDS; i++) { sd[i].id = NOID; sd[i].key = 0; }
            for (v = r0; v < r1; v++) {
                float u = out_ub(out_surrogate(p, v, x, xs, sx8), p->erow2[2 * (size_t)v], p->erow2[2 * (size_t)v + 1], pos[0].xnorm, pos[0].xres);
                float um = u != u ? INFINITY : u;
                if (tr && tr->ub) tr->ub[v] = u;      /* not a device buffer on this path: analysis only */
                if (um > tm) tm = um;
                seed_offer(sd, v, ub_key(u));
                if (pos[0].forced || !(u < theta)) { cnt++; nm21_offer(&tt, v, f2u(nm21_plane_logit_exact(p, v, x))); }
            }
            tiles[tile] = tt; tsurv[tile] = cnt; tmax[tile] = tm;
            for (i = 0; i < NM21_PH_SEEDS; i++) seeds[(size_t)tile * NM21_PH_SEEDS + i] = sd[i];
            S.survivors[0] += cnt;
            if (!cnt) S.tiles_skipped++;
        }
        S.survivors_union = S.survivors[0];
    } else {
        if (mode == NM21_HEAD_FIVE_PASS) {
            for (tile = 0; tile < ntiles; tile++) {
                uint32_t r0 = tile * NM21_PH_TILE, r1 = r0 + NM21_PH_TILE < V ? r0 + NM21_PH_TILE : V;
                for (w = 0; w < W; w++) {
                    nm21_seed *sd = seeds + ((size_t)tile * W + w) * NM21_PH_SEEDS;
                    float tm = -INFINITY;
                    for (i = 0; i < NM21_PH_SEEDS; i++) { sd[i].id = NOID; sd[i].key = 0; }
                    for (v = r0; v < r1; v++) {
                        float u = out_ub(out_surrogate(p, v, x + (size_t)w * K, xs + (size_t)w * K, sx8 + (size_t)w * (K / 8)),
                                         p->erow2[2 * (size_t)v], p->erow2[2 * (size_t)v + 1], pos[w].xnorm, pos[w].xres);
                        float um = u != u ? INFINITY : u;
                        ub[(size_t)w * V + v] = u;
                        if (um > tm) tm = um;
                        seed_offer(sd, v, ub_key(u));
                    }
                    tmax[(size_t)tile * W + w] = tm;
                }
            }
            /* seed pass */
            for (w = 0; w < W; w++) {
                nm21_seed g[NM21_PH_SEEDS];
                nm21_top tt = top_empty();
                for (i = 0; i < NM21_PH_SEEDS; i++) { g[i].id = NOID; g[i].key = 0; }
                for (tile = 0; tile < ntiles; tile++)
                    for (i = 0; i < NM21_PH_SEEDS; i++) { const nm21_seed *s = &seeds[((size_t)tile * W + w) * NM21_PH_SEEDS + i]; seed_offer(g, s->id, s->key); }
                for (i = 0; i < NM21_PH_SEEDS; i++)
                    if (g[i].id != NOID) nm21_offer(&tt, g[i].id, f2u(nm21_plane_logit_exact(p, g[i].id, x + (size_t)w * K)));
                if (tt.error || tt.b == NOID) pos[w].forced = 1u;
                pos[w].bar1 = u2f(tt.x); pos[w].bar2 = u2f(tt.y);
                if (pos[w].forced) pos[w].bar1 = pos[w].bar2 = -INFINITY;
            }
        }
        /* rescue (five-pass or full) */
        for (tile = 0; tile < ntiles; tile++) {
            int skip = 1;
            uint32_t r0 = tile * NM21_PH_TILE, r1 = r0 + NM21_PH_TILE < V ? r0 + NM21_PH_TILE : V, cnt = 0;
            nm21_top tt[NM21_WMAX];
            for (w = 0; w < W; w++) if (pos[w].forced || !(tmax[(size_t)tile * W + w] < pos[w].bar2)) skip = 0;
            for (w = 0; w < W; w++) tt[w] = top_empty();
            if (skip) S.tiles_skipped++;
            else {
                S.bytes_plane += (uint64_t)4 * W * (r1 - r0);
                for (v = r0; v < r1; v++) {
                    int surv = 0;
                    for (w = 0; w < W; w++)
                        if (pos[w].forced || !(ub[(size_t)w * V + v] < pos[w].bar2)) { surv = 1; S.survivors[w]++; }
                    if (!surv) continue;
                    cnt++;
                    for (w = 0; w < W; w++) nm21_offer(&tt[w], v, f2u(nm21_plane_logit_exact(p, v, x + (size_t)w * K)));
                }
            }
            for (w = 0; w < W; w++) tiles[(size_t)tile * W + w] = tt[w];
            tsurv[tile] = cnt;
            S.survivors_union += cnt;
        }
    }
    for (w = 0; w < W; w++) {
        nm21_top t = top_empty();
        for (tile = 0; tile < ntiles; tile++) top_merge(&t, &tiles[(size_t)tile * W + w]);
        picks[w] = top_pick(&t);
    }
    S.bytes_full = (uint64_t)V * row_full_bytes(p);
    if (mode == NM21_HEAD_FIVE_PASS) {
        S.bytes_plane += (uint64_t)V * row_upper_bytes(p) + (uint64_t)4 * W * V
                       + (uint64_t)ntiles * W * (NM21_PH_SEEDS * 8 + 4) * 2
                       + (uint64_t)W * NM21_PH_SEEDS * row_full_bytes(p)
                       + S.survivors_union * row_full_bytes(p)
                       + (uint64_t)ntiles * W * sizeof(nm21_top) * 2;
    } else if (mode == NM21_HEAD_W1_FUSED) {
        uint64_t common = (uint64_t)V * row_upper_bytes(p) + (uint64_t)ntiles * (NM21_PH_SEEDS * 8 + 4 + 4 + sizeof(nm21_top) * 2)
                        + (uint64_t)nhint * row_full_bytes(p);
        S.bytes_w1_opt = common + S.survivors_union * row_lower_bytes(p);
        S.bytes_w1_pess = common + S.survivors_union * row_full_bytes(p);
        S.bytes_plane = S.bytes_w1_opt;
    } else {
        S.bytes_plane = S.bytes_full + (uint64_t)ntiles * W * sizeof(nm21_top) * 2;
    }
    if (st) *st = S;
    if (tr) {
        if (tr->ub && mode == NM21_HEAD_FIVE_PASS) memcpy(tr->ub, ub, (size_t)W * V * 4);
        if (tr->seeds && mode != NM21_HEAD_FULL) memcpy(tr->seeds, seeds, (size_t)W * ntiles * NM21_PH_SEEDS * sizeof(nm21_seed));
        if (tr->tmax && mode != NM21_HEAD_FULL) memcpy(tr->tmax, tmax, (size_t)W * ntiles * 4);
        if (tr->pos) memcpy(tr->pos, pos, W * sizeof(nm21_out_pos));
        if (tr->tiles) memcpy(tr->tiles, tiles, (size_t)W * ntiles * sizeof(nm21_top));
        if (tr->tile_surv) memcpy(tr->tile_surv, tsurv, (size_t)ntiles * 4);
    }
    free(xs); free(sx8); free(ub); free(tmax); free(seeds); free(tiles); free(tsurv);
    return NM21_OK;
}
