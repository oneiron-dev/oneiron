// SPDX-License-Identifier: Apache-2.0
// neon-decode Direct Metal Kernel Pack v21 -- clean-room MSL 3.0 for Apple7+ GPUs incl.
// M4 Max (applegpu_g16s). Upgrade of v2 closing two P2 gaps:
//   (1) split-K RaggedTwoPass direct paged vector SDPA, fp16 and q8_0 KV pages
//       (neon_paged_sdpa_splitk_d{64,128,256}_{fp16,q8} + neon_paged_sdpa_reduce_d{64,128,256});
//   (2) static-outlier-channel-split exact bit-plane PlaneHead (Q6 / Q8), five-pass chain and a
//       hinted W=1 fused fast path that never writes ub[V] (neon_plane_head_{q6,q8}_outlier_w1).
// Non-NAX: no tensor ops, no simdgroup_matrix, no bfloat type, no half arithmetic; bf16/fp16
// are decoded from bits. Compile with fast math OFF:
//   xcrun -sdk macosx metal -std=metal3.0 -fno-fast-math -ffp-contract=off -c ...
//
// Determinism contract (shared with neon_metal_v21_oracle.c): every published float is a fixed
// sequence of binary32 +,-,*,fma with fixed lane ownership, an xor butterfly (16,8,4,2,1) for
// SIMD reductions and a fixed split order s = 0..S-1; exp/rcp/sqrt/round are neon_* routines.
// Hence GPU == C99 mirror oracle BITWISE (normal-range activations; see README).
// Every kernel: 256 threads/threadgroup = 8 SIMD groups of 32, 1-D grid, thread t is lane t%32
// of SIMD group t/32. The same file compiles as C++ under msl_cpu_sim.h (fiber simulator).
#ifndef NEON_MSL_CPU_SIM
#include <metal_stdlib>
using namespace metal;
#define NEON_TG threadgroup
// no a*b+c contraction: every fused op in this file is an explicit fma()
#pragma clang fp contract(off)
#endif

// ------------------------------------------------------------------ records
struct NeonPick { uint best_id; float best_logit; float runner_up_logit; uint error; };
struct NeonTop { uint a; uint x; uint b; uint y; uint error; };
struct NeonSeed { uint id; uint key; };
struct NeonSplitParams { uint L; uint Hq; uint Hkv; uint D; uint base; uint hpt; uint use_gate; uint write_only; float scale; uint S; uint kv_mode; uint pad; };
struct NeonOutParams { uint V; uint K; uint W; uint ntiles; float amax; uint forced_all; uint T; uint nhint; };
struct NeonOutPos { float xnorm; float xres; uint forced; float bar1; float bar2; uint pad; };

constant uint neon_noid = 0xffffffffu;
constant float neon_pre4[4] = {1.0f, 0.0625f, 0.00390625f, 0.000244140625f};

