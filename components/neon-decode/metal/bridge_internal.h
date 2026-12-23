/* SPDX-License-Identifier: Apache-2.0 */
#ifndef NM_BRIDGE_INTERNAL_H
#define NM_BRIDGE_INTERNAL_H
#include "neon_3abc_abi.h"
#include "neon_metal_v21_abi.h"
#include "nm3b.h"
#include "nm3c.h"
/* C and Metal share these allocations. K,V pairs are adjacent slots. */
enum { K0, V0, K1, V1, WEIGHT, PAGE, X0, X1, GATE, TK, TV, OFFSET, LENGTH,
       PM, PL, ACC, COUNTS, IDS, SUMMARY, LOGITS, LP, NF, NBUFS };
enum { LAYERS = 36, LANES = 32, INITIAL_TAIL = 8 };
struct nm_ctx {
    void *device;
    size_t size[NBUFS];
    void *mem[NBUFS];
    void *frozen[WEIGHT+1];
    uint32_t kind, capacity, hkv, d, vocab, pages;
    uint16_t original_scale;
    uint32_t cache_q8, fault;
};
#ifdef __cplusplus
extern "C" {
#endif
int nm_prepare(nm_ctx *, uint32_t, uint32_t, uint32_t, const nm_row *, nm3b_params *, nm_params *);
/* Live host: build the shared pipelines once, write the device name and Apple
 * family into the report, and on a refusal its one-sentence reason. */
int gpu_admit(const char *const *, nm_check *);
int gpu_open(nm_ctx *, const char *const *);
void gpu_close(nm_ctx *);
int gpu_hint(nm_ctx *, int);
int gpu_buffer(nm_ctx *, int, size_t);
int gpu_decode(nm_ctx *, nm21_split_params, uint32_t, uint32_t, double *);
int gpu_score(nm_ctx *, nm3b_params, nm_params, uint32_t, double *, nm_poll, void *);
#ifdef __cplusplus
}
#endif
#endif
