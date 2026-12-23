/* SPDX-License-Identifier: Apache-2.0
 * Step 3b C99 oracles. Little-endian binary32; build with fp-contract off so
 * plain multiplies/adds below stay separate from the explicit fmaf calls.
 *
 * Prefix partials are [K*Hq*S], pacc is [K*Hq*S*D], page row for token t is
 * (pt[t/16]*Hkv + kvh)*16 + t%16. Page counts: npg = ceil(prefix_len/16),
 * pps = ceil(npg/S); split s owns pages [s*pps, min((s+1)*pps, npg)).
 *
 * Grouped (v23 coop order): one accumulator per split. Per page, scores use
 * the 32-lane dot (lane owns D/32 elements: first product, then fmaf) folded
 * by the 16,8,4,2,1 butterfly, times scale plus 0.0f. The old accumulator is
 * rescaled by alpha = exp(old_m - page_max) (0 when old_m is -inf), V rows
 * accumulate in ascending row order including zero-weight fmaf steps over
 * zero-padded invalid rows, and the denominator adds the adjacent-pairwise
 * sum of the 16 weights to s*alpha.
 *
 * W1 serial (v24 regpage order): eight accumulators per split, stride sg
 * owned by sg with pages pg = split_start+sg, +8, ...; the same page step is
 * applied independently, then partials combine in sg order with the global
 * max, first term by multiply and the rest by fmaf.
 *
 * Stage 2 per (tail, head): splits reduce the same way (global max, first
 * multiply, then fmaf for s = 1..S-1). The private tail then runs the v21
 * online step in ascending token order (new maximum: rescale by
 * exp(old_m-sc) and weight 1; otherwise weight exp(sc-old_m)). The two terms
 * merge with M = max(m_pre, m_tail), denom = fmaf(l_tail, ft, l_pre*fp),
 * out = fmaf(acc_tail, ft, acc_pre*fp) * inv, then the optional gate.
 * A zero denominator (in particular both terms empty) gives inv = 0.
 *
 * The fp64 naive is a two-pass max/exp reference over the same dequantised
 * prefix rows and raw fp32 tail rows. Its dot uses eight fp64 partial sums
 * only to keep the 128K-row spot fast; it is a tolerance reference, not a
 * bitwise arm. Queries sharing a kvh reuse each decoded page; batch partial
 * storage for the float arms is capped at about 4 MiB.
 */
#include "nm3b.h"
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static uint32_t f2u(float f) { uint32_t u; memcpy(&u, &f, sizeof(u)); return u; }
static float u2f(uint32_t u) { float f; memcpy(&f, &u, sizeof(f)); return f; }
static uint16_t rd16(const uint8_t *p) {
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}
static float magic_u(uint32_t v) { return u2f(0x4B000000u | v) - 8388608.0f; }

