/* SPDX-License-Identifier: Apache-2.0
 * Dedicated C11 bit-test for metal/qwen35_cpu_oracle.c.
 * Exact (bitwise) checks: every quant dequant layout, Q8_0 quantize anchors,
 * GDN state arithmetic (decay supplied as float), conv1d window order,
 * RMS/L2/gated-norm operation order, MRoPE + Hadamard rotation pairing.
 * Tolerance checks (<=1e-6 rel): libm transcendentals only.
 * Build & run:
 *   cc -std=c11 -Wall -Wextra -Werror -pedantic -O2 -ffp-contract=off \
 *      -Iout/pkg/metal out/pkg/metal/qwen35_cpu_oracle.c \
 *      out/pkg/metal/qwen35_oracle_test.c -lm -o /tmp/q35_oracle_test
 *   /tmp/q35_oracle_test
 */
#include "qwen35_oracle.h"
#include "qwen35_blocks.h"

#include <math.h>
#include <stdio.h>
#include <string.h>

static int g_checks = 0;
static int g_fails = 0;

#define CHECK(cond) do { \
    g_checks++; \
    if (!(cond)) { g_fails++; printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); } \
} while (0)

static uint32_t f2u(float f) { uint32_t u; memcpy(&u, &f, 4); return u; }
static int bits_eq(float a, float b) { return f2u(a) == f2u(b); }
static int closef(float a, float b, float tol) {
    float d = fabsf(a - b);
    float m = fabsf(b);
    return d <= tol * (1.0f + m);
}
static void wr16(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)v; p[1] = (uint8_t)(v >> 8);
}
static uint16_t rd16(const uint8_t *p) {
    return (uint16_t)(p[0] | ((unsigned)p[1] << 8));
}

/* Inverse of ggml get_scale_min_k4, written from the quantizer pack loop. */
static void pack_k4_scales(uint8_t scales[12], const uint8_t sc[8],
                           const uint8_t mn[8]) {
    int j;
    memset(scales, 0, 12);
    for (j = 0; j < 8; ++j) {
        if (j < 4) {
            scales[j] = sc[j];
            scales[j + 4] = mn[j];
        } else {
            scales[j + 4] = (uint8_t)((sc[j] & 0xfu) | ((mn[j] & 0xfu) << 4));
            scales[j - 4] = (uint8_t)(scales[j - 4] | ((sc[j] >> 4) << 6));
            scales[j] = (uint8_t)(scales[j] | ((mn[j] >> 4) << 6));
        }
    }
}

static void test_f16(void) {
    int h;
    CHECK(bits_eq(q35_h2f(0x0000), 0.0f));
    CHECK(f2u(q35_h2f(0x8000)) == 0x80000000u); /* -0.0 */
    CHECK(bits_eq(q35_h2f(0x3c00), 1.0f));
    CHECK(bits_eq(q35_h2f(0xc000), -2.0f));
    CHECK(bits_eq(q35_h2f(0x7bff), 65504.0f));
    CHECK(isinf(q35_h2f(0x7c00)) && q35_h2f(0x7c00) > 0);
    CHECK(isinf(q35_h2f(0xfc00)) && q35_h2f(0xfc00) < 0);
    CHECK(isnan(q35_h2f(0x7e00)));
    CHECK(bits_eq(q35_h2f(0x0001), 5.9604644775390625e-08f)); /* 2^-24 */
    CHECK(bits_eq(q35_h2f(0x03ff), 1023.0f * 5.9604644775390625e-08f));
    /* Exhaustive: h2f then f2h is identity except NaN payloads, which
     * normalize to 0x7e00 preserving sign. */
    for (h = 0; h < 65536; ++h) {
        uint16_t hh = (uint16_t)h;
        uint16_t back = q35_f2h(q35_h2f(hh));
        unsigned e = (unsigned)(hh >> 10) & 31u;
        unsigned m = hh & 0x3ffu;
        if (e == 31u && m != 0u) {
            g_checks++;
            if (back != (uint16_t)((hh & 0x8000u) | 0x7e00u)) {
                g_fails++; printf("FAIL nan roundtrip %04x -> %04x\n", hh, back);
            }
        } else {
            g_checks++;
            if (back != hh) {
                g_fails++; printf("FAIL f16 roundtrip %04x -> %04x\n", hh, back);
            }
        }
    }
    CHECK(q35_f2h(1.0f) == 0x3c00);
    CHECK(q35_f2h(-2.0f) == 0xc000);
    CHECK(q35_f2h(0.0f) == 0x0000);
    CHECK(q35_f2h(-0.0f) == 0x8000);
    CHECK(q35_f2h(65504.0f) == 0x7bff);
    CHECK(q35_f2h(1e30f) == 0x7c00);
    CHECK(q35_f2h(-1e30f) == 0xfc00);
    CHECK(q35_f2h(NAN) == 0x7e00);
    /* RNE ties at 1.0 (ulp 2^-10): 1+2^-11 ties to even 0x3c00;
     * 1+3*2^-11 ties between 0x3c01/0x3c02 -> even 0x3c02. */
    CHECK(q35_f2h(1.0f + 0x1p-11f) == 0x3c00);
    CHECK(q35_f2h(1.0f + 3.0f * 0x1p-11f) == 0x3c02);
    /* Subnormal ties (step 2^-24): 2^-25 -> 0 (even), 3*2^-25 -> 2. */
    CHECK(q35_f2h(0x1p-25f) == 0x0000);
    CHECK(q35_f2h(3.0f * 0x1p-25f) == 0x0002);
    CHECK(q35_f2h(0x1p-24f) == 0x0001);
}

static void test_bf16(void) {
    CHECK(bits_eq(q35_bf162f(0x3f80), 1.0f));
    CHECK(bits_eq(q35_bf162f(0xc000), -2.0f));
    CHECK(bits_eq(q35_bf162f(0x0000), 0.0f));
    CHECK(q35_f2bf16(1.0f) == 0x3f80);
    CHECK(q35_f2bf16(-2.0f) == 0xc000);
    CHECK(q35_f2bf16(0.1f) == 0x3dcd); /* 0x3dcccccd rounds up */
    CHECK(q35_f2bf16(0.0f) == 0x0000);
    CHECK(q35_f2bf16(-0.0f) == 0x8000);
}

