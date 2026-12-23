// SPDX-License-Identifier: Apache-2.0
// Step 3b K=1 fast path in exact grouped sequential-page order.
// One SIMD group owns one split (zero TG staging, zero barriers, zero SG combine),
// processing 4 query heads per KV head directly in registers. Produces bit-exact
// memcmp==0 outputs with step3b_grouped_16k.metal and nm3b_score_grouped_oracle.
#ifndef NEON_MSL_CPU_SIM
#include <metal_stdlib>
using namespace metal;
#define NEON_TG threadgroup
// no a*b+c contraction: every fused op in this file is an explicit fma()
#pragma clang fp contract(off)
#endif

struct NeonScoreParams {
    uint K, Hq, Hkv, D;
    uint prefix_len, S, kv_mode, use_gate;
    uint chunk_w, dispatch_order;
    float scale;
};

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

// DPL=2/4/8. Explicit scalar fields, no dynamically addressed thread arrays.
struct NeonVec { float a, b, c, d, e, f, g, h; };
struct NeonAcc { float m, s; NeonVec o; };
inline NeonVec neon_zero() {
    NeonVec x = {0.0f,0.0f,0.0f,0.0f,0.0f,0.0f,0.0f,0.0f};
    return x;
}
inline NeonAcc neon_empty() {
    NeonAcc a = {-INFINITY, 0.0f, neon_zero()};
    return a;
}
template <uint D, uint MODE>
inline NeonVec neon_cached(device const uchar *cache, ulong row, uint d0) {
    NeonVec x = neon_zero();
    if (MODE == 0u) {
        device const ushort *u = (device const ushort *)cache + row * D + d0;
        if (D == 64u) {
            ushort2 v = *((device const ushort2 *)u);
            x.a = neon_h2f(v.x); x.b = neon_h2f(v.y);
        } else {
            ushort4 v = *((device const ushort4 *)u);
            x.a = neon_h2f(v.x); x.b = neon_h2f(v.y); x.c = neon_h2f(v.z); x.d = neon_h2f(v.w);
            if (D == 256u) {
                ushort4 w = *((device const ushort4 *)(u + 4));
                x.e = neon_h2f(w.x); x.f = neon_h2f(w.y); x.g = neon_h2f(w.z); x.h = neon_h2f(w.w);
            }
        }
    } else {
        // 34-byte q8 blocks are only 2-aligned: scalar ushort loads (2 bytes
        // each) plus exact int8_t sign decode; never a 4-byte vector load here.
        device const uchar *blk = cache + (row * (D / 32u) + d0 / 32u) * 34u;
        float dh = neon_h2f(*((device const ushort *)blk));
        device const ushort *w = (device const ushort *)(blk + 2u + (d0 & 31u));
        if (D == 64u) {
            ushort v = w[0];
            x.a = dh * float(as_type<int8_t>(uchar(v & 0xffu)));
            x.b = dh * float(as_type<int8_t>(uchar(v >> 8u)));
        } else {
            ushort v0 = w[0];
            ushort v1 = w[1];
            x.a = dh * float(as_type<int8_t>(uchar(v0 & 0xffu)));
            x.b = dh * float(as_type<int8_t>(uchar(v0 >> 8u)));
            x.c = dh * float(as_type<int8_t>(uchar(v1 & 0xffu)));
            x.d = dh * float(as_type<int8_t>(uchar(v1 >> 8u)));
            if (D == 256u) {
                ushort v2 = w[2];
                ushort v3 = w[3];
                x.e = dh * float(as_type<int8_t>(uchar(v2 & 0xffu)));
                x.f = dh * float(as_type<int8_t>(uchar(v2 >> 8u)));
                x.g = dh * float(as_type<int8_t>(uchar(v3 & 0xffu)));
                x.h = dh * float(as_type<int8_t>(uchar(v3 >> 8u)));
            }
        }
    }
    return x;
}
template <uint D>
inline NeonVec neon_read(device const float *p) {
    NeonVec x = neon_zero();
    x.a = p[0];
    x.b = p[1];
    if (D >= 128u) {
        x.c = p[2];
        x.d = p[3];
    }
    if (D == 256u) {
        x.e = p[4];
        x.f = p[5];
        x.g = p[6];
        x.h = p[7];
    }
    return x;
}
template <uint D>
inline void neon_write(device float *p, NeonVec x) {
    p[0] = x.a;
    p[1] = x.b;
    if (D >= 128u) {
        p[2] = x.c;
        p[3] = x.d;
    }
    if (D == 256u) {
        p[4] = x.e;
        p[5] = x.f;
        p[6] = x.g;
        p[7] = x.h;
    }
}
template <uint D>
inline float neon_dot(NeonVec q, NeonVec k) {
    float a = q.a * k.a;
    a = fma(q.b, k.b, a);
    if (D >= 128u) {
        a = fma(q.c, k.c, a);
        a = fma(q.d, k.d, a);
    }
    if (D == 256u) {
        a = fma(q.e, k.e, a);
        a = fma(q.f, k.f, a);
        a = fma(q.g, k.g, a);
        a = fma(q.h, k.h, a);
    }
    return a;
}
template <uint D>
inline void neon_scale(thread NeonVec &x, float a) {
    x.a = x.a * a;
    x.b = x.b * a;
    if (D >= 128u) {
        x.c = x.c * a;
        x.d = x.d * a;
    }
    if (D == 256u) {
        x.e = x.e * a;
        x.f = x.f * a;
        x.g = x.g * a;
        x.h = x.h * a;
    }
}
template <uint D>
inline void neon_axpy(thread NeonVec &x, float a, NeonVec v) {
    x.a = fma(a, v.a, x.a);
    x.b = fma(a, v.b, x.b);
    if (D >= 128u) {
        x.c = fma(a, v.c, x.c);
        x.d = fma(a, v.d, x.d);
    }
    if (D == 256u) {
        x.e = fma(a, v.e, x.e);
        x.f = fma(a, v.f, x.f);
        x.g = fma(a, v.g, x.g);
        x.h = fma(a, v.h, x.h);
    }
}