// ------------------------------------------------------- deterministic math (== v2)
inline float neon_magic_u(uint v) { return as_type<float>(0x4B000000u | v) - 8388608.0f; }
inline float neon_bf16(uint b) { return as_type<float>(b << 16); }
inline float neon_fabs(float v) { return as_type<float>(as_type<uint>(v) & 0x7fffffffu); }
inline bool neon_nonfinite(float v) { return (as_type<uint>(v) & 0x7f800000u) == 0x7f800000u; }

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
inline float neon_sqrt_up(float s) {
    if (!(s > 1.1754944e-38f)) return s > 0.0f ? 1.0e-18f : 0.0f;
    float h = 0.5f * s;
    float y = as_type<float>(0x5F3759DFu - (as_type<uint>(s) >> 1));
    float t = y * y; t = fma(-h, t, 1.5f); y = y * t;
    t = y * y; t = fma(-h, t, 1.5f); y = y * t;
    t = y * y; t = fma(-h, t, 1.5f); y = y * t;
    t = s * y;
    return t * 1.0078125f;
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
inline uint neon_or_all(uint v) {
    v |= simd_shuffle_xor(v, ushort(16)); v |= simd_shuffle_xor(v, ushort(8));
    v |= simd_shuffle_xor(v, ushort(4)); v |= simd_shuffle_xor(v, ushort(2));
    v |= simd_shuffle_xor(v, ushort(1));
    return v;
}

// --------------------------------------------- v1 ranking semantics (exact)
inline uint neon_rank_bits(uint v) {
    if ((v & 0x7fffffffu) == 0u) return 0x80000000u;
    return (v & 0x80000000u) ? ~v : (v ^ 0x80000000u);
}
inline bool neon_ahead(uint id, uint v, uint oid, uint ov) {
    uint k = neon_rank_bits(v), o = neon_rank_bits(ov);
    return oid == neon_noid || k > o || (k == o && id < oid);
}
inline void neon_offer(thread NeonTop &t, uint id, uint v) {
    if (id == neon_noid) return;
    if ((v & 0x7f800000u) == 0x7f800000u) { t.error = 1u; return; }
    if (neon_ahead(id, v, t.a, t.x)) { t.b = t.a; t.y = t.x; t.a = id; t.x = v; }
    else if (neon_ahead(id, v, t.b, t.y)) { t.b = id; t.y = v; }
}
inline NeonTop neon_top_empty() { NeonTop t; t.a = neon_noid; t.x = 0u; t.b = neon_noid; t.y = 0u; t.error = 0u; return t; }
inline void neon_top_merge(thread NeonTop &t, NeonTop r) { t.error |= r.error; neon_offer(t, r.a, r.x); neon_offer(t, r.b, r.y); }

// =========================================================================
// 1. Split-K RaggedTwoPass direct paged vector SDPA (decode / verify, L <= 8, causal).
//    Pass 1: grid (Hq/hpt)*S threadgroups, tgx = hp*S + s. Split s owns the pages
//    [s*pps, (s+1)*pps) of the T = base+L positions (pps = ceil(ceil(T/16)/S)); 8 SIMD groups
//    stride its positions with online softmax, fixed-order combine, then publish the
//    UNNORMALISED partial (m, l, acc[D]) per (head, query). Split 0 of the first threadgroup of
//    each KV head writes the L new tokens in place (fp16 or q8_0); every other reader takes new
//    tokens from the inputs through the same rounding, so there is no race and no ordering need.
//    write_only = 1 (final-layer suffix_commit): K/V written, no reads, no attention.
//    Pass 2: grid Hq/hpt; combines s = 0..S-1 in that FIXED order, normalises, optional
//    out * sigmoid(gate). With S = 1 the result is bitwise the v2 single-pass kernel.
// =========================================================================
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
// lane reads DPL consecutive elements (d0..) of cached row R
template <uint D, uint MODE>
inline void neon_kv_cached(device const uchar *c8, ulong R, uint d0, thread float *f) {
    const uint DPL = D / 32u;
    if (MODE == 0u) {
        device const ushort *c = (device const ushort *)c8;
        for (uint j = 0u; j < DPL; ++j) f[j] = neon_h2f(c[R * D + d0 + j]);
    } else {
        device const uchar *blk = c8 + R * (D / 32u * 34u) + (d0 / 32u) * 34u;
        float dh = neon_h2f(((device const ushort *)blk)[0]);
        for (uint j = 0u; j < DPL; ++j) f[j] = dh * (neon_magic_u(uint(blk[2u + (d0 & 31u) + j]) ^ 0x80u) - 128.0f);
    }
}
// lane reads DPL elements of a NEW token (row src of D floats) through the cache rounding
template <uint D, uint MODE>
inline void neon_kv_new(device const float *src, uint d0, thread float *f) {
    const uint DPL = D / 32u;
    if (MODE == 0u) {
        for (uint j = 0u; j < DPL; ++j) f[j] = neon_h2f(neon_f2h(src[d0 + j]));
    } else {
        device const float *b = src + (d0 & ~31u);
        float id; uint d16;
        float dh = neon_q8_scale(b, id, d16);
        for (uint j = 0u; j < DPL; ++j) f[j] = dh * neon_q8_code(b[(d0 & 31u) + j], id);
    }
}

template <uint D, uint MODE>
inline void neon_sdpa_split(device const float *q, device const float *k_new, device const float *v_new,
                            device uchar *kc, device uchar *vc, device const uint *pt,
                            device float *pm, device float *pl, device float *pacc,
                            constant NeonSplitParams &p, uint tgx, uint tid, uint lane, uint sg,
                            threadgroup float *tg_m, threadgroup float *tg_s, threadgroup float *tg_acc) {
    const uint DPL = D / 32u;
    uint L = p.L, Hq = p.Hq, Hkv = p.Hkv, G = Hq / Hkv, hpt = p.hpt, base = p.base, S = p.S;
    uint hp = tgx / S, sp = tgx % S;
    uint h0 = hp * hpt, kvh = h0 / G;
    if (sp == 0u && h0 % G == 0u) {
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
    if (p.write_only != 0u) return;
    uint T = base + L, npg = (T + 15u) / 16u, pps = (npg + S - 1u) / S;
    uint ta = sp * pps * 16u, tb = (sp + 1u) * pps * 16u;
    if (ta > T) ta = T;
    if (tb > T) tb = T;
    uint d0 = lane * DPL;
    float m[16], s[16], o[16][DPL];
    for (uint i = 0u; i < 16u; ++i) { m[i] = -INFINITY; s[i] = 0.0f; for (uint j = 0u; j < DPL; ++j) o[i][j] = 0.0f; }
    for (uint t = ta + sg; t < tb; t += 8u) {
        float kf[DPL], vf[DPL];
        if (t < base) {
            ulong R = (ulong(pt[t >> 4]) * Hkv + kvh) * 16u + (t & 15u);
            neon_kv_cached<D, MODE>(kc, R, d0, kf);
            neon_kv_cached<D, MODE>(vc, R, d0, vf);
        } else {
            ulong src = (ulong(t - base) * Hkv + kvh) * D;
            neon_kv_new<D, MODE>(k_new + src, d0, kf);
            neon_kv_new<D, MODE>(v_new + src, d0, vf);
        }
        for (uint hh = 0u; hh < 2u; ++hh) {
            for (uint l = 0u; l < 8u; ++l) {
                if (hh < hpt && l < L && t <= base + l) {
                    uint pr = hh * 8u + l;
                    device const float *qr = q + (ulong(l) * Hq + h0 + hh) * D + d0;
                    float part = qr[0] * kf[0];
                    for (uint j = 1u; j < DPL; ++j) part = fma(qr[j], kf[j], part);
                    float sc = neon_bfly(part) * p.scale, pv;
                    if (sc > m[pr]) {
                        float c = neon_exp(m[pr] - sc);
                        m[pr] = sc; s[pr] = s[pr] * c;
                        for (uint j = 0u; j < DPL; ++j) o[pr][j] = o[pr][j] * c;
                        pv = 1.0f;
                    } else {
                        pv = neon_exp(sc - m[pr]);
                    }
                    s[pr] = s[pr] + pv;
                    for (uint j = 0u; j < DPL; ++j) o[pr][j] = fma(pv, vf[j], o[pr][j]);
                }
            }
        }
    }
    if (lane == 0u) for (uint i = 0u; i < 16u; ++i) { tg_m[sg * 16u + i] = m[i]; tg_s[sg * 16u + i] = s[i]; }
    for (uint g = 0u; g < 8u; ++g) {                 // fixed-order combine, SIMD group g per round
        threadgroup_barrier(mem_flags::mem_threadgroup);
        if (sg == g) {
            for (uint hh = 0u; hh < 2u; ++hh) {
                for (uint l = 0u; l < 8u; ++l) {
                    if (hh < hpt && l < L) {
                        uint pr = hh * 8u + l;
                        float M = tg_m[pr];
                        for (uint i = 1u; i < 8u; ++i) if (tg_m[i * 16u + pr] > M) M = tg_m[i * 16u + pr];
                        float f = m[pr] == -INFINITY ? 0.0f : neon_exp(m[pr] - M);
                        for (uint j = 0u; j < DPL; ++j) {
                            uint ai = pr * D + d0 + j;
                            if (g == 0u) tg_acc[ai] = o[pr][j] * f;
                            else tg_acc[ai] = fma(o[pr][j], f, tg_acc[ai]);
                        }
                    }
                }
            }
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    ulong P = ulong(tgx) * 16u;                      // == (hp*S + sp)*16
    if (tid < 16u) {
        uint pr = tid, hh = pr >> 3, l = pr & 7u;
        if (hh < hpt && l < L) {
            float M = tg_m[pr];
            for (uint g = 1u; g < 8u; ++g) if (tg_m[g * 16u + pr] > M) M = tg_m[g * 16u + pr];
            float f0 = tg_m[pr] == -INFINITY ? 0.0f : neon_exp(tg_m[pr] - M);
            float S2 = tg_s[pr] * f0;
            for (uint g = 1u; g < 8u; ++g) {
                float mg = tg_m[g * 16u + pr];
                float fg = mg == -INFINITY ? 0.0f : neon_exp(mg - M);
                S2 = fma(tg_s[g * 16u + pr], fg, S2);
            }
            pm[P + pr] = M;
            pl[P + pr] = S2;
        }
    }
    for (uint i = tid; i < 16u * D; i += 256u) {
        uint pr = i / D, hh = pr >> 3, l = pr & 7u;
        if (hh < hpt && l < L) pacc[P * D + i] = tg_acc[i];
    }
}

template <uint D>
inline void neon_sdpa_reduce(device const float *pm, device const float *pl, device const float *pacc,
                             device const float *gate, device float *out, constant NeonSplitParams &p,
                             uint hp, uint tid, threadgroup float *tg_f, threadgroup float *tg_r) {
    uint L = p.L, hpt = p.hpt, S = p.S, Hq = p.Hq, h0 = hp * hpt;
    if (p.write_only != 0u) return;
    ulong P0 = ulong(hp) * S;
    if (tid < 16u) {
        uint pr = tid, hh = pr >> 3, l = pr & 7u;
        if (hh < hpt && l < L) {
            float M = pm[P0 * 16u + pr];
            for (uint s = 1u; s < S; ++s) { float v = pm[(P0 + s) * 16u + pr]; if (v > M) M = v; }
            float Ls = 0.0f;
            for (uint s = 0u; s < S; ++s) {
                float ms = pm[(P0 + s) * 16u + pr];
                float f = ms == -INFINITY ? 0.0f : neon_exp(ms - M);
                float lv = pl[(P0 + s) * 16u + pr];
                tg_f[pr * 32u + s] = f;
                Ls = s == 0u ? lv * f : fma(lv, f, Ls);
            }
            tg_r[pr] = neon_rcp(Ls);
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint i = tid; i < 16u * D; i += 256u) {
        uint pr = i / D, d = i % D, hh = pr >> 3, l = pr & 7u;
        if (hh < hpt && l < L) {
            float A = pacc[(P0 * 16u + pr) * D + d] * tg_f[pr * 32u];
            for (uint s = 1u; s < S; ++s) A = fma(pacc[((P0 + s) * 16u + pr) * D + d], tg_f[pr * 32u + s], A);
            ulong oi = (ulong(l) * Hq + h0 + hh) * D + d;
            float yv = A * tg_r[pr];
            if (p.use_gate != 0u) yv = yv * neon_sigmoid(gate[oi]);
            out[oi] = yv;
        }
    }
}

#define NEON_SPLIT_ARGS                                                                              \
    device const float *q [[buffer(0)]], device const float *k_new [[buffer(1)]],                   \
    device const float *v_new [[buffer(2)]], device uchar *kc [[buffer(3)]],                        \
    device uchar *vc [[buffer(4)]], device const uint *pt [[buffer(5)]],                            \
    device float *pm [[buffer(6)]], device float *pl [[buffer(7)]],                                 \
    device float *pacc [[buffer(8)]], constant NeonSplitParams &p [[buffer(9)]],                    \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]],           \
    uint lane [[thread_index_in_simdgroup]], uint sg [[simdgroup_index_in_threadgroup]]
#define NEON_SPLIT_KERNEL(name, D, MODE)                                                             \
    kernel void name(NEON_SPLIT_ARGS) {                                                              \
        NEON_TG float tg_m[128]; NEON_TG float tg_s[128]; NEON_TG float tg_acc[16 * D];              \
        neon_sdpa_split<D, MODE>(q, k_new, v_new, kc, vc, pt, pm, pl, pacc, p, tgp.x, tid, lane, sg, tg_m, tg_s, tg_acc); \
    }
NEON_SPLIT_KERNEL(neon_paged_sdpa_splitk_d64_fp16, 64u, 0u)
NEON_SPLIT_KERNEL(neon_paged_sdpa_splitk_d128_fp16, 128u, 0u)
NEON_SPLIT_KERNEL(neon_paged_sdpa_splitk_d256_fp16, 256u, 0u)
NEON_SPLIT_KERNEL(neon_paged_sdpa_splitk_d64_q8, 64u, 1u)
NEON_SPLIT_KERNEL(neon_paged_sdpa_splitk_d128_q8, 128u, 1u)
NEON_SPLIT_KERNEL(neon_paged_sdpa_splitk_d256_q8, 256u, 1u)

#define NEON_REDUCE_ARGS                                                                             \
    device const float *pm [[buffer(0)]], device const float *pl [[buffer(1)]],                     \
    device const float *pacc [[buffer(2)]], device const float *gate [[buffer(3)]],                 \
    device float *out [[buffer(4)]], constant NeonSplitParams &p [[buffer(5)]],                     \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]]
#define NEON_REDUCE_KERNEL(name, D)                                                                  \
    kernel void name(NEON_REDUCE_ARGS) {                                                             \
        NEON_TG float tg_f[512]; NEON_TG float tg_r[16];                                             \
        neon_sdpa_reduce<D>(pm, pl, pacc, gate, out, p, tgp.x, tid, tg_f, tg_r);                     \
    }
NEON_REDUCE_KERNEL(neon_paged_sdpa_reduce_d64, 64u)
NEON_REDUCE_KERNEL(neon_paged_sdpa_reduce_d128, 128u)
NEON_REDUCE_KERNEL(neon_paged_sdpa_reduce_d256, 256u)

// =========================================================================
// 2. Static-outlier-channel-split exact bit-plane PlaneHead (Q6 affine g64 / Q8_0 g32).
//    Five-pass chain (any W <= 8): prep -> pass1(ntiles) -> seed(W) -> rescue(ntiles) -> merge(W).
//    W=1 fused fast path: prep(hints) -> w1(ntiles) -> merge(1); no ub[V] store, no seed or
//    rescue dispatch. Survivor threshold = exact runner-up among <= 4 deduplicated hint rows
//    (e.g. the drafter's top-2), a valid LOWER bound of the true runner-up, so every row that
//    can enter the top-2 survives (ub >= exact >= true runner-up >= threshold).
//    Full-vocab baseline: prep(forced_all=1) -> rescue -> merge (same exact arithmetic).
// =========================================================================
inline float neon_sum8(device const float *x) {
    float s = x[0];
    for (uint j = 1u; j < 8u; ++j) s = s + x[j];
    return s;
}
inline uint neon_ub_key(float u) { return u != u ? neon_rank_bits(0x7f800000u) : neon_rank_bits(as_type<uint>(u)); }
inline bool neon_seed_ahead(uint id, uint key, uint sid, uint skey) { return sid == neon_noid || key > skey || (key == skey && id < sid); }
inline void neon_seed_offer(thread uint *sid, thread uint *skey, uint id, uint key) {
    if (id == neon_noid) return;
    for (uint i = 0u; i < 4u; ++i) {
        if (neon_seed_ahead(id, key, sid[i], skey[i])) {
            for (uint j = 3u; j > i; --j) { sid[j] = sid[j - 1u]; skey[j] = skey[j - 1u]; }
            sid[i] = id; skey[i] = key;
            return;
        }
    }
}

// Exact score (both planes) of one row, lane partial, reference order (== v2).
template <uint KIND>
inline void neon_plane_exact_lane(device const ushort *up, device const ushort *lo, device const uchar *meta,
                                  device const float *x, device const float *sx8, uint row, uint K, uint W,
                                  uint lane, thread float *acc) {
    for (uint w = 0u; w < 8u; ++w) acc[w] = 0.0f;
    for (uint k0 = 0u; k0 < K; k0 += 256u) {
        uint e = k0 + 8u * lane;
        if (e >= K) continue;
        ulong base = ulong(row) * K + e;
        uint h0 = up[base / 4u], h1 = up[base / 4u + 1u];
        float qf[8];
        float sc, bb = 0.0f;
        if (KIND == 6u) {
            uint lw = lo[base / 8u];
            for (uint j = 0u; j < 8u; ++j) {
                uint nib = j < 4u ? (h0 >> (4u * j)) & 15u : (h1 >> (4u * (j - 4u))) & 15u;
                qf[j] = neon_magic_u(4u * nib + ((lw >> (2u * j)) & 3u));
            }
            uint sbw = ((device const uint *)meta)[ulong(row) * (K / 64u) + e / 64u];
            sc = neon_bf16(sbw & 0xffffu); bb = neon_bf16(sbw >> 16);
        } else {
            uint l0 = lo[base / 4u], l1 = lo[base / 4u + 1u];
            for (uint j = 0u; j < 8u; ++j) {
                uint nib = j < 4u ? (h0 >> (4u * j)) & 15u : (h1 >> (4u * (j - 4u))) & 15u;
                uint lb = j < 4u ? (l0 >> (4u * j)) & 15u : (l1 >> (4u * (j - 4u))) & 15u;
                qf[j] = neon_magic_u(16u * nib + lb) - 128.0f;
            }
            sc = neon_h2f(((device const ushort *)meta)[ulong(row) * (K / 32u) + e / 32u]);
        }
        for (uint w = 0u; w < 8u; ++w) {
            if (w < W) {
                device const float *xw = x + ulong(w) * K + e;
                float dq = qf[0] * xw[0];
                for (uint j = 1u; j < 8u; ++j) dq = fma(qf[j], xw[j], dq);
                acc[w] = fma(sc, dq, acc[w]);
                if (KIND == 6u) acc[w] = fma(bb, sx8[ulong(w) * (K / 8u) + e / 8u], acc[w]);
            }
        }
    }
}

// Surrogate (upper plane, masked magic nibbles x pre-scaled x) + EXACT outlier residual
// sum_{i<T} r_{c_i} x_{c_i}; lane owns outliers i = lane, lane + 32. r is exact in binary32
// (bf16 s x {-1.5,-0.5,0.5,1.5} for Q6, fp16 d x (l - 7.5) for Q8).
template <uint KIND>
inline void neon_out_surrogate(device const ushort *up, device const uchar *meta, device const float *xs,
                               device const float *sx8, device const float *x, device const uint *ochan,
                               device const uint *olo, uint row, uint K, uint W, uint T, uint lane,
                               thread float *acc) {
    for (uint w = 0u; w < 8u; ++w) acc[w] = 0.0f;
    for (uint k0 = 0u; k0 < K; k0 += 256u) {
        uint e = k0 + 8u * lane;
        if (e < K) {
            ulong base = ulong(row) * K + e;
            uint h0 = up[base / 4u], h1 = up[base / 4u + 1u];
            float m0 = neon_magic_u(h0 & 0x000fu), m1 = neon_magic_u(h0 & 0x00f0u);
            float m2 = neon_magic_u(h0 & 0x0f00u), m3 = neon_magic_u(h0 & 0xf000u);
            float m4 = neon_magic_u(h1 & 0x000fu), m5 = neon_magic_u(h1 & 0x00f0u);
            float m6 = neon_magic_u(h1 & 0x0f00u), m7 = neon_magic_u(h1 & 0xf000u);
            float sc, off;
            if (KIND == 6u) {
                uint sbw = ((device const uint *)meta)[ulong(row) * (K / 64u) + e / 64u];
                float s = neon_bf16(sbw & 0xffffu), b = neon_bf16(sbw >> 16);
                sc = s * 4.0f; off = fma(1.5f, s, b);
            } else {
                float d = neon_h2f(((device const ushort *)meta)[ulong(row) * (K / 32u) + e / 32u]);
                sc = d * 16.0f; off = d * -120.5f;
            }
            for (uint w = 0u; w < 8u; ++w) {
                if (w < W) {
                    device const float *xw = xs + ulong(w) * K + e;
                    float dU = m0 * xw[0];
                    dU = fma(m1, xw[1], dU); dU = fma(m2, xw[2], dU); dU = fma(m3, xw[3], dU);
                    dU = fma(m4, xw[4], dU); dU = fma(m5, xw[5], dU); dU = fma(m6, xw[6], dU);
                    dU = fma(m7, xw[7], dU);
                    acc[w] = fma(sc, dU, acc[w]);
                    acc[w] = fma(off, sx8[ulong(w) * (K / 8u) + e / 8u], acc[w]);
                }
            }
        }
    }
    for (uint i = lane; i < T; i += 32u) {
        uint c = ochan[i];
        float r;
        if (KIND == 6u) {
            uint lw = olo[ulong(row) * (T / 16u) + i / 16u];
            uint sbw = ((device const uint *)meta)[ulong(row) * (K / 64u) + c / 64u];
            r = neon_bf16(sbw & 0xffffu) * (neon_magic_u((lw >> (2u * (i & 15u))) & 3u) - 1.5f);
        } else {
            uint lw = olo[ulong(row) * (T / 8u) + i / 8u];
            r = neon_h2f(((device const ushort *)meta)[ulong(row) * (K / 32u) + c / 32u]) *
                (neon_magic_u((lw >> (4u * (i & 7u))) & 15u) - 7.5f);
        }
        for (uint w = 0u; w < 8u; ++w)
            if (w < W) acc[w] = fma(r, x[ulong(w) * K + c], acc[w]);
    }
}
inline float neon_out_ub(float P, float eres, float efp, float xn, float xr) {
    float t = fma(neon_fabs(P), 9.5367431640625e-07f, 1.0e-30f);
    t = fma(efp, xn, t);
    t = fma(eres, xr, t);
    return P + t;
}

template <uint KIND>
inline void neon_out_prep(device const float *x, device float *xs, device float *sx8, device NeonOutPos *pos,
                          device const uint *omask, device const uint *hints, device const ushort *up,
                          device const ushort *lo, device const uchar *meta, constant NeonOutParams &p,
                          uint w, uint tid, uint lane, uint sg,
                          threadgroup float *red, threadgroup uint *redb, threadgroup float *tg_ex) {
    uint K = p.K;
    device const float *xw = x + ulong(w) * K;
    float ss = 0.0f, sr = 0.0f;
    uint bad = 0u;
    for (uint k = tid; k < K; k += 256u) {
        float v = xw[k];
        ss = fma(v, v, ss);
        if (((omask[k >> 5] >> (k & 31u)) & 1u) == 0u) sr = fma(v, v, sr);
        bad |= neon_nonfinite(v) ? 1u : 0u;
        xs[ulong(w) * K + k] = v * neon_pre4[k & 3u];
    }
    for (uint i = tid; i < K / 8u; i += 256u) sx8[ulong(w) * (K / 8u) + i] = neon_sum8(xw + 8u * i);
    ss = neon_bfly(ss);
    sr = neon_bfly(sr);
    bad = neon_or_all(bad);
    if (lane == 0u) { red[sg] = ss; red[8u + sg] = sr; redb[sg] = bad; }
    uint nh = (w == 0u && p.forced_all == 0u) ? p.nhint : 0u;
    threadgroup_barrier(mem_flags::mem_device | mem_flags::mem_threadgroup);   // sx8 visible to the TG
    if (sg < nh) {
        uint row = hints[sg];
        bool ok = row < p.V;
        for (uint j = 0u; j < sg; ++j) if (hints[j] == row) ok = false;
        if (ok) {
            float acc[8];
            neon_plane_exact_lane<KIND>(up, lo, meta, xw, sx8 + ulong(w) * (K / 8u), row, K, 1u, lane, acc);
            float v = neon_bfly(acc[0]);
            if (lane == 0u) tg_ex[sg] = v;
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        float tot = red[0], rt = red[8];
        uint b = redb[0];
        for (uint i = 1u; i < 8u; ++i) { tot = tot + red[i]; rt = rt + red[8u + i]; b |= redb[i]; }
        NeonOutPos q;
        q.xnorm = neon_sqrt_up(tot);
        q.xres = neon_sqrt_up(rt);
        q.pad = 0u;
        if (!(tot < 3.0e38f) || !(q.xnorm < 1.8446744e19f) || !(q.xnorm * p.amax < 1.2676506e30f)) b = 1u;
        q.forced = (b != 0u || p.forced_all != 0u) ? 1u : 0u;
        q.bar1 = -INFINITY; q.bar2 = -INFINITY;
        if (nh != 0u && q.forced == 0u) {
            NeonTop t = neon_top_empty();
            for (uint i = 0u; i < nh; ++i) {
                uint row = hints[i];
                bool ok = row < p.V;
                for (uint j = 0u; j < i; ++j) if (hints[j] == row) ok = false;
                if (ok) neon_offer(t, row, as_type<uint>(tg_ex[i]));
            }
            if (t.error == 0u && t.b != neon_noid) { q.bar1 = as_type<float>(t.x); q.bar2 = as_type<float>(t.y); }
        }
        pos[w] = q;
    }
}

template <uint KIND>
inline void neon_out_pass1(device const ushort *up, device const uchar *meta, device const float *erow2,
                           device const float *xs, device const float *sx8, device const NeonOutPos *pos,
                           device float *ub, device NeonSeed *seeds, device float *tmax, device const float *x,
                           device const uint *ochan, device const uint *olo, constant NeonOutParams &p,
                           uint tile, uint tid, uint lane, uint sg,
                           threadgroup uint *tg_id, threadgroup uint *tg_key, threadgroup float *tg_tm) {
    uint V = p.V, K = p.K, W = p.W;
    uint sid[4], skey[4];
    for (uint i = 0u; i < 4u; ++i) { sid[i] = neon_noid; skey[i] = 0u; }
    float tm = -INFINITY;
    float xn[8], xr[8];
    for (uint w = 0u; w < 8u; ++w) { xn[w] = w < W ? pos[w].xnorm : 0.0f; xr[w] = w < W ? pos[w].xres : 0.0f; }
    uint row0 = tile * 256u + sg * 32u;
    for (uint r = 0u; r < 32u; ++r) {
        uint row = row0 + r;
        if (row >= V) break;
        float acc[8];
        neon_out_surrogate<KIND>(up, meta, xs, sx8, x, ochan, olo, row, K, W, p.T, lane, acc);
        float er = erow2[2u * row], ef = erow2[2u * row + 1u];
        for (uint w = 0u; w < 8u; ++w) {
            if (w < W) {
                float u = neon_out_ub(neon_bfly(acc[w]), er, ef, xn[w], xr[w]);
                if (lane == w) {
                    ub[ulong(w) * V + row] = u;
                    float um = u != u ? INFINITY : u;
                    if (um > tm) tm = um;
                    neon_seed_offer(sid, skey, row, neon_ub_key(u));
                }
            }
        }
    }
    if (lane < W) {
        for (uint i = 0u; i < 4u; ++i) { tg_id[(sg * 8u + lane) * 4u + i] = sid[i]; tg_key[(sg * 8u + lane) * 4u + i] = skey[i]; }
        tg_tm[sg * 8u + lane] = tm;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < W) {
        uint fid[4], fkey[4];
        float fm = -INFINITY;
        for (uint i = 0u; i < 4u; ++i) { fid[i] = neon_noid; fkey[i] = 0u; }
        for (uint g = 0u; g < 8u; ++g) {
            for (uint i = 0u; i < 4u; ++i) neon_seed_offer(fid, fkey, tg_id[(g * 8u + tid) * 4u + i], tg_key[(g * 8u + tid) * 4u + i]);
            if (tg_tm[g * 8u + tid] > fm) fm = tg_tm[g * 8u + tid];
        }
        for (uint i = 0u; i < 4u; ++i) { NeonSeed s; s.id = fid[i]; s.key = fkey[i]; seeds[(ulong(tile) * W + tid) * 4u + i] = s; }
        tmax[ulong(tile) * W + tid] = fm;
    }
}

template <uint KIND>
inline void neon_out_seed(device const ushort *up, device const ushort *lo, device const uchar *meta,
                          device const float *x, device const float *sx8, device NeonOutPos *pos,
                          device const NeonSeed *seeds, constant NeonOutParams &p, uint w, uint tid, uint lane, uint sg,
                          threadgroup uint *tg_id, threadgroup uint *tg_key, threadgroup float *tg_ex) {
    uint sid[4], skey[4];
    for (uint i = 0u; i < 4u; ++i) { sid[i] = neon_noid; skey[i] = 0u; }
    for (uint i = tid; i < p.ntiles * 4u; i += 256u) {
        NeonSeed s = seeds[(ulong(i / 4u) * p.W + w) * 4u + (i & 3u)];
        neon_seed_offer(sid, skey, s.id, s.key);
    }
    for (uint i = 0u; i < 4u; ++i) { tg_id[tid * 4u + i] = sid[i]; tg_key[tid * 4u + i] = skey[i]; }
    for (uint step = 128u; step > 0u; step >>= 1) {
        threadgroup_barrier(mem_flags::mem_threadgroup);
        if (tid < step) {
            for (uint i = 0u; i < 4u; ++i) neon_seed_offer(sid, skey, tg_id[(tid + step) * 4u + i], tg_key[(tid + step) * 4u + i]);
            for (uint i = 0u; i < 4u; ++i) { tg_id[tid * 4u + i] = sid[i]; tg_key[tid * 4u + i] = skey[i]; }
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (sg < 4u) {
        uint row = tg_id[sg];
        if (row != neon_noid) {
            float acc[8];
            neon_plane_exact_lane<KIND>(up, lo, meta, x + ulong(w) * p.K, sx8 + ulong(w) * (p.K / 8u), row, p.K, 1u, lane, acc);
            float v = neon_bfly(acc[0]);
            if (lane == 0u) tg_ex[sg] = v;
        }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        NeonTop t = neon_top_empty();
        for (uint i = 0u; i < 4u; ++i) if (tg_id[i] != neon_noid) neon_offer(t, tg_id[i], as_type<uint>(tg_ex[i]));
        NeonOutPos q = pos[w];
        if (t.error != 0u || t.b == neon_noid) q.forced = 1u;
        q.bar1 = as_type<float>(t.x); q.bar2 = as_type<float>(t.y);
        if (q.forced != 0u) { q.bar1 = -INFINITY; q.bar2 = -INFINITY; }
        pos[w] = q;
    }
}

template <uint KIND>
inline void neon_out_rescue(device const ushort *up, device const ushort *lo, device const uchar *meta,
                            device const float *x, device const float *sx8, device const NeonOutPos *pos,
                            device const float *ub, device const float *tmax, device NeonTop *tiles,
                            device uint *tile_surv, constant NeonOutParams &p, uint tile, uint tid, uint lane, uint sg,
                            threadgroup NeonTop *tg_top, threadgroup uint *tg_cnt) {
    uint V = p.V, K = p.K, W = p.W;
    uint forced[8];
    float bar2[8];
    bool skip = true;
    for (uint w = 0u; w < 8u; ++w) {
        forced[w] = w < W ? pos[w].forced : 0u;
        bar2[w] = w < W ? pos[w].bar2 : 0.0f;
        if (w < W && (forced[w] != 0u || !(tmax[ulong(tile) * W + w] < bar2[w]))) skip = false;
    }
    if (skip) {
        if (tid < W) tiles[ulong(tile) * W + tid] = neon_top_empty();
        if (tid == 0u) tile_surv[tile] = 0u;
        return;
    }
    NeonTop t = neon_top_empty();
    uint cnt = 0u;
    uint row0 = tile * 256u + sg * 32u;
    for (uint r = 0u; r < 32u; ++r) {
        uint row = row0 + r;
        if (row >= V) break;
        bool surv = false;
        for (uint w = 0u; w < 8u; ++w)
            if (w < W && (forced[w] != 0u || !(ub[ulong(w) * V + row] < bar2[w]))) surv = true;
        if (!surv) continue;
        cnt++;
        float acc[8];
        neon_plane_exact_lane<KIND>(up, lo, meta, x, sx8, row, K, W, lane, acc);
        for (uint w = 0u; w < 8u; ++w) {
            if (w < W) {
                float v = neon_bfly(acc[w]);
                if (lane == w) neon_offer(t, row, as_type<uint>(v));
            }
        }
    }
    if (lane < W) tg_top[sg * 8u + lane] = t;
    if (lane == 0u) tg_cnt[sg] = cnt;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid < W) {
        NeonTop f = neon_top_empty();
        for (uint g = 0u; g < 8u; ++g) neon_top_merge(f, tg_top[g * 8u + tid]);
        tiles[ulong(tile) * W + tid] = f;
    }
    if (tid == 0u) {
        uint s = 0u;
        for (uint g = 0u; g < 8u; ++g) s += tg_cnt[g];
        tile_surv[tile] = s;
    }
}

// W = 1 fused fast path: bound, survivor test against the hint threshold and exact rescue in
// ONE pass over the vocabulary. ub never leaves registers; the tile still publishes its top-4
// ub seeds and ub max (36 B/tile) for diagnostics and for the host's next hint set.
template <uint KIND>
inline void neon_out_w1(device const ushort *up, device const ushort *lo, device const uchar *meta,
                        device const float *erow2, device const float *xs, device const float *sx8,
                        device const NeonOutPos *pos, device const float *x, device const uint *ochan,
                        device const uint *olo, device NeonSeed *seeds, device float *tmax, device NeonTop *tiles,
                        device uint *tile_surv, constant NeonOutParams &p, uint tile, uint tid, uint lane, uint sg,
                        threadgroup NeonTop *tg_top, threadgroup uint *tg_cnt, threadgroup uint *tg_id,
                        threadgroup uint *tg_key, threadgroup float *tg_tm) {
    uint V = p.V, K = p.K;
    NeonOutPos q0 = pos[0];
    float theta = q0.bar2;
    uint forced = q0.forced;
    uint sid[4], skey[4];
    for (uint i = 0u; i < 4u; ++i) { sid[i] = neon_noid; skey[i] = 0u; }
    float tm = -INFINITY;
    NeonTop t = neon_top_empty();
    uint cnt = 0u;
    uint row0 = tile * 256u + sg * 32u;
    for (uint r = 0u; r < 32u; ++r) {
        uint row = row0 + r;
        if (row >= V) break;
        float acc[8];
        neon_out_surrogate<KIND>(up, meta, xs, sx8, x, ochan, olo, row, K, 1u, p.T, lane, acc);
        float u = neon_out_ub(neon_bfly(acc[0]), erow2[2u * row], erow2[2u * row + 1u], q0.xnorm, q0.xres);
        if (lane == 0u) {
            float um = u != u ? INFINITY : u;
            if (um > tm) tm = um;
            neon_seed_offer(sid, skey, row, neon_ub_key(u));
        }
        if (forced != 0u || !(u < theta)) {          // uniform: u is bitwise equal in every lane
            cnt++;
            float ex[8];
            neon_plane_exact_lane<KIND>(up, lo, meta, x, sx8, row, K, 1u, lane, ex);
            float v = neon_bfly(ex[0]);
            if (lane == 0u) neon_offer(t, row, as_type<uint>(v));
        }
    }
    if (lane == 0u) {
        tg_top[sg] = t; tg_cnt[sg] = cnt; tg_tm[sg] = tm;
        for (uint i = 0u; i < 4u; ++i) { tg_id[sg * 4u + i] = sid[i]; tg_key[sg * 4u + i] = skey[i]; }
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (tid == 0u) {
        NeonTop f = neon_top_empty();
        uint s = 0u, fid[4], fkey[4];
        float fm = -INFINITY;
        for (uint i = 0u; i < 4u; ++i) { fid[i] = neon_noid; fkey[i] = 0u; }
        for (uint g = 0u; g < 8u; ++g) {
            neon_top_merge(f, tg_top[g]);
            s += tg_cnt[g];
            if (tg_tm[g] > fm) fm = tg_tm[g];
            for (uint i = 0u; i < 4u; ++i) neon_seed_offer(fid, fkey, tg_id[g * 4u + i], tg_key[g * 4u + i]);
        }
        tiles[tile] = f;
        tile_surv[tile] = s;
        tmax[tile] = fm;
        for (uint i = 0u; i < 4u; ++i) { NeonSeed sd; sd.id = fid[i]; sd.key = fkey[i]; seeds[ulong(tile) * 4u + i] = sd; }
    }
}

#define NEON_OPREP_ARGS                                                                              \
    device const float *x [[buffer(0)]], device float *xs [[buffer(1)]],                            \
    device float *sx8 [[buffer(2)]], device NeonOutPos *pos [[buffer(3)]],                          \
    device const uint *omask [[buffer(4)]], device const uint *hints [[buffer(5)]],                 \
    device const ushort *up [[buffer(6)]], device const ushort *lo [[buffer(7)]],                   \
    device const uchar *meta [[buffer(8)]], constant NeonOutParams &p [[buffer(9)]],                \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]],           \
    uint lane [[thread_index_in_simdgroup]], uint sg [[simdgroup_index_in_threadgroup]]
kernel void neon_plane_prep_outlier_q6(NEON_OPREP_ARGS) {
    NEON_TG float red[16]; NEON_TG uint redb[8]; NEON_TG float tg_ex[4];
    neon_out_prep<6u>(x, xs, sx8, pos, omask, hints, up, lo, meta, p, tgp.x, tid, lane, sg, red, redb, tg_ex);
}
kernel void neon_plane_prep_outlier_q8(NEON_OPREP_ARGS) {
    NEON_TG float red[16]; NEON_TG uint redb[8]; NEON_TG float tg_ex[4];
    neon_out_prep<8u>(x, xs, sx8, pos, omask, hints, up, lo, meta, p, tgp.x, tid, lane, sg, red, redb, tg_ex);
}

#define NEON_OPASS1_ARGS                                                                             \
    device const ushort *up [[buffer(0)]], device const uchar *meta [[buffer(1)]],                  \
    device const float *erow2 [[buffer(2)]], device const float *xs [[buffer(3)]],                  \
    device const float *sx8 [[buffer(4)]], device const NeonOutPos *pos [[buffer(5)]],              \
    device float *ub [[buffer(6)]], device NeonSeed *seeds [[buffer(7)]],                           \
    device float *tmax [[buffer(8)]], device const float *x [[buffer(9)]],                          \
    device const uint *ochan [[buffer(10)]], device const uint *olo [[buffer(11)]],                 \
    constant NeonOutParams &p [[buffer(12)]],                                                       \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]],           \
    uint lane [[thread_index_in_simdgroup]], uint sg [[simdgroup_index_in_threadgroup]]
