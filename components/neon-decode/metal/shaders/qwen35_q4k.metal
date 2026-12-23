// SPDX-License-Identifier: Apache-2.0
// Qwen3.5-9B (Recipe G). See PARITY-AUDIT.md for dispatch decisions.
// b13468 uses distinct arithmetic for get_rows, packed decode and matrix
// staging. The serial CPU oracle is a semantic reference, not a bitwise
// Metal substitute. Built offline where available; otherwise build.rs
// inlines the shared header in the SHA-pinned source for the Apple driver.
#include <metal_stdlib>
using namespace metal;

// ---- scalar params (mirror of Q35MetalParams in qwen35_metal_abi.h) ----
struct Q35P {
    uint kind;
    uint kind2;
    uint cols;
    uint rows;
    uint R;
    uint x_off;
    uint y_off;
    uint w_row0;
    uint pos0;
    uint seq;
    uint hd;
    uint rope_dim;
    uint chunk;
    uint gate_mode;
    uint conv_k;
    uint rank;
    uint groups;
    uint state;
    uint kv_heads;
    uint heads;
    uint cap;
    uint stride;
    uint hstride;
    uint gate_off;
    ulong off0;
    ulong off1;
    float eps;
    float scale;
    float theta_scale;
    float out_scale;
};

// ---- scalar operations -----------------------------------------------------
#include "../qwen35_blocks.h"
static inline float q_sigmoid(float x) { return 1.0f / (1.0f + exp(-x)); }
static inline float q_silu(float x) { return x / (1.0f + exp(-x)); }

// Eight hardware SIMD groups. All 256 lanes participate in the barrier;
// only the caller's thread zero consumes the final reduction.
static inline float q_tg_reduce_sum(float v, threadgroup float *tmp, uint tid) {
    float s = simd_sum(v);
    if ((tid & 31u) == 0) tmp[tid >> 5] = s;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    return simd_sum(tid < 8u ? tmp[tid] : 0.0f);
}
static inline float q_tg_reduce_max(float v, threadgroup float *tmp, uint tid) {
    float s = simd_max(v);
    if ((tid & 31u) == 0) tmp[tid >> 5] = s;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    return simd_max(tid < 8u ? tmp[tid] : -3.4028235e38f);
}

// Match the RMS vector width and two simd_sum stages of norm.metal.
// The Q/K epilogue may have more threads than there are float4s.
static inline float q_norm(device const float *x, uint n, float eps, uint tid,
                           uint nt, threadgroup float *scratch) {
    float partial = 0.0f;
    if ((n & 3u) == 0u) {
        device const float4 *p4 = reinterpret_cast<device const float4 *>(x);
        for (uint i = tid; i < n/4; i += nt) partial += dot(p4[i], p4[i]);
    } else {
        for (uint i = tid; i < n; i += nt) partial += x[i]*x[i];
    }
    float sg = simd_sum(partial);
    uint lane = tid & 31u;
    if (lane == 0) scratch[tid >> 5] = sg;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    return q_rms_scale(simd_sum(lane < nt/32 ? scratch[lane] : 0.f), n, eps);
}

