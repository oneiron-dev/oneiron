/* SPDX-License-Identifier: Apache-2.0
 * Qwen3.5 GGUF (Recipe G) -- pure C11 CPU oracle implementation.
 * See qwen35_oracle.h for the shared numeric contract and ggml source map.
 * Build: cc -std=c11 -Wall -Wextra -Werror -pedantic -O2 -ffp-contract=off \
 *          -c metal/qwen35_cpu_oracle.c
 */
#include "qwen35_oracle.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

/* ---- bit helpers ---------------------------------------------------------- */
static uint32_t f2u(float f) { uint32_t u; memcpy(&u, &f, sizeof(u)); return u; }
static float u2f(uint32_t u) { float f; memcpy(&f, &u, sizeof(f)); return f; }
static uint16_t rd16(const uint8_t *p) {
    return (uint16_t)((uint16_t)p[0] | (uint16_t)((uint16_t)p[1] << 8));
}
static void wr16(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)(v & 0xffu);
    p[1] = (uint8_t)((v >> 8) & 0xffu);
}

/* ---- scalar conversions --------------------------------------------------- */
float q35_h2f(uint16_t h) {
    /* Same exact construction as nm21_h2f in neon_metal_v21_oracle.c. */
    uint32_t s = (uint32_t)(h & 0x8000u) << 16;
    uint32_t e = (h >> 10) & 31u;
    uint32_t m = h & 0x3ffu;
    if (e == 0) {
        float v = (u2f(0x4b000000u | m) - 8388608.0f) * 5.9604644775390625e-08f;
        return u2f(f2u(v) | s);
    }
    if (e == 31u) return u2f(s | 0x7f800000u | (m << 13));
    return u2f(s | ((e + 112u) << 23) | (m << 13));
}

uint16_t q35_f2h(float f) {
    /* Round-to-nearest-even; same algorithm as nm21_f2h (in-tree). */
    uint32_t x = f2u(f);
    uint32_t s = (x >> 16) & 0x8000u;
    uint32_t a = x & 0x7fffffffu;
    if (a >= 0x7f800000u)
        return (uint16_t)(s | 0x7c00u | (a > 0x7f800000u ? 0x200u : 0u));
    if (a >= 0x477ff000u) return (uint16_t)(s | 0x7c00u);
    if (a < 0x38800000u) {
        uint32_t e, m, sh, hm, rem, hf;
        if (a < 0x33000000u) return (uint16_t)s;
        e = a >> 23;
        m = (a & 0x7fffffu) | 0x800000u;
        sh = 126u - e;
        hm = m >> sh;
        rem = m & ((1u << sh) - 1u);
        hf = 1u << (sh - 1u);
        if (rem > hf || (rem == hf && (hm & 1u))) hm++;
        return (uint16_t)(s | hm);
    }
    a = a + 0xfffu + ((a >> 13) & 1u);
    a -= 0x38000000u;
    return (uint16_t)(s | (a >> 13));
}

float q35_bf162f(uint16_t b) { return u2f((uint32_t)b << 16); }

uint16_t q35_f2bf16(float f) {
    uint32_t u = f2u(f);
    if ((u & 0x7f800000u) == 0x7f800000u && (u & 0x7fffffu) != 0u)
        return (uint16_t)((u >> 16) | 0x40u); /* keep NaN quiet/nonzero */
    u += 0x7fffu + ((u >> 16) & 1u);
    return (uint16_t)(u >> 16);
}

/* ---- shape helpers -------------------------------------------------------- */
int q35_block_size(uint32_t kind) {
    switch (kind) {
        case Q35_KIND_F32:
        case Q35_KIND_F16:
        case Q35_KIND_BF16: return 1;
        case Q35_KIND_Q8_0: return Q35_QK8_0;
        case Q35_KIND_Q4_K:
        case Q35_KIND_Q5_K:
        case Q35_KIND_Q6_K: return Q35_QK_K;
        default: return 0;
    }
}

