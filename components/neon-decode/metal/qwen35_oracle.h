/* SPDX-License-Identifier: Apache-2.0
 * Qwen3.5 GGUF (Recipe G) -- pure C11 CPU oracle for the Metal backend.
 *
 * This header is the single numeric contract shared by:
 *   - crates/neon-decode-qwen35-gguf/src/quant.rs   (Rust dequant)
 *   - crates/neon-decode-qwen35-gguf/src/cpu.rs     (Rust CPU F32 reference)
 *   - metal/qwen35_metal.mm + metal/shaders/qwen35_q4k.metal (Metal kernels)
 *
 * Every formula mirrors llama.cpp/ggml at b13468 (the research reference
 * ref-llama-b13468-qwen35.cpp), NOT a re-derivation.  Source map:
 *   Q4_K/Q5_K scale+min unpack .. ggml/src/ggml-quants.c get_scale_min_k4
 *   Q4_K/Q5_K/Q6_K/Q8_0 dequant .. ggml-quants.c dequantize_row_q{4,5,6}_K,q8_0
 *   Q8_0 quantize (KV cache) ..... ggml-quants.c quantize_row_q8_0_ref
 *   GDN delta-rule kernel ........ ggml/src/ggml-cpu/ops.cpp
 *                                  ggml_compute_forward_gated_delta_net_one_chunk
 *   causal conv1d ................ ggml-cpu/ops.cpp ggml_compute_forward_ssm_conv
 *   RMSNorm ...................... ggml-cpu/ops.cpp forward_rms_norm_f32
 *   GDN L2 norm .................. src/models/models.h build_gdn_l2_norm
 *                                  = scale(rms_norm(x,eps/n), 1/sqrtf(n))
 *   attn Hadamard rotation ..... src/llama-kv-cache.cpp ggml_gen_hadamard
 *                                  + chunk selection; src/llama-graph.cpp
 *                                  build_attn rotation sites
 *   MRoPE (NEOX, sections) ....... ggml-cpu/ops.cpp ggml_mrope_cache_init +
 *                                  rotate_pairs, theta_scale=pow(base,-2/n_dims)
 *   layer wiring / gate order .... ref-llama-b13468-qwen35.cpp
 *                                  build_layer_attn{,_linear}, build_norm_gated
 *
 * Bit-exactness contract:
 *   - Byte layouts, integer unpacking, and every float multiply/add/subtract
 *     below are written in the same operation order as ggml.  Build with
 *     -ffp-contract=off so no FMA contraction changes rounding (Rust f32
 *     arithmetic likewise never contracts unless mul_add is used).
 *   - Dot products (matvec, GDN, attention scores) accumulate sequentially
 *     in double, then round once to float -- the scalar ggml_vec_dot path.
 *     SIMD reductions in ggml/Metal may therefore differ by ~1 ulp; parity
 *     tests between CPU oracle and Metal kernels must use a tolerance
 *     (suggested 1e-5 relative) for reduced/part sums, and exact equality
 *     for dequantized values and elementwise ops.
 *   - Transcendentals (expf/log1pf/powf/cosf/sinf/sqrtf) come from the host
 *     libm.  ggml SIMD and Metal use their own approximations, so sigmoid /
 *     silu / softplus / exp / rope trig are tolerance-tested (suggested
 *     1e-6), never bit-compared across implementations.
 *   - The GDN core step takes the decay factor exp(g) as an explicit float
 *     input so the state arithmetic itself is bit-testable without libm exp.
 *
 * Error convention: functions returning int return 0 on success, negative
 * on error (-1 bad argument/length, -2 unsupported kind or misaligned n).
 * Rust Result<T,String> callers map any nonzero return to Err(_).
 * q35_row_bytes returns -1 on error.
 *
 * Real-file reference dims (Qwen3.5-9B-Q4_K_M, pinned GGUF):
 *   embd=4096 ff=12288 heads=16 kv_heads=4 head_dim=value_dim=256
 *   rope_dim=64 sections(pairs)=[11,11,10,0] freq_base=1e7 eps~1e-6
 *   GDN: conv(K)=4 inner=4096 state(dk=dv)=128 groups(k heads)=16
 *        rank(v heads)=32, repeat factor 2 (v_head % k_heads)
 *   Tensor kinds present: F32(0) norms/bias/ssm_a, Q4_K(12) embd/q/gate/ffn,
 *   Q5_K(13) wqkv/ssm_out, Q6_K(14) output/ffn_down/attn_v, Q8_0(8) ssm_beta/alpha.
 */
