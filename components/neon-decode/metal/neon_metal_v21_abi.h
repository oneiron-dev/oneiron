/* SPDX-License-Identifier: Apache-2.0
 * v24 extension of neon-decode Direct Metal Kernel Pack v21 -- shared ABI (C99 and ObjC++).
 * Clean-room upgrade of v2 that closes two P2 gaps:
 *   (1) split-K RaggedTwoPass direct paged vector SDPA, fp16 AND q8_0 KV pages;
 *   (2) static-outlier-channel-split exact bit-plane PlaneHead + hinted W=1 fused fast path.
 * Little endian, IEEE binary32. Every struct below has a byte-identical twin in
 * neon_metal_kernels_v21.metal (Neon* names); v22-v24 use only NeonSplitParams; audit_msl_v24.py checks its
 * fields and bindings. Legacy plane/head declarations below are inherited, not v24 entry points.
 *
 * Determinism contract (unchanged from v2): every published float is a FIXED sequence of
 * binary32 + - * fma / compare / bit ops, fixed lane partitions, fixed xor butterfly
 * (16,8,4,2,1; hw16: 8,4,2,1), fixed split order s = 0..S-1. No float simd_sum, no fast-math, no libm:
 * exp, rcp, sqrt, round are the neon_* routines, written identically in C and MSL.
 * Hence GPU == C99 mirror BITWISE and the M4 Max gate is memcmp.
 */
#ifndef NEON_METAL_V21_ABI_H
#define NEON_METAL_V21_ABI_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

#define NM21_ABI 21u
#define NM21_TG 256u          /* threads per threadgroup (8 SIMD groups of 32) */
#define NM21_WMAX 8u          /* verify width */
#define NM21_STEP 256u        /* K elements per SIMD-group step (8 per lane) */
#define NM21_PH_TILE 256u     /* PlaneHead rows per threadgroup */
#define NM21_PH_SEEDS 4u      /* top-4 upper-bound seeds */
#define NM21_MAX_HINT 4u      /* W=1 fast path: exact hint rows evaluated in prep */
#define NM21_MAX_VOCAB 262144u
#define NM21_PAGE 16u         /* paged KV tokens per page */
#define NM21_SMAX 128u        /* v22/CPU only; v21.metal still limited to 32 */
#define NM21_PR 16u           /* (head, query) pairs per threadgroup: hpt<=2 x L<=8, or hpt=4 x L=1 */
#define NM21_Q8_BLOCK 34u     /* q8_0 KV block: fp16 d + 32 int8 */

enum { NM21_OK = 0, NM21_INVALID = 1, NM21_ALLOC = 2, NM21_DEVICE = 3 };
enum { NM21_KV_FP16 = 0, NM21_KV_Q8_0 = 1 };              /* == CacheMode::{Fp16,Q8_0} */
enum { NM21_PLANE_Q6 = 6, NM21_PLANE_Q8 = 8 };
enum { NM21_HEAD_FIVE_PASS = 0, NM21_HEAD_W1_FUSED = 1, NM21_HEAD_FULL = 2 };

/* ---- records shared with MSL (all 4-byte fields, no padding) ---- */
typedef struct { uint32_t best_id; float best_logit; float runner_up_logit; uint32_t error; } nm21_pick;   /* NeonPick 16B */
typedef struct { uint32_t a; uint32_t x; uint32_t b; uint32_t y; uint32_t error; } nm21_top;              /* NeonTop 20B */
typedef struct { uint32_t id; uint32_t key; } nm21_seed;                                                 /* NeonSeed 8B */
typedef struct { uint32_t L; uint32_t Hq; uint32_t Hkv; uint32_t D; uint32_t base; uint32_t hpt;
                 uint32_t use_gate; uint32_t write_only; float scale; uint32_t S; uint32_t kv_mode; uint32_t pad; } nm21_split_params; /* NeonSplitParams 48B */
typedef struct { uint32_t V; uint32_t K; uint32_t W; uint32_t ntiles; float amax; uint32_t forced_all;
                 uint32_t T; uint32_t nhint; } nm21_out_params;                                          /* NeonOutParams 32B */
typedef struct { float xnorm; float xres; uint32_t forced; float bar1; float bar2; uint32_t pad; } nm21_out_pos; /* NeonOutPos 24B */

