// SPDX-License-Identifier: Apache-2.0
#ifndef NM3C_H
#define NM3C_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
#define NM3C_LABELS 64u
#define NM3C_CASES 128u
#define NM3C_MAX_K 37u
typedef struct { uint16_t d; int8_t qs[32]; } nm_block;
typedef struct { float max_val, sum_hi, sum_lo; uint32_t non_finite; } nm_summary;
typedef struct { uint32_t V, H, K, T, L; } nm_params; /* T=tiles; L=64 always */
typedef struct {
    nm_params p;
    nm_block *w;
    float *x;
    uint32_t *counts, *ids; /* K, K*64 */
    uint32_t *fault; /* K, expected nf flag */
} nm_fixture;
typedef struct {
    nm_summary *s; /* K*T */
    float *logits, *lp; /* K*64 */
    uint32_t *nf; /* K */
} nm_result;
/* make, inv return 0 on success; caller frees via nm_free. */
int nm_make(nm_fixture *f, unsigned index);
/* All K are prefixes of the same 37 tails. rev reverses the selected prefix. */
int nm_inv(nm_fixture *f, unsigned K, int rev);
void nm_free(nm_fixture *f);
/* Caller allocates, prefills all results with 0xff; wide=0 baseline, 1 wide. */
void nm_oracle(const nm_fixture *f, int wide, nm_result out);
/* Returns 0 on success; fills K*64 active nonfault logprobs. */
int nm_fp64(const nm_fixture *f, double *lp);
#ifdef __cplusplus
}
#endif
#endif