static void test_row_bytes_and_errors(void) {
    float dst[256];
    uint8_t buf[512];
    memset(buf, 0, sizeof(buf));
    CHECK(q35_row_bytes(Q35_KIND_F32, 5) == 20);
    CHECK(q35_row_bytes(Q35_KIND_F16, 5) == 10);
    CHECK(q35_row_bytes(Q35_KIND_BF16, 5) == 10);
    CHECK(q35_row_bytes(Q35_KIND_Q8_0, 32) == 34);
    CHECK(q35_row_bytes(Q35_KIND_Q8_0, 64) == 68);
    CHECK(q35_row_bytes(Q35_KIND_Q4_K, 256) == 144);
    CHECK(q35_row_bytes(Q35_KIND_Q5_K, 256) == 176);
    CHECK(q35_row_bytes(Q35_KIND_Q6_K, 256) == 210);
    CHECK(q35_row_bytes(Q35_KIND_Q4_K, 512) == 288);
    CHECK(q35_row_bytes(Q35_KIND_F32, 0) == 0);
    CHECK(q35_row_bytes(2, 32) == -1);          /* Q4_0 unsupported */
    CHECK(q35_row_bytes(99, 32) == -1);
    CHECK(q35_row_bytes(Q35_KIND_Q4_K, 255) == -1);
    CHECK(q35_row_bytes(Q35_KIND_Q8_0, 31) == -1);
    CHECK(q35_row_bytes(Q35_KIND_Q6_K, 128) == -1);
    CHECK(q35_block_size(Q35_KIND_Q4_K) == 256);
    CHECK(q35_block_bytes(Q35_KIND_Q6_K) == 210);
    CHECK(q35_block_bytes(7) == 0);
    /* dequant error paths */
    CHECK(q35_dequant(Q35_KIND_Q8_0, buf, 33, dst, 32) != 0); /* short src */
    CHECK(q35_dequant(Q35_KIND_Q8_0, buf, 35, dst, 32) != 0); /* long src  */
    CHECK(q35_dequant(Q35_KIND_Q8_0, buf, 34, NULL, 32) != 0);
    CHECK(q35_dequant(2, buf, 16, dst, 32) != 0);              /* kind      */
    CHECK(q35_dequant(Q35_KIND_Q4_K, buf, 144, dst, 255) != 0);/* misalign  */
    CHECK(q35_dequant(Q35_KIND_Q8_0, buf, 34, dst, 32) == 0);
    CHECK(q35_dequant(Q35_KIND_F32, buf, 0, dst, 0) == 0);
}

static void test_plain_dequant(void) {
    float src3[3] = {1.5f, -2.25f, 0.0f};
    float dst[3];
    uint8_t enc[6];
    int i;
    CHECK(q35_dequant(Q35_KIND_F32, (const uint8_t *)src3, 12, dst, 3) == 0);
    CHECK(bits_eq(dst[0], 1.5f) && bits_eq(dst[1], -2.25f) && bits_eq(dst[2], 0.0f));
    wr16(enc + 0, 0x3c00); wr16(enc + 2, 0xc000); wr16(enc + 4, 0x3800);
    CHECK(q35_dequant(Q35_KIND_F16, enc, 6, dst, 3) == 0);
    CHECK(bits_eq(dst[0], 1.0f) && bits_eq(dst[1], -2.0f) && bits_eq(dst[2], 0.5f));
    wr16(enc + 0, 0x3f80); wr16(enc + 2, 0xc000); wr16(enc + 4, 0x3f00);
    CHECK(q35_dequant(Q35_KIND_BF16, enc, 6, dst, 3) == 0);
    CHECK(bits_eq(dst[0], 1.0f) && bits_eq(dst[1], -2.0f) && bits_eq(dst[2], 0.5f));
    for (i = 0; i < 3; ++i) CHECK(dst[i] == dst[i]);
}

static void test_q8_0(void) {
    uint8_t blk[34];
    float dst[32];
    float x[32];
    int i;
    /* Hand block: d=0.5 (f16 0x3800), qs = i-16 -> dst = (i-16)*0.5 exact. */
    wr16(blk, 0x3800);
    for (i = 0; i < 32; ++i) blk[2 + i] = (uint8_t)(int8_t)(i - 16);
    CHECK(q35_dequant(Q35_KIND_Q8_0, blk, 34, dst, 32) == 0);
    for (i = 0; i < 32; ++i) CHECK(bits_eq(dst[i], (float)(i - 16) * 0.5f));
    /* Quantize anchors: values -16..15, amax=16, d=16/127, per-unit 127/16.
     * round-half-away: 16->127, 8->64 (63.5 ties away), 1->8, -1->-8. */
    for (i = 0; i < 32; ++i) x[i] = (float)(i - 16);
    memset(blk, 0, sizeof(blk));
    CHECK(q35_q8_0_quantize_row(x, blk, 32) == 0);
    CHECK(rd16(blk) == q35_f2h(16.0f / 127.0f));
    CHECK((int8_t)blk[2 + 16] == 0);     /* x=0  */
    CHECK((int8_t)blk[2 + 31] == 119);
    CHECK((int8_t)blk[2 + 0] == -127);   /* x=-16 */
    CHECK((int8_t)blk[2 + 24] == 64);    /* x=8   */
    CHECK((int8_t)blk[2 + 17] == 8);     /* x=1   */
    CHECK((int8_t)blk[2 + 15] == -8);    /* x=-1  */
    /* Zero block: scale 0, all qs 0. */
    memset(x, 0, sizeof(x));
    memset(blk, 0x5a, sizeof(blk));
    CHECK(q35_q8_0_quantize_row(x, blk, 32) == 0);
    CHECK(rd16(blk) == 0);
    for (i = 0; i < 32; ++i) CHECK(blk[2 + i] == 0);
    /* Misaligned n rejected. */
    CHECK(q35_q8_0_quantize_row(x, blk, 16) != 0);
    CHECK(q35_q8_0_dequant_row(blk, dst, 16) != 0);
    /* Dot vs dequant path (same canonical order): d=0.25, qs pattern. */
    {
        float xx[32];
        double acc = 0.0;
        float got;
        wr16(blk, 0x3400); /* 0.25 */
        for (i = 0; i < 32; ++i) {
            blk[2 + i] = (uint8_t)(int8_t)((i * 7) % 13 - 6);
            xx[i] = (float)(i % 5) - 2.0f;
            acc += (double)xx[i] * (double)((float)(int8_t)blk[2 + i] * 0.25f);
        }
        got = q35_q8_0_dot(xx, blk, 32);
        CHECK(bits_eq(got, (float)acc));
    }
}

