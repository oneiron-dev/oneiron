// SPDX-License-Identifier: Apache-2.0
// Step 3b baseline A: sealed v24 register-page order. Each tail gets
// disjoint work; no KV staging or barriers inside the page traversal.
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
inline float neon_rcp(float y) {
    float r = as_type<float>(0x7EF311C3u - as_type<uint>(y));
    float e = fma(-y, r, 1.0f); r = fma(r, e, r);
    e = fma(-y, r, 1.0f); r = fma(r, e, r);
    e = fma(-y, r, 1.0f); r = fma(r, e, r);
    return r;
}
inline float neon_sigmoid(float x) {
    float t = -x;
    if (t > 80.0f) t = 80.0f;
    return neon_rcp(1.0f + neon_exp(t));
}
inline float neon_bfly(float v) {
    v = v + simd_shuffle_xor(v, ushort(16));
    v = v + simd_shuffle_xor(v, ushort(8));
    v = v + simd_shuffle_xor(v, ushort(4));
    v = v + simd_shuffle_xor(v, ushort(2));
    v = v + simd_shuffle_xor(v, ushort(1));
    return v;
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
// Transpose each SG stripe: one 32-bank row per vector component.
template <uint D>
inline NeonVec neon_tg_read(threadgroup const float *p, uint lane) {
    NeonVec x = neon_zero();
    x.a = p[0u * 32u + lane];
    x.b = p[1u * 32u + lane];
    if (D >= 128u) {
        x.c = p[2u * 32u + lane];
        x.d = p[3u * 32u + lane];
    }
    if (D == 256u) {
        x.e = p[4u * 32u + lane];
        x.f = p[5u * 32u + lane];
        x.g = p[6u * 32u + lane];
        x.h = p[7u * 32u + lane];
    }
    return x;
}
template <uint D>
inline void neon_tg_write(threadgroup float *p, uint lane, NeonVec x) {
    p[0u * 32u + lane] = x.a;
    p[1u * 32u + lane] = x.b;
    if (D >= 128u) {
        p[2u * 32u + lane] = x.c;
        p[3u * 32u + lane] = x.d;
    }
    if (D == 256u) {
        p[4u * 32u + lane] = x.e;
        p[5u * 32u + lane] = x.f;
        p[6u * 32u + lane] = x.g;
        p[7u * 32u + lane] = x.h;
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

// H is the compile-time head count (1, 2, 4). The heads share both cache
// reads. Named fields let the compiler drop the unused heads and DPL suffix.
#define NEON_HEADS(F) F(0u,x) F(1u,y) F(2u,z) F(3u,w)
struct NeonQuad { float x, y, z, w; };
struct NeonQueries { NeonVec x, y, z, w; };
struct NeonTotals { NeonAcc x, y, z, w; };

template <uint D, uint MODE>
inline NeonVec neon_row(device const uchar *cache, ulong row, uint d0, uint r,
                        uint cached) {
    if (r < cached) return neon_cached<D, MODE>(cache, row + r, d0);
    return neon_zero();
}

template <uint D, uint MODE, uint H>
inline NeonQuad neon_dots(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                          uint lane, uint r, uint cached) {
    NeonVec v = neon_row<D, MODE>(kc, row, lane * (D / 32u), r, cached);
    NeonQuad a = {0.0f, 0.0f, 0.0f, 0.0f};
#define HDOT(I,F) if (I < H) a.F = neon_dot<D>(qv.F, v);
    NEON_HEADS(HDOT)
#undef HDOT
    return a;
}

// Butterfly reduce-scatter. At each level each lane keeps one row and
// exchanges the other with the xor partner. Pairwise order 16,8,4,2,1
// is unchanged. The first four levels place the bits of r in lane 4..1.
// 16 shuffles per query/page instead of 16*5. Lane bit 0 is a replica.
inline uint neon_reverse(uint x) {
    return ((x & 1u) << 4u) | ((x & 2u) << 2u) | (x & 4u) | ((x & 8u) >> 2u);
}
inline float neon_merge(float a, float b, uint lane, ushort bit) {
    bool hi = (lane & bit) != 0u;
    float send = hi ? a : b;
    return (hi ? b : a) + simd_shuffle_xor(send, bit);
}
template <uint H>
inline NeonQuad neon_exchange(NeonQuad a, NeonQuad b, uint lane, ushort bit) {
    NeonQuad c = {0.0f, 0.0f, 0.0f, 0.0f};
#define MERGE(I,F) if (I < H) c.F = neon_merge(a.F, b.F, lane, bit);
    NEON_HEADS(MERGE)
#undef MERGE
    return c;
}

// Each level retains only the left result while evaluating the right subtree.
template <uint D, uint MODE, uint H>
inline NeonQuad neon_fold2_cached(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                                  uint lane, uint r, uint cached) {
    NeonQuad a = neon_dots<D, MODE, H>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_dots<D, MODE, H>(qv, kc, row, lane, r + 1u, cached);
    return neon_exchange<H>(a, b, lane, ushort(16));
}
template <uint D, uint MODE, uint H>
inline NeonQuad neon_fold4_cached(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                                  uint lane, uint r, uint cached) {
    NeonQuad a = neon_fold2_cached<D, MODE, H>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_fold2_cached<D, MODE, H>(qv, kc, row, lane, r + 2u, cached);
    return neon_exchange<H>(a, b, lane, ushort(8));
}
template <uint D, uint MODE, uint H>
inline NeonQuad neon_fold8_cached(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                                  uint lane, uint r, uint cached) {
    NeonQuad a = neon_fold4_cached<D, MODE, H>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_fold4_cached<D, MODE, H>(qv, kc, row, lane, r + 4u, cached);
    return neon_exchange<H>(a, b, lane, ushort(4));
}
template <uint D, uint MODE, uint H>
inline NeonQuad neon_fold16_cached(thread const NeonQueries &qv, device const uchar *kc, ulong row,
                                  uint lane, uint r, uint cached) {
    NeonQuad a = neon_fold8_cached<D, MODE, H>(qv, kc, row, lane, r, cached);
    NeonQuad b = neon_fold8_cached<D, MODE, H>(qv, kc, row, lane, r + 8u, cached);
    return neon_exchange<H>(a, b, lane, ushort(2));
}
inline float neon_finish_dot(float a) { return a + simd_shuffle_xor(a, ushort(1)); }

// One scale of the previous numerator and denominator per page. Each
// lane computes exp for its own token; broadcasts feed the ordered V pass.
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

// Only the last page can need zero padding. The register-page V path is
// device-resident (not a TG tile); preserve v24's compact decode loop.
template <uint D, uint MODE, uint H, bool FULL>
inline void neon_stream(thread const NeonQueries &qv, thread NeonTotals &a,
                        device const uchar *kc, device const uchar *vc,
                        constant NeonScoreParams &p, ulong row, uint lane) {
    const uint d0 = lane * (D / 32u), cached = FULL ? 16u : (p.prefix_len & 15u);
    NeonQuad dots = neon_fold16_cached<D, MODE, H>(qv, kc, row, lane, 0u, cached);
    bool valid = FULL || (neon_reverse(lane >> 1u) >> 1u) < cached;
    NeonQuad weights;
#define PAGE(I,F) if (I < H) weights.F = neon_page<D>(a.F, neon_finish_dot(dots.F), p.scale, valid);
    NEON_HEADS(PAGE)
#undef PAGE
#ifndef NEON_MSL_CPU_SIM
#pragma clang loop unroll(disable)
#endif
    for (uint r = 0u; r < 16u; ++r) {
        NeonVec v = neon_row<D, MODE>(vc, row, d0, r, cached);
        const ushort src = ushort(neon_reverse(r));
#define AXPY(I,F) if (I < H) neon_axpy<D>(a.F.o, simd_shuffle(weights.F, src), v);
        NEON_HEADS(AXPY)
#undef AXPY
    }
}

// One head at a time. Only SG 0 reads the transposed stripes. First
// multiply and subsequent FMAs are ordered even when some SGs are empty.
template <uint D>
inline void neon_combine(NeonAcc a, uint sg, uint lane, ulong i,
                         threadgroup float *stage, threadgroup float *tg_m, threadgroup float *tg_s,
                         device float *pm, device float *pl, device float *pacc) {
    neon_tg_write<D>(stage + sg * D, lane, a.o);
    if (lane == 0u) { tg_m[sg] = a.m; tg_s[sg] = a.s; }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (sg == 0u) {
        float M = tg_m[0];
        for (uint g = 1u; g < 8u; ++g) if (tg_m[g] > M) M = tg_m[g];
        float f = tg_m[0] == -INFINITY ? 0.0f : neon_exp(tg_m[0] - M);
        float s = tg_s[0] * f;
        NeonVec o = neon_tg_read<D>(stage, lane);
        neon_scale<D>(o, f);
        for (uint g = 1u; g < 8u; ++g) {
            f = tg_m[g] == -INFINITY ? 0.0f : neon_exp(tg_m[g] - M);
            s = fma(tg_s[g], f, s);
            neon_axpy<D>(o, f, neon_tg_read<D>(stage + g * D, lane));
        }
        if (lane == 0u) { pm[i] = M; pl[i] = s; }
        neon_write<D>(pacc + i * D + lane * (D / 32u), o);
    }
}

template <uint D, uint MODE, uint H>
inline void neon_regpage(device const float *q, device const uchar *kc, device const uchar *vc,
                         device const uint *pt, device float *pm, device float *pl, device float *pacc,
                         constant NeonScoreParams &p, uint tgx, uint lane, uint sg,
                         threadgroup float *stage, threadgroup float *tg_m, threadgroup float *tg_s) {
    const uint hp = tgx / p.S, sp = tgx % p.S, h0 = (hp * H) % p.Hq, kvh = h0 / (p.Hq / p.Hkv);
    const uint npg = (p.prefix_len + 15u) >> 4u, pps = (npg + p.S - 1u) / p.S;
    const uint pg0 = sp * pps, stop = pg0 + pps, endpg = stop < npg ? stop : npg;
    NeonQueries qv;
    NeonTotals a;
#define INIT(I,F) if (I < H) {                                                                    \
        qv.F = neon_read<D>(q + (ulong(hp) * H + I) * D + lane * (D / 32u)); a.F = neon_empty(); \
    }
    NEON_HEADS(INIT)
#undef INIT
    const uint tail = p.prefix_len >> 4u, prefix_end = endpg < tail ? endpg : tail;
    for (uint pg = pg0 + sg; pg < prefix_end; pg += 8u) {
        ulong row = (ulong(pt[pg]) * p.Hkv + kvh) * 16u;
        neon_stream<D, MODE, H, true>(qv, a, kc, vc, p, row, lane);
    }
    if (tail >= pg0 && tail < endpg && ((tail - pg0) & 7u) == sg) {
        ulong row = (ulong(pt[tail]) * p.Hkv + kvh) * 16u;
        neon_stream<D, MODE, H, false>(qv, a, kc, vc, p, row, lane);
    }
#define SEND(I,F) if (I < H) {                                                          \
        ulong i = (ulong(hp) * H + I) * p.S + sp;                                      \
        neon_combine<D>(a.F, sg, lane, i, stage, tg_m, tg_s, pm, pl, pacc);              \
        if (I + 1u < H) threadgroup_barrier(mem_flags::mem_threadgroup);                \
    }
    NEON_HEADS(SEND)
#undef SEND
}
#undef NEON_HEADS

#define NEON_PREFIX_ARGS                                                           \
    device const float *q [[buffer(0)]], device const uchar *kc [[buffer(1)]],     \
    device const uchar *vc [[buffer(2)]], device const uint *pt [[buffer(3)]],     \
    device float *pm [[buffer(4)]], device float *pl [[buffer(5)]],                \
    device float *pacc [[buffer(6)]], constant NeonScoreParams &p [[buffer(7)]],   \
    uint3 tgp [[threadgroup_position_in_grid]], uint lane [[thread_index_in_simdgroup]], \
    uint sg [[simdgroup_index_in_threadgroup]]
#define NEON_PREFIX_KERNEL(name, D, MODE, H)                                       \
    kernel void name(NEON_PREFIX_ARGS) {                                            \
        NEON_TG float stage[8u * D]; NEON_TG float tg_m[8]; NEON_TG float tg_s[8];   \
        neon_regpage<D, MODE, H>(q,kc,vc,pt,pm,pl,pacc,p,tgp.x,lane,sg,stage,tg_m,tg_s); \
    }
NEON_PREFIX_KERNEL(neon_score_prefix_d64_fp16_w1_h1, 64u, 0u, 1u)
NEON_PREFIX_KERNEL(neon_score_prefix_d64_fp16_w1_h2, 64u, 0u, 2u)
NEON_PREFIX_KERNEL(neon_score_prefix_d64_fp16_w1_h4, 64u, 0u, 4u)
NEON_PREFIX_KERNEL(neon_score_prefix_d64_q8_w1_h1, 64u, 1u, 1u)
NEON_PREFIX_KERNEL(neon_score_prefix_d64_q8_w1_h2, 64u, 1u, 2u)
NEON_PREFIX_KERNEL(neon_score_prefix_d64_q8_w1_h4, 64u, 1u, 4u)
NEON_PREFIX_KERNEL(neon_score_prefix_d128_fp16_w1_h1, 128u, 0u, 1u)
NEON_PREFIX_KERNEL(neon_score_prefix_d128_fp16_w1_h2, 128u, 0u, 2u)
NEON_PREFIX_KERNEL(neon_score_prefix_d128_fp16_w1_h4, 128u, 0u, 4u)
NEON_PREFIX_KERNEL(neon_score_prefix_d128_q8_w1_h1, 128u, 1u, 1u)
NEON_PREFIX_KERNEL(neon_score_prefix_d128_q8_w1_h2, 128u, 1u, 2u)
NEON_PREFIX_KERNEL(neon_score_prefix_d128_q8_w1_h4, 128u, 1u, 4u)
NEON_PREFIX_KERNEL(neon_score_prefix_d256_fp16_w1_h1, 256u, 0u, 1u)
NEON_PREFIX_KERNEL(neon_score_prefix_d256_fp16_w1_h2, 256u, 0u, 2u)
NEON_PREFIX_KERNEL(neon_score_prefix_d256_fp16_w1_h4, 256u, 0u, 4u)
NEON_PREFIX_KERNEL(neon_score_prefix_d256_q8_w1_h1, 256u, 1u, 1u)
NEON_PREFIX_KERNEL(neon_score_prefix_d256_q8_w1_h2, 256u, 1u, 2u)
NEON_PREFIX_KERNEL(neon_score_prefix_d256_q8_w1_h4, 256u, 1u, 4u)

#undef NEON_PREFIX_KERNEL
#undef NEON_PREFIX_ARGS

// Stage 2: one TG per independent readout row. The only cross-split
// parallel reduction is max. Both weighted sums visit s = 0..S-1 in order.
template <uint D>
inline void step3b_reduce_and_tail(device const float *pm, device const float *pl,
                                   device const float *pacc, device const float *q,
                                   device const float *gate, device const float *tail_k,
                                   device const float *tail_v, device const uint *tail_offset,
                                   device const uint *tail_len, device float *out,
                                   constant NeonScoreParams &p, uint row, uint tid,
                                   threadgroup float *weights, threadgroup float *tail_acc,
                                   threadgroup float *merge) {
    const uint r = row / p.Hq, h = row % p.Hq, kvh = h / (p.Hq / p.Hkv);
    const ulong base = ulong(row) * p.S;
    float m_pre = -INFINITY;
    if (tid < 128u) {
        for (uint s = tid & 31u; s < p.S; s += 32u) {
            float x = pm[base + s];
            if (x > m_pre) m_pre = x;
        }
        for (uint b = 16u; b != 0u; b >>= 1u) {
            float x = simd_shuffle_xor(m_pre, ushort(b));
            if (x > m_pre) m_pre = x;
        }
        if (tid < p.S) {
            float x = pm[base + tid];
            weights[tid] = x == -INFINITY ? 0.0f : neon_exp(x - m_pre);
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float acc_pre = 0.0f;
    if (tid < D) {
        acc_pre = pacc[base * D + tid] * weights[0];
        for (uint s = 1u; s < p.S; ++s)
            acc_pre = fma(pacc[(base + s) * D + tid], weights[s], acc_pre);
    }
    if (tid < 32u) {
        float l_pre = pl[base] * weights[0];
        for (uint s = 1u; s < p.S; ++s) l_pre = fma(pl[base + s], weights[s], l_pre);
        // SG 0: unquantized private tail. Identical v21 lane ownership,
        // dot chain, butterfly and online-update order for every K.
        const uint d0 = tid * (D / 32u);
        NeonVec qr = neon_read<D>(q + ulong(row) * D + d0);
        NeonAcc a = neon_empty();
        for (uint t = 0u; t < tail_len[r]; ++t) {
            ulong i = ((ulong(tail_offset[r]) + t) * p.Hkv + kvh) * D + d0;
            float sc = neon_bfly(neon_dot<D>(qr, neon_read<D>(tail_k + i))) * p.scale;
            float pv;
            if (sc > a.m) {
                float c = neon_exp(a.m - sc);
                a.m = sc;
                a.s = a.s * c;
                neon_scale<D>(a.o, c);
                pv = 1.0f;
            } else {
                pv = neon_exp(sc - a.m);
            }
            a.s = a.s + pv;
            neon_axpy<D>(a.o, pv, neon_read<D>(tail_v + i));
        }
        tail_acc[d0] = a.o.a; tail_acc[d0 + 1u] = a.o.b;
        if (D >= 128u) { tail_acc[d0 + 2u] = a.o.c; tail_acc[d0 + 3u] = a.o.d; }
        if (D == 256u) {
            tail_acc[d0 + 4u] = a.o.e; tail_acc[d0 + 5u] = a.o.f;
            tail_acc[d0 + 6u] = a.o.g; tail_acc[d0 + 7u] = a.o.h;
        }
        if (tid == 0u) {
            const float M = m_pre > a.m ? m_pre : a.m;
            const float fp = m_pre == -INFINITY ? 0.0f : neon_exp(m_pre - M);
            const float ft = a.m == -INFINITY ? 0.0f : neon_exp(a.m - M);
            float denom = fma(a.s, ft, l_pre * fp);
            merge[0] = fp; merge[1] = ft;
            merge[2] = denom == 0.0f ? 0.0f : neon_rcp(denom);
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < D) {
        ulong i = ulong(row) * D + tid;
        float y = fma(tail_acc[tid], merge[1], acc_pre * merge[0]) * merge[2];
        if (p.use_gate != 0u) y = y * neon_sigmoid(gate[i]);
        out[i] = y;
    }
}

#define NEON_REDUCE_ARGS                                                                \
    device const float *pm [[buffer(0)]], device const float *pl [[buffer(1)]],         \
    device const float *pacc [[buffer(2)]], device const float *q [[buffer(3)]],        \
    device const float *gate [[buffer(4)]], device const float *tail_k [[buffer(5)]],   \
    device const float *tail_v [[buffer(6)]], device const uint *tail_offset [[buffer(7)]], \
    device const uint *tail_len [[buffer(8)]], device float *out [[buffer(9)]],         \
    constant NeonScoreParams &p [[buffer(10)]], uint3 tgp [[threadgroup_position_in_grid]], \
    uint tid [[thread_index_in_threadgroup]]
#define NEON_REDUCE_KERNEL(name, D)                                                       \
    kernel void name(NEON_REDUCE_ARGS) {                                                   \
        NEON_TG float weights[128]; NEON_TG float tail_acc[D]; NEON_TG float merge[3];     \
        step3b_reduce_and_tail<D>(pm,pl,pacc,q,gate,tail_k,tail_v,tail_offset,tail_len,    \
                                  out,p,tgp.x,tid,weights,tail_acc,merge);                 \
    }
NEON_REDUCE_KERNEL(neon_score_tail_reduce_d64, 64u)
NEON_REDUCE_KERNEL(neon_score_tail_reduce_d128, 128u)
NEON_REDUCE_KERNEL(neon_score_tail_reduce_d256, 256u)
#undef NEON_REDUCE_KERNEL
#undef NEON_REDUCE_ARGS
