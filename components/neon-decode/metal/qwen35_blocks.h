// SPDX-License-Identifier: Apache-2.0
// Shared by the offline Metal compiler and the C11 oracle test, which
// compares this index-based reader with the independent row unpacker.
#ifndef NEON_QWEN35_BLOCKS_H
#define NEON_QWEN35_BLOCKS_H
#ifdef __METAL_VERSION__
#define QG_BYTES device const uchar *
static inline float q_load_half(QG_BYTES p) {
    return float(*reinterpret_cast<device const half *>(p));
}
static inline float q_load_float(QG_BYTES p) {
    return *reinterpret_cast<device const float *>(p);
}
static inline float q_load_bf(QG_BYTES p) {
    return as_type<float>(uint(*reinterpret_cast<device const ushort *>(p)) << 16);
}
#else
#include "qwen35_oracle.h"
#include <string.h>
typedef unsigned int uint;
#define QG_BYTES const uint8_t *
static inline float q_load_half(QG_BYTES p) {
    return q35_h2f((uint16_t)(p[0] | (p[1] << 8)));
}
static inline float q_load_float(QG_BYTES p) {
    float f; memcpy(&f, p, 4); return f;
}
static inline float q_load_bf(QG_BYTES p) {
    return q35_bf162f((uint16_t)(p[0] | (p[1] << 8)));
}
#endif
static inline int q_i8(uint b) { return b < 128u ? (int)b : (int)b - 256; }

// One 6-bit scale/min pair for 32 consecutive K-quants. The upper
// four pairs borrow two high bits each from the lower four pairs.
static inline uint q_scale_min(QG_BYTES b, uint j) {
    QG_BYTES s = b + 4;
    uint sc = j < 4 ? s[j] & 63u : (s[j+4] & 15u) | ((s[j-4] >> 6) << 4);
    uint mn = j < 4 ? s[j+4] & 63u : ((uint)s[j+4] >> 4) | ((uint)(s[j] >> 6) << 4);
    return sc | (mn << 8);
}
static inline float q_k45_value(QG_BYTES b, uint j, uint code, float d, float dm) {
    uint pair = q_scale_min(b, j);
    return (d * (float)(pair & 255u)) * (float)code - dm * (float)(pair >> 8);
}
static inline float q_k6_value(QG_BYTES b, uint band, uint lane, uint code, float d) {
    int sc = q_i8(b[192 + 2*band + (lane >> 4)]);
    return (d * (float)sc) * (float)((int)code - 32);
}
static inline float q_read_elem(QG_BYTES w, uint kind, uint idx) {
    if (kind == 0u) return q_load_float(w + idx*4u);
    if (kind == 1u) return q_load_half(w + idx*2u);
    if (kind == 30u) return q_load_bf(w + idx*2u);
    uint lane = idx & 31u;
    if (kind == 8u) {
        QG_BYTES b = w + (idx >> 5)*34u;
        return q_load_half(b) * (float)q_i8(b[2+lane]);
    }
    uint band = (idx >> 5) & 7u;
    if (kind == 14u) {
        QG_BYTES b = w + (idx >> 8)*210u;
        uint lo = b[64*(band >> 2) + 32*(band & 1u) + lane];
        uint hi = b[128 + 32*(band >> 2) + lane];
        uint code = ((lo >> (2*(band & 2u))) & 15u) | (((hi >> (2*(band & 3u))) & 3u) << 4);
        return q_k6_value(b, band, lane, code, q_load_half(b+208));
    }
    const uint extra = kind == 13u ? 32u : 0u;
    QG_BYTES b = w + (idx >> 8)*(144u + extra);
    uint code = (b[16 + extra + 32*(band >> 1) + lane] >> (4*(band & 1u))) & 15u;
    if (extra) code |= ((b[16+lane] >> band) & 1u) << 4;
    return q_k45_value(b, band, code, q_load_half(b), q_load_half(b+2));
}

// The prediction is a reduction of *decayed* rows. Only this scalar
// epilogue is common to serial C and the 32-lane GPU implementation.
static inline float q_gdn_delta(float v, float prediction, float beta) {
    return (v - prediction) * beta;
}
static inline float q_gdn_update(float decayed, float delta, float k) {
    return decayed + delta * k;
}
// Metal staging boundaries. Keep the independent GGML CPU reader above
// unmodified: it deliberately has *no* binary16 divide on Q4_K high nibbles.
#ifdef __METAL_VERSION__
static inline float q_half_round(float x) { return float(half(x)); }
#define QG_EXP precise::exp
#define QG_LOG precise::log
#define QG_SQRT sqrt
#define QG_ROUND round
#else
#include <math.h>
static inline float q_half_round(float x) { return q35_h2f(q35_f2h(x)); }
#define QG_EXP expf
#define QG_LOG logf
#define QG_SQRT sqrtf
#define QG_ROUND roundf
#endif