int q35_block_bytes(uint32_t kind) {
    switch (kind) {
        case Q35_KIND_F32: return 4;
        case Q35_KIND_F16:
        case Q35_KIND_BF16: return 2;
        case Q35_KIND_Q8_0: return 34;  /* f16 scale + 32 int8          */
        case Q35_KIND_Q4_K: return 144; /* 2+2 + 12 scales + 128 qs     */
        case Q35_KIND_Q5_K: return 176; /* 2+2 + 12 scales + 32 qh +128 */
        case Q35_KIND_Q6_K: return 210; /* 128 ql + 64 qh + 16 scales +2*/
        default: return 0;
    }
}

int64_t q35_row_bytes(uint32_t kind, size_t n) {
    int bs = q35_block_size(kind);
    int bb = q35_block_bytes(kind);
    size_t nb;
    if (bs == 0 || bb == 0) return -1;
    if (n == 0) return 0;
    if (n % (size_t)bs != 0) return -1;
    nb = n / (size_t)bs;
    if (nb > SIZE_MAX / (size_t)bb) return -1;
    return (int64_t)(nb * (size_t)bb);
}

void q35_k4_get_scale_min(const uint8_t scales[Q35_K_SCALE], int j,
                          uint8_t *sc, uint8_t *mn) {
    /* ggml-quants.c get_scale_min_k4, j in 0..7. */
    if (j < 4) {
        *sc = (uint8_t)(scales[j] & 63u);
        *mn = (uint8_t)(scales[j + 4] & 63u);
    } else {
        *sc = (uint8_t)((scales[j + 4] & 0xfu) | ((scales[j - 4] >> 6) << 4));
        *mn = (uint8_t)((scales[j + 4] >> 4) | ((scales[j] >> 6) << 4));
    }
}

/* ---- dequantization --------------------------------------------------------- */
static void deq_q8_0(const uint8_t *src, float *dst, size_t n) {
    size_t nb = n / Q35_QK8_0;
    size_t i;
    int j;
    for (i = 0; i < nb; ++i) {
        const uint8_t *blk = src + i * 34;
        float d = q35_h2f(rd16(blk));
        const int8_t *qs = (const int8_t *)(blk + 2);
        for (j = 0; j < Q35_QK8_0; ++j) dst[i * Q35_QK8_0 + (size_t)j] = qs[j] * d;
    }
}

static void deq_q4_k(const uint8_t *src, float *dst, size_t n) {
    size_t nb = n / Q35_QK_K;
    size_t i;
    for (i = 0; i < nb; ++i) {
        const uint8_t *blk = src + i * 144;
        const uint8_t *q = blk + 16;
        const uint8_t *scales = blk + 4;
        float d = q35_h2f(rd16(blk));
        float dmin = q35_h2f(rd16(blk + 2));
        float *y = dst + i * Q35_QK_K;
        int is = 0;
        int chunk, l;
        for (chunk = 0; chunk < Q35_QK_K; chunk += 64) {
            uint8_t sc, mn;
            float d1, m1, d2, m2;
            q35_k4_get_scale_min(scales, is + 0, &sc, &mn);
            d1 = d * sc; m1 = dmin * mn;
            q35_k4_get_scale_min(scales, is + 1, &sc, &mn);
            d2 = d * sc; m2 = dmin * mn;
            for (l = 0; l < 32; ++l) *y++ = d1 * (float)(q[l] & 0xfu) - m1;
            for (l = 0; l < 32; ++l) *y++ = d2 * (float)(q[l] >> 4) - m2;
            q += 32;
            is += 2;
        }
    }
}

static void deq_q5_k(const uint8_t *src, float *dst, size_t n) {
    size_t nb = n / Q35_QK_K;
    size_t i;
    for (i = 0; i < nb; ++i) {
        const uint8_t *blk = src + i * 176;
        const uint8_t *qh = blk + 16;
        const uint8_t *ql = blk + 48;
        const uint8_t *scales = blk + 4;
        float d = q35_h2f(rd16(blk));
        float dmin = q35_h2f(rd16(blk + 2));
        float *y = dst + i * Q35_QK_K;
        int is = 0;
        int chunk, l;
        uint8_t u1 = 1, u2 = 2;
        for (chunk = 0; chunk < Q35_QK_K; chunk += 64) {
            uint8_t sc, mn;
            float d1, m1, d2, m2;
            q35_k4_get_scale_min(scales, is + 0, &sc, &mn);
            d1 = d * sc; m1 = dmin * mn;
            q35_k4_get_scale_min(scales, is + 1, &sc, &mn);
            d2 = d * sc; m2 = dmin * mn;
            for (l = 0; l < 32; ++l)
                *y++ = d1 * (float)((ql[l] & 0xfu) + ((qh[l] & u1) ? 16 : 0)) - m1;
            for (l = 0; l < 32; ++l)
                *y++ = d2 * (float)((ql[l] >> 4) + ((qh[l] & u2) ? 16 : 0)) - m2;
            ql += 32;
            is += 2;
            u1 = (uint8_t)(u1 << 2);
            u2 = (uint8_t)(u2 << 2);
        }
    }
}