static void test_q4_k(void) {
    uint8_t blk[144];
    float dst[256];
    uint8_t sc[8] = {1, 2, 4, 8, 16, 32, 3, 5};
    uint8_t mn[8] = {0, 0, 0, 0, 0, 0, 0, 0};
    int l, c, i;
    /* get_scale_min inverse check on distinct values. */
    {
        uint8_t scales[12];
        uint8_t sc2[8] = {63, 0, 17, 42, 63, 5, 33, 1};
        uint8_t mn2[8] = {9, 63, 2, 0, 44, 63, 7, 18};
        pack_k4_scales(scales, sc2, mn2);
        for (i = 0; i < 8; ++i) {
            uint8_t gs = 0, gm = 0;
            q35_k4_get_scale_min(scales, i, &gs, &gm);
            CHECK(gs == sc2[i]);
            CHECK(gm == mn2[i]);
        }
    }
    /* d=1, dmin=0, distinct power-of-two scales, mn=0:
     * out = sc[sub] * nibble exactly (integers). */
    memset(blk, 0, sizeof(blk));
    wr16(blk, 0x3c00);
    wr16(blk + 2, 0x0000);
    pack_k4_scales(blk + 4, sc, mn);
    for (l = 0; l < 128; ++l) blk[16 + l] = (uint8_t)(((l * 7) % 16) << 4 | (l % 16));
    CHECK(q35_dequant(Q35_KIND_Q4_K, blk, 144, dst, 256) == 0);
    for (c = 0; c < 4; ++c) {
        for (l = 0; l < 32; ++l) {
            const uint8_t *q = blk + 16 + 32 * c;
            float e_lo = (float)sc[2 * c] * (float)(q[l] & 15u);
            float e_hi = (float)sc[2 * c + 1] * (float)(q[l] >> 4);
            CHECK(bits_eq(dst[64 * c + l], e_lo));
            CHECK(bits_eq(dst[64 * c + 32 + l], e_hi));
        }
    }
    /* All-0xFF scales anchor: sc=mn=63; d=0.5, dmin=0.25 ->
     * out = 31.5*q - 15.75 exactly representable. */
    memset(blk, 0, sizeof(blk));
    wr16(blk, 0x3800);
    wr16(blk + 2, 0x3400);
    memset(blk + 4, 0xff, 12);
    for (l = 0; l < 128; ++l) blk[16 + l] = (uint8_t)(l & 0xff);
    CHECK(q35_dequant(Q35_KIND_Q4_K, blk, 144, dst, 256) == 0);
    for (c = 0; c < 4; ++c) {
        for (l = 0; l < 32; ++l) {
            const uint8_t *q = blk + 16 + 32 * c;
            CHECK(bits_eq(dst[64 * c + l], 31.5f * (float)(q[l] & 15u) - 15.75f));
            CHECK(bits_eq(dst[64 * c + 32 + l], 31.5f * (float)(q[l] >> 4) - 15.75f));
        }
    }
}

static void test_q5_k(void) {
    uint8_t blk[176];
    float dst[256];
    uint8_t sc[8] = {1, 2, 4, 8, 16, 32, 3, 5};
    uint8_t mn[8] = {1, 0, 2, 0, 3, 0, 4, 0};
    int l, c;
    memset(blk, 0, sizeof(blk));
    wr16(blk, 0x3c00);          /* d = 1 */
    wr16(blk + 2, 0x3800);      /* dmin = 0.5 */
    pack_k4_scales(blk + 4, sc, mn);
    for (l = 0; l < 32; ++l) blk[16 + l] = (uint8_t)(l * 37 + 5);
    for (l = 0; l < 128; ++l) blk[48 + l] = (uint8_t)(((l * 11) % 16) << 4 | (l % 16));
    CHECK(q35_dequant(Q35_KIND_Q5_K, blk, 176, dst, 256) == 0);
    for (c = 0; c < 4; ++c) {
        uint8_t u1 = (uint8_t)(1u << (2 * c));
        uint8_t u2 = (uint8_t)(2u << (2 * c));
        float d1 = 1.0f * (float)sc[2 * c];
        float m1 = 0.5f * (float)mn[2 * c];
        float d2 = 1.0f * (float)sc[2 * c + 1];
        float m2 = 0.5f * (float)mn[2 * c + 1];
        for (l = 0; l < 32; ++l) {
            const uint8_t *ql = blk + 48 + 32 * c;
            const uint8_t *qh = blk + 16;
            int vlo = (ql[l] & 15) + ((qh[l] & u1) ? 16 : 0);
            int vhi = (ql[l] >> 4) + ((qh[l] & u2) ? 16 : 0);
            CHECK(bits_eq(dst[64 * c + l], d1 * (float)vlo - m1));
            CHECK(bits_eq(dst[64 * c + 32 + l], d2 * (float)vhi - m2));
        }
    }
    /* Anchor: zero low nibbles + all qh bits set -> every value 16 first
     * chunk, with sc[0]=1, mn[0]=1, d=1, dmin=0.5 -> 16 - 0.5 = 15.5. */
    memset(blk + 48, 0, 128);
    memset(blk + 16, 0xff, 32);
    CHECK(q35_dequant(Q35_KIND_Q5_K, blk, 176, dst, 256) == 0);
    CHECK(bits_eq(dst[0], 15.5f));
    CHECK(bits_eq(dst[32], 1.0f * 2 * 16 - 0.0f)); /* sc[1]=2, mn[1]=0 */
}

static void test_q6_k(void) {
    uint8_t blk[210];
    float dst[256];
    int i, half, l;
    /* Spec-mapping sweep with distinct signed scales. */
    memset(blk, 0, sizeof(blk));
    wr16(blk + 208, 0x3c00); /* d = 1 */
    for (i = 0; i < 16; ++i) blk[192 + i] = (uint8_t)(int8_t)(i - 3);
    for (i = 0; i < 128; ++i) blk[i] = (uint8_t)(i * 37 + 11);
    for (i = 0; i < 64; ++i) blk[128 + i] = (uint8_t)(i * 53 + 7);
    CHECK(q35_dequant(Q35_KIND_Q6_K, blk, 210, dst, 256) == 0);
    for (half = 0; half < 2; ++half) {
        const uint8_t *ql = blk + 64 * half;
        const uint8_t *qh = blk + 128 + 32 * half;
        const int8_t *sc = (const int8_t *)(blk + 192) + 8 * half;
        float *y = dst + 128 * half;
        for (l = 0; l < 32; ++l) {
            int is = l / 16;
            int q1 = (int)((ql[l] & 15u) | (((qh[l] >> 0) & 3u) << 4)) - 32;
            int q2 = (int)((ql[l + 32] & 15u) | (((qh[l] >> 2) & 3u) << 4)) - 32;
            int q3 = (int)((ql[l] >> 4) | (((qh[l] >> 4) & 3u) << 4)) - 32;
            int q4 = (int)((ql[l + 32] >> 4) | (((qh[l] >> 6) & 3u) << 4)) - 32;
            CHECK(bits_eq(y[l], 1.0f * (float)sc[is + 0] * (float)q1));
            CHECK(bits_eq(y[l + 32], 1.0f * (float)sc[is + 2] * (float)q2));
            CHECK(bits_eq(y[l + 64], 1.0f * (float)sc[is + 4] * (float)q3));
            CHECK(bits_eq(y[l + 96], 1.0f * (float)sc[is + 6] * (float)q4));
        }
    }
    /* Anchor: ql=qh=0 -> q=-32 everywhere; d=0.5, scales=2 -> -32. */
    memset(blk, 0, sizeof(blk));
    wr16(blk + 208, 0x3800);
    for (i = 0; i < 16; ++i) blk[192 + i] = 2;
    CHECK(q35_dequant(Q35_KIND_Q6_K, blk, 210, dst, 256) == 0);
    for (i = 0; i < 256; ++i) CHECK(bits_eq(dst[i], -32.0f));
    /* Anchor: ql=qh=0xff -> q6u=63, q=31; d=0.5, scales=2 -> 31. */
    memset(blk, 0xff, sizeof(blk));
    wr16(blk + 208, 0x3800);
    for (i = 0; i < 16; ++i) blk[192 + i] = 2;
    CHECK(q35_dequant(Q35_KIND_Q6_K, blk, 210, dst, 256) == 0);
    for (i = 0; i < 256; ++i) CHECK(bits_eq(dst[i], 31.0f));
}