#ifndef NEON_QWEN35_ORACLE_H
#define NEON_QWEN35_ORACLE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* GGML tensor type ids (ggml.h enum ggml_type at b13468). */
enum {
    Q35_KIND_F32  = 0,
    Q35_KIND_F16  = 1,
    Q35_KIND_Q8_0 = 8,
    Q35_KIND_Q4_K = 12,
    Q35_KIND_Q5_K = 13,
    Q35_KIND_Q6_K = 14,
    Q35_KIND_BF16 = 30
};

/* Block geometry.  K-quant superblocks hold 256 elements; Q8_0 holds 32. */
enum {
    Q35_QK_K    = 256,
    Q35_QK8_0   = 32,
    Q35_K_SCALE = 12
};

/* ---- scalar conversions ------------------------------------------------- */
/* F16 -> F32 is exact for every input (subnormals, inf, NaN sign kept).    */
float q35_h2f(uint16_t h);
/* F32 -> F16, IEEE round-to-nearest-even (same algorithm as the in-tree    */
/* neon_metal_v21_oracle.c nm21_f2h).  NaN -> quiet NaN 0x7e00|sign.        */
uint16_t q35_f2h(float f);
/* BF16 -> F32 exact (bit shift).  F32 -> BF16 round-to-nearest-even.       */
float q35_bf162f(uint16_t b);
uint16_t q35_f2bf16(float f);

/* ---- shape helpers ------------------------------------------------------ */
/* Elements per block, bytes per block; 0 if kind unsupported.              */
int q35_block_size(uint32_t kind);
int q35_block_bytes(uint32_t kind);
/* Bytes of one logical row of n elements.  -1 on unsupported kind,         */
/* misaligned n (n%256 for K kinds, n%32 for Q8_0), or size_t overflow.     */
/* n==0 yields 0 for supported kinds.                                       */
int64_t q35_row_bytes(uint32_t kind, size_t n);

/* ---- dequantization ----------------------------------------------------- */
/* Dequantize one row of n elements from src (src_len must equal            */
/* q35_row_bytes(kind,n) exactly).  Arithmetic order per element follows    */
/* ggml dequantize_row_* literally, e.g. Q4_K: y = (d*sc)*q - (dmin*mn).    */
int q35_dequant(uint32_t kind, const uint8_t *src, size_t src_len,
                float *dst, size_t n);

/* Unpack sub-block j (0..7) scale/min (each 0..63) from the 12-byte        */
/* Q4_K/Q5_K scales array.  Inverse of the pack loop in ggml quantizers:    */
/*   j<4 : sc=q[j]&63,            mn=q[j+4]&63                               */
/*   j>=4: sc=(q[j+4]&15)|((q[j-4]>>6)<<4), mn=(q[j+4]>>4)|((q[j]>>6)<<4)    */
void q35_k4_get_scale_min(const uint8_t scales[Q35_K_SCALE], int j,
                          uint8_t *sc, uint8_t *mn);

/* ---- Q8_0 KV-cache helpers ---------------------------------------------- */
/* Quantize n/32 blocks of 32 floats into Q8_0 form (34 bytes/block:        */
/* LE f16 scale + 32 int8).  Mirrors quantize_row_q8_0_ref:                 */
/*   d = amax/127, id = d?1/d:0, stored scale = f16(d),                     */
/*   qs[i] = round-half-away(x[i]*id) saturated to [-128,127]               */
/*   (ggml stores the rounded float directly into int8; saturation only     */
/*   matters if float error pushes |x*id| past 127.5, and matches Rust      */
/*   `as i8` saturation.)  Dequant uses the STORED f16 scale.               */
int q35_q8_0_quantize_row(const float *src, uint8_t *dst, size_t n);
int q35_q8_0_dequant_row(const uint8_t *src, float *dst, size_t n);
/* dot(x, dequant(blocks)) with sequential double accumulation.             */
float q35_q8_0_dot(const float *x, const uint8_t *blocks, size_t n);

/* ---- fused matvec (Metal M=1 decode mirror) ------------------------------ */
/* out[r] = dot(dequant(W row r), x), sequential double accumulation.       */
/* W is `rows` consecutive rows of `cols` elements in `kind` encoding.      */
int q35_matvec_dequant(uint32_t kind, const uint8_t *w, const float *x,
                       float *out, size_t rows, size_t cols);

/* ---- elementwise math ---------------------------------------------------- */
float q35_sigmoid(float x);  /* 1/(1+expf(-x))                     */
float q35_silu(float x);     /* x/(1+expf(-x))  (ggml direct div)  */
float q35_softplus(float x); /* stable log1p(exp(x)); x>=20 -> x   */
/* SwiGLU elementwise: out[i] = silu(gate[i]) * up[i]. */
void q35_swiglu(float *out, const float *gate, const float *up, size_t n);
/* Greedy argmax with lowest-ID tie break (strict > scan). */
uint32_t q35_argmax_lowest(const float *v, size_t n);