#define NEON_HEADS(F) F(0u,x) F(1u,y) F(2u,z) F(3u,w)
struct NeonQuad { float x, y, z, w; };
struct NeonQueries { NeonVec x, y, z, w; };
struct NeonTotals { NeonAcc x, y, z, w; };

template <uint D, uint MODE>
inline NeonVec neon_row(device const uchar *cache, ulong row, uint d0, uint r, uint cached) {
    if (r < cached) return neon_cached<D, MODE>(cache, row + r, d0);
    return neon_zero();
}
template <uint D, uint MODE>
inline NeonQuad neon_dots(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                          uint lane, uint r, uint cached) {
    NeonVec v = neon_row<D, MODE>(kc, row, lane * (D / 32u), r, cached);
    NeonQuad a = {neon_dot<D>(qv.x, v), neon_dot<D>(qv.y, v),
                  neon_dot<D>(qv.z, v), neon_dot<D>(qv.w, v)};
    return a;
}
inline uint neon_reverse(uint x) {
    return ((x & 1u) << 4u) | ((x & 2u) << 2u) | (x & 4u) | ((x & 8u) >> 2u);
}
inline float neon_merge(float a, float b, uint lane, ushort bit) {
    bool hi = (lane & bit) != 0u;
    float send = hi ? a : b;
    return (hi ? b : a) + simd_shuffle_xor(send, bit);
}
inline NeonQuad neon_exchange(NeonQuad a, NeonQuad b, uint lane, ushort bit) {
    NeonQuad c;
    c.x = neon_merge(a.x, b.x, lane, bit);
    c.y = neon_merge(a.y, b.y, lane, bit);
    c.z = neon_merge(a.z, b.z, lane, bit);
    c.w = neon_merge(a.w, b.w, lane, bit);
    return c;
}
template <uint D, uint MODE>
inline NeonQuad neon_fold2(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                           uint lane, uint r, uint cached) {
    NeonQuad a = neon_dots<D, MODE>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_dots<D, MODE>(qv, kc, row, lane, r + 1u, cached);
    return neon_exchange(a, b, lane, ushort(16));
}
template <uint D, uint MODE>
inline NeonQuad neon_fold4(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                           uint lane, uint r, uint cached) {
    NeonQuad a = neon_fold2<D, MODE>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_fold2<D, MODE>(qv, kc, row, lane, r + 2u, cached);
    return neon_exchange(a, b, lane, ushort(8));
}
template <uint D, uint MODE>
inline NeonQuad neon_fold8(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                           uint lane, uint r, uint cached) {
    NeonQuad a = neon_fold4<D, MODE>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_fold4<D, MODE>(qv, kc, row, lane, r + 4u, cached);
    return neon_exchange(a, b, lane, ushort(4));
}
template <uint D, uint MODE>
inline NeonQuad neon_fold16(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                            uint lane, uint r, uint cached) {
    NeonQuad a = neon_fold8<D, MODE>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_fold8<D, MODE>(qv, kc, row, lane, r + 8u, cached);
    return neon_exchange(a, b, lane, ushort(2));
}
inline float neon_finish_dot(float a) { return a + simd_shuffle_xor(a, ushort(1)); }