static void deq_q6_k(const uint8_t *src, float *dst, size_t n) {
    size_t nb = n / Q35_QK_K;
    size_t i;
    for (i = 0; i < nb; ++i) {
        const uint8_t *blk = src + i * 210;
        const uint8_t *ql = blk;
        const uint8_t *qh = blk + 128;
        const int8_t *sc = (const int8_t *)(blk + 192);
        float d = q35_h2f(rd16(blk + 208));
        float *y = dst + i * Q35_QK_K;
        int half, l;
        for (half = 0; half < Q35_QK_K; half += 128) {
            for (l = 0; l < 32; ++l) {
                int is = l / 16;
                int q1 = (int)((ql[l] & 0xfu) | (((qh[l] >> 0) & 3u) << 4)) - 32;
                int q2 = (int)((ql[l + 32] & 0xfu) | (((qh[l] >> 2) & 3u) << 4)) - 32;
                int q3 = (int)((ql[l] >> 4) | (((qh[l] >> 4) & 3u) << 4)) - 32;
                int q4 = (int)((ql[l + 32] >> 4) | (((qh[l] >> 6) & 3u) << 4)) - 32;
                y[l + 0] = d * (float)sc[is + 0] * (float)q1;
                y[l + 32] = d * (float)sc[is + 2] * (float)q2;
                y[l + 64] = d * (float)sc[is + 4] * (float)q3;
                y[l + 96] = d * (float)sc[is + 6] * (float)q4;
            }
            y += 128;
            ql += 64;
            qh += 32;
            sc += 8;
        }
    }
}

int q35_dequant(uint32_t kind, const uint8_t *src, size_t src_len,
                float *dst, size_t n) {
    int64_t need = q35_row_bytes(kind, n);
    size_t i;
    if (need < 0) return -2;
    if (src_len != (size_t)need) return -1;
    if (n == 0) return 0;
    if (!src || !dst) return -1;
    switch (kind) {
        case Q35_KIND_F32:
            memcpy(dst, src, n * sizeof(float));
            return 0;
        case Q35_KIND_F16:
            for (i = 0; i < n; ++i) dst[i] = q35_h2f(rd16(src + 2 * i));
            return 0;
        case Q35_KIND_BF16:
            for (i = 0; i < n; ++i) dst[i] = q35_bf162f(rd16(src + 2 * i));
            return 0;
        case Q35_KIND_Q8_0:
            deq_q8_0(src, dst, n);
            return 0;
        case Q35_KIND_Q4_K:
            deq_q4_k(src, dst, n);
            return 0;
        case Q35_KIND_Q5_K:
            deq_q5_k(src, dst, n);
            return 0;
        case Q35_KIND_Q6_K:
            deq_q6_k(src, dst, n);
            return 0;
        default:
            return -2;
    }
}

/* ---- Q8_0 KV helpers ---------------------------------------------------------- */
int q35_q8_0_quantize_row(const float *src, uint8_t *dst, size_t n) {
    size_t nb, i;
    int j;
    if (!src || !dst) return -1;
    if (n % Q35_QK8_0 != 0) return -2;
    nb = n / Q35_QK8_0;
    for (i = 0; i < nb; ++i) {
        const float *x = src + i * Q35_QK8_0;
        uint8_t *blk = dst + i * 34;
        float amax = 0.0f;
        float d, id;
        int8_t *qs = (int8_t *)(blk + 2);
        for (j = 0; j < Q35_QK8_0; ++j) {
            float v = fabsf(x[j]);
            if (v > amax) amax = v;
        }
        d = amax / 127.0f;
        id = d != 0.0f ? 1.0f / d : 0.0f;
        wr16(blk, q35_f2h(d));
        for (j = 0; j < Q35_QK8_0; ++j) {
            float r = roundf(x[j] * id);
            int q;
            if (r > 127.0f) q = 127;
            else if (r < -128.0f) q = -128;
            else q = (int)r;
            qs[j] = (int8_t)q;
        }
    }
    return 0;
}