/* ---- norms --------------------------------------------------------------- */
/* RMSNorm: scale = 1/sqrtf(mean(x^2)+eps), sum accumulated in double       */
/* sequentially (ggml rms_norm).  dst[i] = (x[i]*scale)*w[i] in that order; */
/* w may be NULL (no weight multiply).  dst may alias x.                    */
void q35_rmsnorm(float *dst, const float *x, const float *w, size_t n,
                 float eps);
/* GDN L2 norm (q/k), b13468 src/models/models.h build_gdn_l2_norm:        */
/*   y = ggml_scale(ggml_rms_norm(x, eps/n), 1/sqrtf(n))                     */
/* i.e. mean=(float)(sum_double/n), s1=1/sqrtf(mean+eps/n),                  */
/* s2=1/sqrtf((float)n), dst[i]=(x[i]*s1)*s2 -- eps lands INSIDE the sqrt    */
/* as sqrt(sum+eps) overall.  (This replaces the generic ggml l2_norm op;   */
/* qwen35 does not use that op here.)  Alias-safe.  q35_gdn_l2norm is the    */
/* same function under its graph name.                                       */
void q35_l2norm(float *dst, const float *x, size_t n, float eps);
void q35_gdn_l2norm(float *dst, const float *x, size_t n, float eps);
/* Gated RMSNorm (ssm_norm * silu(z)): dst = rmsnorm(x,w,eps) * silu(z),    */
/* elementwise in the order ((x*scale)*w)*silu(z).                          */
void q35_gated_rmsnorm(float *out, const float *x, const float *z,
                       const float *w, size_t n, float eps);

/* ---- GDN (gated delta network) ------------------------------------------- */
/* Decay gate per v-head: g = softplus(alpha + dt_bias) * a, where the      */
/* stored ssm_a tensor already holds -exp(A_log) (negative).  These two     */
/* helpers fold the projections' epilogues:                                 */
float q35_gdn_decay(float alpha, float dt_bias, float a); /* expf(g)    */
float q35_gdn_beta(float beta_raw);                       /* sigmoid()  */
float q35_gdn_scale(size_t dv); /* 1/sqrtf(dv): output scale, dv=S_v     */
/* q/k head for v-head hv (ggml kernel: iq1 = iv1 % neq1). */
int q35_gdn_k_head(int v_head, int n_k_heads);

/* One recurrent step for one v-head.  State layout is ggml storage order:  */
/* state[j*dk + i] = S[i][j], j in [0,dv) v-dim, i in [0,dk) k-dim          */
/* (i.e. rows are v-dim, contiguous index is k-dim).  Steps, exactly as     */
/* the ggml kernel:                                                         */
/*   S *= decay                        (expf(g), supplied precomputed)      */
/*   delta[j] = (v[j] - sum_i S[i][j]*k[i]) * beta   (double-accum dot)     */
/*   S[i][j] += k[i] * delta[j]                                             */
/*   out[j]   = (sum_i S_new[i][j]*q[i]) * scale       (double-accum dot)   */
/* q/k must already be L2-normalized by the caller.  out must not alias     */
/* state/q/k/v.                                                             */
void q35_gdn_step(float *state, const float *q, const float *k,
                  const float *v, float decay, float beta, float scale,
                  float *out, size_t dk, size_t dv);
/* Convenience wrapper: decay=q35_gdn_decay(alpha,dt_bias,a),               */
/* beta=q35_gdn_beta(beta_raw), scale=q35_gdn_scale(dv).                    */
void q35_gdn_step_from_gate(float *state, const float *q, const float *k,
                            const float *v, float alpha, float dt_bias,
                            float a, float beta_raw, float *out,
                            size_t dk, size_t dv);

/* Causal conv1d (ssm_conv1d + SiLU epilogue is caller's q35_silu).         */
/* weight[c*K + j], j=0 multiplies the OLDEST window element (ggml ssm_conv */
/* sliding window).  Batch form treats out-of-range history as zero.        */
void q35_conv1d_causal(float *out, const float *in, const float *weight,
                       size_t t_count, size_t channels, size_t ksize);
/* Streaming step: hist holds the previous K-1 inputs per channel in       */
/* [K-1][C] order (oldest first); in_c is the current [C] input.  Window    */
/* for channel c is hist[0][c], ..., hist[K-2][c], in_c[c].                 */
void q35_conv1d_step(float *out_c, const float *in_c, const float *hist,
                     const float *weight, size_t channels, size_t ksize);