// Only Metal get_rows and matrix dequantization, NOT the packed dot.
// Odd bands use codes still in bits 4..7. dequantize.h divides the
// corresponding d by 16.h for Q4_K, but by 16.f for Q5_K.
static inline float q_stage_d(float d, uint kind, uint band, uint wide_d) {
    if (!(band & 1u)) return d;
    if (kind != 12u || wide_d) return d / 16.0f;
#ifdef __METAL_VERSION__
    return float(half(d) / half(16.0f));
#else
    return q_half_round(d / 16.0f);
#endif
}
static inline float q_stage_elem(QG_BYTES w, uint kind, uint i, uint wide_d) {
    if (kind == 14u) {
        // Metal subtracts 32*dl after the product (positive zero on
        // cancellation); CPU's signed-zero variant is kept in q_read_elem.
        float val = q_read_elem(w, kind, i);
        return val == 0.f ? 0.f : val;
    }
    if (kind != 12u || (i & 32u) == 0u || wide_d) return q_read_elem(w, kind, i);
    QG_BYTES b = w + (i >> 8)*144u;
    uint j = (i >> 5) & 7u;
    uint v = b[16 + (j >> 1)*32 + (i & 31u)] & 240u;
    return q_k45_value(b, j, v, q_stage_d(q_load_half(b), kind, j, wide_d), q_load_half(b+2));
}

// One lane expands 16 values of a single sub-block. All quantized
// GEMM inputs have row widths divisible by 32. The first index is
// 16-aligned; headers and nibble planes do not change within the run.
#ifdef __METAL_VERSION__
#define QG_LOCAL thread
#define QG_UNROLL _Pragma("clang loop unroll(full)")
#else
#define QG_LOCAL
#define QG_UNROLL
#endif
static inline void q_unpack16(QG_BYTES w, uint kind, uint i, uint wide_d, QG_LOCAL float *v) {
    uint band = (i >> 5) & 7u, lane = i & 31u;
    if (kind == 12u || kind == 13u) {
        uint extra = kind == 13u ? 32u : 0u;
        QG_BYTES b = w + (i >> 8)*(144u + extra);
        QG_BYTES q = b + 16 + extra + 32*(band >> 1) + lane;
        float d = q_stage_d(q_load_half(b), kind, band, wide_d), dm = q_load_half(b+2);
        uint pair = q_scale_min(b, band);
        float dl = d*(float)(pair & 255u), ml = dm*(float)(pair >> 8);
        uint shift = (band & 1u)*4;
        QG_UNROLL
        for (uint j = 0; j < 16; ++j) {
            uint code = q[j] & (15u << shift);
            if (extra) code |= ((b[16+lane+j] >> band) & 1u) << (4+shift);
            v[j] = dl*(float)code - ml;
        }
    } else if (kind == 14u) {
        QG_BYTES b = w + (i >> 8)*210u;
        QG_BYTES lo = b + 64*(band >> 2) + 32*(band & 1u) + lane;
        QG_BYTES hi = b + 128 + 32*(band >> 2) + lane;
        float dl = q_load_half(b+208)*(float)q_i8(b[192 + 2*band + (lane >> 4)]);
        QG_UNROLL
        for (uint j = 0; j < 16; ++j) {
            uint code = ((lo[j] >> (2*(band & 2u))) & 15u) | (((hi[j] >> (2*(band & 3u))) & 3u) << 4);
            v[j] = dl*(float)code - dl*32.0f;
        }
    } else { // Q8_0
        QG_BYTES b = w + (i >> 5)*34u;
        float d = q_load_half(b);
        QG_UNROLL
        for (uint j = 0; j < 16; ++j) v[j] = d * (float)q_i8(b[2+lane+j]);
    }
}
// Factored decode dots. Keep a separate path from matrix dequantization:
// the per-block scale and minimum multiply sums, not individual elements.
#ifdef __METAL_VERSION__
#define QG_INPUT device const float *
#else
#define QG_INPUT const float *
#endif
static inline float q_mv45(QG_BYTES w, QG_INPUT x, uint cols, uint lane, uint five) {
    uint block = five ? lane % 4 : lane / 8;
    uint slice = five ? lane / 4 : lane % 8;
    uint first = 2*(slice >> 2), off = 8*(slice & 3u);
    float sum = 0.f;
    for (; block < cols/256; block += 4) {
        QG_BYTES b = w + block*(five ? 176u : 144u);
        float codes = 0.f, mins = 0.f;
        QG_UNROLL
        for (uint j = 0; j < 4; ++j) {
            uint band = first + (j & 1u) + 4*(j >> 1);
            QG_INPUT xp = x + 256*block + 32*band + off;
            QG_BYTES q = b + (five ? 48u : 16u) + 32*(band >> 1) + off;
            uint pair = q_scale_min(b, band);
            uint mask = j & 1u ? 240u : 15u;
            float sx = 0.f, a = 0.f, h = 0.f;
            QG_UNROLL
            for (uint i = 0; i < 8; ++i) {
                sx += xp[i];
                if (five) {
                    a += xp[i]*(float)(q[i] & mask);
                    h += (b[16+off+i] & (1u << band)) ? xp[i] : 0.f;
                } else if (i & 1u) {
                    h += xp[i]*(float)((q[i] & mask) << 8);
                } else {
                    a += xp[i]*(float)(q[i] & mask);
                }
            }
            float sc = (float)(pair & 255u), inv = j & 1u ? 0.0625f : 1.f;
            codes += five ? (a*inv + h*16.f)*sc : (a + h/256.f)*sc*inv;
            mins += sx*(float)(pair >> 8);
        }
        sum += q_load_half(b)*codes - q_load_half(b+2)*mins;
    }
    return sum;
}
static inline float q_mv6(QG_BYTES w, QG_INPUT x, uint cols, uint lane) {
    uint side = lane >> 4, off = 4*((lane >> 1) & 7u);
    float sum = 0.f;
    for (uint block = lane & 1u; block < cols/256; block += 2) {
        QG_BYTES b = w + block*210;
        float inner = 0.f;
        QG_UNROLL
        for (uint j = 0; j < 4; ++j) {
            uint band = 4*side + j;
            float a = 0.f;
            QG_UNROLL
            for (uint i = 0; i < 4; ++i) {
                uint lo = b[64*side + 32*(j & 1u) + off+i];
                uint hi = b[128 + 32*side + off+i];
                uint v = ((lo >> (2*(j & 2u))) & 15u) | (((hi >> (2*j)) & 3u) << 4);
                a += x[256*block + 32*band + off+i]*(float)((int)v-32);
            }
            inner += a*(float)q_i8(b[192 + 2*band + (off >> 4)]);
        }
        sum += q_load_half(b+208)*inner;
    }
    return sum;
}
static inline float q_mv8(QG_BYTES w, QG_INPUT x, uint cols, uint tid) {
    float sum = 0.f;
    uint off = (tid & 3u)*8;
    for (uint block = tid/4; block < cols/32; block += 32) {
        QG_BYTES b = w + block*34;
        float a = 0.f;
        QG_UNROLL
        for (uint i = 0; i < 8; ++i) a += x[32*block+off+i]*(float)q_i8(b[2+off+i]);
        sum += a*q_load_half(b);
    }
    return sum;
}
#undef QG_INPUT
#undef QG_LOCAL
#undef QG_UNROLL

