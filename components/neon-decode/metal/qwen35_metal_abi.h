// SPDX-License-Identifier: Apache-2.0
// Qwen3.5-9B GGUF (Recipe G) -- Apple Metal backend C ABI.
//
// This header is the single interface contract between:
//   - crates/neon-decode-qwen35-gguf/src/metal.rs   (safe Rust owner)
//   - metal/qwen35_metal.mm                         (ObjC++ graph encoder)
//   - metal/shaders/qwen35_q4k.metal                (kernels; see the
//     Q35MetalParams mirror there -- field order must stay identical)
// Numerical contract: PARITY-AUDIT.md; scalar CPU reference: qwen35_oracle.h.
//
// Error convention: functions returning int return 0 on success and a
// negative code on failure; a human-readable message is written into the
// caller-provided errbuf (NUL-terminated, truncated to errcap) when
// errbuf != NULL.  Pointer-returning creators return NULL on failure
// with the same errbuf convention.  There is no CPU fallback anywhere:
// a failure to build the GPU graph is an error, never a silent path.
#ifndef NEON_QWEN35_METAL_ABI_H
#define NEON_QWEN35_METAL_ABI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// GGML tensor type ids (ggml.h enum ggml_type at b13468).  Only these
// kinds are accepted for weights; anything else is rejected at create.
enum {
    Q35M_KIND_F32  = 0,
    Q35M_KIND_F16  = 1,
    Q35M_KIND_Q8_0 = 8,
    Q35M_KIND_Q4_K = 12,
    Q35M_KIND_Q5_K = 13,
    Q35M_KIND_Q6_K = 14,
    Q35M_KIND_BF16 = 30
};

// Hyperparameters, mirroring Hp in gguf.rs (field order is ABI).
typedef struct {
    uint32_t layers;
    uint32_t embd;
    uint32_t ff;
    uint32_t heads;
    uint32_t kv_heads;
    uint32_t head_dim;    // attention key/head length (== value_dim)
    uint32_t value_dim;   // attention value/head length
    uint32_t rope_dim;    // partial rotary dimension
    uint32_t conv;        // GDN conv1d kernel size
    uint32_t inner;       // GDN inner size == rank * state
    uint32_t state;       // GDN k/v head dim
    uint32_t rank;        // GDN v-head count / time-step rank
    uint32_t groups;      // GDN k-head count
    uint32_t vocab;
    uint32_t context;
    uint32_t sections[4]; // MRoPE pair sections, sum == rope_dim/2
    float    eps;
    float    freq_base;
} Q35MetalConfig;

// One weight tensor (or a row-range slice of a fused tensor, obtained by
// advancing `data` by whole rows).  Element (r, c) lives at row r in
// GGML storage order: dims[0] == cols is the contiguous dimension.
typedef struct {
    const uint8_t *data; // start of this tensor's rows inside the file span
    uint64_t len;        // bytes: rows * row_bytes(kind, cols)
    uint32_t kind;       // Q35M_KIND_*
    uint32_t cols;       // elements per row (input extent)
    uint32_t rows;       // rows (output extent; 1 for vectors)
} Q35MetalTensor;