static void test_matvec(void) {
    uint8_t w[68];
    float x[32], out[2];
    double a0 = 0.0, a1 = 0.0;
    int i, r;
    for (i = 0; i < 32; ++i) x[i] = (float)(i % 3) - 1.0f;
    wr16(w, 0x3800);      /* row0 d=0.5 */
    wr16(w + 34, 0x3400); /* row1 d=0.25 */
    for (i = 0; i < 32; ++i) {
        w[2 + i] = (uint8_t)(int8_t)(i - 8);
        w[34 + 2 + i] = (uint8_t)(int8_t)(8 - i);
        a0 += (double)x[i] * (double)((float)(i - 8) * 0.5f);
        a1 += (double)x[i] * (double)((float)(8 - i) * 0.25f);
    }
    CHECK(q35_matvec_dequant(Q35_KIND_Q8_0, w, x, out, 2, 32) == 0);
    CHECK(bits_eq(out[0], (float)a0));
    CHECK(bits_eq(out[1], (float)a1));
    CHECK(q35_matvec_dequant(2, w, x, out, 2, 32) != 0);
    /* F32 matvec alias-free sanity. */
    {
        float wf[4] = {1, 2, 3, 4};
        float xf[4] = {1, 0, -1, 2};
        float of[1];
        CHECK(q35_matvec_dequant(Q35_KIND_F32, (const uint8_t *)wf, xf, of, 1, 4) == 0);
        CHECK(bits_eq(of[0], 6.0f));
        (void)r;
    }
}

static void test_norms(void) {
    float x[4] = {1, 2, 3, 4};
    float w[4] = {2, 1, 0.5f, 1};
    float y[4];
    float scale = 1.0f / sqrtf(7.5f);
    int i;
    q35_rmsnorm(y, x, w, 4, 0.0f);
    for (i = 0; i < 4; ++i) CHECK(bits_eq(y[i], (x[i] * scale) * w[i]));
    q35_rmsnorm(y, x, NULL, 4, 0.0f);
    for (i = 0; i < 4; ++i) CHECK(bits_eq(y[i], x[i] * scale));
    /* In-place alias. */
    q35_rmsnorm(x, x, w, 4, 0.0f);
    CHECK(bits_eq(x[0], (1.0f * scale) * 2.0f));
    /* GDN L2 norm (b13468 build_gdn_l2_norm): scale(rms_norm(x,eps/n),
     * 1/sqrtf(n)) -- two sequential multiplies, eps inside sqrt. */
    {
        float v[2] = {3, 4};
        float o[2];
        float mean = (float)((9.0 + 16.0) / 2.0);
        float s1 = 1.0f / sqrtf(mean + 0.0f);
        float s2 = 1.0f / sqrtf(2.0f);
        q35_l2norm(o, v, 2, 0.0f);
        CHECK(bits_eq(o[0], (3.0f * s1) * s2));
        CHECK(bits_eq(o[1], (4.0f * s1) * s2));
        /* Same result via the graph-named alias. */
        {
            float o2v[2];
            q35_gdn_l2norm(o2v, v, 2, 0.0f);
            CHECK(bits_eq(o2v[0], o[0]) && bits_eq(o2v[1], o[1]));
        }
        /* eps/n inside sqrt: [3,4], eps=2 -> s1=1/sqrt(12.5+1). */
        {
            float e1 = 1.0f / sqrtf(mean + 2.0f / 2.0f);
            q35_l2norm(o, v, 2, 2.0f);
            CHECK(bits_eq(o[0], (3.0f * e1) * s2));
            CHECK(bits_eq(o[1], (4.0f * e1) * s2));
        }
        /* Zero vector stays zero (finite scale1*s2 times 0). */
        v[0] = 0; v[1] = 0;
        q35_l2norm(o, v, 2, 1e-6f);
        CHECK(bits_eq(o[0], 0.0f) && bits_eq(o[1], 0.0f));
        /* Tiny vector: mean~0, s1 ~ 1/sqrt(eps/n), s2=1/sqrt(2),
         * overall ~ x/sqrt(sum+eps) = 1e-8/sqrt(1e-16+1e-6) ~ 1e-5. */
        v[0] = 1e-8f; v[1] = 0;
        q35_l2norm(o, v, 2, 1e-6f);
        CHECK(closef(o[0], 1e-5f, 1e-3f));
        /* n=1: rms_norm then scale by 1 -> sign only (eps=0). */
        {
            float one[1] = {-2.0f};
            float oo[1];
            q35_l2norm(oo, one, 1, 0.0f);
            CHECK(bits_eq(oo[0], -1.0f));
        }
        /* Result has unit norm (eps=0): 0.6^2+0.8^2=1. */
        v[0] = 3; v[1] = 4;
        q35_l2norm(o, v, 2, 0.0f);
        CHECK(closef(o[0] * o[0] + o[1] * o[1], 1.0f, 1e-6f));
    }
    /* Gated RMSNorm vs independent recompute. */
    {
        float gx[3] = {2, -1, 0.5f};
        float gz[3] = {0, 1, -2};
        float gw[3] = {1, 2, 3};
        float go[3];
        double sum = 4.0 + 1.0 + 0.25;
        float gs = 1.0f / sqrtf((float)(sum / 3.0) + 0.0f);
        q35_gated_rmsnorm(go, gx, gz, gw, 3, 0.0f);
        for (i = 0; i < 3; ++i) {
            float silu = gz[i] / (1.0f + expf(-gz[i]));
            CHECK(bits_eq(go[i], ((gx[i] * gs) * gw[i]) * silu));
        }
    }
}