template <uint D>
inline float neon_page(thread NeonAcc &a, float dotval, float scale, bool valid) {
    float sc = valid ? dotval * scale + 0.0f : -INFINITY;
    float m = sc;
    for (uint bit = 16u; bit >= 2u; bit >>= 1u) {
        float other = simd_shuffle_xor(m, ushort(bit));
        if (other > m) m = other;
    }
    if (a.m > m) m = a.m;
    float alpha = a.m == -INFINITY ? 0.0f : neon_exp(a.m - m);
    float pv = sc == -INFINITY ? 0.0f : neon_exp(sc - m);
    float sum = pv;
    sum += simd_shuffle_xor(sum, ushort(16));
    sum += simd_shuffle_xor(sum, ushort(8));
    sum += simd_shuffle_xor(sum, ushort(4));
    sum += simd_shuffle_xor(sum, ushort(2));
    a.m = m;
    a.s = a.s * alpha + sum;
    neon_scale<D>(a.o, alpha);
    return pv;
}

// Device-resident V stream (identical to v24_w1_regpage / step3b_w1_serial).
template <uint D, uint MODE, bool FULL>
inline void neon_stream_k1(thread const NeonQueries &qv, thread NeonTotals &a,
                           device const uchar *kc, device const uchar *vc,
                           constant NeonScoreParams &p, ulong row, uint lane) {
    const uint d0 = lane * (D / 32u), cached = FULL ? 16u : (p.prefix_len & 15u);
    NeonQuad dots = neon_fold16<D, MODE>(qv, kc, row, lane, 0u, cached);
    bool valid = FULL || (neon_reverse(lane >> 1u) >> 1u) < cached;
    NeonQuad weights;
#define PAGE(I,F) weights.F = neon_page<D>(a.F, neon_finish_dot(dots.F), p.scale, valid);
    NEON_HEADS(PAGE)
#undef PAGE
#ifndef NEON_MSL_CPU_SIM
#pragma clang loop unroll(disable)
#endif
    for (uint r = 0u; r < 16u; ++r) {
        NeonVec v = neon_row<D, MODE>(vc, row, d0, r, cached);
        const ushort src = ushort(neon_reverse(r));
#define AXPY(I,F) neon_axpy<D>(a.F.o, simd_shuffle(weights.F, src), v);
        NEON_HEADS(AXPY)
#undef AXPY
    }
}