/* ---- deterministic math, identical in MSL ---- */
float nm21_bf16(uint16_t b);
float nm21_h2f(uint16_t h);
uint16_t nm21_f2h(float f);
float nm21_magic_u(uint32_t v);
float nm21_exp(float x);
float nm21_rcp(float y);
float nm21_sigmoid(float x);
float nm21_sqrt_up(float s);
float nm21_rne_small(float v);            /* round-half-even for |v| < 2^22 via 1.5*2^23 */
uint32_t nm21_rank_bits(uint32_t v);
void nm21_offer(nm21_top *t, uint32_t id, uint32_t bits);
nm21_pick nm21_argmax(const float *logits, uint32_t n);

/* ---- 1. split-K paged SDPA ----
 * KV cache page layout (both modes): row R(t, kvh) = (pt[t/16]*Hkv + kvh)*16 + t%16.
 *   fp16: row = D halves.   q8_0: row = D/32 blocks {uint16 d (fp16); int8 q[32]} = D/32*34 bytes.
 * q8_0 quantisation of a block x[32]: a = max|x| (NaN skipped), d16 = f2h(a * (1/127)f),
 *   dh = h2f(d16), id = dh > 0 ? rcp(dh) : 0, q = clamp(rne(x*id), -127, 127); value = dh*q (exact).
 * Partials (pass 1 -> pass 2): P = hp*S + s, pm[P*16+pr], pl[P*16+pr], pacc[(P*16+pr)*D+d],
 *   pr = hh*8 + l (v22 hpt==4,L==1: pr = hh). Pass 2 combines s = 0..S-1 in that fixed order. */
size_t nm21_kv_row_bytes(uint32_t mode, uint32_t D);
void nm21_q8_quant_block(const float *x32, uint16_t *d16, int8_t *q32, float *deq32);
void nm21_sdpa_splitk(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                      const float *gate, uint8_t *k_cache, uint8_t *v_cache, const uint32_t *pt,
                      float *pm, float *pl, float *pacc, float *out);      /* mirror of pass1 + pass2 */
void nm22_sdpa_coop_g4_oracle(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                      const float *gate, uint8_t *k_cache, uint8_t *v_cache, const uint32_t *pt,
                      float *pm, float *pl, float *pacc, float *out);      /* mirror of pass1 + pass2 */
void nm23_sdpa_w1_regpage_oracle(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                      const float *gate, uint8_t *k_cache, uint8_t *v_cache, const uint32_t *pt,
                      float *pm, float *pl, float *pacc, float *out);      /* v23 W=1 regpage mirror of pass1 + pass2 (precondition L==1; returns early on L!=1) */
void nm24_sdpa_coop_hw16_oracle(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                      const float *gate, uint8_t *k_cache, uint8_t *v_cache, const uint32_t *pt,
                      float *pm, float *pl, float *pacc, float *out);      /* v24 16-lane half-warp coop mirror of pass1 + pass2 (dispatched kernels are L>1/_l8; single-accumulator order, see oracle.c) */
void nm21_sdpa_naive(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                     const float *gate, const uint8_t *k_cache, const uint8_t *v_cache, const uint32_t *pt,
                     double *out);                                         /* f64, same quantised K/V */
/* v2 single-pass fp16 mirror (reference only: S=1 split-K must equal it bitwise) */
void nm21_sdpa_v2ref(const nm21_split_params *p, const float *q, const float *k_new, const float *v_new,
                     const float *gate, const uint16_t *k_cache, const uint16_t *v_cache, const uint32_t *pt, float *out);

/* ---- 2. outlier-split PlaneHead ----
 * Planes exactly as v2 (Q6 affine g64: up nibble + lo 2 bits + sb word; Q8_0 g32: up/lo nibbles + d),
 * plus a STATIC outlier channel list ochan[T] (ascending, T in {0,16,32,48,64}) chosen at load
 * time, and dense lower bits of those channels: olo (Q6: T/16 words/row, 2 bits each; Q8: T/8
 * words/row, 4 bits each). Pass 1 adds the EXACT outlier residual sum_{c in O} r_c x_c (r_c is
 * exact in binary32) to the surrogate and bounds only the remaining channels:
 *   ub = Pc + |Pc|*2^-20 + 1e-30 + efp*N + eres*Nres,
 *   erow2[2v] = eres >= ||r_v restricted to non-O||_2,
 *   erow2[2v+1] = efp >= gamma_(K+128) * (A_v + A'_v + ||r_v restricted to O||_2),
 *   N >= ||x||_2, Nres >= ||x restricted to non-O||_2 (deterministic sqrt, x1.0078 margin). */