float nm3b_h2f(uint16_t h) {
    uint32_t s = (uint32_t)(h & 0x8000u) << 16, e = (h >> 10) & 31u, m = h & 0x3ffu;
    if (e == 0u) { float v = magic_u(m) * 5.9604644775390625e-08f; return u2f(f2u(v) | s); }
    if (e == 31u) return u2f(s | 0x7f800000u | (m << 13));
    return u2f(s | ((e + 112u) << 23) | (m << 13));
}
uint16_t nm3b_f2h(float f) {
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

static inline float n_exp(float x) {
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
    float r = u2f(0x7EF311C3u - f2u(y)), e;
    e = fmaf(-y, r, 1.0f); r = fmaf(r, e, r);
    e = fmaf(-y, r, 1.0f); r = fmaf(r, e, r);
    e = fmaf(-y, r, 1.0f); r = fmaf(r, e, r);
    return r;
}
static float n_sigmoid(float x) {
    float t = -x;
    if (t > 80.0f) t = 80.0f;
    return n_rcp(1.0f + n_exp(t));
}

/* Keep only the half of each butterfly that contributes to lane 0.
 * Specialize the inner loop at constant widths, without reassociation. */
static inline float dot_lanes(const float *q, const float *k, uint32_t dpl) {
    float part[32];
    for (uint32_t lane = 0; lane < 32u; ++lane) {
        uint32_t d0 = lane*dpl;
        float a = q[d0] * k[d0];
        for (uint32_t j = 1; j < dpl; ++j) a = fmaf(q[d0+j], k[d0+j], a);
        part[lane] = a;
    }
    for (uint32_t off = 16u; off; off >>= 1)
        for (uint32_t i = 0; i < off; ++i) part[i] = part[i] + part[i+off];
    return part[0];
}
static inline float dot32(const float *q, const float *k, uint32_t D) {
    if (D == 128u) return dot_lanes(q, k, 4u);
    if (D == 64u) return dot_lanes(q, k, 2u);
    return dot_lanes(q, k, 8u);
}

static int mul_sz(size_t a, size_t b, size_t *r) {
    if (a != 0u && b > SIZE_MAX / a) return 1;
    *r = a * b;
    return 0;
}
static int validate(const nm3b_fixture *f, const void *out) {
    const nm3b_params *p;
    size_t n, r;
    if (!f || !out) return 1;
    p = &f->p;
    if (!p->K || !p->Hq || !p->Hkv || !p->D || !p->S) return 1;
    if (p->D != 64u && p->D != 128u && p->D != 256u) return 1;
    if (p->S > 128u || p->Hq % p->Hkv != 0u) return 1;
    if (p->kv_mode > 1u || p->use_gate > 1u) return 1;
    if (!(p->scale == p->scale) || p->scale == INFINITY || p->scale == -INFINITY) return 1;
    if (!f->q || !f->tail_len || !f->tail_offset) return 1;
    if (p->use_gate && !f->gate) return 1;
    if (p->prefix_len && (!f->pt || !f->kc || !f->vc)) return 1;
    if (mul_sz((size_t)p->K, (size_t)p->Hq, &n) || mul_sz(n, (size_t)p->D, &n)) return 1;
    for (r = 0u; r < (size_t)p->K; r++) {
        if (f->tail_len[r]) {
            if (!f->tail_k || !f->tail_v || f->tail_offset[r] > f->total_tail_tok ||
                f->tail_len[r] > f->total_tail_tok - f->tail_offset[r]) return 1;
        }
    }
    return 0;
}

static void decode_row(uint32_t mode, uint32_t D, const uint8_t *cache, size_t row, float *dst) {
    uint32_t d;
    if (mode == NM3B_FP16) {
        const uint8_t *src = cache + row * (size_t)D * 2u;
        for (d = 0u; d < D; d++) dst[d] = nm3b_h2f(rd16(src + 2u * (size_t)d));
    } else {
        const uint8_t *src = cache + row * ((size_t)D / 32u * 34u);
        for (d = 0u; d < D; d++) {
            const uint8_t *blk = src + ((size_t)(d / 32u) * 34u);
            dst[d] = nm3b_h2f(rd16(blk)) * (float)(int8_t)blk[2u + (d & 31u)];
        }
    }
}
/* Decode one logical page. Invalid rows in the last page are zero in both
 * outputs; the V zeros are consumed by zero-weight fmaf steps in page_step. */
static void decode_page(const nm3b_fixture *f, uint32_t pg, uint32_t kvh,
                        float *kpage, float *vpage) {
    const nm3b_params *p = &f->p;
    uint32_t r, D = p->D;
    size_t base = ((size_t)f->pt[pg] * p->Hkv + kvh) * 16u;
    uint64_t t0 = (uint64_t)pg * 16u;
    for (r = 0u; r < 16u; r++) {
        if (t0 + r < (uint64_t)p->prefix_len) {
            decode_row(p->kv_mode, D, f->kc, base + r, kpage + (size_t)r * D);
            if (vpage) decode_row(p->kv_mode, D, f->vc, base + r, vpage + (size_t)r * D);
        } else {
            memset(kpage + (size_t)r * D, 0, (size_t)D * sizeof(float));
            if (vpage) memset(vpage + (size_t)r * D, 0, (size_t)D * sizeof(float));
        }
    }
}

static inline void page_step(const float *q, const float *kpage, const float *vpage,
                      uint32_t D, float scale, uint32_t nvalid,
                      float *mp, float *spd, float *o) {
    float sc[16], pw[16], mx = *mp, alpha;
    uint32_t r, d, n;
    for (r = 0u; r < 16u; r++) {
        if (r < nvalid) {
            sc[r] = dot32(q, kpage + (size_t)r * D, D) * scale + 0.0f;
            if (sc[r] > mx) mx = sc[r];
        } else sc[r] = -INFINITY;
    }
    alpha = (*mp == -INFINITY) ? 0.0f : n_exp(*mp - mx);
    *mp = mx;
    for (d = 0u; d < D; d++) o[d] = o[d] * alpha;
    for (r = 0u; r < 16u; r++) {
        float pv = (r < nvalid) ? n_exp(sc[r] - mx) : 0.0f;
        const float *v = vpage + (size_t)r * D;
        pw[r] = pv;
        for (d = 0u; d < D; d++) o[d] = fmaf(pv, v[d], o[d]);
    }
    for (n = 1u; n < 16u; n *= 2u)
        for (r = 0u; r < 16u; r += 2u * n) pw[r] = pw[r] + pw[r + n];
    *spd = *spd * alpha + pw[0];
}

static uint32_t page_valid(const nm3b_fixture *f, uint32_t pg) {
    uint64_t t0 = (uint64_t)pg * 16u, left;
    if (t0 >= (uint64_t)f->p.prefix_len) return 0u;
    left = (uint64_t)f->p.prefix_len - t0;
    return left > 16u ? 16u : (uint32_t)left;
}

/* One query's prefix-split reduce, v21-online tail, and two-term merge. */
static void stage2(const nm3b_fixture *f, uint32_t r, uint32_t h,
                   const float *pm, const float *pl, const float *pacc,
                   float *acc_pre, float *acc_tail, float *out) {
    const nm3b_params *p = &f->p;
    uint32_t G = p->Hq / p->Hkv, D = p->D, S = p->S, kvh = h / G;
    const float *qrow = f->q + (((size_t)r * p->Hq + h) * (size_t)D);
    const float *grow = f->gate ? f->gate + (((size_t)r * p->Hq + h) * (size_t)D) : NULL;
    float mpre = pm[0], lpre, f0, mtail = -INFINITY, ltail = 0.0f;
    float M, fp, ft, denom, inv;
    uint32_t s, d, tt;
    for (s = 1u; s < S; s++) if (pm[s] > mpre) mpre = pm[s];
    f0 = (pm[0] == -INFINITY) ? 0.0f : n_exp(pm[0] - mpre);
    lpre = pl[0] * f0;
    for (s = 1u; s < S; s++) {
        float fs = (pm[s] == -INFINITY) ? 0.0f : n_exp(pm[s] - mpre);
        lpre = fmaf(pl[s], fs, lpre);
    }
    for (d = 0u; d < D; d++) acc_pre[d] = pacc[d] * f0;
    for (s = 1u; s < S; s++) {
        float fs = (pm[s] == -INFINITY) ? 0.0f : n_exp(pm[s] - mpre);
        const float *src = pacc + (size_t)s * D;
        for (d = 0u; d < D; d++) acc_pre[d] = fmaf(src[d], fs, acc_pre[d]);
    }
    for (d = 0u; d < D; d++) acc_tail[d] = 0.0f;
    for (tt = 0u; tt < f->tail_len[r]; tt++) {
        size_t tok = (size_t)f->tail_offset[r] + tt;
        const float *krow = f->tail_k + ((tok * (size_t)p->Hkv + kvh) * (size_t)D);
        const float *vrow = f->tail_v + ((tok * (size_t)p->Hkv + kvh) * (size_t)D);
        float sc = dot32(qrow, krow, D) * p->scale, pv;
        if (sc > mtail) {
            float c = n_exp(mtail - sc);
            mtail = sc;
            ltail = ltail * c;
            for (d = 0u; d < D; d++) acc_tail[d] = acc_tail[d] * c;
            pv = 1.0f;
        } else pv = n_exp(sc - mtail);
        ltail = ltail + pv;
        for (d = 0u; d < D; d++) acc_tail[d] = fmaf(pv, vrow[d], acc_tail[d]);
    }
    M = mpre;
    if (mtail > M) M = mtail;
    fp = (mpre == -INFINITY) ? 0.0f : n_exp(mpre - M);
    ft = (mtail == -INFINITY) ? 0.0f : n_exp(mtail - M);
    denom = fmaf(ltail, ft, lpre * fp);
    inv = (denom == 0.0f) ? 0.0f : n_rcp(denom);
    for (d = 0u; d < D; d++) {
        float y = fmaf(acc_tail[d], ft, acc_pre[d] * fp) * inv;
        if (p->use_gate) y = y * n_sigmoid(grow[d]);
        out[d] = y;
    }
}

static size_t batch_cap(size_t group, uint32_t S, uint32_t D, int w1) {
    size_t per = 0u, cap;
    if (mul_sz((size_t)S, (size_t)D + 2u, &per) || mul_sz(per, sizeof(float), &per) ||
        per == 0u) return 1u;
    cap = (size_t)4u * 1024u * 1024u / per;
    if (w1) {
        size_t per8 = (size_t)D * 8u * sizeof(float);
        size_t cap8 = (size_t)4u * 1024u * 1024u / per8;
        if (cap8 < cap) cap = cap8;
    }
    if (cap == 0u) cap = 1u;
    return cap < group ? cap : group;
}

static int run_score(const nm3b_fixture *f, float *out, int w1) {
    const nm3b_params *p;
    uint32_t G, D, S, npg, pps, kvh, s, sg;
    size_t group, nbcap, n1, n2, n3, page_n;
    float *kpage = NULL, *vpage = NULL, *pm = NULL, *pl = NULL, *pacc = NULL;
    float *og = NULL, *msg = NULL, *ssg = NULL, *cur_m = NULL, *cur_s = NULL;
    float *acc_pre = NULL, *acc_tail = NULL;
    size_t qpos;
    if (validate(f, out)) return 1;
    p = &f->p;
    G = p->Hq / p->Hkv; D = p->D; S = p->S;
    npg = (uint32_t)(((uint64_t)p->prefix_len + 15u) / 16u);
    pps = (uint32_t)(((uint64_t)npg + S - 1u) / S);
    if (mul_sz((size_t)p->K, (size_t)G, &group)) return 1;
    nbcap = batch_cap(group, S, D, w1);
    if (mul_sz(16u, (size_t)D, &page_n) || mul_sz(page_n, sizeof(float), &n3)) return 1;
    kpage = (float *)malloc(n3);
    vpage = (float *)malloc(n3);
    if (mul_sz(nbcap, (size_t)S, &n1) || mul_sz(n1, sizeof(float), &n2) ||
        mul_sz(n1, (size_t)D, &n3) || mul_sz(n3, sizeof(float), &n3)) {
        free(kpage); free(vpage); return 2;
    }
    pm = (float *)malloc(n2);
    pl = (float *)malloc(n2);
    pacc = (float *)malloc(n3);
    cur_m = (float *)malloc(nbcap * sizeof(float));
    cur_s = (float *)malloc(nbcap * sizeof(float));
    acc_pre = (float *)malloc((size_t)D * sizeof(float));
    acc_tail = (float *)malloc((size_t)D * sizeof(float));
    if (w1) {
        if (mul_sz(nbcap, 8u, &n1) || mul_sz(n1, (size_t)D, &n2) ||
            mul_sz(n2, sizeof(float), &n3)) {
            free(kpage); free(vpage); free(pm); free(pl); free(pacc);
            free(cur_m); free(cur_s); free(acc_pre); free(acc_tail);
            return 2;
        }
        og = (float *)malloc(n3);
        msg = (float *)malloc(nbcap * 8u * sizeof(float));
        ssg = (float *)malloc(nbcap * 8u * sizeof(float));
    }
    if (!kpage || !vpage || !pm || !pl || !pacc || !cur_m || !cur_s ||
        !acc_pre || !acc_tail || (w1 && (!og || !msg || !ssg))) {
        free(kpage); free(vpage); free(pm); free(pl); free(pacc);
        free(og); free(msg); free(ssg); free(cur_m); free(cur_s);
        free(acc_pre); free(acc_tail);
        return 2;
    }
    for (kvh = 0u; kvh < p->Hkv; kvh++) {
        for (qpos = 0u; qpos < group; ) {
            size_t nb = group - qpos < nbcap ? group - qpos : nbcap, qi;
            memset(pacc, 0, nb * (size_t)S * (size_t)D * sizeof(float));
            for (s = 0u; s < S; s++) {
                size_t pga = (size_t)s * pps, pgb = pga + pps, pg;
                if (pgb > npg) pgb = npg;
                if (pga >= pgb) {
                    for (qi = 0u; qi < nb; qi++) {
                        pm[qi * (size_t)S + s] = -INFINITY;
                        pl[qi * (size_t)S + s] = 0.0f;
                    }
                    continue;
                }
                if (!w1) {
                    for (qi = 0u; qi < nb; qi++) { cur_m[qi] = -INFINITY; cur_s[qi] = 0.0f; }
                    for (pg = pga; pg < pgb; pg++) {
                        uint32_t nv = page_valid(f, (uint32_t)pg);
                        decode_page(f, (uint32_t)pg, kvh, kpage, vpage);
                        for (qi = 0u; qi < nb; qi++) {
                            size_t gq = qpos + qi, r = gq / G, h = (size_t)kvh * G + (gq % G);
                            const float *qrow = f->q + (((size_t)r * p->Hq + h) * (size_t)D);
                            page_step(qrow, kpage, vpage, D, p->scale, nv, &cur_m[qi], &cur_s[qi],
                                      pacc + ((qi * (size_t)S + s) * (size_t)D));
                        }
                    }
                    for (qi = 0u; qi < nb; qi++) {
                        pm[qi * (size_t)S + s] = cur_m[qi];
                        pl[qi * (size_t)S + s] = cur_s[qi];
                    }
                } else {
                    size_t i8;
                    memset(og, 0, nb * 8u * (size_t)D * sizeof(float));
                    for (i8 = 0u; i8 < nb * 8u; i8++) { msg[i8] = -INFINITY; ssg[i8] = 0.0f; }
                    for (sg = 0u; sg < 8u; sg++) {
                        size_t pg;
                        for (pg = pga + sg; pg < pgb; pg += 8u) {
                            uint32_t nv = page_valid(f, (uint32_t)pg);
                            decode_page(f, (uint32_t)pg, kvh, kpage, vpage);
                            for (qi = 0u; qi < nb; qi++) {
                                size_t gq = qpos + qi, r = gq / G, h = (size_t)kvh * G + (gq % G);
                                const float *qrow = f->q + (((size_t)r * p->Hq + h) * (size_t)D);
                                float *o = og + (((qi * 8u + sg)) * (size_t)D);
                                page_step(qrow, kpage, vpage, D, p->scale, nv,
                                          &msg[qi * 8u + sg], &ssg[qi * 8u + sg], o);
                            }
                        }
                    }
                    for (qi = 0u; qi < nb; qi++) {
                        float fg[8], M = msg[qi * 8u], S2;
                        uint32_t d;
                        size_t base8 = qi * 8u;
                        for (sg = 1u; sg < 8u; sg++) if (msg[base8 + sg] > M) M = msg[base8 + sg];
                        for (sg = 0u; sg < 8u; sg++)
                            fg[sg] = (msg[base8 + sg] == -INFINITY) ? 0.0f :
                                     n_exp(msg[base8 + sg] - M);
                        S2 = ssg[base8] * fg[0];
                        for (sg = 1u; sg < 8u; sg++) S2 = fmaf(ssg[base8 + sg], fg[sg], S2);
                        for (d = 0u; d < D; d++) {
                            float acc = og[base8 * (size_t)D + d] * fg[0];
                            for (sg = 1u; sg < 8u; sg++)
                                acc = fmaf(og[(base8 + sg) * (size_t)D + d], fg[sg], acc);
                            pacc[((qi * (size_t)S + s) * (size_t)D) + d] = acc;
                        }
                        pm[qi * (size_t)S + s] = M;
                        pl[qi * (size_t)S + s] = S2;
                    }
                }
            }
            for (qi = 0u; qi < nb; qi++) {
                size_t gq = qpos + qi, r = gq / G, h = (size_t)kvh * G + (gq % G);
                float *orow = out + (((size_t)r * p->Hq + h) * (size_t)D);
                stage2(f, (uint32_t)r, (uint32_t)h, pm + qi * (size_t)S, pl + qi * (size_t)S,
                       pacc + (qi * (size_t)S * (size_t)D), acc_pre, acc_tail, orow);
            }
            qpos += nb;
        }
    }
    free(kpage); free(vpage); free(pm); free(pl); free(pacc);
    free(og); free(msg); free(ssg); free(cur_m); free(cur_s);
    free(acc_pre); free(acc_tail);
    return 0;
}

int nm3b_score_grouped_oracle(const nm3b_fixture *f, float *out) { return run_score(f, out, 0); }
int nm3b_score_w1_serial_oracle(const nm3b_fixture *f, float *out) { return run_score(f, out, 1); }

static double dot64(const float *q, const float *k, uint32_t D) {
    double part[8] = {0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0};
    uint32_t b, a, nb = D / 8u;
    for (b = 0u; b < nb; b++)
        for (a = 0u; a < 8u; a++)
            part[a] += (double)q[b * 8u + a] * (double)k[b * 8u + a];
    return ((part[0] + part[1]) + (part[2] + part[3])) +
           ((part[4] + part[5]) + (part[6] + part[7]));
}

int nm3b_score_naive_fp64(const nm3b_fixture *f, double *out) {
    const nm3b_params *p;
    uint32_t G, D, npg, kvh;
    size_t group, page_n, n3, qi;
    float *kpage = NULL, *vpage = NULL;
    double *mx = NULL, *denom = NULL, *acc = NULL, scale_d;
    if (validate(f, out)) return 1;
    p = &f->p;
    G = p->Hq / p->Hkv; D = p->D;
    scale_d = (double)p->scale;
    npg = (uint32_t)(((uint64_t)p->prefix_len + 15u) / 16u);
    if (mul_sz((size_t)p->K, (size_t)G, &group)) return 1;
    if (mul_sz(16u, (size_t)D, &page_n) || mul_sz(page_n, sizeof(float), &n3)) return 1;
    kpage = (float *)malloc(n3);
    vpage = (float *)malloc(n3);
    mx = (double *)malloc(group * sizeof(double));
    denom = (double *)malloc(group * sizeof(double));
    if (mul_sz(group, (size_t)D, &page_n) || mul_sz(page_n, sizeof(double), &n3)) {
        free(kpage); free(vpage); free(mx); free(denom);
        return 2;
    }
    acc = (double *)malloc(n3);
    if (!kpage || !vpage || !mx || !denom || !acc) {
        free(kpage); free(vpage); free(mx); free(denom); free(acc);
        return 2;
    }
    for (kvh = 0u; kvh < p->Hkv; kvh++) {
        uint32_t pg, r16;
        size_t gq;
        for (qi = 0u; qi < group; qi++) { mx[qi] = -INFINITY; denom[qi] = 0.0; }
        memset(acc, 0, group * (size_t)D * sizeof(double));
        for (pg = 0u; pg < npg; pg++) {
            uint32_t nv = page_valid(f, pg);
            decode_page(f, pg, kvh, kpage, NULL);
            for (qi = 0u; qi < group; qi++) {
                size_t rr = qi / G, h = (size_t)kvh * G + (qi % G);
                const float *qrow = f->q + (((size_t)rr * p->Hq + h) * (size_t)D);
                for (r16 = 0u; r16 < nv; r16++) {
                    double sc = dot64(qrow, kpage + (size_t)r16 * D, D) * scale_d;
                    if (sc > mx[qi]) mx[qi] = sc;
                }
            }
        }
        for (qi = 0u; qi < group; qi++) {
            size_t rr = qi / G, h = (size_t)kvh * G + (qi % G), tt;
            const float *qrow = f->q + (((size_t)rr * p->Hq + h) * (size_t)D);
            for (tt = 0u; tt < f->tail_len[rr]; tt++) {
                size_t tok = (size_t)f->tail_offset[rr] + tt;
                const float *krow = f->tail_k + ((tok * (size_t)p->Hkv + kvh) * (size_t)D);
                double sc = dot64(qrow, krow, D) * scale_d;
                if (sc > mx[qi]) mx[qi] = sc;
            }
        }
        for (pg = 0u; pg < npg; pg++) {
            uint32_t nv = page_valid(f, pg);
            decode_page(f, pg, kvh, kpage, vpage);
            for (qi = 0u; qi < group; qi++) {
                size_t rr = qi / G, h = (size_t)kvh * G + (qi % G);
                const float *qrow = f->q + (((size_t)rr * p->Hq + h) * (size_t)D);
                double *a = acc + qi * (size_t)D;
                for (r16 = 0u; r16 < nv; r16++) {
                    double sc = dot64(qrow, kpage + (size_t)r16 * D, D) * scale_d;
                    double e = (mx[qi] == -INFINITY) ? 0.0 : exp(sc - mx[qi]);
                    const float *v = vpage + (size_t)r16 * D;
                    uint32_t d;
                    denom[qi] += e;
                    for (d = 0u; d < D; d++) a[d] += e * (double)v[d];
                }
            }
        }
        for (qi = 0u; qi < group; qi++) {
            size_t rr = qi / G, h = (size_t)kvh * G + (qi % G), tt;
            const float *qrow = f->q + (((size_t)rr * p->Hq + h) * (size_t)D);
            double *a = acc + qi * (size_t)D;
            for (tt = 0u; tt < f->tail_len[rr]; tt++) {
                size_t tok = (size_t)f->tail_offset[rr] + tt;
                const float *krow = f->tail_k + ((tok * (size_t)p->Hkv + kvh) * (size_t)D);
                const float *vrow = f->tail_v + ((tok * (size_t)p->Hkv + kvh) * (size_t)D);
                double sc = dot64(qrow, krow, D) * scale_d;
                double e = (mx[qi] == -INFINITY) ? 0.0 : exp(sc - mx[qi]);
                uint32_t d;
                denom[qi] += e;
                for (d = 0u; d < D; d++) a[d] += e * (double)vrow[d];
            }
        }
        for (gq = 0u; gq < group; gq++) {
            size_t rr = gq / G, h = (size_t)kvh * G + (gq % G);
            double *orow = out + (((size_t)rr * p->Hq + h) * (size_t)D);
            const double *a = acc + gq * (size_t)D;
            const float *grow = f->gate ? f->gate + (((size_t)rr * p->Hq + h) * (size_t)D) : NULL;
            uint64_t tot = (uint64_t)p->prefix_len + f->tail_len[rr];
            uint32_t d;
            for (d = 0u; d < D; d++) {
                double y = tot ? a[d] / denom[gq] : 0.0;
                if (p->use_gate) y *= 1.0 / (1.0 + exp(-(double)grow[d]));
                orow[d] = y;
            }
        }
    }
    free(kpage); free(vpage); free(mx); free(denom); free(acc);
    return 0;
}