kernel void neon_plane_head_q6_outlier_pass1(NEON_OPASS1_ARGS) {
    NEON_TG uint tg_id[256]; NEON_TG uint tg_key[256]; NEON_TG float tg_tm[64];
    neon_out_pass1<6u>(up, meta, erow2, xs, sx8, pos, ub, seeds, tmax, x, ochan, olo, p, tgp.x, tid, lane, sg, tg_id, tg_key, tg_tm);
}
kernel void neon_plane_head_q8_outlier_pass1(NEON_OPASS1_ARGS) {
    NEON_TG uint tg_id[256]; NEON_TG uint tg_key[256]; NEON_TG float tg_tm[64];
    neon_out_pass1<8u>(up, meta, erow2, xs, sx8, pos, ub, seeds, tmax, x, ochan, olo, p, tgp.x, tid, lane, sg, tg_id, tg_key, tg_tm);
}

#define NEON_OSEED_ARGS                                                                              \
    device const ushort *up [[buffer(0)]], device const ushort *lo [[buffer(1)]],                   \
    device const uchar *meta [[buffer(2)]], device const float *x [[buffer(3)]],                    \
    device const float *sx8 [[buffer(4)]], device NeonOutPos *pos [[buffer(5)]],                    \
    device const NeonSeed *seeds [[buffer(6)]], constant NeonOutParams &p [[buffer(7)]],            \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]],           \
    uint lane [[thread_index_in_simdgroup]], uint sg [[simdgroup_index_in_threadgroup]]