/* ---- MRoPE / RoPE --------------------------------------------------------- */
/* NEOX rotation over the first n_dims of each head_dim vector:             */
/*   pair i (0<=i<n_dims/2): (x[i], x[i+n_dims/2]) rotated by theta_i        */
/*   theta_i selected by sector = i % sum(sections_pairs) from pos[4]       */
/*   (t,h,w,e ranges in ggml_mrope_cache_init order), each component's      */
/*   theta advanced by theta_scale=powf(freq_base,-2/n_dims) per pair by    */
/*   repeated multiplication.  Dims >= n_dims pass through unchanged.       */
/* sections_pairs are PAIR counts (real file: [11,11,10,0], sum*2=64=n_dims) */
/* For text decode pos[0..3] are all the token position, which reduces to   */
/* plain NEOX rope.  Returns -1 on bad args (odd/oversized n_dims, NULL).   */
/* out may alias x.                                                         */
int q35_mrope_neox(float *out, const float *x, const int32_t pos[4],
                   const int sections_pairs[4], size_t n_dims,
                   size_t head_dim, float freq_base);
int q35_rope_neox_text(float *out, const float *x, int32_t pos,
                       size_t n_dims, size_t head_dim, float freq_base);

/* ---- full attention with Q8_0 KV cache (decode, one query) ---------------- */
float q35_attn_scale(size_t head_dim); /* 1/sqrtf(head_dim) */
/* Softmax with max subtraction; float accumulation in index order. */
void q35_softmax(float *dst, const float *src, size_t n);
/* out[d] = sum_{t<seq_len} softmax_t(score) * V_deq[t][d],                 */
/* score_t = scale * dot(q, K_deq[t]) (double-accum dot, float result);    */
/* kcache/vcache layout: [pos][head_dim/32 blocks][34 bytes Q8_0].          */
/* Caller guarantees all seq_len positions are causal-visible.  With         */
/* attn_rot active the caches must already contain ROTATED K (chunk_k) and   */
/* V (chunk_v) values and q must be rotated; use q35_attn_decode_q8_rot      */
/* for the full llama order (it also rotates the output back).               */
int q35_attn_decode_q8(float *out, const float *q, const uint8_t *kcache,
                       const uint8_t *vcache, size_t seq_len,
                       size_t head_dim, float scale);

/* ---- Hadamard attention rotation (llama attn_rot, Q8 KV cache) ----------- */
/* When model.attn_rot is on (b13468 default) AND the KV cache type is       */
/* quantized (Recipe G: Q8_0/Q8_0) AND head_dim%64==0, llama rotates:        */
/*   Q,K by chunk_k (largest power of two dividing head_dim, >=64;           */
/*         256 on the real file) -- after RoPE, before K quantization;       */
/*   V  by chunk_v = 64 -- before V quantization;                             */
/*   attention output by chunk_v again (involution = inverse) -- before      */
/*         the qwen35 sigmoid(gate) multiply and wo.                         */
/* head_dim=32 (or any head_dim%64!=0): no rotation anywhere.                */
/* The transform per chunk is the orthonormal Sylvester Hadamard matrix      */
/* (ggml_gen_hadamard: [[H,H],[H,-H]], entries +-1/sqrt(chunk); symmetric,   */
/* hence its own inverse).  Upstream applies it as a matmul; this oracle's   */
/* canonical form is the equivalent butterfly (stages len=1,2,... with       */
/* (u+v, u-v), then one multiply by 1/sqrtf(chunk) per element).  Float      */
/* rounding differs from matmul dots by ~1 ulp; Rust/Metal must use the      */
/* butterfly form for oracle parity.  Chunk helpers return 0 when rotation   */
/* is disabled for this head_dim.                                            */
int q35_hadamard_chunk_k(size_t head_dim);
int q35_hadamard_chunk_v(size_t head_dim);
/* In-place rotation of one head vector, chunk by chunk.  chunk==0 is a      */
/* no-op returning 0.  -1 on NULL x, non-power-of-two chunk, or              */
/* head_dim%chunk!=0.                                                        */
int q35_hadamard_apply(float *x, size_t head_dim, size_t chunk);
/* Rotated decode: q_in must already be chunk_k-rotated (after RoPE) and     */
/* kcache/vcache must hold chunk_k/chunk_v-rotated, Q8_0-quantized K/V.      */
/* Computes q35_attn_decode_q8 then applies the chunk_v rotation to out      */
/* in place, yielding the post-rotation/pre-gate tensor.  When rotation is   */
/* disabled (head_dim%64!=0) it is exactly q35_attn_decode_q8.               */
int q35_attn_decode_q8_rot(float *out, const float *q_rot,
                           const uint8_t *kcache_rot,
                           const uint8_t *vcache_rot, size_t seq_len,
                           size_t head_dim, float scale);

#ifdef __cplusplus
}
#endif
#endif /* NEON_QWEN35_ORACLE_H */