int q35_q8_0_dequant_row(const uint8_t *src, float *dst, size_t n) {
    if (!src || !dst) return -1;
    if (n % Q35_QK8_0 != 0) return -2;
    deq_q8_0(src, dst, n);
    return 0;
}

float q35_q8_0_dot(const float *x, const uint8_t *blocks, size_t n) {
    /* Sequential double accumulation over dequantized values (float
     * qs*d promoted to double), matching dequant-then-dot. */
    double acc = 0.0;
    size_t nb = n / Q35_QK8_0;
    size_t i;
    int j;
    if (!x || !blocks) return 0.0f;
    for (i = 0; i < nb; ++i) {
        const uint8_t *blk = blocks + i * 34;
        float d = q35_h2f(rd16(blk));
        const int8_t *qs = (const int8_t *)(blk + 2);
        for (j = 0; j < Q35_QK8_0; ++j) {
            float dq = qs[j] * d;
            acc += (double)x[i * Q35_QK8_0 + (size_t)j] * (double)dq;
        }
    }
    return (float)acc;
}

int q35_matvec_dequant(uint32_t kind, const uint8_t *w, const float *x,
                       float *out, size_t rows, size_t cols) {
    int64_t rb = q35_row_bytes(kind, cols);
    size_t r, i;
    if (rb < 0) return -2;
    if (!w || !x || !out) return -1;
    /* Scratch-free per-row dot: dequantize the row twice? No -- dot each
     * block kind directly through a small local dequant of one block is
     * complex across kinds; instead dequantize elementwise via a second
     * pass structure: accumulate in block order by dequantizing the whole
     * row into a caller-visible pattern is avoided by using a fixed
     * stack-free approach: call q35_dequant per row into a heap-free
     * chunked loop using block-size staging on the stack for one block. */
    {
        float stage[Q35_QK_K];
        size_t bs = (size_t)q35_block_size(kind);
        size_t done;
        for (r = 0; r < rows; ++r) {
            const uint8_t *row = w + r * (size_t)rb;
            double acc = 0.0;
            if (bs == 1) {
                /* F32/F16/BF16: stage in chunks of up to QK_K elements
                 * through the generic dequant entry point. */
                for (done = 0; done < cols; ) {
                    size_t take = cols - done;
                    if (take > Q35_QK_K) take = Q35_QK_K;
                    if (q35_dequant(kind, row + done * (size_t)q35_block_bytes(kind),
                                    take * (size_t)q35_block_bytes(kind),
                                    stage, take) != 0)
                        return -1;
                    for (i = 0; i < take; ++i)
                        acc += (double)stage[i] * (double)x[done + i];
                    done += take;
                }
            } else {
                for (done = 0; done < cols; done += bs) {
                    if (q35_dequant(kind, row + (done / bs) * (size_t)q35_block_bytes(kind),
                                    (size_t)q35_block_bytes(kind), stage, bs) != 0)
                        return -1;
                    for (i = 0; i < bs; ++i)
                        acc += (double)stage[i] * (double)x[done + i];
                }
            }
            out[r] = (float)acc;
        }
    }
    return 0;
}

/* ---- elementwise math ---------------------------------------------------------- */
float q35_sigmoid(float x) { return 1.0f / (1.0f + expf(-x)); }
float q35_silu(float x) { return x / (1.0f + expf(-x)); }

float q35_softplus(float x) {
    if (x >= 20.0f) return x;
    return log1pf(expf(x));
}

void q35_swiglu(float *out, const float *gate, const float *up, size_t n) {
    size_t i;
    /* Read both inputs before writing each element (alias-safe pairwise). */
    for (i = 0; i < n; ++i) {
        float g = gate[i];
        float u = up[i];
        out[i] = q35_silu(g) * u;
    }
}

