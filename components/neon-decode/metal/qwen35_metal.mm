// SPDX-License-Identifier: Apache-2.0
// Qwen3.5-9B GGUF (Recipe G) -- Apple Metal graph encoder (ObjC++).
//
// One command buffer per <=256-token chunk: embedding gather,
// per layer [RMSNorm -> GDN or full attention -> residual -> RMSNorm
// -> SwiGLU FFN -> residual], final RMSNorm and the LM head, with one
// completion wait per chunk and one logits copy-out per call. Prefill uses tiled
// GEMM kernels, decode (rows == 1) uses the fused matvec kernels; the
// recurrent state, conv history and Q8_0 KV cache live in the cache
// object and are updated in place by the kernels.  Weight tensors are
// bound zero-copy from the caller's file span when its base is page
// aligned (mmap): the buffer start is rounded DOWN to a page boundary
// and bound with setBuffer:offset:delta, per tensor segment.  There is
// no CPU fallback: any graph problem is an error return.
#import "qwen35_metal_abi.h"

#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <dispatch/dispatch.h>

// The seven NEON_QWEN35_* tuning and math switches come from the process
// environment only when this is 1: build.rs defines it for the Cargo
// feature `metal-tuning-env`. Otherwise their defaults are compiled in
// and no environment variable is consulted.
#ifndef NEON_QWEN35_ALLOW_TUNING_ENV
#define NEON_QWEN35_ALLOW_TUNING_ENV 0
#endif

static_assert(sizeof(Q35MetalParams) == 128, "shader scalar ABI");
// Mirrors of src/metal.rs (MetalConfig, MetalTensor, MetalLayer,
// MetalModelDesc, MetalDeviceInfo), which asserts the same numbers.
static_assert(sizeof(Q35MetalConfig) == 84, "Q35MetalConfig ABI");
static_assert(offsetof(Q35MetalConfig, sections) == 60, "Q35MetalConfig ABI");
static_assert(offsetof(Q35MetalConfig, eps) == 76, "Q35MetalConfig ABI");
static_assert(offsetof(Q35MetalConfig, freq_base) == 80, "Q35MetalConfig ABI");
static_assert(sizeof(Q35MetalTensor) == 32, "Q35MetalTensor ABI");
static_assert(offsetof(Q35MetalTensor, len) == 8, "Q35MetalTensor ABI");
static_assert(offsetof(Q35MetalTensor, kind) == 16, "Q35MetalTensor ABI");
static_assert(offsetof(Q35MetalTensor, rows) == 24, "Q35MetalTensor ABI");
static_assert(sizeof(Q35MetalLayer) == 656, "Q35MetalLayer ABI");
static_assert(offsetof(Q35MetalLayer, recurrent) == 640, "Q35MetalLayer ABI");
static_assert(offsetof(Q35MetalLayer, qkv_form) == 644, "Q35MetalLayer ABI");
static_assert(sizeof(Q35MetalModelDesc) == 128, "Q35MetalModelDesc ABI");
static_assert(offsetof(Q35MetalModelDesc, layers) == 96, "Q35MetalModelDesc ABI");
static_assert(offsetof(Q35MetalModelDesc, layer_count) == 104, "Q35MetalModelDesc ABI");
static_assert(offsetof(Q35MetalModelDesc, base) == 112, "Q35MetalModelDesc ABI");
static_assert(offsetof(Q35MetalModelDesc, base_len) == 120, "Q35MetalModelDesc ABI");
static_assert(sizeof(Q35MetalDeviceInfo) == 136, "Q35MetalDeviceInfo ABI");
static_assert(offsetof(Q35MetalDeviceInfo, apple_family) == 128, "Q35MetalDeviceInfo ABI");
static_assert(offsetof(Q35MetalDeviceInfo, tuning_env) == 132, "Q35MetalDeviceInfo ABI");

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstdarg>
#include <cstring>
#include <string>
#include <unordered_map>
#include <vector>
#include <mutex>
#include <unistd.h>