static inline float q_softplus(float x) {
    if (x > 20.0f) return x;
    float e = QG_EXP(x);
    if (e < 2.5e-38f) return e;
    if (e > 1.0f) return QG_LOG(1.0f + e);
    // log(1+e) = 2 atanh(e/(2+e)); b13468 stops at the y^13 term.
    float y = e / (2.0f + e), z = y*y;
    float p = 1.0f/13.0f;
    p = p*z + 1.0f/11.0f;
    p = p*z + 1.0f/9.0f;
    p = p*z + 1.0f/7.0f;
    p = p*z + 1.0f/5.0f;
    p = p*z + 1.0f/3.0f;
    return (2.0f*y) * (p*z + 1.0f);
}
static inline float q_rms_scale(float sum, uint n, float eps) {
    return 1.0f / QG_SQRT(sum/(float)n + eps);
}
static inline float q_fwht_lane(float v, float peer, uint high) {
    // b13468's shuffle butterfly computes the difference first.
    return (peer-v) + (high ? 0.0f : 2.0f)*v;
}
static inline float q_kv_scale(float amax) {
#ifdef __METAL_VERSION__
#pragma METAL fp math_mode(safe)
#endif
    return amax / 127.0f;
}
static inline int q_kv_code(float x, float d) {
#ifdef __METAL_VERSION__
#pragma METAL fp math_mode(safe)
#endif
    float inv = d == 0.0f ? 0.0f : 1.0f/d;
    return (int)QG_ROUND(x*inv);
}
#undef QG_EXP
#undef QG_LOG
#undef QG_SQRT
#undef QG_ROUND
#undef QG_BYTES
#endif
