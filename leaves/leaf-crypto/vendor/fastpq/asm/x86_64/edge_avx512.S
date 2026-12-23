#include "fastp_asm.h"
/* Written by gen/main.py.
 * Clearing memory in full 64-byte cache lines. */

FASTP_TEXT fastpq_edge_wipe_avx512
/* void wipe(void *p, size_t bytes): p and bytes are multiples of 64, bytes > 0. */
  .p2align 6
FASTP_LOCAL fastpq_edge_wipe_avx512
  vpxor %xmm0, %xmm0, %xmm0
  .p2align 4
Lfastpq_edge_wipe_avx512_more:
  vmovdqa64 %zmm0, (%rdi)
  addq $64, %rdi
  subq $64, %rsi
  jne Lfastpq_edge_wipe_avx512_more
  retq
FASTP_END fastpq_edge_wipe_avx512

FASTP_TEXT