namespace {

void set_err(char *errbuf, size_t errcap, const char *fmt, ...) {
    if (!errbuf || errcap == 0) return;
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(errbuf, errcap, fmt, ap);
    va_end(ap);
    errbuf[errcap - 1] = '\0';
}

int64_t row_bytes_of(uint32_t kind, uint64_t cols) {
    // Mirrors q35_row_bytes in qwen35_oracle.h.
    uint64_t rb;
    switch (kind) {
        case Q35M_KIND_F32: return cols <= (uint64_t)INT64_MAX / 4 ? (int64_t)(cols * 4) : -1;
        case Q35M_KIND_F16:
        case Q35M_KIND_BF16: return cols <= (uint64_t)INT64_MAX / 2 ? (int64_t)(cols * 2) : -1;
        case Q35M_KIND_Q8_0:
            if (cols % 32 != 0) return -1;
            rb = (cols / 32) * 34;
            return rb <= (uint64_t)INT64_MAX ? (int64_t)rb : -1;
        case Q35M_KIND_Q4_K:
        case Q35M_KIND_Q5_K:
        case Q35M_KIND_Q6_K: {
            if (cols % 256 != 0) return -1;
            uint64_t per = (kind == Q35M_KIND_Q4_K) ? 144 : (kind == Q35M_KIND_Q5_K) ? 176 : 210;
            rb = (cols / 256) * per;
            return rb <= (uint64_t)INT64_MAX ? (int64_t)rb : -1;
        }
        default: return -1;
    }
}

uint32_t hadamard_chunk_k(uint32_t hd) {
    if (hd == 0 || hd % 64 != 0) return 0;
    uint32_t c = 64;
    while (hd % (2 * c) == 0) c *= 2;
    return c;
}

struct Seg {
    id<MTLBuffer> buf = nil;
    uint32_t first_row = 0;
    uint32_t nrows = 0;
    uint64_t offset = 0; // NoCopy page-rounding delta, 0 for copy buffers
};

struct TensorGPU {
    std::vector<Seg> segs;
    uint32_t kind = 0;
    uint32_t cols = 0;
    uint32_t rows = 0;
    bool empty = true;
};

struct LayerGPU {
    TensorGPU attn_norm, post_norm;
    TensorGPU qkv, z, conv1d, dt, a, beta, alpha, ssm_norm, ssm_out;
    TensorGPU q, k, v, wo, q_norm, k_norm;
    TensorGPU ffn_gate, ffn_up, ffn_down;
    bool recurrent = false;
    uint32_t qkv_form = 0;
    uint32_t kv_slot = 0;
};

struct CacheImpl {
    mutable std::mutex mtx;
    bool init = false;
    uint32_t full_layers = 0;
    Q35MetalConfig cfg{};
    uint64_t pos = 0;
    uint64_t cap = 0; // KV token capacity of the current buffers
    id<MTLBuffer> conv_hist[2] = {nil, nil};
    int hist_cur = 0;
    id<MTLBuffer> gdn_state = nil;
    id<MTLBuffer> kv_k = nil;
    id<MTLBuffer> kv_v = nil;
    id<MTLCommandQueue> queue = nil;
};

struct DeviceImpl {
    id<MTLDevice> dev = nil;
    id<MTLCommandQueue> queue = nil;
    id<MTLBuffer> dummy = nil;
    std::unordered_map<std::string, id<MTLComputePipelineState>> pipes;
    Q35MetalConfig cfg{};
    uint32_t vocab = 0;
    uint32_t chunk_k = 0;
    uint32_t chunk_v = 0;
    uint32_t eff_rope = 0;
    uint32_t key_dim = 0;  // state * groups
    uint32_t conv_dim = 0; // 2*key_dim + inner
    uint32_t q_dim = 0;    // heads * head_dim
    uint32_t kv_dim = 0;   // kv_heads * head_dim
    uint32_t full_layers = 0;
    float attn_scale = 0;
    bool gemm_f32 = false;
    bool scalar_tile = false;
    bool wide_d = false;
    bool metal_gather = false;
    bool serial_attention = false;
    bool prefill_mv = false;
    TensorGPU token_embd, output, output_norm;
    std::vector<LayerGPU> layers;
    // Scratch (grow-only, sized for the current chunk; reallocated only
    // between forwards, when no command buffer is in flight).
    id<MTLBuffer> s_x = nil, s_h = nil, s_qkv = nil, s_z = nil;
    id<MTLBuffer> s_beta = nil, s_alpha = nil, s_conv = nil, s_core = nil;
    id<MTLBuffer> s_gated = nil, s_qg = nil, s_gate = nil, s_k = nil;
    id<MTLBuffer> s_v = nil, s_qrot = nil, s_krot = nil, s_attn = nil;
    id<MTLBuffer> s_ffn_g = nil, s_ffn_u = nil, s_scores = nil;
    id<MTLBuffer> s_logits = nil, s_ids = nil;
    id<MTLBuffer> s_fa_k = nil, s_fa_v = nil;
    std::mutex mtx; // serializes forwards on this device
};

id<MTLComputePipelineState> get_pipe(DeviceImpl *d, const char *name) {
    auto it = d->pipes.find(name);
    return it == d->pipes.end() ? nil : it->second;
}

bool make_tensor(DeviceImpl *d, const Q35MetalModelDesc *model,
                 const Q35MetalTensor &desc, TensorGPU &out, std::string &err) {
    out = TensorGPU();
    out.kind = desc.kind;
    out.cols = desc.cols;
    out.rows = desc.rows;
    if (desc.rows == 0) {
        out.empty = true;
        return true;
    }
    int64_t rb64 = row_bytes_of(desc.kind, desc.cols);
    if (rb64 <= 0) {
        err = "unsupported tensor kind or misaligned row extent";
        return false;
    }
    uint64_t rb = (uint64_t)rb64;
    if (desc.len != rb * (uint64_t)desc.rows) {
        err = "tensor byte length does not match rows*row_bytes(kind, cols)";
        return false;
    }
    if (!desc.data) {
        err = "tensor has rows but no data pointer";
        return false;
    }
    out.empty = false;
    uint64_t page = (uint64_t)sysconf(_SC_PAGESIZE);
    if (page == 0) page = 4096;
    bool base_aligned = model->base &&
        ((uintptr_t)model->base % page) == 0 &&
        desc.data >= model->base &&
        (uint64_t)(desc.data - model->base) + desc.len <= model->base_len;
    uint64_t seg_limit = 128ull << 20;
    if (d->dev.maxBufferLength > 0) {
        seg_limit = std::min<uint64_t>((uint64_t)d->dev.maxBufferLength, seg_limit);
    }
    uint64_t rows_per_seg = seg_limit / rb;
    rows_per_seg = (rows_per_seg / 32) * 32;
    if (rows_per_seg == 0) rows_per_seg = 32;
    for (uint32_t start = 0; start < desc.rows; start += (uint32_t)rows_per_seg) {
        uint32_t nrows = desc.rows - start;
        if (nrows > rows_per_seg) nrows = (uint32_t)rows_per_seg;
        const uint8_t *ptr = desc.data + (uint64_t)start * rb;
        uint64_t byte_len = (uint64_t)nrows * rb;
        id<MTLBuffer> buf = nil;
        uint64_t delta = 0;
        if (base_aligned) {
            // Zero-copy straight out of the mmap span: round the start
            // DOWN to a page boundary and bind with offset = delta.
            uint64_t dlt = (uint64_t)((uintptr_t)ptr % page);
            const uint8_t *rptr = ptr - dlt;
            uint64_t rlen = ((dlt + byte_len + page - 1) / page) * page;
            bool in_span = rptr >= model->base &&
                (uint64_t)(rptr - model->base) + rlen <= model->base_len;
            if (in_span) {
                buf = [d->dev newBufferWithBytesNoCopy:(void *)rptr
                                                length:(NSUInteger)rlen
                                               options:MTLResourceStorageModeShared
                                            deallocator:nil];
                if (buf) delta = dlt;
            }
        }
        if (!buf) {
            buf = [d->dev newBufferWithBytes:ptr
                                      length:(NSUInteger)byte_len
                                     options:MTLResourceStorageModeShared];
            delta = 0;
        }
        if (!buf) {
            err = "failed to allocate GPU buffer for a weight tensor segment";
            return false;
        }
        Seg seg;
        seg.buf = buf;
        seg.first_row = start;
        seg.nrows = nrows;
        seg.offset = delta;
        out.segs.push_back(seg);
    }
    return true;
}

bool tensor_required(const TensorGPU &t, bool single_seg, const std::string &what, std::string &err) {
    if (t.empty || t.segs.empty()) {
        err = "missing required tensor slot: " + what;
        return false;
    }
    if (single_seg && t.segs.size() != 1) {
        err = "tensor slot must fit one GPU buffer segment: " + what;
        return false;
    }
    return true;
}

bool cfg_equal(const Q35MetalConfig &a, const Q35MetalConfig &b) {
    return a.layers == b.layers && a.embd == b.embd && a.ff == b.ff &&
           a.heads == b.heads && a.kv_heads == b.kv_heads &&
           a.head_dim == b.head_dim && a.value_dim == b.value_dim &&
           a.rope_dim == b.rope_dim && a.conv == b.conv && a.inner == b.inner &&
           a.state == b.state && a.rank == b.rank && a.groups == b.groups &&
           a.vocab == b.vocab && a.context == b.context &&
           a.sections[0] == b.sections[0] && a.sections[1] == b.sections[1] &&
           a.sections[2] == b.sections[2] && a.sections[3] == b.sections[3] &&
           a.eps == b.eps && a.freq_base == b.freq_base;
}

bool ensure_buf(DeviceImpl *d, id<MTLBuffer> __strong &slot, uint64_t bytes, std::string &err) {
    if (bytes == 0) {
        slot = nil;
        return true;
    }
    if (!slot || slot.length < bytes) {
        id<MTLBuffer> nb = [d->dev newBufferWithLength:(NSUInteger)bytes
                                               options:MTLResourceStorageModeShared];
        if (!nb) {
            err = "scratch buffer allocation failed";
            return false;
        }
        slot = nb;
    }
    return true;
}

uint64_t kv_per_token(uint32_t hd) { return (uint64_t)(hd / 32) * 34; }

bool cache_init(DeviceImpl *d, CacheImpl *c, uint64_t needed_tokens, std::string &err) {
    if (c->init) {
        if (!cfg_equal(c->cfg, d->cfg) || c->full_layers != d->full_layers) {
            err = "cache was initialized for a different model shape";
            return false;
        }
        return true;
    }
    if (c->pos != 0) {
        err = "cache has a position but no initialized state";
        return false;
    }
    uint32_t layers = d->cfg.layers;
    uint32_t conv_dim = d->conv_dim;
    c->conv_hist[0] = nil;
    c->conv_hist[1] = nil;
    c->hist_cur = 0;
    if (d->cfg.conv > 1) {
        // Per-layer history: layer il's slice starts at il*hb_layer.
        uint64_t hb = (uint64_t)layers * (d->cfg.conv - 1) * conv_dim * 4;
        for (int i = 0; i < 2; ++i) {
            id<MTLBuffer> h = [d->dev newBufferWithLength:(NSUInteger)hb
                                                  options:MTLResourceStorageModeShared];
            if (!h) { err = "conv history allocation failed"; return false; }
            std::memset([h contents], 0, (size_t)hb);
            c->conv_hist[i] = h;
        }
    }
    {
        uint64_t sb = (uint64_t)layers * d->cfg.rank * d->cfg.state * d->cfg.state * 4;
        id<MTLBuffer> s = [d->dev newBufferWithLength:(NSUInteger)sb
                                              options:MTLResourceStorageModeShared];
        if (!s) { err = "GDN state allocation failed"; return false; }
        std::memset([s contents], 0, (size_t)sb);
        c->gdn_state = s;
    }
    uint64_t cap = 1024;
    while (cap < needed_tokens) cap *= 2;
    if (d->full_layers > 0) {
        uint64_t per_layer = cap * d->cfg.kv_heads * kv_per_token(d->cfg.head_dim);
        uint64_t total = per_layer * d->full_layers;
        id<MTLBuffer> kk = [d->dev newBufferWithLength:(NSUInteger)total
                                               options:MTLResourceStorageModeShared];
        id<MTLBuffer> vv = [d->dev newBufferWithLength:(NSUInteger)total
                                               options:MTLResourceStorageModeShared];
        if (!kk || !vv) { err = "KV cache allocation failed"; return false; }
        c->kv_k = kk;
        c->kv_v = vv;
    }
    c->cap = cap;
    c->cfg = d->cfg;
    c->full_layers = d->full_layers;
    c->queue = d->queue;
    c->init = true;
    return true;
}

bool cache_grow_kv(DeviceImpl *d, CacheImpl *c, uint64_t needed_tokens, std::string &err) {
    if (d->full_layers == 0 || c->cap >= needed_tokens) return true;
    uint64_t new_cap = c->cap ? c->cap : 1024;
    while (new_cap < needed_tokens) new_cap *= 2;
    uint64_t per_layer_old = c->cap * d->cfg.kv_heads * kv_per_token(d->cfg.head_dim);
    uint64_t per_layer_new = new_cap * d->cfg.kv_heads * kv_per_token(d->cfg.head_dim);
    uint64_t total_new = per_layer_new * d->full_layers;
    id<MTLBuffer> nk = [d->dev newBufferWithLength:(NSUInteger)total_new
                                           options:MTLResourceStorageModeShared];
    id<MTLBuffer> nv = [d->dev newBufferWithLength:(NSUInteger)total_new
                                           options:MTLResourceStorageModeShared];
    if (!nk || !nv) { err = "KV cache growth allocation failed"; return false; }
    if (c->kv_k && per_layer_old > 0) {
        // One committed blit between forwards; growth is geometric, so
        // this happens O(log) times per sequence, never per token.
        id<MTLCommandBuffer> cb = [d->queue commandBuffer];
        id<MTLBlitCommandEncoder> blit = [cb blitCommandEncoder];
        if (!blit) { err = "KV grow blit unavailable"; return false; }
        for (uint32_t il = 0; il < d->full_layers; ++il) {
            [blit copyFromBuffer:c->kv_k
                     sourceOffset:(NSUInteger)((uint64_t)il * per_layer_old)
                        toBuffer:nk
               destinationOffset:(NSUInteger)((uint64_t)il * per_layer_new)
                            size:(NSUInteger)per_layer_old];
            [blit copyFromBuffer:c->kv_v
                     sourceOffset:(NSUInteger)((uint64_t)il * per_layer_old)
                        toBuffer:nv
               destinationOffset:(NSUInteger)((uint64_t)il * per_layer_new)
                            size:(NSUInteger)per_layer_old];
        }
        [blit endEncoding];
        [cb commit];
        [cb waitUntilCompleted];
        if (cb.status == MTLCommandBufferStatusError) {
            err = "KV cache growth blit failed";
            return false;
        }
    }
    c->kv_k = nk;
    c->kv_v = nv;
    c->cap = new_cap;
    return true;
}

// ---- encode helpers -----------------------------------------------------------

void bind_buf(id<MTLComputeCommandEncoder> enc, id<MTLBuffer> buf, uint64_t off, NSUInteger idx, DeviceImpl *d) {
    [enc setBuffer:(buf ? buf : d->dummy) offset:(NSUInteger)off atIndex:idx];
}
void set_params(id<MTLComputeCommandEncoder> enc, const Q35MetalParams &p, NSUInteger idx) {
    [enc setBytes:&p length:sizeof(p) atIndex:idx];
}
void dispatch_tg(id<MTLComputeCommandEncoder> enc, uint32_t groups, uint32_t threads) {
    [enc dispatchThreadgroups:MTLSizeMake(groups, 1, 1)
       threadsPerThreadgroup:MTLSizeMake(threads, 1, 1)];
}
void dispatch_flat(id<MTLComputeCommandEncoder> enc, uint64_t n) {
    uint32_t groups = (uint32_t)((n + 255) / 256);
    if (groups == 0) groups = 1;
    dispatch_tg(enc, groups, 256);
}

// Linear projection y[0..R, row_begin..row_end) = W * x.  x/y element
// offsets are for token row 0 / row_begin of this call.  Weight segment
// binds carry the row offset (setBuffer:offset:), so p.w_row0 stays 0.
bool encode_linear(DeviceImpl *d, id<MTLComputeCommandEncoder> enc,
                   const TensorGPU &w, id<MTLBuffer> x, uint64_t x_off,
                   id<MTLBuffer> y, uint64_t y_off,
                   uint32_t row_begin, uint32_t row_end,
                   uint32_t chunk_r, bool use_gemm, std::string &err) {
    int64_t rb64 = row_bytes_of(w.kind, w.cols);
    if (rb64 <= 0) { err = "encode_linear: bad weight kind"; return false; }
    uint64_t rb = (uint64_t)rb64;
    if (use_gemm) {
        bool quant = w.kind == Q35M_KIND_Q4_K || w.kind == Q35M_KIND_Q5_K ||
                     w.kind == Q35M_KIND_Q6_K || w.kind == Q35M_KIND_Q8_0;
        bool wide = quant && !d->gemm_f32 && !d->scalar_tile;
        id<MTLComputePipelineState> pipe = get_pipe(d, wide ? "q35_gemm64" : "q35_gemm");
        if (!pipe) { err = "missing pipeline q35_gemm"; return false; }
        for (const Seg &seg : w.segs) {
            uint32_t seg_first = seg.first_row;
            uint32_t seg_end = seg.first_row + seg.nrows;
            uint32_t begin = std::max(row_begin, seg_first);
            uint32_t end = std::min(row_end, seg_end);
            if (begin >= end) continue;
            uint32_t seg_rows = end - begin;
            [enc setComputePipelineState:pipe];
            bind_buf(enc, seg.buf, seg.offset + (uint64_t)(begin - seg_first) * rb, 0, d);
            bind_buf(enc, x, 0, 1, d);
            bind_buf(enc, y, 0, 2, d);
            Q35MetalParams pr{};
            pr.kind = w.kind;
            pr.cols = w.cols;
            pr.rows = seg_rows;
            pr.R = chunk_r;
            pr.x_off = (uint32_t)x_off;
            pr.y_off = (uint32_t)(y_off + (begin - row_begin));
            pr.w_row0 = 0;
            pr.stride = w.rows;
            pr.gate_mode = d->gemm_f32 ? 1u : 0u;
            pr.kind2 = d->wide_d;
            set_params(enc, pr, 3);
            uint32_t gx = (chunk_r + 31) / 32;
            uint32_t tile = wide ? 64 : 32;
            uint32_t gy = (seg_rows + tile - 1) / tile;
            [enc dispatchThreadgroups:MTLSizeMake(gx, gy, 1)
               threadsPerThreadgroup:MTLSizeMake(wide ? 128 : 256, 1, 1)];
        }
    } else {
        bool q8 = w.kind == Q35M_KIND_Q8_0;
        id<MTLComputePipelineState> pipe = get_pipe(d, q8 ? "q35_matvec8" : "q35_matvec");
        if (!pipe) { err = "missing pipeline q35_matvec"; return false; }
        for (const Seg &seg : w.segs) {
            uint32_t seg_first = seg.first_row;
            uint32_t seg_end = seg.first_row + seg.nrows;
            uint32_t begin = std::max(row_begin, seg_first);
            uint32_t end = std::min(row_end, seg_end);
            if (begin >= end) continue;
            uint32_t seg_rows = end - begin;
            [enc setComputePipelineState:pipe];
            bind_buf(enc, seg.buf, seg.offset + (uint64_t)(begin - seg_first) * rb, 0, d);
            bind_buf(enc, x, 0, 1, d);
            bind_buf(enc, y, 0, 2, d);
            Q35MetalParams pr{};
            pr.kind = w.kind;
            pr.cols = w.cols;
            pr.rows = seg_rows;
            pr.R = chunk_r;
            pr.x_off = (uint32_t)x_off;
            pr.y_off = (uint32_t)(y_off + (begin - row_begin));
            pr.w_row0 = 0;
            set_params(enc, pr, 3);
            if (q8) dispatch_tg(enc, (seg_rows + 1) / 2, 128);
            else dispatch_tg(enc, (seg_rows + 7) / 8, 256);
        }
    }
    return true;
}

bool encode_rmsnorm(DeviceImpl *d, id<MTLComputeCommandEncoder> enc,
                    id<MTLBuffer> x, const TensorGPU &w, id<MTLBuffer> y,
                    uint32_t R, uint32_t cols, std::string &err) {
    id<MTLComputePipelineState> pipe = get_pipe(d, "q35_rmsnorm");
    if (!pipe || w.segs.empty()) { err = "q35_rmsnorm unavailable or empty weight"; return false; }
    [enc setComputePipelineState:pipe];
    bind_buf(enc, x, 0, 0, d);
    bind_buf(enc, w.segs[0].buf, w.segs[0].offset, 1, d);
    bind_buf(enc, y, 0, 2, d);
    Q35MetalParams pr{};
    pr.kind = w.kind;
    pr.cols = cols;
    pr.R = R;
    pr.eps = d->cfg.eps;
    set_params(enc, pr, 3);
    uint32_t items = cols % 4 == 0 ? cols / 4 : cols;
    uint32_t limit = std::min<uint32_t>(1024, (uint32_t)pipe.maxTotalThreadsPerThreadgroup);
    dispatch_tg(enc, R, std::min((items+31)/32, limit/32) * 32);
    return true;
}

bool encode_add(DeviceImpl *d, id<MTLComputeCommandEncoder> enc,
                id<MTLBuffer> x, id<MTLBuffer> y, uint32_t R, uint32_t cols, std::string &err,
                uint32_t residual_off = 0) {
    id<MTLComputePipelineState> pipe = get_pipe(d, "q35_add");
    if (!pipe) { err = "missing pipeline q35_add"; return false; }
    [enc setComputePipelineState:pipe];
    bind_buf(enc, x, 0, 0, d);
    bind_buf(enc, y, 0, 1, d);
    Q35MetalParams pr{};
    pr.cols = cols;
    pr.R = R;
    pr.x_off = residual_off;
    set_params(enc, pr, 2);
    dispatch_flat(enc, (uint64_t)R * cols);
    return true;
}

bool encode_layer(DeviceImpl *d, CacheImpl *c, id<MTLComputeCommandEncoder> enc,
                  const LayerGPU &layer, uint32_t il,
                  uint32_t &R, uint64_t chunk_pos0, uint64_t seq_stride,
                  std::string &err) {
    const Q35MetalConfig &cfg = d->cfg;
    uint32_t embd = cfg.embd;
    uint32_t ff = cfg.ff;
    uint32_t inner = cfg.inner;
    uint32_t rank = cfg.rank;
    uint32_t groups = cfg.groups;
    uint32_t dk = cfg.state;
    uint32_t dv = cfg.state; // inner == rank*state, validated at create
    uint32_t hd = cfg.head_dim;
    bool gemm = R > 1;
    const bool last = il + 1 == cfg.layers;
    uint32_t residual_off = 0;
    // attn norm
    if (!encode_rmsnorm(d, enc, d->s_x, layer.attn_norm, d->s_h, R, embd, err)) return false;
    if (layer.recurrent) {
        // GDN projections from the normed input.
        if (!encode_linear(d, enc, layer.qkv, d->s_h, 0, d->s_qkv, 0, 0, d->conv_dim, R, gemm, err)) return false;
        if (!encode_linear(d, enc, layer.z, d->s_h, 0, d->s_z, 0, 0, inner, R, gemm, err)) return false;
        if (!encode_linear(d, enc, layer.beta, d->s_h, 0, d->s_beta, 0, 0, rank, R, gemm, err)) return false;
        if (!encode_linear(d, enc, layer.alpha, d->s_h, 0, d->s_alpha, 0, 0, rank, R, gemm, err)) return false;
        uint64_t hist_off = (uint64_t)il * (cfg.conv - 1) * d->conv_dim * 4;
        // Same four-tap dot for prefill and decode.
        {
            id<MTLComputePipelineState> pipe = get_pipe(d, "q35_conv1d");
            if (!pipe || layer.conv1d.segs.empty()) { err = "q35_conv1d unavailable"; return false; }
            [enc setComputePipelineState:pipe];
            bind_buf(enc, d->s_qkv, 0, 0, d);
            bind_buf(enc, c->conv_hist[c->hist_cur], hist_off, 1, d);
            bind_buf(enc, layer.conv1d.segs[0].buf, layer.conv1d.segs[0].offset, 2, d);
            bind_buf(enc, d->s_conv, 0, 3, d);
            Q35MetalParams pr{};
            pr.kind = layer.conv1d.kind;
            pr.cols = d->conv_dim;
            pr.R = R;
            pr.conv_k = cfg.conv;
            set_params(enc, pr, 4);
            dispatch_flat(enc, (uint64_t)R * d->conv_dim);
        }
        // History ping-pong: update writes the other buffer, then flip.
        if (cfg.conv > 1) {
            id<MTLComputePipelineState> pipe = get_pipe(d, "q35_conv_hist_update");
            if (!pipe) { err = "missing pipeline q35_conv_hist_update"; return false; }
            [enc setComputePipelineState:pipe];
            bind_buf(enc, d->s_qkv, 0, 0, d);
            bind_buf(enc, c->conv_hist[c->hist_cur], hist_off, 1, d);
            bind_buf(enc, c->conv_hist[1 - c->hist_cur], hist_off, 2, d);
            Q35MetalParams pr{};
            pr.cols = d->conv_dim;
            pr.R = R;
            pr.conv_k = cfg.conv;
            set_params(enc, pr, 3);
            dispatch_flat(enc, (uint64_t)(cfg.conv - 1) * d->conv_dim);
            // hist_cur flips once per chunk in q35_metal_forward, after
            // every layer has been encoded -- never per layer.
        }
        // Normalize Q/K once and materialize decay and beta in their
        // projection buffers. The following scan has no TG barriers.
        {
            auto prep = get_pipe(d, "q35_gdn_prepare");
            auto step = get_pipe(d, "q35_gdn_step");
            if (!prep || !step || layer.dt.segs.empty() || layer.a.segs.empty()) { err = "GDN unavailable"; return false; }
            [enc setComputePipelineState:prep];
            bind_buf(enc, d->s_conv, 0, 0, d);
            bind_buf(enc, d->s_beta, 0, 1, d);
            bind_buf(enc, d->s_alpha, 0, 2, d);
            bind_buf(enc, layer.dt.segs[0].buf, layer.dt.segs[0].offset, 3, d);
            bind_buf(enc, layer.a.segs[0].buf, layer.a.segs[0].offset, 4, d);
            Q35MetalParams pr{};
            pr.kind = layer.dt.kind;
            pr.kind2 = layer.a.kind;
            pr.cols = d->conv_dim;
            pr.R = R;
            pr.rank = rank;
            pr.groups = groups;
            pr.state = dk;
            pr.eps = cfg.eps / (float)dk;
            pr.scale = 1.0f / std::sqrt((float)dk);
            pr.off0 = (uint64_t)il * rank * dk * dv;
            set_params(enc, pr, 5);
            dispatch_tg(enc, R * groups * 2, dk <= 128 ? 32 : 64);
            [enc setComputePipelineState:step];
            bind_buf(enc, c->gdn_state, 0, 3, d);
            bind_buf(enc, d->s_core, 0, 4, d);
            set_params(enc, pr, 5);
            dispatch_tg(enc, (rank * dv + 7) / 8, 256);
        }
        // Gated RMSNorm.
        {
            id<MTLComputePipelineState> pipe = get_pipe(d, "q35_gated_rmsnorm");
            if (!pipe || layer.ssm_norm.segs.empty()) { err = "q35_gated_rmsnorm unavailable"; return false; }
            [enc setComputePipelineState:pipe];
            bind_buf(enc, d->s_core, 0, 0, d);
            bind_buf(enc, d->s_z, 0, 1, d);
            bind_buf(enc, layer.ssm_norm.segs[0].buf, layer.ssm_norm.segs[0].offset, 2, d);
            bind_buf(enc, d->s_gated, 0, 3, d);
            Q35MetalParams pr{};
            pr.kind = layer.ssm_norm.kind;
            pr.hd = dv;
            pr.R = R;
            pr.rank = rank;
            pr.eps = cfg.eps;
            set_params(enc, pr, 4);
            dispatch_tg(enc, R * rank, 32);
        }
        if (!encode_linear(d, enc, layer.ssm_out, d->s_gated, 0, d->s_h, 0, 0, embd, R, gemm, err)) return false;
    } else {
        // Full attention.
        uint32_t heads = cfg.heads;
        uint32_t kv_heads = cfg.kv_heads;
        uint32_t q_dim = d->q_dim;
        uint32_t kv_dim = d->kv_dim;
        bool separate_gate = (layer.qkv_form == 1);
        if (!encode_linear(d, enc, layer.q, d->s_h, 0, d->s_qg, 0, 0,
                           separate_gate ? q_dim : 2 * q_dim, R, gemm, err)) return false;
        if (separate_gate) {
            if (!encode_linear(d, enc, layer.z, d->s_h, 0, d->s_gate, 0, 0, q_dim, R, gemm, err)) return false;
        }
        if (!encode_linear(d, enc, layer.k, d->s_h, 0, d->s_k, 0, 0, kv_dim, R, gemm, err)) return false;
        if (!encode_linear(d, enc, layer.v, d->s_h, 0, d->s_v, 0, 0, kv_dim, R, gemm, err)) return false;
        // Q/K norm + MRoPE + Hadamard(chunk_k).  p.heads carries this
        // invocation's head count (Q: heads, K: kv_heads).
        {
            id<MTLComputePipelineState> pipe = get_pipe(d, "q35_qk_norm_rope_had");
            if (!pipe || layer.q_norm.segs.empty() || layer.k_norm.segs.empty()) { err = "q35_qk_norm_rope_had unavailable"; return false; }
            [enc setComputePipelineState:pipe];
            bind_buf(enc, d->s_qg, 0, 0, d);
            bind_buf(enc, layer.q_norm.segs[0].buf, layer.q_norm.segs[0].offset, 1, d);
            bind_buf(enc, d->s_qrot, 0, 2, d);
            Q35MetalParams pr{};
            pr.kind = layer.q_norm.kind;
            pr.hd = hd;
            pr.heads = heads;
            pr.kv_heads = kv_heads;
            pr.R = R;
            pr.pos0 = (uint32_t)chunk_pos0;
            pr.eps = cfg.eps;
            pr.scale = cfg.freq_base; // rope pow base
            pr.rope_dim = d->eff_rope;
            pr.chunk = d->chunk_k;
            pr.gate_mode = separate_gate ? 1 : 0;
            pr.stride = separate_gate ? q_dim : 2 * q_dim;
            pr.hstride = separate_gate ? hd : 2 * hd;
            pr.gate_off = separate_gate ? 0 : hd;
            set_params(enc, pr, 3);
            dispatch_tg(enc, R * heads, 256);
            [enc setComputePipelineState:pipe];
            bind_buf(enc, d->s_k, 0, 0, d);
            bind_buf(enc, layer.k_norm.segs[0].buf, layer.k_norm.segs[0].offset, 1, d);
            bind_buf(enc, d->s_krot, 0, 2, d);
            pr.kind = layer.k_norm.kind;
            pr.heads = kv_heads;
            pr.stride = kv_dim;
            pr.hstride = hd;
            pr.gate_off = 0;
            pr.gate_mode = 0;
            set_params(enc, pr, 3);
            dispatch_tg(enc, R * kv_heads, 256);
        }
        // KV stores (K already rotated; V gets chunk_v rotation inside).
        {
            id<MTLComputePipelineState> pipe = get_pipe(d, "q35_kv_store");
            if (!pipe) { err = "missing pipeline q35_kv_store"; return false; }
            uint64_t per_token = kv_per_token(hd);
            uint64_t layer_off = (uint64_t)layer.kv_slot * c->cap * kv_heads * per_token;
            [enc setComputePipelineState:pipe];
            bind_buf(enc, d->s_krot, 0, 0, d);
            bind_buf(enc, c->kv_k, 0, 1, d);
            Q35MetalParams pr{};
            pr.hd = hd;
            pr.kv_heads = kv_heads;
            pr.stride = kv_dim;
            pr.pos0 = (uint32_t)chunk_pos0;
            pr.chunk = 0;
            pr.cap = (uint32_t)c->cap;
            pr.off0 = layer_off;
            set_params(enc, pr, 2);
            dispatch_tg(enc, R * kv_heads, 256);
            [enc setComputePipelineState:pipe];
            bind_buf(enc, d->s_v, 0, 0, d);
            bind_buf(enc, c->kv_v, 0, 1, d);
            pr.chunk = d->chunk_v;
            set_params(enc, pr, 2);
            dispatch_tg(enc, R * kv_heads, 256);
        }
        // After the last layer's cache write, an intermediate chunk has
        // no more state to advance and no requested output row.
        if (last && chunk_pos0 + R < seq_stride) return true;
        if (hd == 256 && !d->serial_attention) {
            Q35MetalParams pr{};
            pr.R = R;
            pr.heads = heads;
            pr.kv_heads = kv_heads;
            pr.pos0 = (uint32_t)chunk_pos0;
            pr.off0 = (uint64_t)layer.kv_slot * c->cap * kv_heads * kv_per_token(hd);
            pr.stride = separate_gate ? q_dim : 2*q_dim;
            pr.hstride = separate_gate ? hd : 2*hd;
            pr.gate_off = separate_gate ? 0 : hd;
            pr.scale = d->attn_scale;
            id<MTLBuffer> gate = separate_gate ? d->s_gate : d->s_qg;
            if (R < 20) {
                auto vec = get_pipe(d, "q35_fa_vec");
                auto merge = get_pipe(d, "q35_fa_merge");
                if (!vec || !merge) { err = "vector attention unavailable"; return false; }
                uint32_t groups = 1;
                while (groups < 4 && 2048*groups < pr.pos0+R) groups *= 2;
                [enc setComputePipelineState:vec];
                bind_buf(enc, d->s_qrot, 0, 0, d);
                bind_buf(enc, c->kv_k, 0, 1, d);
                bind_buf(enc, c->kv_v, 0, 2, d);
                bind_buf(enc, d->s_scores, 0, 3, d);
                set_params(enc, pr, 4);
                dispatch_tg(enc, R*heads*32, groups*32);
                [enc setComputePipelineState:merge];
                bind_buf(enc, d->s_scores, 0, 0, d);
                bind_buf(enc, gate, 0, 1, d);
                bind_buf(enc, d->s_attn, 0, 2, d);
                set_params(enc, pr, 3);
                dispatch_tg(enc, R*heads, 256);
            } else {
                auto stage = get_pipe(d, "q35_fa_stage");
                auto tile = get_pipe(d, "q35_fa_tile");
                if (!stage || !tile) { err = "tiled attention unavailable"; return false; }
                pr.seq = (pr.pos0+R+63)/64*64;
                [enc setComputePipelineState:stage];
                bind_buf(enc, c->kv_k, 0, 0, d);
                bind_buf(enc, c->kv_v, 0, 1, d);
                bind_buf(enc, d->s_fa_k, 0, 2, d);
                bind_buf(enc, d->s_fa_v, 0, 3, d);
                set_params(enc, pr, 4);
                dispatch_flat(enc, (uint64_t)pr.seq*kv_heads*64);
                [enc setComputePipelineState:tile];
                bind_buf(enc, d->s_qrot, 0, 0, d);
                bind_buf(enc, d->s_fa_k, 0, 1, d);
                bind_buf(enc, d->s_fa_v, 0, 2, d);
                bind_buf(enc, gate, 0, 3, d);
                bind_buf(enc, d->s_attn, 0, 4, d);
                set_params(enc, pr, 5);
                dispatch_tg(enc, ((R+7)/8)*heads, 256);
            }
        } else {
            id<MTLComputePipelineState> p_scores = get_pipe(d, "q35_attn_scores");
            id<MTLComputePipelineState> p_soft = get_pipe(d, "q35_attn_softmax_v");
            if (!p_scores || !p_soft) { err = "attention pipelines unavailable"; return false; }
            uint64_t per_token = kv_per_token(hd);
            uint64_t layer_off = (uint64_t)layer.kv_slot * c->cap * kv_heads * per_token;
            for (uint32_t tile = 0; tile < R; tile += 32) {
                uint32_t tile_r = std::min<uint32_t>(32, R - tile);
                [enc setComputePipelineState:p_scores];
                bind_buf(enc, d->s_qrot, 0, 0, d);
                bind_buf(enc, c->kv_k, 0, 1, d);
                bind_buf(enc, d->s_scores, 0, 2, d);
                Q35MetalParams pr{};
                pr.hd = hd;
                pr.heads = heads;
                pr.kv_heads = kv_heads;
                pr.R = tile_r;
                pr.pos0 = (uint32_t)(chunk_pos0 + tile);
                pr.x_off = tile * heads * hd; // element offset into Q
                pr.seq = (uint32_t)seq_stride;
                pr.cap = (uint32_t)c->cap;
                pr.off0 = layer_off;
                pr.scale = d->attn_scale;
                set_params(enc, pr, 3);
                dispatch_tg(enc, tile_r * heads, 256);
                [enc setComputePipelineState:p_soft];
                bind_buf(enc, d->s_scores, 0, 0, d);
                bind_buf(enc, c->kv_v, 0, 1, d);
                bind_buf(enc, separate_gate ? d->s_gate : d->s_qg, 0, 2, d);
                bind_buf(enc, d->s_attn, 0, 3, d);
                pr.x_off = tile; // token offset into gate source
                pr.y_off = tile * heads * hd;
                pr.chunk = d->chunk_v;
                pr.gate_mode = separate_gate ? 1 : 0;
                pr.stride = separate_gate ? q_dim : 2 * q_dim;
                pr.hstride = separate_gate ? hd : 2 * hd;
                pr.gate_off = separate_gate ? 0 : hd;
                set_params(enc, pr, 4);
                dispatch_tg(enc, tile_r * heads, 256);
            }
        }
        // qwen35.cpp crops attention and the matching residual before
        // WO in the last layer. This changes the projection to a matvec.
        uint32_t attn_off = 0;
        if (last) {
            residual_off = (R-1)*embd;
            attn_off = (R-1)*q_dim;
            R = 1;
            gemm = false;
        }
        if (!encode_linear(d, enc, layer.wo, d->s_attn, attn_off, d->s_h, 0, 0, embd, R, gemm, err)) return false;
    }
    // Residual + post-attention norm + SwiGLU FFN + residual.
    if (!encode_add(d, enc, d->s_x, d->s_h, R, embd, err, residual_off)) return false;
    if (!encode_rmsnorm(d, enc, d->s_x, layer.post_norm, d->s_h, R, embd, err)) return false;
    if (!encode_linear(d, enc, layer.ffn_gate, d->s_h, 0, d->s_ffn_g, 0, 0, ff, R, gemm, err)) return false;
    if (!encode_linear(d, enc, layer.ffn_up, d->s_h, 0, d->s_ffn_u, 0, 0, ff, R, gemm, err)) return false;
    {
        id<MTLComputePipelineState> pipe = get_pipe(d, "q35_swiglu");
        if (!pipe) { err = "missing pipeline q35_swiglu"; return false; }
        [enc setComputePipelineState:pipe];
        bind_buf(enc, d->s_ffn_g, 0, 0, d);
        bind_buf(enc, d->s_ffn_u, 0, 1, d);
        Q35MetalParams pr{};
        pr.cols = ff;
        pr.R = R;
        set_params(enc, pr, 2);
        dispatch_flat(enc, (uint64_t)R * ff);
    }
    if (!encode_linear(d, enc, layer.ffn_down, d->s_ffn_g, 0, d->s_h, 0, 0, embd, R, gemm, err)) return false;
    if (!encode_add(d, enc, d->s_x, d->s_h, R, embd, err)) return false;
    return true;
}

bool ensure_scratch(DeviceImpl *d, uint32_t chunk_r, uint64_t seq_total, uint64_t ids_n, std::string &err) {
    const Q35MetalConfig &cfg = d->cfg;
    uint64_t R = chunk_r;
    // Sequential reference calls (no id* slot table: ARC __strong
    // members are only ever replaced through id<MTLBuffer>& here).
    if (!ensure_buf(d, d->s_x, R * cfg.embd * 4, err)) return false;
    if (!ensure_buf(d, d->s_h, R * cfg.embd * 4, err)) return false;
    if (!ensure_buf(d, d->s_qkv, R * d->conv_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_z, R * cfg.inner * 4, err)) return false;
    if (!ensure_buf(d, d->s_beta, R * cfg.rank * 4, err)) return false;
    if (!ensure_buf(d, d->s_alpha, R * cfg.rank * 4, err)) return false;
    if (!ensure_buf(d, d->s_conv, R * d->conv_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_core, R * cfg.inner * 4, err)) return false;
    if (!ensure_buf(d, d->s_gated, R * cfg.inner * 4, err)) return false;
    if (!ensure_buf(d, d->s_qg, R * 2 * d->q_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_gate, R * d->q_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_k, R * d->kv_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_v, R * d->kv_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_qrot, R * d->q_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_krot, R * d->kv_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_attn, R * d->q_dim * 4, err)) return false;
    if (!ensure_buf(d, d->s_ffn_g, R * cfg.ff * 4, err)) return false;
    if (!ensure_buf(d, d->s_ffn_u, R * cfg.ff * 4, err)) return false;
    if (cfg.head_dim == 256 && !d->serial_attention) {
        // seq_total is the power-of-two KV capacity (>=1024), hence
        // covers the rounded-up final stripe. One layer reuses this pair.
        if (R >= 20) {
            uint64_t bytes = seq_total * d->kv_dim * 2;
            if (!ensure_buf(d, d->s_fa_k, bytes, err) || !ensure_buf(d, d->s_fa_v, bytes, err)) return false;
        }
        if (!ensure_buf(d, d->s_scores, std::min<uint64_t>(R, 19) * cfg.heads * 32 * 65 * 16, err)) return false;
    } else if (!ensure_buf(d, d->s_scores, 32ull * cfg.heads * seq_total * 4, err)) return false;
    if (!ensure_buf(d, d->s_ids, std::max<uint64_t>(ids_n, R) * 4, err)) return false;
    return true;
}

} // namespace