// Per-layer resolved weights.  The Rust resolver normalizes every
// accepted GGUF tensor form (fused attn_qkv_gate / split attn_qkv +
// attn_gate|attn_z, fused ssm_beta_alpha[_cat] / split beta+alpha,
// ssm_a / ssm_a.weight, post_attention_norm / attn_post_norm, full
// attention attn_q fused-Q+gate per head / attn_q + separate gate /
// fused attn_qkv, attn_output / attn_out) into the slots below by
// advancing `data` by whole rows of fused tensors, so the encoder and
// kernels see exactly one layout per slot:
//
//   recurrent != 0 (GDN layer), full-attention slots unused (zeroed):
//     qkv  [embd, 2*state*groups + inner]   rows: q | k | v channels
//     z    [embd, inner]                    gated-norm gate projection
//     beta [embd, rank], alpha [embd, rank]
//     conv1d [conv, conv_dim] (cols=conv, rows=conv_dim)
//     dt [rank], a [rank], ssm_norm [state], ssm_out [inner, embd]
//   recurrent == 0 (full attention), GDN slots unused (zeroed):
//     qkv_form == 0: q is query+gate fused per head,
//                    rows = 2 * heads * head_dim ([q_h | gate_h] * heads)
//     qkv_form == 1: q rows = heads * head_dim; z is the separate gate,
//                    rows = heads * head_dim
//     qkv_form == 2: q holds the fused attn_qkv rows
//                    [q+gate (2*heads*head_dim) | k | v]; the resolver
//                    has already split k/v into their own slots by
//                    advancing data, identical layout to form 0.
//     k [embd, kv_heads*head_dim], v [embd, kv_heads*value_dim]
//     wo [heads*value_dim, embd]
//     q_norm [head_dim], k_norm [head_dim] (gate uses q_norm slot only
//     as its storage; the gate values themselves are never normed)
typedef struct {
    Q35MetalTensor attn_norm;
    Q35MetalTensor post_norm;
    // GDN (recurrent layers)
    Q35MetalTensor qkv;
    Q35MetalTensor z;
    Q35MetalTensor conv1d;
    Q35MetalTensor dt;
    Q35MetalTensor a;
    Q35MetalTensor beta;
    Q35MetalTensor alpha;
    Q35MetalTensor ssm_norm;
    Q35MetalTensor ssm_out;
    // Full attention
    Q35MetalTensor q;
    Q35MetalTensor k;
    Q35MetalTensor v;
    Q35MetalTensor wo;
    Q35MetalTensor q_norm;
    Q35MetalTensor k_norm;
    // FFN (all layers)
    Q35MetalTensor ffn_gate;
    Q35MetalTensor ffn_up;
    Q35MetalTensor ffn_down;
    uint32_t recurrent;  // Hp::recurrent(i)
    uint32_t qkv_form;   // full attention only: 0, 1 or 2 (see above)
    uint32_t _pad[2];
} Q35MetalLayer;

typedef struct {
    Q35MetalTensor token_embd;  // [embd, vocab]
    Q35MetalTensor output;      // [embd, vocab] (== token_embd when tied)
    Q35MetalTensor output_norm; // [embd]
    const Q35MetalLayer *layers;
    uint32_t layer_count;
    uint32_t _pad;
    // Whole-file span the tensor pointers belong to.  Used only to
    // validate zero-copy page rounding (rounded-down start must stay
    // inside this span); never dereferenced beyond tensor lengths.
    const uint8_t *base;
    uint64_t base_len;
} Q35MetalModelDesc;