// Like the short FWHT path, scale at entry, then perform low bits
// inside a SIMD group. The wider stages pair adjacent register banks.
static inline void q_hadamard(threadgroup float *sbuf, uint n, uint chunk, uint tid) {
    if (!chunk) return;
    float scale = 1.0f / sqrt(float(chunk));
    if (chunk <= 256u) {
        uint lane = tid & 31u, width = chunk >> 5;
        for (uint base = (tid >> 5)*chunk; base < n; base += 8*chunk) {
            float bank[8];
            for (uint i = 0; i < width; ++i) {
                float v = sbuf[base + i*32 + lane]*scale;
                for (uint s = 1; s < 32; s *= 2) {
                    float peer = simd_shuffle_xor(v, ushort(s));
                    v = q_fwht_lane(v, peer, lane & s);
                }
                bank[i] = v;
            }
            for (uint s = 1; s < width; s *= 2) {
                for (uint i = 0; i < width; ++i) if (!(i & s)) {
                    float a = bank[i], b = bank[i+s];
                    bank[i] = a+b;
                    bank[i+s] = a-b;
                }
            }
            for (uint i = 0; i < width; ++i) sbuf[base + i*32 + lane] = bank[i];
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
        return;
    }
    for (uint i = tid; i < n; i += 256u) sbuf[i] *= scale;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint step = 1; step < chunk; step *= 2) {
        for (uint i = tid; i < n/2; i += 256u) {
            uint u = 2*(i & ~(step-1u)) + (i & (step-1u));
            float a = sbuf[u], b = sbuf[u+step];
            sbuf[u] = step < 32u ? q_fwht_lane(a, b, 0) : a+b;
            sbuf[u+step] = a-b;
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
}

// ---- embedding gather -------------------------------------------------------
// One thread per output element; rows whose token id falls outside this
// segment's row range are skipped (host dispatches once per segment).
kernel void q35_embed(device const uchar *w [[buffer(0)]],
                      device const uint *ids [[buffer(1)]],
                      device float *out [[buffer(2)]],
                      constant Q35P &p [[buffer(3)]],
                      uint gid [[thread_position_in_grid]]) {
    uint total = p.R * p.cols;
    if (gid >= total) return;
    uint t = gid / p.cols;
    uint e = gid % p.cols;
    uint id = ids[p.x_off + t];
    if (id < p.w_row0 || id >= p.w_row0 + p.rows) return;
    uint base = (id - p.w_row0) * p.cols;
    out[gid] = q_stage_elem(w, p.kind, base + e, p.kind2);
}

// ---- single-row projections incl. LM head ----------------------------------
kernel void q35_matvec(device const uchar *w [[buffer(0)]],
                       device const float *x [[buffer(1)]],
                       device float *y [[buffer(2)]],
                       constant Q35P &p [[buffer(3)]],
                       uint tid [[thread_index_in_threadgroup]],
                       uint tg [[threadgroup_position_in_grid]]) {
    uint row = tg * 8 + (tid >> 5), lane = tid & 31u;
    if (row >= p.rows) return;
    device const float *src = x + p.x_off;
    float part = 0.f;
    if (p.kind == 12u || p.kind == 13u) {
        uint five = p.kind == 13u;
        device const uchar *b = w + row*(p.cols/256)*(five ? 176u : 144u);
        part = five ? q_mv45(b, src, p.cols, lane, 1) : q_mv45(b, src, p.cols, lane, 0);
    } else if (p.kind == 14u) {
        part = q_mv6(w + row*(p.cols/256)*210, src, p.cols, lane);
    } else {
        for (uint i = lane; i < p.cols; i += 32) part += q_read_elem(w, p.kind, row*p.cols+i)*src[i];
    }
    float value = simd_sum(part);
    if (!lane) y[p.y_off + row] = value;
}

// Q8_0 alpha/beta projections: four SIMD groups cooperate on a row pair.
kernel void q35_matvec8(device const uchar *w [[buffer(0)]],
                        device const float *x [[buffer(1)]],
                        device float *y [[buffer(2)]],
                        constant Q35P &p [[buffer(3)]],
                        uint tid [[thread_index_in_threadgroup]],
                        uint tg [[threadgroup_position_in_grid]]) {
    threadgroup float partial[8];
    uint row = tg*2, sg = tid >> 5, lane = tid & 31u, pitch = (p.cols/32)*34;
    for (uint i = 0; i < 2; ++i) {
        float a = row+i < p.rows ? q_mv8(w + (row+i)*pitch, x + p.x_off, p.cols, tid) : 0.f;
        float s = simd_sum(a);
        if (!lane) partial[4*i+sg] = s;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (sg < 2 && row+sg < p.rows) {
        float v = simd_sum(lane < 4 ? partial[sg*4+lane] : 0.f);
        if (!lane) y[p.y_off+row+sg] = v;
    }
}

// ---- prefill: SIMD matrix multiply on 32x32x32 tiles ------------------------
// Each of 8 SIMD groups accumulates a disjoint 8x16 result. Load W in
// GGML row order and transpose in registers. Zero-fill edge fragments;
// a bounded final scatter handles R<32 and short projections such as beta.
template<typename T, typename Frag>
static inline void q_tile(device const uchar *w, device const float *x, device float *y,
                          constant Q35P &p, uint tid, uint2 tg,
                          threadgroup T *a, threadgroup T *b, threadgroup float *result) {
    uint tx = tg.x * 32u, wy = tg.y * 32u;
    uint group = tid >> 5, r0 = (group >> 1)*8, c0 = (group & 1u)*16;
    simdgroup_float8x8 lo = make_filled_simdgroup_matrix<float, 8, 8>(0.f);
    simdgroup_float8x8 hi = make_filled_simdgroup_matrix<float, 8, 8>(0.f);
    for (uint k0 = 0; k0 < p.cols; k0 += 32) {
        for (uint idx = tid; idx < 1024; idx += 256) {
            uint i = idx >> 5, k = k0 + (idx & 31u);
            a[idx] = T(tx+i < p.R && k < p.cols ? x[p.x_off + (tx+i)*p.cols + k] : 0.f);
            b[idx] = T(wy+i < p.rows && k < p.cols ? q_stage_elem(w, p.kind, (wy+i)*p.cols + k, p.kind2) : 0.f);
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
#pragma clang loop unroll(full)
        for (uint k = 0; k < 32; k += 8) {
            Frag lhs, rhs0, rhs1;
            simdgroup_load(lhs, a + r0*32 + k, 32, ulong2(0, 0), false);
            simdgroup_load(rhs0, b + c0*32 + k, 32, ulong2(0, 0), true);
            simdgroup_load(rhs1, b + (c0+8)*32 + k, 32, ulong2(0, 0), true);
            simdgroup_multiply_accumulate(lo, lhs, rhs0, lo);
            simdgroup_multiply_accumulate(hi, lhs, rhs1, hi);
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
    simdgroup_store(lo, result + r0*32 + c0, 32, ulong2(0, 0), false);
    simdgroup_store(hi, result + r0*32 + c0 + 8, 32, ulong2(0, 0), false);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint idx = tid; idx < 1024; idx += 256) {
        uint r = tx + (idx >> 5), c = wy + (idx & 31u);
        if (r < p.R && c < p.rows) y[p.y_off + r*p.stride + c] = result[idx];
    }
}

kernel void q35_gemm(device const uchar *w [[buffer(0)]],
                     device const float *x [[buffer(1)]],
                     device float *y [[buffer(2)]],
                     constant Q35P &p [[buffer(3)]],
                     uint tid [[thread_index_in_threadgroup]],
                     uint2 tg [[threadgroup_position_in_grid]]) {
    threadgroup float a[1024], b[1024], result[1024];
    if (p.gate_mode == 0u && (p.kind == 12u || p.kind == 13u || p.kind == 14u || p.kind == 8u)) {
        // Stock Metal K-quant GEMM stages half inputs and accumulates F32.
        q_tile<half, simdgroup_half8x8>(w, x, y, p, tid, tg,
            reinterpret_cast<threadgroup half *>(a), reinterpret_cast<threadgroup half *>(b), result);
    } else {
        q_tile<float, simdgroup_float8x8>(w, x, y, p, tid, tg, a, b, result);
    }
}

// Packed 32-token x 64-output tile. Four SIMD groups own disjoint
// 16x32 rectangles. Each group reuses a 2x4 grid of input fragments;
// each accumulator sees exactly the same ascending K fragments as q_tile.
kernel void q35_gemm64(device const uchar *w [[buffer(0)]],
                       device const float *x [[buffer(1)]],
                       device float *y [[buffer(2)]],
                       constant Q35P &p [[buffer(3)]],
                       uint tid [[thread_index_in_threadgroup]],
                       uint2 tg [[threadgroup_position_in_grid]]) {
    threadgroup float tile[2048]; // reuse for bounded edge stores
    threadgroup half *a = reinterpret_cast<threadgroup half *>(tile);
    threadgroup half *b = a + 1024;
    uint r = tg.x*32, c = tg.y*64;
    uint sr = (tid >> 6)*16, sc = ((tid >> 5) & 1u)*32;
    simdgroup_float8x8 acc[8];
#pragma clang loop unroll(full)
    for (uint i = 0; i < 8; ++i) acc[i] = make_filled_simdgroup_matrix<float, 8, 8>(0.f);
    for (uint k = 0; k < p.cols; k += 32) {
        uint wr = c + (tid >> 1), xr = r + (tid >> 2);
        float v[16];
        q_unpack16(w, p.kind, min(wr, p.rows-1)*p.cols + k + 16*(tid & 1u), p.kind2, v);
        device const float *xp = x + p.x_off + min(xr, p.R-1)*p.cols + k + 8*(tid & 3u);
        threadgroup_barrier(mem_flags::mem_threadgroup);
#pragma clang loop unroll(full)
        for (uint i = 0; i < 8; ++i) a[tid*8 + i] = half(xp[i]);
#pragma clang loop unroll(full)
        for (uint i = 0; i < 16; ++i) b[tid*16 + i] = half(v[i]);
        threadgroup_barrier(mem_flags::mem_threadgroup);
#pragma clang loop unroll(full)
        for (uint kk = 0; kk < 32; kk += 8) {
            simdgroup_half8x8 lhs[2], rhs;
            simdgroup_load(lhs[0], a + sr*32 + kk, 32, ulong2(0), false);
            simdgroup_load(lhs[1], a + (sr+8)*32 + kk, 32, ulong2(0), false);
#pragma clang loop unroll(full)
            for (uint i = 0; i < 4; ++i) {
                simdgroup_load(rhs, b + (sc+8*i)*32 + kk, 32, ulong2(0), true);
                simdgroup_multiply_accumulate(acc[i], lhs[0], rhs, acc[i]);
                simdgroup_multiply_accumulate(acc[4+i], lhs[1], rhs, acc[4+i]);
            }
        }
    }
    if (r+32 <= p.R && c+64 <= p.rows && ((p.y_off | p.stride) & 3u) == 0) {
#pragma clang loop unroll(full)
        for (uint i = 0; i < 8; ++i) {
            uint off = (r+sr+8*(i>>2))*p.stride + c+sc+8*(i&3u);
            simdgroup_store(acc[i], y + p.y_off + off, p.stride, ulong2(0), false);
        }
    } else {
        threadgroup_barrier(mem_flags::mem_threadgroup);
#pragma clang loop unroll(full)
        for (uint i = 0; i < 8; ++i) {
            uint off = (sr+8*(i>>2))*64 + sc+8*(i&3u);
            simdgroup_store(acc[i], tile + off, 64, ulong2(0), false);
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
        for (uint i = tid; i < 2048; i += 128) {
            uint row = r + (i >> 6), col = c + (i & 63u);
            if (row < p.R && col < p.rows) y[p.y_off + row*p.stride + col] = tile[i];
        }
    }
}

// ---- RMSNorm rows: one threadgroup per row ---------------------------------
kernel void q35_rmsnorm(device const float *x [[buffer(0)]],
                        device const uchar *w [[buffer(1)]],
                        device float *y [[buffer(2)]],
                        constant Q35P &p [[buffer(3)]],
                        uint tid [[thread_index_in_threadgroup]],
                        uint tg [[threadgroup_position_in_grid]],
                        uint ntg [[threads_per_threadgroup]]) {
    threadgroup float sred[32];
    uint base = tg * p.cols;
    device const float *row = x + p.x_off + base;
    float scale = q_norm(row, p.cols, p.eps, tid, ntg, sred);
    for (uint i = tid; i < p.cols; i += ntg) {
        y[p.y_off + base + i] = (row[i] * scale) * q_read_elem(w, p.kind, i);
    }
}

// ---- residual add (x += y), flat --------------------------------------------
kernel void q35_add(device float *x [[buffer(0)]],
                    device const float *y [[buffer(1)]],
                    constant Q35P &p [[buffer(2)]],
                    uint gid [[thread_position_in_grid]]) {
    uint n = p.R * p.cols;
    if (gid >= n) return;
    x[gid] = x[p.x_off + gid] + y[p.y_off + gid];
}

// ---- SwiGLU in place on the gate buffer: silu(gate) * up --------------------
kernel void q35_swiglu(device float *gate [[buffer(0)]],
                       device const float *up [[buffer(1)]],
                       constant Q35P &p [[buffer(2)]],
                       uint gid [[thread_position_in_grid]]) {
    uint n = p.R * p.cols;
    if (gid >= n) return;
    float g = gate[gid];
    gate[gid] = q_silu(g) * up[gid];
}

// ---- GDN causal conv1d + SiLU ----------------------------------------------
// Thread per (token, channel).  Window element j reads local token
// t-(K-1)+j; negative local rows come from the persistent history
// buffer ([slot][channel], slot 0 oldest) holding the K-1 rows before
// this chunk.  Weight element (c*K + j), tap 0 = oldest.
static inline float q_window(device const float *qkv,
                             device const float *hist,
                             constant Q35P &p,
                             uint t, uint c, uint j) {
    int s = int(t) - int(p.conv_k - 1u) + int(j);
    if (s >= 0) return qkv[uint(s) * p.cols + c];
    if (p.conv_k > 1u) return hist[uint(int(p.conv_k - 1u) + s) * p.cols + c];
    return 0.0f;
}

kernel void q35_conv1d(device const float *qkv [[buffer(0)]],
                       device const float *hist [[buffer(1)]],
                       device const uchar *cw [[buffer(2)]],
                       device float *out [[buffer(3)]],
                       constant Q35P &p [[buffer(4)]],
                       uint gid [[thread_position_in_grid]]) {
    uint total = p.R * p.cols;
    if (gid >= total) return;
    uint t = gid / p.cols;
    uint c = gid % p.cols;
    float sumf;
    if (p.conv_k == 4u) {
        float4 xs = float4(q_window(qkv, hist, p, t, c, 0u),
                           q_window(qkv, hist, p, t, c, 1u),
                           q_window(qkv, hist, p, t, c, 2u),
                           q_window(qkv, hist, p, t, c, 3u));
        float4 ws = float4(q_read_elem(cw, p.kind, c * 4u + 0u),
                           q_read_elem(cw, p.kind, c * 4u + 1u),
                           q_read_elem(cw, p.kind, c * 4u + 2u),
                           q_read_elem(cw, p.kind, c * 4u + 3u));
        sumf = dot(xs, ws);
    } else {
        float acc = 0.0f;
        for (uint j = 0u; j < p.conv_k; ++j) {
            acc += q_window(qkv, hist, p, t, c, j)
                 * q_read_elem(cw, p.kind, c * p.conv_k + j);
        }
        sumf = acc;
    }
    out[gid] = q_silu(sumf);
}

// ---- conv history update: hist_new = last K-1 qkv rows of this chunk -------
// Falls back to hist_old rows when the chunk has fewer than K-1 tokens.
kernel void q35_conv_hist_update(device const float *qkv [[buffer(0)]],
                                 device const float *hist_old [[buffer(1)]],
                                 device float *hist_new [[buffer(2)]],
                                 constant Q35P &p [[buffer(3)]],
                                 uint gid [[thread_position_in_grid]]) {
    uint slots = p.conv_k - 1u;
    uint total = slots * p.cols;
    if (gid >= total) return;
    uint slot = gid / p.cols;
    uint c = gid % p.cols;
    int src = int(p.R) - int(slots) + int(slot);
    float v;
    if (src >= 0) {
        v = qkv[uint(src) * p.cols + c];
    } else {
        v = hist_old[uint(int(slots) + src) * p.cols + c];
    }
    hist_new[slot * p.cols + c] = v;
}

// Normalize each distinct convolved Q/K row once, before it fans out
// to multiple heads and all state rows. Q and K are contiguous [group][dk].
kernel void q35_gdn_prepare(device float *conv [[buffer(0)]],
                            device float *beta [[buffer(1)]],
                            device float *alpha [[buffer(2)]],
                            device const uchar *dt [[buffer(3)]],
                            device const uchar *a [[buffer(4)]],
                            constant Q35P &p [[buffer(5)]],
                            uint tid [[thread_index_in_threadgroup]],
                            uint tg [[threadgroup_position_in_grid]],
                            uint ntg [[threads_per_threadgroup]]) {
    threadgroup float part[8];
    uint t = tg / (2*p.groups), h = tg % (2*p.groups);
    device float *row = conv + t*p.cols + h*p.state;
    float scale = q_norm(row, p.state, p.eps, tid, ntg, part);
    threadgroup_barrier(mem_flags::mem_device);
    for (uint i = tid; i < p.state; i += ntg) row[i] = (row[i]*scale)*p.scale;
    if (h == 0) {
        for (uint hv = tid; hv < p.rank; hv += ntg) {
            uint j = t*p.rank + hv;
            beta[j] = q_sigmoid(beta[j]);
            float biased = alpha[j] + q_read_elem(dt, p.kind, hv);
            alpha[j] = exp(q_softplus(biased)*q_read_elem(a, p.kind2, hv));
        }
    }
}

// One SIMD group owns one contiguous transposed state row. With dk=128
// each lane reduces FOUR ADJACENT columns, not columns 32 apart. No
// threadgroup synchronization is needed during the causal scan.
template<uint N>
static inline void q_scan(device const float *conv, device const float *beta,
                          device const float *decay, device float *state,
                          device float *core, constant Q35P &p, uint j, uint lane) {
    uint dk = p.state, hv = j / dk;
    if (hv >= p.rank) return;
    uint start = lane*N;
    ulong base = p.off0 + ulong(j)*dk;
    float st[N];
#pragma clang loop unroll(full)
    for (uint i = 0; i < N; ++i) st[i] = start+i < dk ? state[base+start+i] : 0.f;
    uint keys = p.groups*dk;
    uint qoff = (hv % p.groups)*dk;
    float scale = 1.f/sqrt(float(dk));
    for (uint t = 0; t < p.R; ++t) {
        device const float *mix = conv + t*p.cols;
        float pred = 0.f, key[N];
        uint gate = t*p.rank + hv;
#pragma clang loop unroll(full)
        for (uint i = 0; i < N; ++i) {
            key[i] = start+i < dk ? mix[keys+qoff+start+i] : 0.f;
            st[i] *= decay[gate];
            pred += st[i]*key[i];
        }
        float delta = q_gdn_delta(mix[2*keys+j], simd_sum(pred), beta[gate]);
        float y = 0.f;
#pragma clang loop unroll(full)
        for (uint i = 0; i < N; ++i) {
            st[i] = q_gdn_update(st[i], delta, key[i]);
            float q = start+i < dk ? mix[qoff+start+i] : 0.f;
            y += st[i]*q;
        }
        float result = simd_sum(y)*scale;
        if (!lane) core[t*p.rank*dk+j] = result;
    }
#pragma clang loop unroll(full)
    for (uint i = 0; i < N; ++i) if (start+i < dk) state[base+start+i] = st[i];
}

kernel void q35_gdn_step(device const float *conv [[buffer(0)]],
                         device const float *beta [[buffer(1)]],
                         device const float *decay [[buffer(2)]],
                         device float *state [[buffer(3)]],
                         device float *core [[buffer(4)]],
                         constant Q35P &p [[buffer(5)]],
                         uint gid [[thread_position_in_grid]]) {
    if (p.state == 128) q_scan<4>(conv, beta, decay, state, core, p, gid>>5, gid&31u);
    else q_scan<8>(conv, beta, decay, state, core, p, gid>>5, gid&31u);
}

// ---- GDN gated RMSNorm: rmsnorm(core, ssm_norm) * silu(z), per v-head ------
kernel void q35_gated_rmsnorm(device const float *core [[buffer(0)]],
                              device const float *z [[buffer(1)]],
                              device const uchar *w [[buffer(2)]],
                              device float *out [[buffer(3)]],
                              constant Q35P &p [[buffer(4)]],
                              uint tid [[thread_index_in_threadgroup]],
                              uint tg [[threadgroup_position_in_grid]]) {
    threadgroup float sred[8];
    uint base = tg * p.hd;
    float scale = q_norm(core + base, p.hd, p.eps, tid, 32, sred);
    for (uint i = tid; i < p.hd; i += 32u) {
        float v = (core[base+i] * scale) * q_read_elem(w, p.kind, i);
        out[base+i] = v * q_silu(z[base+i]);
    }
}

// ---- Q/K fused epilogue: RMSNorm -> MRoPE-NeoX -> Hadamard(chunk_k) -------
// One threadgroup per (token, head).  src row stride = p.stride,
// per-head stride = p.hstride (Q fused form: head block holds
// [q_h | gate_h], q part at offset 0; separate form: contiguous).
// scale field carries freq_base for the rope pow().
// Output dst is the contiguous rotated head vector [token][head][hd].
kernel void q35_qk_norm_rope_had(device const float *src [[buffer(0)]],
                                 device const uchar *nw [[buffer(1)]],
                                 device float *dst [[buffer(2)]],
                                 constant Q35P &p [[buffer(3)]],
                                 uint tid [[thread_index_in_threadgroup]],
                                 uint tg [[threadgroup_position_in_grid]]) {
    threadgroup float s0[2048];
    threadgroup float sred[8];
    // Host sets p.heads to the head count of this invocation (Q: heads,
    // K: kv_heads) so the packed output layout is [token][head][hd].
    uint head_count = p.heads;
    if (head_count == 0u) return;
    uint token = tg / head_count;
    uint head = tg % head_count;
    uint base = token * p.stride + head * p.hstride;
    uint hd = p.hd;
    device const float *row = src + p.x_off + base;
    float scale = q_norm(row, hd, p.eps, tid, 256, sred);
    for (uint e = tid; e < hd; e += 256u) s0[e] = (row[e]*scale)*q_read_elem(nw, p.kind, e);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    // Text positions on all active axes are identical. One thread owns
    // each NEOX pair; the non-rotary tail of s0 is already in place.
    uint pairs = p.rope_dim/2;
    float pos = float(p.pos0 + token);
    for (uint i = tid; i < pairs; i += 256) {
        float theta = pos * pow(p.scale, (-1.f/float(p.rope_dim))*float(2*i));
        float cs = cos(theta), sn = sin(theta);
        float a = s0[i], b = s0[i+pairs];
        s0[i] = a*cs - b*sn;
        s0[i+pairs] = a*sn + b*cs;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    q_hadamard(s0, hd, p.chunk, tid);
    uint obase = token * p.heads * hd + head * hd;
    // K path: caller sets heads := kv_heads so the output packs per token.
    for (uint e = tid; e < hd; e += 256u) {
        dst[p.y_off + obase + e] = s0[e];
    }
}

// ---- Q8_0 KV store: optional V Hadamard(64) then quantize ------------------
// One threadgroup per (token, kv_head).  dst is the layer KV buffer;
// off0 = layer byte offset, cap = token capacity stride.
kernel void q35_kv_store(device const float *src [[buffer(0)]],
                         device uchar *kv [[buffer(1)]],
                         constant Q35P &p [[buffer(2)]],
                         uint tid [[thread_index_in_threadgroup]],
                         uint tg [[threadgroup_position_in_grid]]) {
    threadgroup float sbuf[2048];
    uint token = tg / p.kv_heads;
    uint kh = tg % p.kv_heads;
    uint hd = p.hd;
    uint base = token * p.stride + kh * hd;
    for (uint e = tid; e < hd; e += 256u) sbuf[e] = src[p.x_off + base + e];
    threadgroup_barrier(mem_flags::mem_threadgroup);
    q_hadamard(sbuf, hd, p.chunk, tid);
    uint per_token = (hd / 32u) * 34u;
    ulong tok_off = p.off0 + ulong(token + p.pos0) * ulong(p.kv_heads) * ulong(per_token) + ulong(kh) * ulong(per_token);
    // SIMD group = one independent GGML block. Quantize with the F32
    // scale, not the rounded half subsequently used by attention.
    uint lane = tid & 31u;
    for (uint blk = tid >> 5; blk < hd / 32u; blk += 8u) {
        float v = sbuf[blk*32 + lane];
        float d = q_kv_scale(simd_max(fabs(v)));
        ulong off = tok_off + ulong(blk)*34u;
        if (lane == 0) {
            ushort bits = as_type<ushort>(half(d));
            kv[off] = uchar(bits & 255u);
            kv[off+1] = uchar(bits >> 8);
        }
        int code = q_kv_code(v, d);
        kv[off+2+lane] = uchar(code & 255);
    }
}

static inline float q_q8_elem(device const uchar *kc, uint e) {
    uint blk = e >> 5;
    uint r = e & 31u;
    device const uchar *b = kc + blk * 34u;
    float d = q_load_half(b);
    return float(q_i8(b[2u + r])) * d;
}

// Read four adjacent signed codes. The KV cache itself remains Q8_0;
// both flash paths consume rounded half operands, not float dequants.
static inline half4 q_kv4(device const uchar *row, uint i) {
    device const uchar *b = row + 34*(i >> 3);
    device const packed_char4 *code = reinterpret_cast<device const packed_char4 *>(b+2);
    return half4(float4(code[i & 7u]) * q_load_half(b));
}

// b13468 on Apple9: dk=dv=256 uses one 32-lane dot below 1024
// padded KV rows and four 8-lane dots thereafter. KV padding is 256.
template<uint NE>
static inline float2 q_vec_stripe(device const float4 *q, device const uchar *kc,
                                 device const uchar *vc, constant Q35P &p,
                                 uint row, uint start, uint step, uint lane,
                                 threadgroup float *w, threadgroup float4 *o) {
    constexpr uint width = 32/NE;
    uint x = lane % width, y = lane / width;
    uint h = row % p.heads, kh = h*p.kv_heads/p.heads;
    uint limit = p.pos0 + row/p.heads + 1;
    uint pitch = p.kv_heads*272;
    ulong base = p.off0 + kh*272;
    float m = -1.e30f, sum = 0.f;
    o[lane] = o[lane+32] = float4(0.f);
    simdgroup_barrier(mem_flags::mem_threadgroup);
    for (uint s = start; s < limit; s += step) {
        for (uint j = 0; j < 32; j += NE) {
            uint pos = s+j+y;
            float a = 0.f;
            if (pos < limit) {
                device const uchar *k = kc + base + pos*pitch;
#pragma clang loop unroll(full)
                for (uint z = 0; z < 64/width; ++z) {
                    uint i = x + width*z;
                    a += dot(float4(q_kv4(k, i)), float4(half4(q[row*64+i])));
                }
            }
            if (NE == 1) {
                a = simd_sum(a);
            } else {
                a += simd_shuffle_down(a, 4);
                a += simd_shuffle_down(a, 2);
                a += simd_shuffle_down(a, 1);
            }
            if (!x) w[j+y] = pos < limit ? a*p.scale : -1.e30f;
        }
        simdgroup_barrier(mem_flags::mem_threadgroup);
        float score = w[lane];
        float next = simd_max(max(m, score));
        float retain = exp(m-next), prob = exp(score-next);
        sum = sum*retain + simd_sum(prob);
        m = next;
        w[lane] = prob;
        simdgroup_barrier(mem_flags::mem_threadgroup);
        for (uint i = x; i < 64; i += width) {
            float4 pv = 0.f;
            for (uint j = y; j < 32; j += NE) {
                if (s+j < limit) pv += float4(q_kv4(vc + base + (s+j)*pitch, i))*w[j];
            }
            if (NE == 4) {
#pragma clang loop unroll(full)
                for (uint c = 0; c < 4; ++c) {
                    pv[c] += simd_shuffle_down(pv[c], 16);
                    pv[c] += simd_shuffle_down(pv[c], 8);
                }
            }
            if (!y) o[i] = o[i]*retain + pv;
        }
        simdgroup_barrier(mem_flags::mem_threadgroup);
    }
    return float2(sum,m);
}

// Each scratch row holds 64 float4s plus (sum,max) per partition,
// stripes interleaved by partition.
kernel void q35_fa_vec(device const float4 *q [[buffer(0)]],
                       device const uchar *kc [[buffer(1)]],
                       device const uchar *vc [[buffer(2)]],
                       device float4 *tmp [[buffer(3)]],
                       constant Q35P &p [[buffer(4)]],
                       uint tid [[thread_index_in_threadgroup]],
                       uint tg [[threadgroup_position_in_grid]],
                       uint ntg [[threads_per_threadgroup]]) {
    threadgroup float weights[128];
    threadgroup float4 partial[4*64];
    threadgroup float2 stats[4];
    uint sg = tid >> 5, lane = tid & 31u;
    uint groups = ntg >> 5, row = tg >> 5, stripe = tg & 31u;
    uint start = (stripe*groups + sg)*32, step = 1024*groups;
    threadgroup float *w = weights + sg*32;
    threadgroup float4 *o = partial + sg*64;
    float2 sm;
    if (p.pos0+p.R <= 768) sm = q_vec_stripe<1>(q,kc,vc,p,row,start,step,lane,w,o);
    else sm = q_vec_stripe<4>(q,kc,vc,p,row,start,step,lane,w,o);
    if (!lane) stats[sg] = sm;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint d = groups/2; d; d >>= 1) {
        if (sg < d) {
            float2 a = stats[sg], b = stats[sg+d];
            simdgroup_barrier(mem_flags::mem_threadgroup); // before lane zero overwrites stats[sg]
            float mx = max(a.y,b.y), u = exp(a.y-mx), v = exp(b.y-mx);
            if (!lane) stats[sg] = float2(a.x*u + b.x*v, mx);
            for (uint i = lane; i < 64; i += 32) o[i] = o[i]*u + o[64*d+i]*v;
        }
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
    if (!sg) {
        device float4 *dst = tmp + row*(65*32) + stripe;
        for (uint i = lane; i < 64; i += 32) dst[i*32] = o[i];
        if (!lane) dst[64*32] = float4(stats[0],0.f,0.f);
    }
}

kernel void q35_fa_merge(device const float4 *tmp [[buffer(0)]],
                         device const float *gate [[buffer(1)]],
                         device float *out [[buffer(2)]],
                         constant Q35P &p [[buffer(3)]],
                         uint tid [[thread_index_in_threadgroup]],
                         uint row [[threadgroup_position_in_grid]]) {
    threadgroup float stage[256];
    uint lane = tid & 31u;
    device const float4 *src = tmp + row*(65*32) + lane;
    float2 stats = src[64*32].xy;
    float factor = exp(stats.y - simd_max(stats.y));
    float inv = 1.f / simd_sum(stats.x*factor);
    for (uint i = tid >> 5; i < 64; i += 8) {
        float4 a = simd_sum(src[i*32]*factor)*inv;
        if (!lane) for (uint k = 0; k < 4; ++k) stage[i*4+k] = a[k];
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    q_hadamard(stage, 256, 64, tid);
    uint g = row/p.heads*p.stride + row%p.heads*p.hstride + p.gate_off;
    out[row*256+tid] = stage[tid]*q_sigmoid(gate[g+tid]);
}

// Prefill: expand the active layer only. Pad the final 64-row stripe
// explicitly; masked rows must not read uninitialized or future cache.
kernel void q35_fa_stage(device const uchar *kc [[buffer(0)]],
                         device const uchar *vc [[buffer(1)]],
                         device half4 *k [[buffer(2)]],
                         device half4 *v [[buffer(3)]],
                         constant Q35P &p [[buffer(4)]],
                         uint gid [[thread_position_in_grid]]) {
    uint row = gid >> 6, pos = row/p.kv_heads;
    if (pos >= p.seq) return;
    if (pos >= p.pos0+p.R) { k[gid] = half4(0); v[gid] = half4(0); return; }
    ulong off = p.off0 + row*272;
    k[gid] = q_kv4(kc+off, gid & 63u);
    v[gid] = q_kv4(vc+off, gid & 63u);
}

// Eight queries share a 64-key stripe. All score, softmax and output
// accumulators stay F32. One SIMD group per query for normalization,
// one per 8-key or 32-channel slab for the two matrix products.
kernel void q35_fa_tile(device const float *q [[buffer(0)]],
                        device const half *k [[buffer(1)]],
                        device const half *v [[buffer(2)]],
                        device const float *gate [[buffer(3)]],
                        device float *out [[buffer(4)]],
                        constant Q35P &p [[buffer(5)]],
                        uint tid [[thread_index_in_threadgroup]],
                        uint tg [[threadgroup_position_in_grid]]) {
    threadgroup half query[8*256];
    threadgroup float prob[8*64], result[8*256];
    uint sg = tid >> 5, lane = tid & 31u;
    uint h = tg % p.heads, first = (tg/p.heads)*8, t = first+sg;
    uint kv = (h*p.kv_heads/p.heads)*256, stride = p.kv_heads*256;
    uint row = (t*p.heads+h)*256;
    uint limit = p.pos0 + min(t+1,p.R);
    uint end = p.pos0 + min(first+8,p.R);
    for (uint i = lane; i < 256; i += 32) {
        query[sg*256+i] = t < p.R ? half(q[row+i]) : half(0);
        result[sg*256+i] = 0.f;
    }
    float m = -1.e30f, sum = 0.f;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    for (uint s = 0; s < end; s += 64) {
        simdgroup_float8x8 score = make_filled_simdgroup_matrix<float, 8, 8>(0.f);
        for (uint i = 0; i < 256; i += 8) {
            simdgroup_half8x8 a, b;
            simdgroup_load(a, query + i, 256, ulong2(0), false);
            simdgroup_load(b, k + kv + (s+sg*8)*stride + i, stride, ulong2(0), true);
            simdgroup_multiply_accumulate(score, a, b, score);
        }
        simdgroup_store(score, prob + sg*8, 64, ulong2(0), false);
        threadgroup_barrier(mem_flags::mem_threadgroup);
        uint j = sg*64 + lane*2;
        float lo = s+2*lane < limit ? prob[j]*p.scale : -1.e30f;
        float hi = s+2*lane+1 < limit ? prob[j+1]*p.scale : -1.e30f;
        float next = simd_max(max(m,max(lo,hi)));
        float retain = exp(m-next);
        float2 weight = exp(float2(lo,hi)-next);
        m = next;
        sum = sum*retain + simd_sum(weight.x + weight.y);
        prob[j] = weight.x;
        prob[j+1] = weight.y;
        for (uint i = lane; i < 256; i += 32) result[sg*256+i] *= retain;
        threadgroup_barrier(mem_flags::mem_threadgroup);
        simdgroup_float8x8 acc[4];
#pragma clang loop unroll(full)
        for (uint i = 0; i < 4; ++i) simdgroup_load(acc[i], result + sg*32 + i*8, 256, ulong2(0), false);
        for (uint r = 0; r < 64; r += 8) {
            simdgroup_float8x8 a;
            simdgroup_load(a, prob+r, 64, ulong2(0), false);
#pragma clang loop unroll(full)
            for (uint i = 0; i < 4; ++i) {
                simdgroup_half8x8 b;
                simdgroup_load(b, v + kv + (s+r)*stride + sg*32 + i*8, stride, ulong2(0), false);
                simdgroup_multiply_accumulate(acc[i], a, b, acc[i]);
            }
        }
#pragma clang loop unroll(full)
        for (uint i = 0; i < 4; ++i) simdgroup_store(acc[i], result + sg*32 + i*8, 256, ulong2(0), false);
        threadgroup_barrier(mem_flags::mem_threadgroup);
    }
    float inv = 1.f/sum;
    for (uint i = lane; i < 256; i += 32) result[sg*256+i] *= inv;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    q_hadamard(result, 2048, 64, tid);
    if (t < p.R) {
        uint g = t*p.stride + h*p.hstride + p.gate_off;
        for (uint i = lane; i < 256; i += 32) out[row+i] = result[sg*256+i]*q_sigmoid(gate[g+i]);
    }
}

// ---- attention scores: one threadgroup per (query token, q-head) ----------
// scores layout [tile_token][head][seq_stride]; seq = scores stride.
kernel void q35_attn_scores(device const float *qrot [[buffer(0)]],
                            device const uchar *kcache [[buffer(1)]],
                            device float *scores [[buffer(2)]],
                            constant Q35P &p [[buffer(3)]],
                            uint tid [[thread_index_in_threadgroup]],
                            uint tg [[threadgroup_position_in_grid]]) {
    uint token = tg / p.heads;
    uint h = tg % p.heads;
    uint kh = h * p.kv_heads / p.heads;
    uint limit = p.pos0 + token + 1u;
    device const float *q = qrot + p.x_off + (token * p.heads + h) * p.hd;
    uint per_token = (p.hd / 32u) * 34u;
    ulong base = p.off0 + ulong(kh) * ulong(per_token);
    uint sstride = p.kv_heads * per_token;
    device float *srow = scores + (token * p.heads + h) * p.seq;
    uint lane = tid & 31u;
    for (uint s = tid >> 5; s < limit; s += 8) {
        device const uchar *kc = kcache + base + ulong(s) * ulong(sstride);
        float partial = 0.f;
        for (uint e = lane; e < p.hd; e += 32) partial += q[e] * q_q8_elem(kc,e);
        float sc = simd_sum(partial) * p.scale;
        if (lane == 0) srow[s] = sc;
    }
}

// ---- softmax + V mix + Hadamard_v inverse + sigmoid(gate) ------------------
// One threadgroup per (query token, q-head).  y_off = tile start element
// offset in out; gate token index = x_off + token (chunk-local tokens).
// Gate source: gate_mode 0 -> fused qg buffer (stride = 2*q_dim,
// hstride = 2*hd, gate_off = hd); gate_mode 1 -> separate gate buffer
// (stride = q_dim, hstride = hd, gate_off = 0).
kernel void q35_attn_softmax_v(device float *scores [[buffer(0)]],
                               device const uchar *vcache [[buffer(1)]],
                               device const float *gate [[buffer(2)]],
                               device float *out [[buffer(3)]],
                               constant Q35P &p [[buffer(4)]],
                               uint tid [[thread_index_in_threadgroup]],
                               uint tg [[threadgroup_position_in_grid]]) {
    threadgroup float sbuf[2048];
    threadgroup float sred[8];
    threadgroup float smax;
    threadgroup float sinv;
    uint token = tg / p.heads;
    uint h = tg % p.heads;
    uint kh = h * p.kv_heads / p.heads;
    uint limit = p.pos0 + token + 1u;
    device float *srow = scores + (token * p.heads + h) * p.seq;
    float pmax = -3.4028235e38f;
    for (uint s = tid; s < limit; s += 256u) pmax = max(pmax, srow[s]);
    float mx = q_tg_reduce_max(pmax, sred, tid);
    if (tid == 0u) smax = mx;
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float sum = 0.0f;
    for (uint s = tid; s < limit; s += 256u) {
        float weight = exp(srow[s] - smax);
        srow[s] = weight;
        sum += weight;
    }
    float tot = q_tg_reduce_sum(sum, sred, tid);
    if (tid == 0u) sinv = (tot != 0.0f) ? (1.0f / tot) : 0.0f;
    threadgroup_barrier(mem_flags::mem_threadgroup | mem_flags::mem_device);
    float inv = sinv;
    uint hd = p.hd;
    uint per_token = (hd / 32u) * 34u;
    ulong base = p.off0 + ulong(kh) * ulong(per_token);
    uint sstride = p.kv_heads * per_token;
    for (uint e = tid; e < hd; e += 256u) {
        float acc = 0.0f;
        for (uint s = 0u; s < limit; ++s) {
            float prob = srow[s] * inv;
            device const uchar *vb = vcache + base + ulong(s) * ulong(sstride);
            acc += prob * q_q8_elem(vb, e);
        }
        sbuf[e] = acc;
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    q_hadamard(sbuf, hd, p.chunk, tid);
    uint gtoken = p.x_off + token;
    uint gbase = gtoken * p.stride + h * p.hstride + p.gate_off;
    uint obase = p.y_off + (token * p.heads + h) * hd;
    for (uint e = tid; e < hd; e += 256u) {
        out[obase + e] = sbuf[e] * q_sigmoid(gate[gbase + e]);
    }
}