// 128 threads/TG = 4 independent SIMD groups, one split per SG, sequential page order.
// Zero threadgroup memory and zero barriers: early return on sp >= p.S is deadlock-free.
template <uint D, uint MODE>
inline void neon_grouped_k1(device const float *q, device const uchar *kc, device const uchar *vc,
                            device const uint *pt, device float *pm, device float *pl, device float *pacc,
                            constant NeonScoreParams &p, uint tgx, uint lane, uint sg) {
    const uint s_groups = (p.S + 3u) >> 2u;
    const uint kvh = tgx / s_groups;
    const uint sp = (tgx % s_groups) * 4u + sg;
    if (kvh >= p.Hkv || sp >= p.S) return;
    const uint G = p.Hq / p.Hkv;
    const uint h1 = (kvh + 1u) * G;
    const uint npg = (p.prefix_len + 15u) >> 4u, pps = (npg + p.S - 1u) / p.S;
    const uint first = sp * pps, stop = first + pps, endpg = stop < npg ? stop : npg;
    const uint full = p.prefix_len >> 4u, prefix_full_end = endpg < full ? endpg : full;
    for (uint h0 = kvh * G; h0 < h1; h0 += 4u) {
        NeonQueries qv;
        NeonTotals a;
#define INIT(I,F)                                                                                \
        bool active##F = (h0 + I) < h1;                                                          \
        qv.F = active##F ? neon_read<D>(q + ulong(h0 + I) * D + lane * (D / 32u)) : neon_zero(); \
        a.F = neon_empty();
        NEON_HEADS(INIT)
#undef INIT
        uint pg = first;
        for (; pg < prefix_full_end; ++pg) {
            ulong row = (ulong(pt[pg]) * p.Hkv + kvh) * 16u;
            neon_stream_k1<D, MODE, true>(qv, a, kc, vc, p, row, lane);
        }
        if (pg < endpg) {
            ulong row = (ulong(pt[pg]) * p.Hkv + kvh) * 16u;
            neon_stream_k1<D, MODE, false>(qv, a, kc, vc, p, row, lane);
        }
#define PUBLISH(I,F) if (active##F) {                                                            \
            ulong i = ulong(h0 + I) * p.S + sp;                                                  \
            if (lane == 0u) { pm[i] = a.F.m; pl[i] = a.F.s; }                                    \
            neon_write<D>(pacc + i * D + lane * (D / 32u), a.F.o);                               \
        }
        NEON_HEADS(PUBLISH)
#undef PUBLISH
    }
}
#undef NEON_HEADS

#define NEON_K1_ARGS                                                                \
    device const float *q [[buffer(0)]], device const uchar *kc [[buffer(1)]],      \
    device const uchar *vc [[buffer(2)]], device const uint *pt [[buffer(3)]],      \
    device float *pm [[buffer(4)]], device float *pl [[buffer(5)]],                 \
    device float *pacc [[buffer(6)]], constant NeonScoreParams &p [[buffer(7)]],    \
    uint3 tgp [[threadgroup_position_in_grid]], uint lane [[thread_index_in_simdgroup]], \
    uint sg [[simdgroup_index_in_threadgroup]]
#define NEON_K1_KERNEL(name, D, MODE)                                               \
    kernel void name(NEON_K1_ARGS) {                                                \
        neon_grouped_k1<D, MODE>(q, kc, vc, pt, pm, pl, pacc, p, tgp.x, lane, sg);  \
    }
NEON_K1_KERNEL(neon_score_prefix_d64_fp16_k1_regpage, 64u, 0u)
NEON_K1_KERNEL(neon_score_prefix_d64_q8_k1_regpage, 64u, 1u)
NEON_K1_KERNEL(neon_score_prefix_d128_fp16_k1_regpage, 128u, 0u)
NEON_K1_KERNEL(neon_score_prefix_d128_q8_k1_regpage, 128u, 1u)
NEON_K1_KERNEL(neon_score_prefix_d256_fp16_k1_regpage, 256u, 0u)
NEON_K1_KERNEL(neon_score_prefix_d256_q8_k1_regpage, 256u, 1u)
#undef NEON_K1_KERNEL
#undef NEON_K1_ARGS