static void test_math_helpers(void) {
    float xs[5] = {-3, -0.5f, 0, 0.7f, 4};
    int i;
    CHECK(bits_eq(q35_sigmoid(0.0f), 0.5f));
    CHECK(bits_eq(q35_silu(0.0f), 0.0f));
    for (i = 0; i < 5; ++i) {
        double xd = (double)xs[i];
        CHECK(closef(q35_sigmoid(xs[i]), (float)(1.0 / (1.0 + exp(-xd))), 1e-6f));
        CHECK(closef(q35_silu(xs[i]), (float)(xd / (1.0 + exp(-xd))), 1e-6f));
        CHECK(closef(q35_softplus(xs[i]), (float)log1p(exp(xd)), 1e-6f));
    }
    CHECK(bits_eq(q35_softplus(100.0f), 100.0f));
    CHECK(closef(q35_softplus(-100.0f), 0.0f, 1e-6f));
    /* SwiGLU. */
    {
        float gate[4] = {0, 1, -1, 2};
        float up[4] = {1, 2, 3, 4};
        float o[4];
        q35_swiglu(o, gate, up, 4);
        for (i = 0; i < 4; ++i) {
            float silu = gate[i] / (1.0f + expf(-gate[i]));
            CHECK(closef(o[i], silu * up[i], 1e-6f));
        }
        CHECK(bits_eq(o[0], 0.0f));
    }
    /* Argmax lowest-ID tie break. */
    {
        float a1v[4] = {1, 3, 3, 2};
        float a2v[2] = {5, 5};
        float a3v[1] = {-7};
        CHECK(q35_argmax_lowest(a1v, 4) == 1);
        CHECK(q35_argmax_lowest(a2v, 2) == 0);
        CHECK(q35_argmax_lowest(a3v, 1) == 0);
    }
    /* GDN gate helpers vs double math. */
    CHECK(closef(q35_gdn_beta(0.3f), (float)(1.0 / (1.0 + exp(-0.3))), 1e-6f));
    {
        double sp = log1p(exp(0.8 + (-1.2)));
        double expect = exp(sp * (-2.0));
        CHECK(closef(q35_gdn_decay(0.8f, -1.2f, -2.0f), (float)expect, 1e-6f));
    }
    CHECK(q35_gdn_k_head(17, 16) == 1);
    CHECK(q35_gdn_k_head(31, 16) == 15);
    CHECK(q35_gdn_k_head(0, 16) == 0);
    CHECK(bits_eq(q35_gdn_scale(256), 1.0f / 16.0f));
    CHECK(bits_eq(q35_attn_scale(256), 0.0625f));
}

static void test_conv(void) {
    enum { T = 6, C = 3, K = 4 };
    float in[T * C], wgt[C * K], out[T * C];
    float hist[(K - 1) * C];
    float stepo[C];
    int t, c, j;
    for (t = 0; t < T; ++t)
        for (c = 0; c < C; ++c)
            in[t * C + c] = (float)((t * 3 + c) % 7 - 3) * 0.5f;
    for (c = 0; c < C; ++c)
        for (j = 0; j < K; ++j)
            wgt[c * K + j] = (float)((c * 4 + j) % 5 - 2) * 0.25f;
    q35_conv1d_causal(out, in, wgt, T, C, K);
    for (t = 0; t < T; ++t) {
        for (c = 0; c < C; ++c) {
            float s = 0.0f;
            for (j = 0; j < K; ++j) {
                int64_t st = (int64_t)t - (K - 1) + j;
                float xv = st >= 0 ? in[(size_t)st * C + c] : 0.0f;
                s += xv * wgt[c * K + j];
            }
            CHECK(bits_eq(out[t * C + c], s));
        }
    }
    /* Streaming step must reproduce the batch rows token by token. */
    memset(hist, 0, sizeof(hist));
    for (t = 0; t < T; ++t) {
        q35_conv1d_step(stepo, in + t * C, hist, wgt, C, K);
        for (c = 0; c < C; ++c) CHECK(bits_eq(stepo[c], out[t * C + c]));
        memmove(hist, hist + C, (size_t)(K - 2) * C * sizeof(float));
        memcpy(hist + (K - 2) * C, in + t * C, (size_t)C * sizeof(float));
    }
}

/* Test-local GDN spec (decay-first, double dots), independent re-derivation
 * from the ggml kernel pseudocode. */
static void spec_gdn_step(float *state, const float *q, const float *k,
                          const float *v, float decay, float beta,
                          float scale, float *out, size_t dk, size_t dv) {
    size_t idx, j, i;
    for (idx = 0; idx < dk * dv; ++idx) state[idx] *= decay;
    for (j = 0; j < dv; ++j) {
        float *row = state + j * dk;
        double acc = 0.0;
        float delta;
        for (i = 0; i < dk; ++i) acc += (double)row[i] * (double)k[i];
        delta = (v[j] - (float)acc) * beta;
        for (i = 0; i < dk; ++i) row[i] += delta * k[i];
    }
    for (j = 0; j < dv; ++j) {
        double acc = 0.0;
        for (i = 0; i < dk; ++i) acc += (double)state[j * dk + i] * (double)q[i];
        out[j] = (float)acc * scale;
    }
}

static void test_gdn(void) {
    enum { DK = 4, DV = 3 };
    float state0[DV * DK] = {0.5f, -0.25f, 1.0f, 0.0f,
                               -0.5f, 0.75f, 0.125f, -1.0f,
                               0.3f, 0.3f, -0.3f, 0.6f};
    float q[DK] = {0.5f, -0.5f, 0.25f, 1.0f};
    float k[DK] = {0.25f, 0.5f, -1.0f, 0.0f};
    float v[DV] = {1.0f, -2.0f, 0.5f};
    float s1[DV * DK], s2[DV * DK], o1[DV], o2[DV];
    float decay = 0.75f, beta = 0.3f;
    float scale = 1.0f / sqrtf((float)DV);
    int t, i;
    memcpy(s1, state0, sizeof(s1));
    memcpy(s2, state0, sizeof(s2));
    q35_gdn_step(s1, q, k, v, decay, beta, scale, o1, DK, DV);
    spec_gdn_step(s2, q, k, v, decay, beta, scale, o2, DK, DV);
    for (i = 0; i < DV * DK; ++i) CHECK(bits_eq(s1[i], s2[i]));
    for (i = 0; i < DV; ++i) CHECK(bits_eq(o1[i], o2[i]));
    /* Three recurrent steps stay bit-identical to the spec recurrence. */
    for (t = 0; t < 3; ++t) {
        float qq[DK], kk[DK], vv[DV];
        float oa[DV], ob[DV];
        for (i = 0; i < DK; ++i) {
            qq[i] = q[i] * (0.5f + 0.25f * (float)(t + 1));
            kk[i] = k[i] - 0.1f * (float)t;
        }
        for (i = 0; i < DV; ++i) vv[i] = v[i] + 0.2f * (float)t;
        q35_gdn_step(s1, qq, kk, vv, decay, beta, scale, oa, DK, DV);
        spec_gdn_step(s2, qq, kk, vv, decay, beta, scale, ob, DK, DV);
        for (i = 0; i < DV; ++i) CHECK(bits_eq(oa[i], ob[i]));
    }
    for (i = 0; i < DV * DK; ++i) CHECK(bits_eq(s1[i], s2[i]));
    /* beta=0: state only decays; out = (decayed S q)*scale. */
    {
        float sz[DV * DK], so[DV];
        double acc0 = 0.0;
        float e0;
        memcpy(sz, state0, sizeof(sz));
        q35_gdn_step(sz, q, k, v, 0.5f, 0.0f, scale, so, DK, DV);
        for (i = 0; i < DK; ++i) acc0 += (double)(state0[i] * 0.5f) * (double)q[i];
        e0 = (float)acc0 * scale;
        CHECK(bits_eq(so[0], e0));
        for (i = 0; i < DV * DK; ++i) CHECK(bits_eq(sz[i], state0[i] * 0.5f));
    }
    /* from_gate wrapper consistency with decay/beta helpers. */
    {
        float sa[DV * DK], sb[DV * DK], oa[DV], ob[DV];
        memcpy(sa, state0, sizeof(sa));
        memcpy(sb, state0, sizeof(sb));
        q35_gdn_step_from_gate(sa, q, k, v, 0.4f, -0.9f, -1.5f, 0.2f, oa, DK, DV);
        spec_gdn_step(sb, q, k, v, q35_gdn_decay(0.4f, -0.9f, -1.5f),
                      q35_gdn_beta(0.2f), q35_gdn_scale(DV), ob, DK, DV);
        for (i = 0; i < DV; ++i) CHECK(bits_eq(oa[i], ob[i]));
        for (i = 0; i < DV * DK; ++i) CHECK(bits_eq(sa[i], sb[i]));
    }
}