typedef struct {
    uint32_t kind, V, K, T;
    uint8_t *up;        /* V*K/2 */
    uint8_t *lo;        /* V*K/4 (Q6) or V*K/2 (Q8) */
    uint32_t *sb;       /* Q6: V*K/64 */
    uint16_t *d;        /* Q8: V*K/32 */
    uint32_t *ochan;    /* T (may be NULL if T == 0) */
    uint32_t *omask;    /* K/32 words: bit c set iff c in O */
    uint32_t *olo;      /* V * (T/16 or T/8) */
    float *erow2;       /* 2V */
    float amax;
} nm21_planes;

typedef struct {
    uint64_t survivors[NM21_WMAX];  /* rows with ub >= bar_w (or forced), per position */
    uint64_t survivors_union;
    uint64_t tiles_total, tiles_skipped;
    uint64_t bytes_full;            /* full-vocab head bytes (same packing) */
    uint64_t bytes_plane;           /* five-pass bytes incl. ub/seed traffic */
    uint64_t bytes_w1_opt;          /* W=1 fused: survivors re-read only the lower plane (cache hit) */
    uint64_t bytes_w1_pess;         /* W=1 fused: survivors re-read the whole row */
} nm21_plane_stats;

uint32_t nm21_olo_words(uint32_t kind, uint32_t T);
int nm21_q6_pack(const uint8_t *q, const uint16_t *s_bf16, const uint16_t *b_bf16, uint32_t V, uint32_t K,
                 const uint32_t *ochan, uint32_t T, nm21_planes *out);
int nm21_q8_pack(const uint8_t *blocks, uint32_t V, uint32_t K, const uint32_t *ochan, uint32_t T, nm21_planes *out);
void nm21_planes_free(nm21_planes *p);
float nm21_q6_logit_src(const uint8_t *q, const uint16_t *s, const uint16_t *b, uint32_t K, uint32_t row, const float *x);
float nm21_q8_logit_src(const uint8_t *blocks, uint32_t K, uint32_t row, const float *x);
float nm21_plane_logit_exact(const nm21_planes *p, uint32_t row, const float *x);

/* Mirrors of the GPU pipelines. Optional outputs (NULL to skip) are the device buffers the
 * kernels write, for bitwise simulator / GPU comparison:
 *   ub[W*V] (five-pass only), seeds[ntiles*W*4], tmax[ntiles*W], pos[W], tiles[ntiles*W], tile_surv[ntiles]. */
typedef struct {
    float *ub; nm21_seed *seeds; float *tmax; nm21_out_pos *pos; nm21_top *tiles; uint32_t *tile_surv;
} nm21_head_trace;
int nm21_plane_head(const nm21_planes *p, const float *x, uint32_t W, uint32_t mode,
                    const uint32_t *hints, uint32_t nhint, nm21_pick *picks, nm21_plane_stats *st,
                    nm21_head_trace *tr);

/* ---- ObjC++ Metal host driver (neon_metal_v21_host.mm, macOS only) ---- */
typedef struct nm21_context nm21_context;
typedef struct nm21_head nm21_head;
typedef struct { double gpu_ms; double wall_ms; } nm21_timing;
int nm21_context_open(const char *library_path, nm21_context **out);
void nm21_context_close(nm21_context *ctx);
const char *nm21_device_name(const nm21_context *ctx);
int nm21_sdpa_gpu(nm21_context *ctx, const nm21_split_params *p, const float *q, const float *k_new,
                  const float *v_new, const float *gate, uint8_t *k_cache, uint8_t *v_cache, size_t cache_bytes,
                  const uint32_t *pt, uint32_t n_pages, float *pm, float *pl, float *pacc, float *out,
                  uint32_t iters, nm21_timing *t);
int nm21_head_open(nm21_context *ctx, const nm21_planes *p, nm21_head **out);
void nm21_head_close(nm21_head *h);
int nm21_head_gpu(nm21_head *h, const float *x, uint32_t W, uint32_t mode, const uint32_t *hints, uint32_t nhint,
                  nm21_pick *picks, nm21_head_trace *tr, uint32_t iters, nm21_timing *t);

#ifdef __cplusplus
}
#endif
#endif
