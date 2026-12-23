/* SPDX-License-Identifier: Apache-2.0
 * Step 3b. Little-endian binary32. Read-only prefix, independent ragged tails.
 * Partial index i = (r*Hq + h)*S + s. Page row = (pt[t/16]*Hkv+kvh)*16+t%16.
 * Cache row: D binary16s or D/32 blocks {binary16 scale, signed byte code[32]}.
 */
#ifndef NM3B_H
#define NM3B_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

enum { NM3B_FP16 = 0, NM3B_Q8 = 1, NM3B_MAX_K = 37, NM3B_TG = 256 };
typedef struct {
    uint32_t K, Hq, Hkv, D;
    uint32_t prefix_len, S, kv_mode, use_gate;
    uint32_t chunk_w, dispatch_order;
    float scale;
} nm3b_params;

/* All input buffers owned by fixture; views may shrink p.K or permute
 * query/gate/offset/length together. Padded allocations at least one element. */
typedef struct {
    nm3b_params p;
    float *q, *gate, *tail_k, *tail_v;
    uint32_t *tail_offset, *tail_len, *pt;
    uint8_t *kc, *vc;
    size_t cache_bytes; /* per K or V buffer, including padding */
    uint32_t n_pages, total_tail_tok; /* allocated, >= 1 */
} nm3b_fixture;

typedef struct {
    uint32_t D, Hkv, G, prefix_len, K, S, kv_mode, use_gate, seed;
    uint32_t pattern; /* 0 normal, 1 zero, 2 signed zero, 3 outlier, 4 cancellation */
    int32_t tail; /* -1 edge ragged, -2 long ragged, >=0 fixed */
} nm3b_case;

size_t nm3b_case_count(void); /* main suite, excludes invariance and long */
nm3b_case nm3b_case_at(size_t i);
nm3b_case nm3b_invariance_case(void); /* K=37 */
nm3b_case nm3b_long_case(void); /* seed 31337 */
int nm3b_make(nm3b_fixture *f, nm3b_case c); /* 0 success */
void nm3b_reverse(nm3b_fixture *f); /* reverse first p.K queries, gates, lengths, offsets in place */
void nm3b_free(nm3b_fixture *f);

/* Independent CPU mirrors. Output [K,Hq,D], 0 success. */
int nm3b_score_grouped_oracle(const nm3b_fixture *f, float *out);
int nm3b_score_w1_serial_oracle(const nm3b_fixture *f, float *out);
int nm3b_score_naive_fp64(const nm3b_fixture *f, double *out);
float nm3b_h2f(uint16_t bits);
uint16_t nm3b_f2h(float x);
#ifdef __cplusplus
}
#endif
#endif