static void test_rope(void) {
    /* Text NEOX: head=16, n_dims=8, base=1e4, pos=2. */
    {
        float x[16], y[16], e[16];
        float ts = powf(10000.0f, -2.0f / 8.0f);
        float th = 2.0f;
        int i, p;
        for (i = 0; i < 16; ++i) x[i] = (float)i - 4.0f;
        CHECK(q35_rope_neox_text(y, x, 2, 8, 16, 10000.0f) == 0);
        for (p = 0; p < 4; ++p) {
            float cs = cosf(th), sn = sinf(th);
            e[p] = x[p] * cs - x[p + 4] * sn;
            e[p + 4] = x[p] * sn + x[p + 4] * cs;
            th *= ts;
        }
        for (i = 8; i < 16; ++i) e[i] = x[i];
        for (i = 0; i < 16; ++i) CHECK(bits_eq(y[i], e[i]));
    }
    /* Distinct MRoPE axes: sections=[1,1,1,1] pairs, pos=[10,20,30,40]. */
    {
        float x[8] = {1, 2, 3, 4, 5, 6, 7, 8};
        float y[8], e[8];
        int32_t pos[4] = {10, 20, 30, 40};
        int secs[4] = {1, 1, 1, 1};
        float ts = powf(10000.0f, -2.0f / 8.0f);
        float comp[4] = {10.0f, 20.0f * ts, 30.0f * ts * ts, 40.0f * ts * ts * ts};
        int p;
        /* Component thetas were advanced once per earlier pair (all four
         * components multiply every iteration in ggml) -- comp[] above. */
        CHECK(q35_mrope_neox(y, x, pos, secs, 8, 8, 10000.0f) == 0);
        for (p = 0; p < 4; ++p) {
            float cs = cosf(comp[p]), sn = sinf(comp[p]);
            e[p] = x[p] * cs - x[p + 4] * sn;
            e[p + 4] = x[p] * sn + x[p + 4] * cs;
        }
        for (p = 0; p < 8; ++p) CHECK(closef(y[p], e[p], 1e-5f));
    }
    /* Real-file geometry: n_dims=64, head=256, sections=[11,11,10,0],
     * all axes = pos (text).  Dims >= 64 unchanged; pair 0 angle = pos. */
    {
        static float x[256], y[256];
        int32_t pos[4] = {5, 5, 5, 5};
        int secs[4] = {11, 11, 10, 0};
        int i;
        for (i = 0; i < 256; ++i) x[i] = (float)(i % 9) - 4.0f;
        CHECK(q35_mrope_neox(y, x, pos, secs, 64, 256, 10000000.0f) == 0);
        for (i = 64; i < 256; ++i) CHECK(bits_eq(y[i], x[i]));
        CHECK(closef(y[0], x[0] * cosf(5.0f) - x[32] * sinf(5.0f), 1e-5f));
        CHECK(closef(y[32], x[0] * sinf(5.0f) + x[32] * cosf(5.0f), 1e-5f));
    }
    /* Bad args. */
    {
        float x[4] = {0, 0, 0, 0}, y[4];
        int32_t pos[4] = {0, 0, 0, 0};
        int secs[4] = {1, 0, 0, 0};
        CHECK(q35_mrope_neox(y, x, pos, secs, 3, 4, 10000.0f) != 0);
        CHECK(q35_mrope_neox(y, x, pos, secs, 8, 4, 10000.0f) != 0);
    }
}

static void test_softmax_and_attn(void) {
    float s[3] = {1, 2, 3};
    float p[3];
    float mx = 3.0f;
    float e1 = expf(1 - mx), e2 = expf(2 - mx), e3 = expf(3 - mx);
    float tot = e1 + e2 + e3;
    CHECK(closef((q35_softmax(p, s, 3), p[0]), e1 / tot, 1e-6f));
    CHECK(closef(p[1], e2 / tot, 1e-6f));
    CHECK(closef(p[2], e3 / tot, 1e-6f));
    {
        float big[2] = {1000, 1001};
        float pb[2];
        q35_softmax(pb, big, 2);
        CHECK(closef(pb[0] + pb[1], 1.0f, 1e-6f));
        CHECK(pb[1] > pb[0]);
    }
    /* Q8 KV attention vs dequantized spec, seq_len=3 and causal prefix 2. */
    {
        enum { HD = 32, SEQ = 3 };
        float qv[HD], kf[SEQ][HD], vf[SEQ][HD];
        uint8_t kc[SEQ * 34], vc[SEQ * 34];
        float out[HD];
        float scale = 1.0f / sqrtf((float)HD);
        int t, d;
        for (d = 0; d < HD; ++d) qv[d] = (float)(d % 5) - 2.0f;
        for (t = 0; t < SEQ; ++t) {
            for (d = 0; d < HD; ++d) {
                kf[t][d] = (float)((t * 7 + d * 3) % 11 - 5) * 0.4f;
                vf[t][d] = (float)((t * 5 + d) % 7 - 3) * 0.6f;
            }
            CHECK(q35_q8_0_quantize_row(kf[t], kc + t * 34, HD) == 0);
            CHECK(q35_q8_0_quantize_row(vf[t], vc + t * 34, HD) == 0);
        }
        CHECK(q35_attn_decode_q8(out, qv, kc, vc, SEQ, HD, scale) == 0);
        /* Expected from dequantized tensors (independent path). */
        {
            float kk[SEQ][HD], vv[SEQ][HD], sc[SEQ], pr[SEQ];
            float m2 = -1e30f, sum = 0.0f;
            for (t = 0; t < SEQ; ++t) {
                double acc = 0.0;
                CHECK(q35_dequant(Q35_KIND_Q8_0, kc + t * 34, 34, kk[t], HD) == 0);
                CHECK(q35_dequant(Q35_KIND_Q8_0, vc + t * 34, 34, vv[t], HD) == 0);
                for (d = 0; d < HD; ++d) acc += (double)qv[d] * (double)kk[t][d];
                sc[t] = (float)acc * scale;
                if (sc[t] > m2) m2 = sc[t];
            }
            for (t = 0; t < SEQ; ++t) { pr[t] = expf(sc[t] - m2); sum += pr[t]; }
            for (t = 0; t < SEQ; ++t) pr[t] /= sum;
            for (d = 0; d < HD; ++d) {
                float acc = 0.0f;
                for (t = 0; t < SEQ; ++t) acc += pr[t] * vv[t][d];
                CHECK(closef(out[d], acc, 1e-6f));
            }
        }
        /* Empty cache -> zeros. */
        CHECK(q35_attn_decode_q8(out, qv, kc, vc, 0, HD, scale) == 0);
        for (d = 0; d < HD; ++d) CHECK(bits_eq(out[d], 0.0f));
        CHECK(q35_attn_decode_q8(out, qv, kc, vc, SEQ, 24, scale) != 0);
    }
}