uint32_t q35_argmax_lowest(const float *v, size_t n) {
    uint32_t best = 0;
    size_t i;
    if (!v || n == 0) return 0;
    for (i = 1; i < n; ++i) {
        if (v[i] > v[best]) best = (uint32_t)i;
    }
    return best;
}

/* ---- norms ------------------------------------------------------------------------ */
void q35_rmsnorm(float *dst, const float *x, const float *w, size_t n,
                 float eps) {
    double sum = 0.0;
    float mean, scale;
    size_t i;
    if (!dst || !x || n == 0) return;
    for (i = 0; i < n; ++i) sum += (double)(x[i] * x[i]);
    mean = (float)(sum / (double)n);
    scale = 1.0f / sqrtf(mean + eps);
    for (i = 0; i < n; ++i) {
        float v = x[i] * scale;
        if (w) v = v * w[i];
        dst[i] = v;
    }
}

void q35_l2norm(float *dst, const float *x, size_t n, float eps) {
    /* b13468 build_gdn_l2_norm: ggml_scale(ggml_rms_norm(x, eps/n),
     * 1.0f/sqrtf(n)).  Two sequential float multiplies per element. */
    double sum = 0.0;
    float mean, s1, s2;
    size_t i;
    if (!dst || !x || n == 0) return;
    for (i = 0; i < n; ++i) sum += (double)(x[i] * x[i]);
    mean = (float)(sum / (double)n);
    s1 = 1.0f / sqrtf(mean + eps / (float)n);
    s2 = 1.0f / sqrtf((float)n);
    for (i = 0; i < n; ++i) dst[i] = (x[i] * s1) * s2;
}

void q35_gdn_l2norm(float *dst, const float *x, size_t n, float eps) {
    q35_l2norm(dst, x, n, eps);
}

void q35_gated_rmsnorm(float *out, const float *x, const float *z,
                       const float *w, size_t n, float eps) {
    double sum = 0.0;
    float mean, scale;
    size_t i;
    if (!out || !x || !z || n == 0) return;
    for (i = 0; i < n; ++i) sum += (double)(x[i] * x[i]);
    mean = (float)(sum / (double)n);
    scale = 1.0f / sqrtf(mean + eps);
    for (i = 0; i < n; ++i) {
        float xi = x[i];
        float zi = z[i];
        float v = xi * scale;
        if (w) v = v * w[i];
        out[i] = v * q35_silu(zi);
    }
}

/* ---- GDN ------------------------------------------------------------------------------ */
float q35_gdn_decay(float alpha, float dt_bias, float a) {
    return expf(q35_softplus(alpha + dt_bias) * a);
}
float q35_gdn_beta(float beta_raw) { return q35_sigmoid(beta_raw); }
float q35_gdn_scale(size_t dv) { return 1.0f / sqrtf((float)dv); }
int q35_gdn_k_head(int v_head, int n_k_heads) {
    if (n_k_heads <= 0) return 0;
    return v_head % n_k_heads;
}

void q35_gdn_step(float *state, const float *q, const float *k,
                  const float *v, float decay, float beta, float scale,
                  float *out, size_t dk, size_t dv) {
    size_t idx, j, i;
    if (!state || !q || !k || !v || !out) return;
    /* Decay first (ggml kernel order). */
    for (idx = 0; idx < dk * dv; ++idx) state[idx] *= decay;
    for (j = 0; j < dv; ++j) {
        float *row = state + j * dk;
        double acc = 0.0;
        float sum, delta;
        for (i = 0; i < dk; ++i) acc += (double)row[i] * (double)k[i];
        sum = (float)acc;
        delta = (v[j] - sum) * beta;
        for (i = 0; i < dk; ++i) row[i] += delta * k[i];
    }
    for (j = 0; j < dv; ++j) {
        const float *row = state + j * dk;
        double acc = 0.0;
        for (i = 0; i < dk; ++i) acc += (double)row[i] * (double)q[i];
        out[j] = (float)acc * scale;
    }
}

void q35_gdn_step_from_gate(float *state, const float *q, const float *k,
                            const float *v, float alpha, float dt_bias,
                            float a, float beta_raw, float *out,
                            size_t dk, size_t dv) {
    q35_gdn_step(state, q, k, v, q35_gdn_decay(alpha, dt_bias, a),
                 q35_gdn_beta(beta_raw), q35_gdn_scale(dv), out, dk, dv);
}

