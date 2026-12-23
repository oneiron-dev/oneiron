// SPDX-License-Identifier: Apache-2.0
// neon-decode v23_coop_bf_8k SDPA. Independent MSL 3.0 library. 256 threads = 8 x 32; bank-free 8 KiB K-then-V TG tile.
// v21 deterministic math, cache format and split ABI; S <= 128.
#ifndef NEON_MSL_CPU_SIM
#include <metal_stdlib>
using namespace metal;
#define NEON_TG threadgroup
// no a*b+c contraction: every fused op in this file is an explicit fma()
#pragma clang fp contract(off)
#endif

struct NeonSplitParams { uint L; uint Hq; uint Hkv; uint D; uint base; uint hpt; uint use_gate; uint write_only; float scale; uint S; uint kv_mode; uint pad; };

inline float neon_magic_u(uint v) { return as_type<float>(0x4B000000u | v) - 8388608.0f; }
inline float neon_fabs(float v) { return as_type<float>(as_type<uint>(v) & 0x7fffffffu); }
inline float neon_h2f(uint h) {
    uint s = (h & 0x8000u) << 16, e = (h >> 10) & 31u, m = h & 0x3ffu;
    if (e == 0u) {
        float v = neon_magic_u(m) * 5.9604644775390625e-08f;
        return as_type<float>(as_type<uint>(v) | s);
    }
    if (e == 31u) return as_type<float>(s | 0x7f800000u | (m << 13));
    return as_type<float>(s | ((e + 112u) << 23) | (m << 13));
}
inline ushort neon_f2h(float f) {
    uint x = as_type<uint>(f), s = (x >> 16) & 0x8000u, a = x & 0x7fffffffu;
    if (a >= 0x7f800000u) return ushort(s | 0x7c00u | (a > 0x7f800000u ? 0x200u : 0u));
    if (a >= 0x477ff000u) return ushort(s | 0x7c00u);
    if (a < 0x38800000u) {
        if (a < 0x33000000u) return ushort(s);
        uint e = a >> 23, m = (a & 0x7fffffu) | 0x800000u, sh = 126u - e;
        uint hm = m >> sh, rem = m & ((1u << sh) - 1u), hf = 1u << (sh - 1u);
        if (rem > hf || (rem == hf && (hm & 1u))) hm++;
        return ushort(s | hm);
    }
    a = a + 0xfffu + ((a >> 13) & 1u);
    a -= 0x38000000u;
    return ushort(s | (a >> 13));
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
// round half to even for |v| < 2^22 (two IEEE adds, no int<->float instruction)
inline float neon_rne_small(float v) { return (v + 12582912.0f) - 12582912.0f; }
inline float neon_bfly(float v) {
    v = v + simd_shuffle_xor(v, ushort(16));
    v = v + simd_shuffle_xor(v, ushort(8));
    v = v + simd_shuffle_xor(v, ushort(4));
    v = v + simd_shuffle_xor(v, ushort(2));
    v = v + simd_shuffle_xor(v, ushort(1));
    return v;
}

// q8_0 block scale: d16 = f2h(max|x| / 127), id = 1/h2f(d16) (0 for an all-zero block)
inline float neon_q8_scale(device const float *b, thread float &id, thread uint &d16) {
    float a = 0.0f;
    for (uint i = 0u; i < 32u; ++i) { float v = neon_fabs(b[i]); if (v > a) a = v; }
    d16 = uint(neon_f2h(a * 0.007874015718698502f));
    float dh = neon_h2f(d16);
    id = dh > 0.0f ? neon_rcp(dh) : 0.0f;
    return dh;
}
inline float neon_q8_code(float x, float id) {
    float r = neon_rne_small(x * id);
    if (r > 127.0f) r = 127.0f;
    if (r < -127.0f) r = -127.0f;
    return r;
}

// Only the first split of the first head tile commits. Even in that tile
// attention reads new tokens from the raw inputs, never from raced cache bytes.
template <uint D, uint MODE>
inline void neon_commit(constant NeonSplitParams &p, uint kvh, uint tid,
                        device const float *k_new, device const float *v_new,
                        device uchar *kc, device uchar *vc, device const uint *pt) {
    uint L = p.L, base = p.base, Hkv = p.Hkv;
    if (MODE == 0u) {
        device ushort *k16 = (device ushort *)kc;
        device ushort *v16 = (device ushort *)vc;
        for (uint i = tid; i < L * D; i += 256u) {
            uint j = i / D, d = i % D, t = base + j;
            ulong ix = ((ulong(pt[t >> 4]) * Hkv + kvh) * 16u + (t & 15u)) * D + d;
            ulong src = (ulong(j) * Hkv + kvh) * D + d;
            k16[ix] = neon_f2h(k_new[src]);
            v16[ix] = neon_f2h(v_new[src]);
        }
    } else {
        const uint NB = D / 32u;
        for (uint i = tid; i < 2u * L * NB; i += 256u) {
            uint kv = i / (L * NB), r = i % (L * NB), j = r / NB, b = r % NB, t = base + j;
            ulong row = (ulong(pt[t >> 4]) * Hkv + kvh) * 16u + (t & 15u);
            device uchar *blk = (kv == 0u ? kc : vc) + row * (NB * 34u) + b * 34u;
            device const float *src = (kv == 0u ? k_new : v_new) + (ulong(j) * Hkv + kvh) * D + b * 32u;
            float id; uint d16;
            neon_q8_scale(src, id, d16);
            ((device ushort *)blk)[0] = ushort(d16);
            for (uint e = 0u; e < 32u; ++e) {
                float c = neon_q8_code(src[e], id);
                blk[2u + e] = uchar((as_type<uint>(c + 12582912.0f) - 0x4B400000u) & 0xffu);
            }
        }
    }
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
inline float neon_byte(uint w, uint sh, float dh) {
    return dh * (neon_magic_u(((w >> sh) & 255u) ^ 128u) - 128.0f);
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
        // 34-byte q8 blocks are only 2-aligned! packed_uchar4 avoids misaligned
        // uint accesses or a speculative load across a concurrently written row.
        device const uchar *blk = cache + (row * (D / 32u) + d0 / 32u) * 34u;
        float dh = neon_h2f(*((device const ushort *)blk));
        device const uchar *b = blk + 2u + (d0 & 31u);
        if (D == 64u) {
            uint v = *((device const ushort *)b);
            x.a = neon_byte(v, 0u, dh); x.b = neon_byte(v, 8u, dh);
        } else {
            uint v = as_type<uint>(*((device const packed_uchar4 *)b));
            x.a = neon_byte(v, 0u, dh); x.b = neon_byte(v, 8u, dh);
            x.c = neon_byte(v,16u, dh); x.d = neon_byte(v,24u, dh);
            if (D == 256u) {
                uint w = as_type<uint>(*((device const packed_uchar4 *)(b + 4)));
                x.e = neon_byte(w, 0u, dh); x.f = neon_byte(w, 8u, dh);
                x.g = neon_byte(w,16u, dh); x.h = neon_byte(w,24u, dh);
            }
        }
    }
    return x;
}
template <uint D, uint MODE>
inline NeonVec neon_new(device const float *row, uint d0) {
    NeonVec x = neon_zero();
    float id = 0.0f, dh = 0.0f;
    if (MODE != 0u) {
        uint d16;
        dh = neon_q8_scale(row + (d0 & ~31u), id, d16);
    }
    device const float *b = row + d0;
    x.a = MODE == 0u ? neon_h2f(neon_f2h(b[0])) : dh * neon_q8_code(b[0], id);
    x.b = MODE == 0u ? neon_h2f(neon_f2h(b[1])) : dh * neon_q8_code(b[1], id);
    if (D >= 128u) {
        x.c = MODE == 0u ? neon_h2f(neon_f2h(b[2])) : dh * neon_q8_code(b[2], id);
        x.d = MODE == 0u ? neon_h2f(neon_f2h(b[3])) : dh * neon_q8_code(b[3], id);
    }
    if (D == 256u) {
        x.e = MODE == 0u ? neon_h2f(neon_f2h(b[4])) : dh * neon_q8_code(b[4], id);
        x.f = MODE == 0u ? neon_h2f(neon_f2h(b[5])) : dh * neon_q8_code(b[5], id);
        x.g = MODE == 0u ? neon_h2f(neon_f2h(b[6])) : dh * neon_q8_code(b[6], id);
        x.h = MODE == 0u ? neon_h2f(neon_f2h(b[7])) : dh * neon_q8_code(b[7], id);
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
inline NeonVec neon_tg_read(threadgroup const float *p) {
    // Bank-free transposed tile: p is r * D + lane; component c at c * 32u.
    NeonVec x = neon_zero();
    x.a = p[0u * 32u];
    x.b = p[1u * 32u];
    if (D >= 128u) {
        x.c = p[2u * 32u];
        x.d = p[3u * 32u];
    }
    if (D == 256u) {
        x.e = p[4u * 32u];
        x.f = p[5u * 32u];
        x.g = p[6u * 32u];
        x.h = p[7u * 32u];
    }
    return x;
}
template <uint D>
inline void neon_tg_write(threadgroup float *p, NeonVec x) {
    // Bank-free transposed tile: p is r * D + lane; component c at c * 32u.
    p[0u * 32u] = x.a;
    p[1u * 32u] = x.b;
    if (D >= 128u) {
        p[2u * 32u] = x.c;
        p[3u * 32u] = x.d;
    }
    if (D == 256u) {
        p[4u * 32u] = x.e;
        p[5u * 32u] = x.f;
        p[6u * 32u] = x.g;
        p[7u * 32u] = x.h;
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

inline uint neon_slot(uint hpt, uint hh, uint l) { return hpt == 4u ? hh : hh * 8u + l; }

// ----- Cooperative GQA: one 16-row load per KV head/tile/split.
// Each SG stores just four score scalars per lane, not 4x16 per lane.
struct NeonQuad { float x, y, z, w; };
struct NeonQueries { NeonVec x, y, z, w; };

template <uint D>
inline NeonQuad neon_dots(thread const NeonQueries &qv, threadgroup const float *k) {
    NeonVec v = neon_tg_read<D>(k);
    NeonQuad a = {neon_dot<D>(qv.x, v), neon_dot<D>(qv.y, v),
                  neon_dot<D>(qv.z, v), neon_dot<D>(qv.w, v)};
    return a;
}

template <uint D>
inline NeonQuad neon_dots_reg(thread const NeonQueries &qv, NeonVec v) {
    NeonQuad a = {neon_dot<D>(qv.x, v), neon_dot<D>(qv.y, v),
                  neon_dot<D>(qv.z, v), neon_dot<D>(qv.w, v)};
    return a;
}

template <uint D, uint MODE>
inline NeonVec neon_read_row(device const uchar *cache, device const float *fresh,
                             constant NeonSplitParams &p, ulong row, uint pg, uint r, uint kvh, uint d0) {
    uint t = pg * 16u + r;
    if (t < p.base) return neon_cached<D, MODE>(cache, row + r, d0);
    if (t < p.base + p.L)
        return neon_new<D, MODE>(fresh + (ulong(t - p.base) * p.Hkv + kvh) * D, d0);
    return neon_zero();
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
inline NeonQuad neon_exchange(NeonQuad a, NeonQuad b, uint lane, ushort bit) {
    NeonQuad c;
    c.x = neon_merge(a.x, b.x, lane, bit);
    c.y = neon_merge(a.y, b.y, lane, bit);
    c.z = neon_merge(a.z, b.z, lane, bit);
    c.w = neon_merge(a.w, b.w, lane, bit);
    return c;
}
template <uint D>
inline NeonQuad neon_fold2(thread const NeonQueries &qv, threadgroup const float *k, uint lane) {
    NeonQuad a = neon_dots<D>(qv, k);
    NeonQuad b = neon_dots<D>(qv, k + 1u * D);
    return neon_exchange(a, b, lane, ushort(16));
}
template <uint D>
inline NeonQuad neon_fold4(thread const NeonQueries &qv, threadgroup const float *k, uint lane) {
    NeonQuad a = neon_fold2<D>(qv, k, lane);
    NeonQuad b = neon_fold2<D>(qv, k + 2u * D, lane);
    return neon_exchange(a, b, lane, ushort(8));
}
template <uint D>
inline NeonQuad neon_fold8(thread const NeonQueries &qv, threadgroup const float *k, uint lane) {
    NeonQuad a = neon_fold4<D>(qv, k, lane);
    NeonQuad b = neon_fold4<D>(qv, k + 4u * D, lane);
    return neon_exchange(a, b, lane, ushort(4));
}
template <uint D>
inline NeonQuad neon_fold16(thread const NeonQueries &qv, threadgroup const float *k, uint lane) {
    NeonQuad a = neon_fold8<D>(qv, k, lane);
    NeonQuad b = neon_fold8<D>(qv, k + 8u * D, lane);
    return neon_exchange(a, b, lane, ushort(2));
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

template <uint D, uint MODE>
inline void neon_stage(threadgroup float *dest, device const uchar *cache, device const float *fresh,
                       constant NeonSplitParams &p, ulong row, uint pg, uint kvh, uint sg, uint lane) {
    const uint d0 = lane * (D / 32u);
    if ((pg + 1u) * 16u <= p.base) {
        neon_tg_write<D>(dest + sg * D + lane, neon_cached<D, MODE>(cache, row + sg, d0));
        neon_tg_write<D>(dest + (sg+8u) * D + lane, neon_cached<D, MODE>(cache, row + sg + 8u, d0));
    } else {
        for (uint r = sg; r < 16u; r += 8u) {
            uint t = pg * 16u + r;
            NeonVec x = neon_zero();
            if (t < p.base) x = neon_cached<D, MODE>(cache, row + r, d0);
            else if (t < p.base + p.L)
                x = neon_new<D, MODE>(fresh + (ulong(t - p.base) * p.Hkv + kvh) * D, d0);
            neon_tg_write<D>(dest + r * D + lane, x);
        }
    }
}

template <uint D>
inline void neon_publish(constant NeonSplitParams &p, uint h, uint l, uint sp, uint lane,
                         NeonAcc a, device float *pm, device float *pl, device float *pacc) {
    ulong i = (ulong(h / p.hpt) * p.S + sp) * 16u + neon_slot(p.hpt, h % p.hpt, l);
    if (lane == 0u) { pm[i] = a.m; pl[i] = a.s; }
    neon_write<D>(pacc + i * D + lane * (D / 32u), a.o);
}

// In L=1, all eight SGs are useful. Each SG owns two consecutive rows
// of K,V for up to four heads; one shared 4x16 score tile. Each SG tracks
// the same global page maximum and denominator but a different o stripe.
template <uint D>
inline void neon_join(thread NeonAcc &a, threadgroup float *dst, uint g) {
    if (g != 0u) {
        NeonVec x = neon_tg_read<D>(dst);
        a.o.a = x.a + a.o.a;
        a.o.b = x.b + a.o.b;
        if (D >= 128u) {
            a.o.c = x.c + a.o.c;
            a.o.d = x.d + a.o.d;
        }
        if (D == 256u) {
            a.o.e = x.e + a.o.e;
            a.o.f = x.f + a.o.f;
            a.o.g = x.g + a.o.g;
            a.o.h = x.h + a.o.h;
        }
    }
    if (g != 7u) neon_tg_write<D>(dst, a.o);
}

#define NEON_QUAD(F) F(0u,x) F(1u,y) F(2u,z) F(3u,w)

#define NEON_VACC(I,F) neon_axpy<D>(a##F.o, simd_shuffle(weights.F, src), v);
#define NEON_VROW(R) { NeonVec v = neon_tg_read<D>(tg_v + (R) * D + lane); ushort src = ushort(neon_reverse(R)); NEON_QUAD(NEON_VACC) }
template <uint D, uint MODE, uint W>
inline void neon_coop(device const float *q, device const float *k_new, device const float *v_new,
                      device uchar *kc, device uchar *vc, device const uint *pt,
                      device float *pm, device float *pl, device float *pacc,
                      constant NeonSplitParams &p, uint tgx, uint tid, uint lane, uint sg,
                      threadgroup float *stage) {
    const uint G = p.Hq / p.Hkv, kvh = tgx / p.S, sp = tgx % p.S;
    if (sp == 0u) neon_commit<D, MODE>(p, kvh, tid, k_new, v_new, kc, vc, pt);
    if (p.write_only != 0u) return;
    // One TG per (kvh, split). G=8 loops over two four-head tiles; at G<=4
    // there is just one traversal. A tile ends with a TG barrier, also at W=1.
    for (uint h0 = kvh * G; h0 < (kvh + 1u) * G; h0 += 4u) {
        const uint d0 = lane * (D / 32u), npg = (p.base + p.L + 15u) / 16u, pps = (npg + p.S - 1u) / p.S;
        const uint first = sp * pps, stop = (sp + 1u) * pps, endpg = stop < npg ? stop : npg;
        const uint h = W == 1u ? h0 : h0 + sg / 2u, l = W == 1u ? 0u : (sg & 1u) * 4u;
        threadgroup float *tg_k = stage;
        threadgroup float *tg_v = stage;
        // W=1 keeps K/V rows in registers and uses only the 4*D join tile
        // plus 64 score floats of TG scratch; W>1 scores stay in registers.
        threadgroup float *scores = stage + (W == 1u ? 4u * D : 0u);
        NeonQueries qv;
#define INIT(I,F)                                                                             \
        uint h##F = W == 1u ? h + I : h, l##F = W == 1u ? 0u : l + I;                            \
        bool active##F = h##F < (kvh + 1u) * G && l##F < p.L;                                     \
        qv.F = active##F ? neon_read<D>(q + (ulong(l##F) * p.Hq + h##F) * D + d0) : neon_zero();   \
        NeonAcc a##F = neon_empty();
        NEON_QUAD(INIT)
#undef INIT
        uint token = neon_reverse(lane >> 1u) >> 1u;
        for (uint pg = first; pg < endpg; ++pg) {
            ulong row = (ulong(pt[pg]) * p.Hkv + kvh) * 16u;
            NeonQuad dotvals;
            if (W == 1u) {
                for (uint r = 2u * sg; r < 2u * sg + 2u; ++r) {
                    NeonVec kv = neon_read_row<D, MODE>(kc, k_new, p, row, pg, r, kvh, d0);
                    NeonQuad z4 = neon_dots_reg<D>(qv, kv);
#define SCORE(I,F) { float sc = neon_bfly(z4.F); if (lane == 0u) scores[I * 16u + r] = sc; }
                    NEON_QUAD(SCORE)
#undef SCORE
                }
                threadgroup_barrier(mem_flags::mem_threadgroup);
#define GET(I,F) dotvals.F = scores[I * 16u + token];
                NEON_QUAD(GET)
#undef GET
            } else {
                neon_stage<D, MODE>(tg_k, kc, k_new, p, row, pg, kvh, sg, lane);
                threadgroup_barrier(mem_flags::mem_threadgroup);
                dotvals = neon_fold16<D>(qv, tg_k + lane, lane);
#define FINISH(I,F) dotvals.F = neon_finish_dot(dotvals.F);
                NEON_QUAD(FINISH)
#undef FINISH
                // All K readers retired; V reuses the one 16*D tile.
                threadgroup_barrier(mem_flags::mem_threadgroup);
                neon_stage<D, MODE>(tg_v, vc, v_new, p, row, pg, kvh, sg, lane);
            }
            NeonQuad weights;
#define PAGE(I,F) weights.F = neon_page<D>(a##F, dotvals.F, p.scale, pg * 16u + token <= p.base + l##F);
            NEON_QUAD(PAGE)
#undef PAGE
            if (W == 1u) {
                for (uint r = 2u * sg; r < 2u * sg + 2u; ++r) {
                    NeonVec v = neon_read_row<D, MODE>(vc, v_new, p, row, pg, r, kvh, d0);
                    ushort src = ushort(neon_reverse(r));
#define ACCUM(I,F) neon_axpy<D>(a##F.o, simd_shuffle(weights.F, src), v);
                    NEON_QUAD(ACCUM)
#undef ACCUM
                }
            } else {
                threadgroup_barrier(mem_flags::mem_threadgroup);
                NEON_VROW(0u)
                NEON_VROW(1u)
                NEON_VROW(2u)
                NEON_VROW(3u)
                NEON_VROW(4u)
                NEON_VROW(5u)
                NEON_VROW(6u)
                NEON_VROW(7u)
                NEON_VROW(8u)
                NEON_VROW(9u)
                NEON_VROW(10u)
                NEON_VROW(11u)
                NEON_VROW(12u)
                NEON_VROW(13u)
                NEON_VROW(14u)
                NEON_VROW(15u)
            }
            threadgroup_barrier(mem_flags::mem_threadgroup);
        }
        if (W == 1u) {
            // Register rows are done; reuse the join scratch in SG order.
            for (uint g = 0u; g < 8u; ++g) {
                if (sg == g) {
#define JOIN(I,F) neon_join<D>(a##F, stage + I * D + lane, g);
                    NEON_QUAD(JOIN)
#undef JOIN
                }
                threadgroup_barrier(mem_flags::mem_threadgroup);
            }
        }
        if (W != 1u || sg == 7u) {
#define PUBLISH(I,F) if (active##F) neon_publish<D>(p,h##F,l##F,sp,lane,a##F,pm,pl,pacc);
            NEON_QUAD(PUBLISH)
#undef PUBLISH
        }
    }
}
#undef NEON_VROW
#undef NEON_VACC
#undef NEON_QUAD

#define NEON_SPLIT_ARGS                                                                              \
    device const float *q [[buffer(0)]], device const float *k_new [[buffer(1)]],                   \
    device const float *v_new [[buffer(2)]], device uchar *kc [[buffer(3)]],                        \
    device uchar *vc [[buffer(4)]], device const uint *pt [[buffer(5)]],                            \
    device float *pm [[buffer(6)]], device float *pl [[buffer(7)]],                                 \
    device float *pacc [[buffer(8)]], constant NeonSplitParams &p [[buffer(9)]],                    \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]],           \
    uint lane [[thread_index_in_simdgroup]], uint sg [[simdgroup_index_in_threadgroup]]
#define NEON_COOP_KERNEL(name, D, MODE, W)                                                    \
    kernel void name(NEON_SPLIT_ARGS) {                                                        \
        NEON_TG float stage[(W == 1u ? (4u * D + 64u) : 16u * D)];              \
        neon_coop<D, MODE, W>(q,k_new,v_new,kc,vc,pt,pm,pl,pacc,p,tgp.x,tid,lane,sg,stage); \
    }
NEON_COOP_KERNEL(neon_coop_d64_fp16_l1, 64u, 0u, 1u)
NEON_COOP_KERNEL(neon_coop_d64_fp16_l8, 64u, 0u, 8u)
NEON_COOP_KERNEL(neon_coop_d64_q8_l1, 64u, 1u, 1u)
NEON_COOP_KERNEL(neon_coop_d64_q8_l8, 64u, 1u, 8u)
NEON_COOP_KERNEL(neon_coop_d128_fp16_l1, 128u, 0u, 1u)
NEON_COOP_KERNEL(neon_coop_d128_fp16_l8, 128u, 0u, 8u)
NEON_COOP_KERNEL(neon_coop_d128_q8_l1, 128u, 1u, 1u)
NEON_COOP_KERNEL(neon_coop_d128_q8_l8, 128u, 1u, 8u)
NEON_COOP_KERNEL(neon_coop_d256_fp16_l1, 256u, 0u, 1u)
NEON_COOP_KERNEL(neon_coop_d256_fp16_l8, 256u, 0u, 8u)
NEON_COOP_KERNEL(neon_coop_d256_q8_l1, 256u, 1u, 1u)
NEON_COOP_KERNEL(neon_coop_d256_q8_l8, 256u, 1u, 8u)
#undef NEON_COOP_KERNEL

// One TG per (head, query). Form weights in parallel, then keep both
// normalization and weighted accumulation in strictly increasing split order.
template <uint D>
inline void neon_reduce(device const float *pm, device const float *pl, device const float *pacc,
                        device const float *gate, device float *out, constant NeonSplitParams &p,
                        uint row, uint tid, threadgroup float *tg_f, threadgroup float *tg_l,
                        threadgroup float *tg_inv) {
    if (p.write_only != 0u) return;
    uint l = row / p.Hq, h = row % p.Hq, S = p.S;
    ulong i = ulong(h / p.hpt) * S * 16u + neon_slot(p.hpt, h % p.hpt, l);
    if (tid < 128u) {
        float m = -INFINITY;
        for (uint s = tid & 31u; s < S; s += 32u) {
            float x = pm[i + 16u * s];
            if (x > m) m = x;
        }
        for (uint b = 16u; b != 0u; b >>= 1u) {
            float x = simd_shuffle_xor(m, ushort(b));
            if (x > m) m = x;
        }
        if (tid < S) {
            float x = pm[i + 16u * tid];
            tg_f[tid] = x == -INFINITY ? 0.0f : neon_exp(x - m);
            tg_l[tid] = pl[i + 16u * tid];
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        float s0 = tg_l[0] * tg_f[0];
        for (uint s = 1u; s < S; ++s) s0 = fma(tg_l[s], tg_f[s], s0);
        *tg_inv = neon_rcp(s0);
    }
    float a = 0.0f;
    if (tid < D) {
        a = pacc[i * D + tid] * tg_f[0];
        for (uint s = 1u; s < S; ++s) a = fma(pacc[(i + s * 16u) * D + tid], tg_f[s], a);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < D) {
        ulong oi = ulong(row) * D + tid;
        float y = a * *tg_inv;
        if (p.use_gate != 0u) y = y * neon_sigmoid(gate[oi]);
        out[oi] = y;
    }
}

#define NEON_REDUCE_ARGS                                                                             \
    device const float *pm [[buffer(0)]], device const float *pl [[buffer(1)]],                     \
    device const float *pacc [[buffer(2)]], device const float *gate [[buffer(3)]],                 \
    device float *out [[buffer(4)]], constant NeonSplitParams &p [[buffer(5)]],                     \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]]
#define NEON_REDUCE_KERNEL(name, D)                                                         \
    kernel void name(NEON_REDUCE_ARGS) {                                                     \
        NEON_TG float tg_f[128]; NEON_TG float tg_l[128]; NEON_TG float tg_inv;             \
        neon_reduce<D>(pm, pl, pacc, gate, out, p, tgp.x, tid, tg_f, tg_l, &tg_inv);         \
    }
NEON_REDUCE_KERNEL(neon_coop_reduce_d64, 64u)
NEON_REDUCE_KERNEL(neon_coop_reduce_d128, 128u)
NEON_REDUCE_KERNEL(neon_coop_reduce_d256, 256u)
#undef NEON_REDUCE_KERNEL
#undef NEON_REDUCE_ARGS
#undef NEON_SPLIT_ARGS