static void spec_hadamard(float *a, size_t n) {
    /* Test-local butterfly, written from the Sylvester recursion
     * [[H,H],[H,-H]] / sqrt(n) (ggml_gen_hadamard entries +-1/sqrt(n)). */
    float s = 1.0f / sqrtf((float)n);
    size_t len, i, j;
    for (len = 1; len < n; len <<= 1) {
        for (i = 0; i < n; i += 2 * len) {
            for (j = 0; j < len; ++j) {
                float u = a[i + j];
                float v = a[i + j + len];
                a[i + j] = u + v;
                a[i + j + len] = u - v;
            }
        }
    }
    for (i = 0; i < n; ++i) a[i] *= s;
}

static void test_hadamard(void) {
    /* Chunk selection (llama-kv-cache.cpp): k = largest pow2 dividing
     * head_dim (from 64 up), v = 64; both 0 unless head_dim%64==0. */
    CHECK(q35_hadamard_chunk_k(256) == 256);
    CHECK(q35_hadamard_chunk_k(128) == 128);
    CHECK(q35_hadamard_chunk_k(192) == 64);
    CHECK(q35_hadamard_chunk_k(64) == 64);
    CHECK(q35_hadamard_chunk_k(96) == 0);
    CHECK(q35_hadamard_chunk_k(32) == 0);
    CHECK(q35_hadamard_chunk_k(0) == 0);
    CHECK(q35_hadamard_chunk_v(256) == 64);
    CHECK(q35_hadamard_chunk_v(192) == 64);
    CHECK(q35_hadamard_chunk_v(64) == 64);
    CHECK(q35_hadamard_chunk_v(32) == 0);
    /* chunk=2 anchor: [3,1] -> [(3+1)/sqrt2, (3-1)/sqrt2] bitwise. */
    {
        float a[2] = {3, 1};
        float s = 1.0f / sqrtf(2.0f);
        CHECK(q35_hadamard_apply(a, 2, 2) == 0);
        CHECK(bits_eq(a[0], (3.0f + 1.0f) * s));
        CHECK(bits_eq(a[1], (3.0f - 1.0f) * s));
    }
    /* chunk=4 anchor from explicit Sylvester matrix rows:
     * H4 x / 2 for x=[1,2,3,4] = [10,-2,-4,0]/2 = [5,-1,-2,0]. */
    {
        float a[4] = {1, 2, 3, 4};
        float e[4] = {5, -1, -2, 0};
        int i;
        CHECK(q35_hadamard_apply(a, 4, 4) == 0);
        for (i = 0; i < 4; ++i) CHECK(bits_eq(a[i], e[i]));
        /* Involution on this exact-valued case (rotate again = identity). */
        CHECK(q35_hadamard_apply(a, 4, 4) == 0);
        CHECK(bits_eq(a[0], 1.0f) && bits_eq(a[1], 2.0f));
        CHECK(bits_eq(a[2], 3.0f) && bits_eq(a[3], 4.0f));
    }
    /* Basis vector under chunk=256: every entry = 1/sqrt(256) = 1/16
     * (first Sylvester column is all +1), exact in float. */
    {
        static float a[256];
        int i;
        memset(a, 0, sizeof(a));
        a[0] = 1.0f;
        CHECK(q35_hadamard_apply(a, 256, 256) == 0);
        for (i = 0; i < 256; ++i) CHECK(bits_eq(a[i], 0.0625f));
    }
    /* Chunking independence: chunk=64 over 128 dims treats blocks
     * separately (rotating the whole 128-vector in 64-chunks equals
     * rotating each half alone). */
    {
        float a[128], b[128];
        int i;
        for (i = 0; i < 128; ++i) {
            a[i] = (float)(i % 7) - 3.0f;
            b[i] = a[i];
        }
        CHECK(q35_hadamard_apply(a, 128, 64) == 0);
        spec_hadamard(b, 64);
        spec_hadamard(b + 64, 64);
        for (i = 0; i < 128; ++i) CHECK(bits_eq(a[i], b[i]));
    }
    /* Orthogonality: dot(q,k) preserved when both rotated (chunk=256),
     * energy preserved; involution holds to tolerance at n=64. */
    {
        static float q[256], k[256], q0[256], k0[256];
        double d0 = 0.0, d1 = 0.0, e0 = 0.0, e1 = 0.0;
        int i;
        for (i = 0; i < 256; ++i) {
            q[i] = (float)(i % 9) - 4.0f;
            k[i] = (float)(i % 5) - 2.0f;
        }
        memcpy(q0, q, sizeof(q));
        memcpy(k0, k, sizeof(k));
        for (i = 0; i < 256; ++i) {
            d0 += (double)q0[i] * (double)k0[i];
            e0 += (double)q0[i] * (double)q0[i];
        }
        CHECK(q35_hadamard_apply(q, 256, 256) == 0);
        CHECK(q35_hadamard_apply(k, 256, 256) == 0);
        for (i = 0; i < 256; ++i) {
            d1 += (double)q[i] * (double)k[i];
            e1 += (double)q[i] * (double)q[i];
        }
        CHECK(fabs(d1 - d0) <= 1e-3 * (1.0 + fabs(d0)));
        CHECK(fabs(e1 - e0) <= 1e-4 * (1.0 + e0));
        /* Involution at n=64 to float tolerance. */
        {
            float a[64], orig[64];
            for (i = 0; i < 64; ++i) a[i] = (float)(i % 11) - 5.0f;
            memcpy(orig, a, sizeof(a));
            CHECK(q35_hadamard_apply(a, 64, 64) == 0);
            CHECK(q35_hadamard_apply(a, 64, 64) == 0);
            for (i = 0; i < 64; ++i) CHECK(closef(a[i], orig[i], 1e-5f));
        }
    }
    /* Argument errors and disabled no-op. */
    {
        float a[4] = {1, 2, 3, 4};
        float keep[4] = {1, 2, 3, 4};
        CHECK(q35_hadamard_apply(a, 4, 0) == 0);
        CHECK(memcmp(a, keep, sizeof(a)) == 0);
        CHECK(q35_hadamard_apply(a, 4, 3) != 0);
        CHECK(q35_hadamard_apply(a, 100, 64) != 0);
        CHECK(q35_hadamard_apply(NULL, 4, 2) != 0);
    }
}