void q35_conv1d_causal(float *out, const float *in, const float *weight,
                       size_t t_count, size_t channels, size_t ksize) {
    size_t t, c, j;
    if (!out || !in || !weight || ksize == 0) return;
    for (t = 0; t < t_count; ++t) {
        for (c = 0; c < channels; ++c) {
            float sumf = 0.0f;
            for (j = 0; j < ksize; ++j) {
                /* Window index t-(K-1)+j; negative history reads zero. */
                int64_t src_t = (int64_t)t - (int64_t)(ksize - 1) + (int64_t)j;
                float xv = src_t >= 0 ? in[(size_t)src_t * channels + c] : 0.0f;
                sumf += xv * weight[c * ksize + j];
            }
            out[t * channels + c] = sumf;
        }
    }
}

void q35_conv1d_step(float *out_c, const float *in_c, const float *hist,
                     const float *weight, size_t channels, size_t ksize) {
    size_t c, j;
    if (!out_c || !in_c || !weight || ksize == 0) return;
    for (c = 0; c < channels; ++c) {
        float sumf = 0.0f;
        for (j = 0; j + 1 < ksize; ++j) {
            float xv = hist ? hist[j * channels + c] : 0.0f;
            sumf += xv * weight[c * ksize + j];
        }
        sumf += in_c[c] * weight[c * ksize + (ksize - 1)];
        out_c[c] = sumf;
    }
}

/* ---- MRoPE ------------------------------------------------------------------------------ */
int q35_mrope_neox(float *out, const float *x, const int32_t pos[4],
                   const int sections_pairs[4], size_t n_dims,
                   size_t head_dim, float freq_base) {
    float theta_scale, th_t, th_h, th_w, th_e;
    int sect_sum, sec_w, sec_e;
    size_t pair, pairs, i;
    if (!out || !x || !pos || !sections_pairs) return -1;
    if (n_dims == 0 || (n_dims % 2) != 0 || n_dims > head_dim) return -1;
    sect_sum = sections_pairs[0] + sections_pairs[1] +
               sections_pairs[2] + sections_pairs[3];
    if (sect_sum <= 0) return -1;
    sec_w = sections_pairs[1] + sections_pairs[0];
    sec_e = sections_pairs[2] + sec_w;
    theta_scale = powf(freq_base, -2.0f / (float)n_dims);
    th_t = (float)pos[0];
    th_h = (float)pos[1];
    th_w = (float)pos[2];
    th_e = (float)pos[3];
    pairs = n_dims / 2;
    for (pair = 0; pair < pairs; ++pair) {
        int sector = (int)(pair % (size_t)sect_sum);
        float theta, cs, sn, x0, x1;
        if (sector < sections_pairs[0]) theta = th_t;
        else if (sector < sec_w) theta = th_h;
        else if (sector < sec_e) theta = th_w;
        else theta = th_e;
        cs = cosf(theta);
        sn = sinf(theta);
        x0 = x[pair];
        x1 = x[pair + pairs];
        out[pair] = x0 * cs - x1 * sn;
        out[pair + pairs] = x0 * sn + x1 * cs;
        th_t *= theta_scale;
        th_h *= theta_scale;
        th_w *= theta_scale;
        th_e *= theta_scale;
    }
    for (i = n_dims; i < head_dim; ++i) out[i] = x[i];
    return 0;
}

int q35_rope_neox_text(float *out, const float *x, int32_t pos,
                       size_t n_dims, size_t head_dim, float freq_base) {
    /* Text decode: all four MRoPE axes equal the token position, so the
     * section choice is immaterial; a single uniform section sum keeps the
     * sector arithmetic in the general path. */
    int32_t p[4];
    int secs[4];
    p[0] = p[1] = p[2] = p[3] = pos;
    secs[0] = (int)(n_dims / 2);
    secs[1] = secs[2] = secs[3] = 0;
    return q35_mrope_neox(out, x, p, secs, n_dims, head_dim, freq_base);
}

/* ---- attention ----------------------------------------------------------------------------- */
float q35_attn_scale(size_t head_dim) {
    return 1.0f / sqrtf((float)head_dim);
}