extern "C" {

int q35_metal_device_info(Q35MetalDeviceInfo *out, char *errbuf, size_t errcap) {
    @autoreleasepool {
        if (!out) {
            set_err(errbuf, errcap, "%s", "null device info argument");
            return -1;
        }
        std::memset(out, 0, sizeof(*out));
        out->tuning_env = NEON_QWEN35_ALLOW_TUNING_ENV ? 1u : 0u;
        id<MTLDevice> dev = MTLCreateSystemDefaultDevice();
        if (!dev) {
            set_err(errbuf, errcap, "%s", "no Metal device available on this machine");
            return -1;
        }
        const char *name = [[dev name] UTF8String];
        if (name) std::snprintf(out->name, sizeof(out->name), "%s", name);
        // MTLGPUFamilyApple1 is 1001; raw values need no SDK enum name.
        for (uint32_t n = 10; n >= 1; --n) {
            if ([dev supportsFamily:(MTLGPUFamily)(1000 + n)]) {
                out->apple_family = n;
                break;
            }
        }
        return 0;
    }
}

void *q35_metal_create(const Q35MetalConfig *cfg_in, const Q35MetalModelDesc *model,
                       const uint8_t *metallib, size_t metallib_len,
                       char *errbuf, size_t errcap) {
    @autoreleasepool {
        std::string err;
        DeviceImpl *d = new DeviceImpl();
        auto fail = [&]() -> void * {
            set_err(errbuf, errcap, "%s", err.c_str());
            delete d;
            return nullptr;
        };
        if (!cfg_in || !model || !model->layers || !metallib || metallib_len == 0) {
            err = "null argument or empty metallib";
            return fail();
        }
        d->cfg = *cfg_in;
        const Q35MetalConfig &cfg = d->cfg;
        // Mirror the cpu.rs derived() shape contract.
        if (cfg.layers == 0 || cfg.embd == 0 || cfg.ff == 0) { err = "layers/embd/ff must be nonzero"; return fail(); }
        if (cfg.heads == 0 || cfg.kv_heads == 0 || cfg.heads % cfg.kv_heads != 0) { err = "kv_heads must be nonzero and divide heads"; return fail(); }
        if (cfg.head_dim == 0 || cfg.head_dim != cfg.value_dim) { err = "key_length and value_length must match and be nonzero"; return fail(); }
        if (cfg.head_dim % 32 != 0) { err = "head_dim must be a multiple of 32 (Q8_0 KV cache)"; return fail(); }
        if (cfg.head_dim > 2048) { err = "head_dim exceeds fused-kernel staging limit (2048)"; return fail(); }
        if (cfg.state > 256) { err = "GDN state size exceeds the gdn_step kernel limit (256)"; return fail(); }
        if (cfg.groups == 0 || cfg.rank == 0 || cfg.state == 0 || cfg.conv == 0) { err = "ssm group_count/time_step_rank/state_size/conv_kernel must be nonzero"; return fail(); }
        if ((uint64_t)cfg.rank * cfg.state != cfg.inner) { err = "ssm inner_size != time_step_rank * state_size"; return fail(); }
        if (cfg.rope_dim % 2 != 0) { err = "rope dimension_count must be even"; return fail(); }
        {
            uint32_t sec_sum = cfg.sections[0] + cfg.sections[1] + cfg.sections[2] + cfg.sections[3];
            if (cfg.rope_dim > 0 && sec_sum != cfg.rope_dim / 2) { err = "rope dimension_sections must sum to rope_dim/2"; return fail(); }
            if (cfg.rope_dim == 0 && sec_sum != 0) { err = "rope sections present with rope_dim == 0"; return fail(); }
        }
        if (cfg.vocab == 0) { err = "vocab must be nonzero"; return fail(); }
        if (model->layer_count != cfg.layers) { err = "layer_count does not match block_count"; return fail(); }
        if (!(cfg.eps > 0.0f) || !(cfg.freq_base > 0.0f)) { err = "eps/freq_base must be positive"; return fail(); }
        d->vocab = cfg.vocab;
        d->key_dim = cfg.state * cfg.groups;
        d->conv_dim = 2 * d->key_dim + cfg.inner;
        d->q_dim = cfg.heads * cfg.head_dim;
        d->kv_dim = cfg.kv_heads * cfg.head_dim;
        d->chunk_k = hadamard_chunk_k(cfg.head_dim);
        d->chunk_v = (cfg.head_dim % 64 == 0) ? 64 : 0;
        d->eff_rope = std::min(cfg.rope_dim, cfg.head_dim) & ~1u;
        d->attn_scale = 1.0f / std::sqrt((float)cfg.head_dim);
#if NEON_QWEN35_ALLOW_TUNING_ENV
        {
            auto enabled = [](const char *key) {
                const char *v = std::getenv(key);
                return v && std::strcmp(v, "1") == 0;
            };
            d->scalar_tile = enabled("NEON_QWEN35_SCALAR_TILE");
            d->wide_d = enabled("NEON_QWEN35_WIDE_D");
            d->metal_gather = enabled("NEON_QWEN35_METAL_GATHER");
            d->serial_attention = enabled("NEON_QWEN35_SERIAL_ATTN");
            d->gemm_f32 = enabled("NEON_QWEN35_GEMM_F32");
            d->prefill_mv = enabled("NEON_QWEN35_PREFILL_MV");
        }
#else
        // Release build: every tuning switch keeps its default (off).
        d->scalar_tile = false;
        d->wide_d = false;
        d->metal_gather = false;
        d->serial_attention = false;
        d->gemm_f32 = false;
        d->prefill_mv = false;
#endif
        d->dev = MTLCreateSystemDefaultDevice();
        if (!d->dev) { err = "no Metal device available on this machine"; return fail(); }
        d->queue = [d->dev newCommandQueue];
        if (!d->queue) { err = "failed to create Metal command queue"; return fail(); }
        d->dummy = [d->dev newBufferWithLength:4 options:MTLResourceStorageModeShared];
        if (!d->dummy) { err = "failed to allocate dummy buffer"; return fail(); }
        // Pipeline states from either a prebuilt binary metallib ("MTLB") or
        // SHA-pinned inlined MSL source (Apple Command Line Tools without xcrun metal).
        {
            NSError *nserr = nil;
            id<MTLLibrary> lib = nil;
            if (metallib_len >= 4 && std::memcmp(metallib, "MTLB", 4) == 0) {
                // The immutable Rust library bytes live for the process lifetime.
                dispatch_data_t data = dispatch_data_create(metallib, metallib_len,
                                                            dispatch_get_global_queue(0, 0), ^{});
                lib = [d->dev newLibraryWithData:data error:&nserr];
            } else {
                MTLCompileOptions *opts = [[MTLCompileOptions alloc] init];
                if (@available(macOS 15.0, *)) {
                    opts.languageVersion = MTLLanguageVersion3_2;
                } else if (@available(macOS 14.0, *)) {
                    opts.languageVersion = MTLLanguageVersion3_1;
                } else {
                    opts.languageVersion = MTLLanguageVersion3_0;
                }
                if (@available(macOS 15.0, *)) {
#if NEON_QWEN35_ALLOW_TUNING_ENV
                    const char *e_math = std::getenv("NEON_QWEN35_MATH_MODE");
                    if (!e_math || std::strcmp(e_math, "fast") == 0) {
                        opts.mathMode = MTLMathModeFast;
                        opts.mathFloatingPointFunctions = MTLMathFloatingPointFunctionsFast;
                    } else if (e_math && std::strcmp(e_math, "relaxed") == 0) {
                        opts.mathMode = MTLMathModeRelaxed;
                        opts.mathFloatingPointFunctions = MTLMathFloatingPointFunctionsPrecise;
                    } else {
                        opts.mathMode = MTLMathModeSafe;
                        opts.mathFloatingPointFunctions = MTLMathFloatingPointFunctionsPrecise;
                    }
#else
                    // Release build: the mode an unset NEON_QWEN35_MATH_MODE selects.
                    opts.mathMode = MTLMathModeFast;
                    opts.mathFloatingPointFunctions = MTLMathFloatingPointFunctionsFast;
#endif
                }
                NSString *src = [[NSString alloc] initWithBytes:metallib
                                                         length:(NSUInteger)metallib_len
                                                       encoding:NSUTF8StringEncoding];
                if (!src) {
                    err = "Metal shader source is not valid UTF-8";
                    return fail();
                }
                lib = [d->dev newLibraryWithSource:src options:opts error:&nserr];
            }
            if (!lib) {
                err = std::string("failed to load metallib: ") +
                      (nserr ? [[nserr localizedDescription] UTF8String] : "unknown error");
                return fail();
            }
            static const char *kNames[] = {
                "q35_embed", "q35_matvec", "q35_matvec8", "q35_gemm", "q35_gemm64", "q35_rmsnorm", "q35_add",
                "q35_swiglu", "q35_conv1d", "q35_conv_hist_update", "q35_gdn_prepare", "q35_gdn_step",
                "q35_gated_rmsnorm", "q35_qk_norm_rope_had", "q35_kv_store",
                "q35_attn_scores", "q35_attn_softmax_v",
                "q35_fa_vec", "q35_fa_merge", "q35_fa_stage", "q35_fa_tile",
            };
            for (const char *name : kNames) {
                id<MTLFunction> fn = [lib newFunctionWithName:@(name)];
                if (!fn) { err = std::string("metallib is missing kernel ") + name; return fail(); }
                NSError *perr = nil;
                id<MTLComputePipelineState> ps = [d->dev newComputePipelineStateWithFunction:fn error:&perr];
                if (!ps) {
                    err = std::string("failed to build pipeline for ") + name + ": " +
                          (perr ? [[perr localizedDescription] UTF8String] : "unknown error");
                    return fail();
                }
                // Check the largest group this pipeline actually uses.
                NSUInteger required = 256;
                if (!std::strcmp(name, "q35_gemm64") || !std::strcmp(name, "q35_matvec8") ||
                    !std::strcmp(name, "q35_fa_vec")) required = 128;
                if (!std::strcmp(name, "q35_gdn_prepare")) required = 64;
                if (!std::strcmp(name, "q35_gated_rmsnorm")) required = 32;
                if (ps.threadExecutionWidth != 32 || ps.maxTotalThreadsPerThreadgroup < required) {
                    err = std::string("unsupported threadgroup geometry: ") + name;
                    return fail();
                }
                d->pipes[name] = ps;
            }
        }
        // Weights.
        if (!make_tensor(d, model, model->token_embd, d->token_embd, err)) return fail();
        if (!make_tensor(d, model, model->output, d->output, err)) return fail();
        if (!make_tensor(d, model, model->output_norm, d->output_norm, err)) return fail();
        if (!tensor_required(d->token_embd, false, "token_embd", err)) return fail();
        if (!tensor_required(d->output, false, "output", err)) return fail();
        if (!tensor_required(d->output_norm, true, "output_norm", err)) return fail();
        if (d->token_embd.rows != cfg.vocab || d->token_embd.cols != cfg.embd ||
            d->output.rows != cfg.vocab || d->output.cols != cfg.embd) {
            err = "embedding/output tensor shape does not match [embd, vocab]";
            return fail();
        }
        d->layers.resize(cfg.layers);
        d->full_layers = 0;
        for (uint32_t il = 0; il < cfg.layers; ++il) {
            const Q35MetalLayer &src = model->layers[il];
            LayerGPU &L = d->layers[il];
            L.recurrent = src.recurrent != 0;
            L.qkv_form = src.qkv_form;
            struct Slot { const Q35MetalTensor *src; TensorGPU *dst; const char *name; bool single; };
            Slot slots[] = {
                {&src.attn_norm, &L.attn_norm, "attn_norm", true},
                {&src.post_norm, &L.post_norm, "post_norm", true},
                {&src.qkv, &L.qkv, "qkv", false},
                {&src.z, &L.z, "z", false},
                {&src.conv1d, &L.conv1d, "conv1d", true},
                {&src.dt, &L.dt, "ssm_dt", true},
                {&src.a, &L.a, "ssm_a", true},
                {&src.beta, &L.beta, "ssm_beta", false},
                {&src.alpha, &L.alpha, "ssm_alpha", false},
                {&src.ssm_norm, &L.ssm_norm, "ssm_norm", true},
                {&src.ssm_out, &L.ssm_out, "ssm_out", false},
                {&src.q, &L.q, "attn_q", false},
                {&src.k, &L.k, "attn_k", false},
                {&src.v, &L.v, "attn_v", false},
                {&src.wo, &L.wo, "attn_output", false},
                {&src.q_norm, &L.q_norm, "attn_q_norm", true},
                {&src.k_norm, &L.k_norm, "attn_k_norm", true},
                {&src.ffn_gate, &L.ffn_gate, "ffn_gate", false},
                {&src.ffn_up, &L.ffn_up, "ffn_up", false},
                {&src.ffn_down, &L.ffn_down, "ffn_down", false},
            };
            for (const Slot &s : slots) {
                if (!make_tensor(d, model, *s.src, *s.dst, err)) return fail();
                (void)s;
            }
            std::string what;
            auto need = [&](const TensorGPU &t, bool single, const char *name) -> bool {
                what = "blk." + std::to_string(il) + "." + name;
                return tensor_required(t, single, what, err);
            };
            if (!need(L.attn_norm, true, "attn_norm.weight")) return fail();
            if (!need(L.post_norm, true, "post_attention_norm.weight")) return fail();
            if (!need(L.ffn_gate, false, "ffn_gate.weight")) return fail();
            if (!need(L.ffn_up, false, "ffn_up.weight")) return fail();
            if (!need(L.ffn_down, false, "ffn_down.weight")) return fail();
            if (L.recurrent) {
                if (!need(L.qkv, false, "attn_qkv")) return fail();
                if (!need(L.z, false, "attn_gate/z")) return fail();
                if (!need(L.conv1d, true, "ssm_conv1d.weight")) return fail();
                if (!need(L.dt, true, "ssm_dt.bias")) return fail();
                if (!need(L.a, true, "ssm_a")) return fail();
                if (!need(L.beta, false, "ssm_beta")) return fail();
                if (!need(L.alpha, false, "ssm_alpha")) return fail();
                if (!need(L.ssm_norm, true, "ssm_norm.weight")) return fail();
                if (!need(L.ssm_out, false, "ssm_out.weight")) return fail();
            } else {
                L.kv_slot = d->full_layers++;
                if (!need(L.q, false, "attn_q")) return fail();
                if (!need(L.k, false, "attn_k.weight")) return fail();
                if (!need(L.v, false, "attn_v.weight")) return fail();
                if (!need(L.wo, false, "attn_output.weight")) return fail();
                if (!need(L.q_norm, true, "attn_q_norm.weight")) return fail();
                if (!need(L.k_norm, true, "attn_k_norm.weight")) return fail();
                if (L.qkv_form == 1 && !need(L.z, false, "attn_gate.weight")) return fail();
                if (L.qkv_form > 2) { err = "invalid qkv_form"; return fail(); }
            }
        }
        if (!ensure_buf(d, d->s_logits, (uint64_t)d->vocab * 4, err)) return fail();
        return d;
    }
}

void q35_metal_free(void *device) {
    delete (DeviceImpl *)device;
}

void *q35_metal_cache_new(void) {
    return new CacheImpl();
}

void *q35_metal_cache_clone(const void *cache_in) {
    @autoreleasepool {
        CacheImpl *src = (CacheImpl *)cache_in;
        if (!src) return new CacheImpl();
        std::lock_guard<std::mutex> lock(src->mtx);
        CacheImpl *dst = new CacheImpl();
        if (!src->init) return dst;
        dst->cfg = src->cfg;
        dst->full_layers = src->full_layers;
        dst->pos = src->pos;
        dst->cap = src->cap;
        dst->hist_cur = src->hist_cur;
        dst->queue = src->queue;
        dst->init = true;
        auto clone_buf = [&](id<MTLBuffer> sbuf) -> id<MTLBuffer> {
            if (!sbuf || sbuf.length == 0) return nil;
            id<MTLDevice> dev = [sbuf device];
            return [dev newBufferWithLength:sbuf.length options:MTLResourceStorageModeShared];
        };
        dst->gdn_state = clone_buf(src->gdn_state);
        dst->conv_hist[0] = clone_buf(src->conv_hist[0]);
        dst->conv_hist[1] = clone_buf(src->conv_hist[1]);
        dst->kv_k = clone_buf(src->kv_k);
        dst->kv_v = clone_buf(src->kv_v);
        if ((src->gdn_state && !dst->gdn_state) || (src->kv_k && !dst->kv_k) ||
            (src->kv_v && !dst->kv_v) || (src->conv_hist[0] && !dst->conv_hist[0]) ||
            (src->conv_hist[1] && !dst->conv_hist[1])) {
            delete dst;
            return nullptr;
        }
        id<MTLCommandQueue> q = src->queue;
        if (q) {
            id<MTLCommandBuffer> cb = [q commandBuffer];
            id<MTLBlitCommandEncoder> blit = [cb blitCommandEncoder];
            if (!blit) { delete dst; return nullptr; }
            auto copy = [&](id<MTLBuffer> sbuf, id<MTLBuffer> dbuf) {
                if (sbuf && dbuf && sbuf.length > 0) {
                    [blit copyFromBuffer:sbuf sourceOffset:0 toBuffer:dbuf destinationOffset:0 size:sbuf.length];
                }
            };
            copy(src->gdn_state, dst->gdn_state);
            copy(src->conv_hist[0], dst->conv_hist[0]);
            copy(src->conv_hist[1], dst->conv_hist[1]);
            copy(src->kv_k, dst->kv_k);
            copy(src->kv_v, dst->kv_v);
            [blit endEncoding];
            [cb commit];
            [cb waitUntilCompleted];
            if (cb.status == MTLCommandBufferStatusError) {
                delete dst;
                return nullptr;
            }
        }
        return dst;
    }
}

void q35_metal_cache_free(void *cache) {
    delete (CacheImpl *)cache;
}

uint64_t q35_metal_cache_pos(const void *cache_in) {
    CacheImpl *c = (CacheImpl *)cache_in;
    if (!c) return 0;
    std::lock_guard<std::mutex> lock(c->mtx);
    return c->init ? c->pos : 0;
}

int q35_metal_forward(void *device, void *cache_in,
                      const uint32_t *ids, size_t n,
                      float *logits_out, size_t vocab,
                      char *errbuf, size_t errcap) {
    @autoreleasepool {
        DeviceImpl *d = (DeviceImpl *)device;
        CacheImpl *c = (CacheImpl *)cache_in;
        std::string err;
        auto fail = [&](int code) -> int {
            set_err(errbuf, errcap, "%s", err.c_str());
            return code;
        };
        if (!d || !c || !ids || !logits_out || n == 0) { err = "null argument or empty token list"; return fail(-1); }
        if (vocab != d->vocab) { err = "vocab argument does not match device"; return fail(-1); }
        std::lock_guard<std::mutex> lock_d(d->mtx);
        std::lock_guard<std::mutex> lock_c(c->mtx);
        for (size_t i = 0; i < n; ++i) {
            if (ids[i] >= d->vocab) { err = "token id out of range for embedding table"; return fail(-1); }
        }
        if (d->cfg.context > 0 && c->pos + n > d->cfg.context) { err = "context length exceeded"; return fail(-1); }
        if (!cache_init(d, c, c->pos + n, err)) return fail(-2);
        if (!cache_grow_kv(d, c, c->pos + n, err)) return fail(-2);
        uint64_t start_pos = c->pos;
        size_t chunk_cap = d->prefill_mv ? 1 : 256;
        uint32_t first_chunk = (uint32_t)std::min<size_t>(n, chunk_cap);
        if (!ensure_scratch(d, first_chunk, c->cap, n, err)) return fail(-2);
        // All token ids are uploaded once; every chunk's embed dispatch
        // addresses its slice through p.x_off.
        std::memcpy([d->s_ids contents], ids, n * sizeof(uint32_t));
        uint64_t cur_pos = start_pos;
        size_t done = 0;
        while (done < n) {
            // Bound GPU watchdog exposure for 7,941-token prefill. All layers
            // of a chunk share one ordered encoder; no layer-level fences.
            id<MTLCommandBuffer> cb = [d->queue commandBuffer];
            if (!cb) { err = "failed to create command buffer"; return fail(-2); }
            id<MTLComputeCommandEncoder> enc = [cb computeCommandEncoder];
            if (!enc) { err = "failed to create compute encoder"; return fail(-2); }
            uint32_t R = (uint32_t)std::min<size_t>(n - done, chunk_cap);
            // Avoid a standalone tiny tail after a full chunk. The last
            // two chunks remain <= chunk_cap and cover the same IDs.
            if (R == 256 && n-done > R && n-done-R < 20) R -= 32;
            uint32_t active = R; // last-layer output crop does not shorten the cache
            // Embedding gather, one dispatch per weight segment.
            {
                id<MTLComputePipelineState> pipe = get_pipe(d, "q35_embed");
                if (!pipe) { err = "missing pipeline q35_embed"; [enc endEncoding]; return fail(-2); }
                for (const Seg &seg : d->token_embd.segs) {
                    [enc setComputePipelineState:pipe];
                    bind_buf(enc, seg.buf, seg.offset, 0, d);
                    bind_buf(enc, d->s_ids, 0, 1, d);
                    bind_buf(enc, d->s_x, 0, 2, d);
                    Q35MetalParams pr{};
                    pr.kind = d->token_embd.kind;
                    // Stock keeps input embeddings on CPU. Reproduce its
                    // F32 unpack on GPU; Metal get_rows is a separate probe.
                    pr.kind2 = !d->metal_gather;
                    pr.cols = d->cfg.embd;
                    pr.R = R;
                    pr.rows = seg.nrows;
                    pr.w_row0 = seg.first_row;
                    pr.x_off = (uint32_t)done; // token offset into the ids buffer
                    set_params(enc, pr, 3);
                    dispatch_flat(enc, (uint64_t)R * d->cfg.embd);
                }
            }
            for (uint32_t il = 0; il < d->cfg.layers; ++il) {
                if (!encode_layer(d, c, enc, d->layers[il], il, active, cur_pos, start_pos + n, err)) {
                    [enc endEncoding];
                    return fail(-3);
                }
            }
            // Conv history ping-pong flips once per chunk, here, after all
            // layers have been encoded against the current buffer pair.
            if (d->cfg.conv > 1) c->hist_cur = 1 - c->hist_cur;
            if (done + R == n) {
                // Final norm on this chunk, LM head on its last row only.
                if (!encode_rmsnorm(d, enc, d->s_x, d->output_norm, d->s_h, active, d->cfg.embd, err)) {
                    [enc endEncoding];
                    return fail(-3);
                }
                uint64_t x_off = (uint64_t)(active - 1) * d->cfg.embd;
                if (!encode_linear(d, enc, d->output, d->s_h, x_off, d->s_logits, 0, 0, d->vocab, 1, false, err)) {
                    [enc endEncoding];
                    return fail(-3);
                }
            }
            [enc endEncoding];
            [cb commit];
            [cb waitUntilCompleted];
            if (cb.status == MTLCommandBufferStatusError) {
                NSError *e = cb.error;
                err = std::string("GPU command buffer failed: ") +
                      (e ? [[e localizedDescription] UTF8String] : "unknown error");
                return fail(-3);
            }
            cur_pos += R;
            done += R;
        }
        c->pos = cur_pos;
        std::memcpy(logits_out, [d->s_logits contents], (size_t)d->vocab * sizeof(float));
        return 0;
    }
}

} // extern "C"