static void test_attn_rot(void) {
    /* Full llama order at head_dim=64 (chunk_k=64, chunk_v=64):
     * rotate Q (post-RoPE) and K/V, quantize Q8_0, decode, rotate the
     * output back before the gate.  Expected via the dequantized spec. */
    enum { HD = 64, SEQ = 3 };
    float q0[HD], kf[SEQ][HD], vf[SEQ][HD];
    float qr[HD], kr[SEQ][HD], vr[SEQ][HD];
    uint8_t kc[SEQ * 68], vc[SEQ * 68];
    float out[HD];
    float scale = 1.0f / sqrtf((float)HD);
    int t, d;
    for (d = 0; d < HD; ++d) q0[d] = (float)(d % 5) - 2.0f;
    for (t = 0; t < SEQ; ++t) {
        for (d = 0; d < HD; ++d) {
            kf[t][d] = (float)((t * 7 + d * 3) % 11 - 5) * 0.4f;
            vf[t][d] = (float)((t * 5 + d) % 7 - 3) * 0.6f;
        }
    }
    memcpy(qr, q0, sizeof(qr));
    memcpy(kr, kf, sizeof(kr));
    memcpy(vr, vf, sizeof(vr));
    CHECK(q35_hadamard_apply(qr, HD, (size_t)q35_hadamard_chunk_k(HD)) == 0);
    for (t = 0; t < SEQ; ++t) {
        CHECK(q35_hadamard_apply(kr[t], HD, (size_t)q35_hadamard_chunk_k(HD)) == 0);
        CHECK(q35_hadamard_apply(vr[t], HD, (size_t)q35_hadamard_chunk_v(HD)) == 0);
        CHECK(q35_q8_0_quantize_row(kr[t], kc + t * 68, HD) == 0);
        CHECK(q35_q8_0_quantize_row(vr[t], vc + t * 68, HD) == 0);
    }
    CHECK(q35_attn_decode_q8_rot(out, qr, kc, vc, SEQ, HD, scale) == 0);
    {
        float kk[SEQ][HD], vv[SEQ][HD], sc[SEQ], pr[SEQ], pre[HD];
        float m2 = -1e30f, sum = 0.0f;
        for (t = 0; t < SEQ; ++t) {
            double acc = 0.0;
            CHECK(q35_dequant(Q35_KIND_Q8_0, kc + t * 68, 68, kk[t], HD) == 0);
            CHECK(q35_dequant(Q35_KIND_Q8_0, vc + t * 68, 68, vv[t], HD) == 0);
            for (d = 0; d < HD; ++d) acc += (double)qr[d] * (double)kk[t][d];
            sc[t] = (float)acc * scale;
            if (sc[t] > m2) m2 = sc[t];
        }
        for (t = 0; t < SEQ; ++t) { pr[t] = expf(sc[t] - m2); sum += pr[t]; }
        for (t = 0; t < SEQ; ++t) pr[t] /= sum;
        for (d = 0; d < HD; ++d) {
            float acc = 0.0f;
            for (t = 0; t < SEQ; ++t) acc += pr[t] * vv[t][d];
            pre[d] = acc;
        }
        CHECK(q35_hadamard_apply(pre, HD, (size_t)q35_hadamard_chunk_v(HD)) == 0);
        for (d = 0; d < HD; ++d) CHECK(closef(out[d], pre[d], 1e-5f));
    }
    /* head_dim=32: rotation disabled, _rot == plain decode bitwise. */
    {
        enum { H32 = 32 };
        float q32[H32], o_plain[H32], o_rot[H32];
        uint8_t kc32[34], vc32[34];
        float kf32[H32], vf32[H32];
        int i;
        for (i = 0; i < H32; ++i) {
            q32[i] = (float)(i % 3) - 1.0f;
            kf32[i] = (float)(i % 7) - 3.0f;
            vf32[i] = (float)(i % 5) - 2.0f;
        }
        CHECK(q35_q8_0_quantize_row(kf32, kc32, H32) == 0);
        CHECK(q35_q8_0_quantize_row(vf32, vc32, H32) == 0);
        CHECK(q35_attn_decode_q8(o_plain, q32, kc32, vc32, 1, H32,
                                 q35_attn_scale(H32)) == 0);
        CHECK(q35_attn_decode_q8_rot(o_rot, q32, kc32, vc32, 1, H32,
                                    q35_attn_scale(H32)) == 0);
        for (i = 0; i < H32; ++i) CHECK(bits_eq(o_rot[i], o_plain[i]));
    }
}

// Exercise the very same element addressing and scale extraction that
// xcrun compiles, including transitions across block and row boundaries.
static void test_shader_readers(void) {
    static const unsigned kinds[] = {0, 1, 30, 8, 12, 13, 14};
    uint8_t data[512 * 4];
    float out[512];
    uint32_t rng = 713;
    for (unsigned t = 0; t < sizeof(kinds)/sizeof(kinds[0]); ++t) {
        unsigned kind = kinds[t];
        size_t len = (size_t)q35_row_bytes(kind, 512);
        for (unsigned trial = 0; trial < 8; ++trial) {
            for (size_t i = 0; i < len; ++i) {
                rng = rng * 1664525u + 1013904223u;
                data[i] = (uint8_t)(rng >> 24);
            }
            if (kind == 8 || kind == 12 || kind == 13 || kind == 14) {
                for (size_t i = 0; i < len; i += (size_t)q35_block_bytes(kind)) {
                    wr16(data + i + (kind == 14 ? 208 : 0), (uint16_t)(0x2b03 + trial));
                    if (kind == 12 || kind == 13) wr16(data + i + 2, 0x3851);
                }
            }
            CHECK(q35_dequant(kind, data, len, out, 512) == 0);
            for (unsigned i = 0; i < 512; ++i)
                CHECK(bits_eq(q_read_elem(data, kind, i), out[i]));
        }
    }
    float state[4] = {1, 2, -3, 4}, q[2] = {1, -2}, k[2] = {0.5f, 0.25f};
    float v[2] = {3, 4}, y[2];
    float rows[4]; memcpy(rows, state, sizeof(rows));
    q35_gdn_step(state, q, k, v, 0.75f, 0.25f, 1.f, y, 2, 2);
    for (int j = 0; j < 2; ++j) {
        float a = rows[2*j] * 0.75f, b = rows[2*j+1] * 0.75f;
        float delta = q_gdn_delta(v[j], a*k[0] + b*k[1], 0.25f);
        CHECK(bits_eq(state[2*j], q_gdn_update(a, delta, k[0])));
        CHECK(bits_eq(state[2*j+1], q_gdn_update(b, delta, k[1])));
    }
}

int main(void) {
    test_shader_readers();
    test_f16();
    test_bf16();
    test_row_bytes_and_errors();
    test_plain_dequant();
    test_q8_0();
    test_q4_k();
    test_q5_k();
    test_q6_k();
    test_matvec();
    test_norms();
    test_math_helpers();
    test_conv();
    test_gdn();
    test_rope();
    test_softmax_and_attn();
    test_hadamard();
    test_attn_rot();
    printf("%s: %d checks, %d failures\n",
           g_fails == 0 ? "PASS" : "FAIL", g_checks, g_fails);
    return g_fails == 0 ? 0 : 1;
}