// Kernel scalar parameters.  Mirrored field-for-field by `struct Q35P`
// in shaders/qwen35_q4k.metal (Metal has no access to this header).
// Unused fields are zeroed by the encoder; kernels document which
// fields each of them reads.  128 bytes total.
typedef struct {
    uint32_t kind;      // weight kind (conv/gdn: dt kind)
    uint32_t kind2;     // GDN: ssm_a kind; embed/GEMM: use F32 Q4_K d
    uint32_t cols;      // K extent per row / vector length
    uint32_t rows;      // output rows in this dispatch / segment rows
    uint32_t R;         // token rows in this chunk dispatch
    uint32_t x_off;     // element offset into the x/src buffer
    uint32_t y_off;     // element offset into the y/dst buffer
    uint32_t w_row0;    // embedding segment first row
    uint32_t pos0;      // global position of token row 0 of this dispatch
    uint32_t seq;       // scores stride or padded FA staging length
    uint32_t hd;        // head_dim (gdn_step: dv)
    uint32_t rope_dim;  // effective rotary dimension (already clamped)
    uint32_t chunk;     // Hadamard chunk, 0 = rotation disabled
    uint32_t gate_mode; // gate form; scalar GEMM: 1 stages float instead of half
    uint32_t conv_k;    // GDN conv kernel size
    uint32_t rank;      // GDN v-head count
    uint32_t groups;    // GDN k-head count
    uint32_t state;     // GDN k-head dim (dk)
    uint32_t kv_heads;
    uint32_t heads;
    uint32_t cap;       // KV-cache token capacity (buffer stride)
    uint32_t stride;    // row stride of the y/src-per-token buffer
    uint32_t hstride;   // per-head stride inside q/gate source buffer
    uint32_t gate_off;  // gate offset within per-head block (form 0)
    uint64_t off0;      // byte offset (kv bases) or element offset (state)
    uint64_t off1;      // reserved, currently zero
    float    eps;
    float    scale;     // attention scale, rope freq_base or GDN L2 factor
    float    theta_scale; // unused placeholder kept for ABI stability
    float    out_scale; // reserved (readout scale now computed on GPU)
} Q35MetalParams;

// The system default Metal device, read without building a model device
// (so the startup parity check can run before any weights are registered).
// Mirrored by `MetalDeviceInfo` in src/metal.rs.  136 bytes.
typedef struct {
    char name[128];        // [device name], NUL-terminated UTF-8, truncated to fit
    uint32_t apple_family; // highest N in 1..10 with supportsFamily(1000 + N),
                           // i.e. MTLGPUFamilyApple<N>; 0 when none
    uint32_t tuning_env;   // 1 when this object reads the seven NEON_QWEN35_*
                           // tuning and math environment variables
                           // (compiled with NEON_QWEN35_ALLOW_TUNING_ENV=1), else 0
} Q35MetalDeviceInfo;

// Fill *out for the system default device.  Returns 0 on success, negative
// when out is NULL or the machine has no Metal device (message in errbuf).
int q35_metal_device_info(Q35MetalDeviceInfo *out, char *errbuf, size_t errcap);

// Create a device: load the pinned metallib or compile pinned UTF-8 MSL
// (embedded bytes or a loaded external file), zero-copy GPU weight
// buffers from the descriptor span where the platform allows (page
// rounded-down start + setBuffer:offset:delta), copy buffers otherwise.
// The caller keeps model->base live and immutable until q35_metal_free.
// Returns NULL on any failure (message in errbuf).
void *q35_metal_create(const Q35MetalConfig *cfg,
                       const Q35MetalModelDesc *model,
                       const uint8_t *metallib, size_t metallib_len,
                       char *errbuf, size_t errcap);
void q35_metal_free(void *device);

// Cache lifecycle.  A fresh cache is empty (zero state, position 0) and
// is sized lazily by the first forward against the device config.
// Clone deep-copies the GPU state (conv history, GDN state, KV cache,
// position) and may synchronize; it is never called on the hot path.
// Cloning an empty cache yields an empty cache.  NULL on OOM failure.
void *q35_metal_cache_new(void);
void *q35_metal_cache_clone(const void *cache);
void q35_metal_cache_free(void *cache);
uint64_t q35_metal_cache_pos(const void *cache); // 0 for empty/NULL

// Run `n` token ids through the model starting at the cache position,
// advancing the recurrent/KV state in place, and write the vocab logits
// after the last token into logits_out (vocab floats). There is one
// completion wait per chunk of at most 256 tokens, and a blit on KV
// capacity growth. Returns 0 on
// success, negative on error (message in errbuf); on error the cache
// state is unspecified and must be discarded.
int q35_metal_forward(void *device, void *cache,
                      const uint32_t *ids, size_t n,
                      float *logits_out, size_t vocab,
                      char *errbuf, size_t errcap);

#ifdef __cplusplus
}
#endif
#endif // NEON_QWEN35_METAL_ABI_H