kernel void neon_plane_head_q6_outlier_seed(NEON_OSEED_ARGS) {
    NEON_TG uint tg_id[1024]; NEON_TG uint tg_key[1024]; NEON_TG float tg_ex[4];
    neon_out_seed<6u>(up, lo, meta, x, sx8, pos, seeds, p, tgp.x, tid, lane, sg, tg_id, tg_key, tg_ex);
}
kernel void neon_plane_head_q8_outlier_seed(NEON_OSEED_ARGS) {
    NEON_TG uint tg_id[1024]; NEON_TG uint tg_key[1024]; NEON_TG float tg_ex[4];
    neon_out_seed<8u>(up, lo, meta, x, sx8, pos, seeds, p, tgp.x, tid, lane, sg, tg_id, tg_key, tg_ex);
}

#define NEON_ORESCUE_ARGS                                                                            \
    device const ushort *up [[buffer(0)]], device const ushort *lo [[buffer(1)]],                   \
    device const uchar *meta [[buffer(2)]], device const float *x [[buffer(3)]],                    \
    device const float *sx8 [[buffer(4)]], device const NeonOutPos *pos [[buffer(5)]],              \
    device const float *ub [[buffer(6)]], device const float *tmax [[buffer(7)]],                   \
    device NeonTop *tiles [[buffer(8)]], device uint *tile_surv [[buffer(9)]],                      \
    constant NeonOutParams &p [[buffer(10)]],                                                       \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]],           \
    uint lane [[thread_index_in_simdgroup]], uint sg [[simdgroup_index_in_threadgroup]]