void q35_softmax(float *dst, const float *src, size_t n) {
    float mx, sum = 0.0f;
    size_t i;
    if (!dst || !src || n == 0) return;
    mx = src[0];
    for (i = 1; i < n; ++i) if (src[i] > mx) mx = src[i];
    for (i = 0; i < n; ++i) {
        dst[i] = expf(src[i] - mx);
        sum += dst[i];
    }
    for (i = 0; i < n; ++i) dst[i] /= sum;
}

int q35_attn_decode_q8(float *out, const float *q, const uint8_t *kcache,
                       const uint8_t *vcache, size_t seq_len,
                       size_t head_dim, float scale) {
    size_t t, d;
    size_t per_token;
    float *scores;
    float *probs;
    if (!out || !q || !kcache || !vcache) return -1;
    if (head_dim == 0 || (head_dim % Q35_QK8_0) != 0) return -2;
    if (seq_len == 0) {
        for (d = 0; d < head_dim; ++d) out[d] = 0.0f;
        return 0;
    }
    per_token = (head_dim / Q35_QK8_0) * 34;
    scores = (float *)malloc(seq_len * sizeof(float));
    probs = (float *)malloc(seq_len * sizeof(float));
    if (!scores || !probs) { free(scores); free(probs); return -1; }
    for (t = 0; t < seq_len; ++t)
        scores[t] = q35_q8_0_dot(q, kcache + t * per_token, head_dim) * scale;
    q35_softmax(probs, scores, seq_len);
    for (d = 0; d < head_dim; ++d) {
        float acc = 0.0f;
        size_t blk_off = (d / Q35_QK8_0) * 34;
        size_t within = d % Q35_QK8_0;
        for (t = 0; t < seq_len; ++t) {
            const uint8_t *blk = vcache + t * per_token + blk_off;
            float vd = q35_h2f(rd16(blk));
            const int8_t *qs = (const int8_t *)(blk + 2);
            float vdeq = qs[within] * vd;
            acc += probs[t] * vdeq;
        }
        out[d] = acc;
    }
    free(scores);
    free(probs);
    return 0;
}

/* ---- Hadamard attention rotation ------------------------------------------ */
int q35_hadamard_chunk_k(size_t head_dim) {
    size_t c;
    if (head_dim == 0 || (head_dim % 64) != 0) return 0;
    c = 64;
    while ((head_dim % (2 * c)) == 0) c *= 2;
    return (int)c;
}

int q35_hadamard_chunk_v(size_t head_dim) {
    if (head_dim == 0 || (head_dim % 64) != 0) return 0;
    return 64;
}

int q35_hadamard_apply(float *x, size_t head_dim, size_t chunk) {
    float s;
    size_t base, len, i, j;
    if (!x) return -1;
    if (chunk == 0) return 0; /* rotation disabled: no-op */
    if ((chunk & (chunk - 1)) != 0) return -1;
    if ((head_dim % chunk) != 0) return -1;
    s = 1.0f / sqrtf((float)chunk);
    for (base = 0; base < head_dim; base += chunk) {
        float *a = x + base;
        for (len = 1; len < chunk; len <<= 1) {
            for (i = 0; i < chunk; i += 2 * len) {
                for (j = 0; j < len; ++j) {
                    float u = a[i + j];
                    float v = a[i + j + len];
                    a[i + j] = u + v;
                    a[i + j + len] = u - v;
                }
            }
        }
        for (i = 0; i < chunk; ++i) a[i] *= s;
    }
    return 0;
}

int q35_attn_decode_q8_rot(float *out, const float *q_rot,
                           const uint8_t *kcache_rot,
                           const uint8_t *vcache_rot, size_t seq_len,
                           size_t head_dim, float scale) {
    int rc = q35_attn_decode_q8(out, q_rot, kcache_rot, vcache_rot, seq_len,
                                head_dim, scale);
    int chunk_v;
    if (rc != 0) return rc;
    chunk_v = q35_hadamard_chunk_v(head_dim);
    if (chunk_v > 0) {
        if (q35_hadamard_apply(out, head_dim, (size_t)chunk_v) != 0) return -1;
    }
    return 0;
}
