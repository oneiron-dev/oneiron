/* SPDX-License-Identifier: Apache-2.0 */
#ifndef NEON_3ABC_ABI_H
#define NEON_3ABC_ABI_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
/* A handle is single-owner. All calls are synchronous. Pointers supplied by
 * the caller (including the poll closure) are borrowed only for that call. */
typedef struct nm_ctx nm_ctx;
enum { NM_SMALL, NM_FULL, NM_EDGE_DECODE, NM_LONG_DECODE };
enum { NM_RUN, NM_EXACT, NM_DOUBLE };
enum { NM_OK, NM_ERROR, NM_MISMATCH, NM_STOP };
typedef struct {
    uint32_t state[9]; /* four gdn cells, four conv cells, ring phase */
    uint32_t closing, count, ids[64];
    /* Either all NULL (conformance projection), or q and gate [Hq,D]
     * and contiguous tail K and V [closing,Hkv,D]. */
    const float *q, *gate, *tail_k, *tail_v;
} nm_row;
typedef struct { uint32_t nf; float lp[64]; } nm_scores;
typedef int (*nm_poll)(void *cookie, uint32_t finished_layers);
/* Sources: 8 NUL-terminated strings in dispatch-table order (NULL for CPU). */
nm_ctx *nm_open(uint32_t kind, const char *const *sources);
void nm_close(nm_ctx *c);
int nm_live(void);
/* Score handles: KV slots 0 and 1 (packed K then packed V), 2 = head.
 * Decode handles: slot 0. Replacement uses the full capacity in bytes. */
int nm_upload(nm_ctx *c, uint32_t slot, const uint8_t *data, size_t bytes);
int nm_freeze(nm_ctx *c);
int nm_readonly(nm_ctx *c);
int nm_residency(nm_ctx *c, int enabled);
int nm_fault(nm_ctx *c, uint32_t fault); /* 0 restore, 1 qNaN, 2 Inf in last vocab row */
/* 1..32 rows. NM_DOUBLE also writes k*64 doubles, others allow fp64=NULL. */
int nm_score(nm_ctx *c, uint32_t prefix, uint32_t k, uint32_t legacy, uint32_t mode,
             const nm_row *rows, nm_scores *scores, double *fp64, double *gpu_ms,
             nm_poll poll, void *cookie);
/* Decode: width=1 or 8. Q & optional gate [width,4096], new K and V
 * [width,1024], output [width,4096]. S=0 selects pinned dispatch. Checked
 * mode compares output and complete post-append caches against C99. */
int nm_decode(nm_ctx *c, uint32_t base, uint32_t width, uint32_t q8, uint32_t baseline,
              uint32_t splits, uint32_t iters, uint32_t check, const float *q,
              const float *key, const float *value, const float *gate, float *out,
              double *gpu_ms, double *max_error);
/* Startup parity check. A device qualifies by measurement: every gating
 * output must have the same bits as the compiled-in C99 oracle (memcmp == 0,
 * bound zero). Gating: log-probs, non-finite flags, decode outputs, appended
 * caches and read-only inputs, which is what a caller receives and what the
 * M4 Max record shows bit-identical. Advisory: the score intermediates (final
 * attention output, tile summaries, label logits), compared and reported but
 * never deciding `passed`. 840 bytes, no padding; strings NUL-terminated. */
#define NM_CHECK_CONTRACT "neon-metal-3abc-vs-c99/1: bit-exact (memcmp) on log-probs, non-finite flags, " \
                          "decode outputs, appended caches and read-only inputs"
typedef struct {
    double max_abs_diff;   /* largest |candidate - oracle| over gating binary32 values */
    uint32_t live;         /* 1 when this build drives a Metal device */
    uint32_t apple_family; /* highest N in 1..10 with supportsFamily(1000+N); 0 = none */
    uint32_t passed;       /* 1 when every gating output was bit-identical */
    uint32_t cases;        /* cases run */
    uint32_t comparisons;  /* gating outputs compared, over all cases run */
    uint32_t failed_case;  /* first failing case; UINT32_MAX when none */
    uint32_t advisory_comparisons; /* advisory outputs compared */
    uint32_t advisory_mismatches;  /* advisory outputs whose bits differed */
    char device[128];      /* MTLDevice name; empty when there is no device */
    char contract[160];    /* NM_CHECK_CONTRACT */
    char failure[256];     /* one sentence; empty when passed */
    char advisory_first_mismatch[256]; /* one sentence; empty when none */
} nm_check;
/* Live builds: examine the default device and run the check once per process
 * (call from one thread before the first nm_open; later calls copy the stored
 * report). nm_open returns NULL until it has passed. Oracle builds report that
 * no device is live. Returns NM_OK only when the check passed. */
int nm_startup_check(const char *const *sources, nm_check *report);
/* Every build: the same comparison with the C99 oracle as its own candidate.
 * flip_case/flip_output select one output of one case in which the candidate
 * flips bit 0 of byte 0 (UINT32_MAX: none). Uses no device arithmetic. */
int nm_check_selftest(const char *const *sources, uint32_t flip_case, uint32_t flip_output,
                      nm_check *report);
#ifdef __cplusplus
}
#endif
#endif