kernel void neon_plane_head_q6_outlier_rescue(NEON_ORESCUE_ARGS) {
    NEON_TG NeonTop tg_top[64]; NEON_TG uint tg_cnt[8];
    neon_out_rescue<6u>(up, lo, meta, x, sx8, pos, ub, tmax, tiles, tile_surv, p, tgp.x, tid, lane, sg, tg_top, tg_cnt);
}
kernel void neon_plane_head_q8_outlier_rescue(NEON_ORESCUE_ARGS) {
    NEON_TG NeonTop tg_top[64]; NEON_TG uint tg_cnt[8];
    neon_out_rescue<8u>(up, lo, meta, x, sx8, pos, ub, tmax, tiles, tile_surv, p, tgp.x, tid, lane, sg, tg_top, tg_cnt);
}

#define NEON_OW1_ARGS                                                                                \
    device const ushort *up [[buffer(0)]], device const ushort *lo [[buffer(1)]],                   \
    device const uchar *meta [[buffer(2)]], device const float *erow2 [[buffer(3)]],                \
    device const float *xs [[buffer(4)]], device const float *sx8 [[buffer(5)]],                    \
    device const NeonOutPos *pos [[buffer(6)]], device const float *x [[buffer(7)]],                \
    device const uint *ochan [[buffer(8)]], device const uint *olo [[buffer(9)]],                   \
    device NeonSeed *seeds [[buffer(10)]], device float *tmax [[buffer(11)]],                       \
    device NeonTop *tiles [[buffer(12)]], device uint *tile_surv [[buffer(13)]],                    \
    constant NeonOutParams &p [[buffer(14)]],                                                       \
    uint3 tgp [[threadgroup_position_in_grid]], uint tid [[thread_index_in_threadgroup]],           \
    uint lane [[thread_index_in_simdgroup]], uint sg [[simdgroup_index_in_threadgroup]]
kernel void neon_plane_head_q6_outlier_w1(NEON_OW1_ARGS) {
    NEON_TG NeonTop tg_top[8]; NEON_TG uint tg_cnt[8]; NEON_TG uint tg_id[32]; NEON_TG uint tg_key[32]; NEON_TG float tg_tm[8];
    neon_out_w1<6u>(up, lo, meta, erow2, xs, sx8, pos, x, ochan, olo, seeds, tmax, tiles, tile_surv, p, tgp.x, tid, lane, sg,
                    tg_top, tg_cnt, tg_id, tg_key, tg_tm);
}
kernel void neon_plane_head_q8_outlier_w1(NEON_OW1_ARGS) {
    NEON_TG NeonTop tg_top[8]; NEON_TG uint tg_cnt[8]; NEON_TG uint tg_id[32]; NEON_TG uint tg_key[32]; NEON_TG float tg_tm[8];
    neon_out_w1<8u>(up, lo, meta, erow2, xs, sx8, pos, x, ochan, olo, seeds, tmax, tiles, tile_surv, p, tgp.x, tid, lane, sg,
                    tg_top, tg_cnt, tg_id, tg_key, tg_tm);
}

kernel void neon_plane_head_outlier_merge(device const NeonTop *tiles [[buffer(0)]],
                                          device NeonPick *picks [[buffer(1)]],
                                          constant NeonOutParams &p [[buffer(2)]],
                                          uint3 tgp [[threadgroup_position_in_grid]],
                                          uint tid [[thread_index_in_threadgroup]]) {
    NEON_TG NeonTop work[256];
    uint w = tgp.x;
    NeonTop t = neon_top_empty();
    for (uint i = tid; i < p.ntiles; i += 256u) neon_top_merge(t, tiles[ulong(i) * p.W + w]);
    work[tid] = t;
    for (uint step = 128u; step > 0u; step >>= 1) {
        threadgroup_barrier(mem_flags::mem_threadgroup);
        if (tid < step) { neon_top_merge(t, work[tid + step]); work[tid] = t; }
    }
    if (tid == 0u) {
        NeonPick q;
        q.best_id = t.a; q.best_logit = as_type<float>(t.x); q.runner_up_logit = as_type<float>(t.y); q.error = t.error;
        picks[w] = q;
    }
}
