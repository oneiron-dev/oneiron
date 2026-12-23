#include "fastp_asm.h"
/* Written by gen/main.py.
 * Entering and leaving calls on secrets. */

FASTP_TEXT fastpq_edge_enter_x86
/* uint64_t enter(void): sets MXCSR and returns the value that it had. */
  .p2align 6
FASTP_LOCAL fastpq_edge_enter_x86
  stmxcsr -8(%rsp)
  movl $8127, -4(%rsp)
  ldmxcsr -4(%rsp)
  movl -8(%rsp), %eax
  lfence
  retq
FASTP_END fastpq_edge_enter_x86

FASTP_TEXT fastpq_edge_leave_sse2
/* int leave(uint64_t saved, int result): restores MXCSR except for its flags, clears the
 * caller-saved registers, and returns result. */
  .p2align 6
FASTP_LOCAL fastpq_edge_leave_sse2
  orl $63, %edi
  movl %edi, -8(%rsp)
  lfence
  ldmxcsr -8(%rsp)
  movl %esi, %eax
  pxor %xmm0, %xmm0
  pxor %xmm1, %xmm1
  pxor %xmm2, %xmm2
  pxor %xmm3, %xmm3
  pxor %xmm4, %xmm4
  pxor %xmm5, %xmm5
  pxor %xmm6, %xmm6
  pxor %xmm7, %xmm7
  pxor %xmm8, %xmm8
  pxor %xmm9, %xmm9
  pxor %xmm10, %xmm10
  pxor %xmm11, %xmm11
  pxor %xmm12, %xmm12
  pxor %xmm13, %xmm13
  pxor %xmm14, %xmm14
  pxor %xmm15, %xmm15
  xorl %ecx, %ecx
  xorl %edx, %edx
  xorl %esi, %esi
  xorl %edi, %edi
  xorl %r8d, %r8d
  xorl %r9d, %r9d
  xorl %r10d, %r10d
  xorl %r11d, %r11d
  retq
FASTP_END fastpq_edge_leave_sse2

FASTP_TEXT fastpq_edge_leave_avx2
/* int leave(uint64_t saved, int result): restores MXCSR except for its flags, clears the
 * caller-saved registers, and returns result. */
  .p2align 6
FASTP_LOCAL fastpq_edge_leave_avx2
  orl $63, %edi
  movl %edi, -8(%rsp)
  lfence
  ldmxcsr -8(%rsp)
  movl %esi, %eax
  vpxor %xmm0, %xmm0, %xmm0
  vpxor %xmm1, %xmm1, %xmm1
  vpxor %xmm2, %xmm2, %xmm2
  vpxor %xmm3, %xmm3, %xmm3
  vpxor %xmm4, %xmm4, %xmm4
  vpxor %xmm5, %xmm5, %xmm5
  vpxor %xmm6, %xmm6, %xmm6
  vpxor %xmm7, %xmm7, %xmm7
  vpxor %xmm8, %xmm8, %xmm8
  vpxor %xmm9, %xmm9, %xmm9
  vpxor %xmm10, %xmm10, %xmm10
  vpxor %xmm11, %xmm11, %xmm11
  vpxor %xmm12, %xmm12, %xmm12
  vpxor %xmm13, %xmm13, %xmm13
  vpxor %xmm14, %xmm14, %xmm14
  vpxor %xmm15, %xmm15, %xmm15
  vzeroupper
  xorl %ecx, %ecx
  xorl %edx, %edx
  xorl %esi, %esi
  xorl %edi, %edi
  xorl %r8d, %r8d
  xorl %r9d, %r9d
  xorl %r10d, %r10d
  xorl %r11d, %r11d
  retq
FASTP_END fastpq_edge_leave_avx2

FASTP_TEXT fastpq_edge_wipe_avx2
/* void wipe(void *p, size_t bytes): p and bytes are multiples of 64, bytes > 0. */
  .p2align 6
FASTP_LOCAL fastpq_edge_wipe_avx2
  vpxor %xmm0, %xmm0, %xmm0
  .p2align 4
Lfastpq_edge_wipe_avx2_more:
  vmovdqa %ymm0, (%rdi)
  vmovdqa %ymm0, 32(%rdi)
  addq $64, %rdi
  subq $64, %rsi
  jne Lfastpq_edge_wipe_avx2_more
  retq
FASTP_END fastpq_edge_wipe_avx2

FASTP_TEXT fastpq_edge_leave_avx512
/* int leave(uint64_t saved, int result): restores MXCSR except for its flags, clears the
 * caller-saved registers, and returns result. */
  .p2align 6
FASTP_LOCAL fastpq_edge_leave_avx512
  orl $63, %edi
  movl %edi, -8(%rsp)
  lfence
  ldmxcsr -8(%rsp)
  movl %esi, %eax
  vpxor %xmm0, %xmm0, %xmm0
  vpxor %xmm1, %xmm1, %xmm1
  vpxor %xmm2, %xmm2, %xmm2
  vpxor %xmm3, %xmm3, %xmm3
  vpxor %xmm4, %xmm4, %xmm4
  vpxor %xmm5, %xmm5, %xmm5
  vpxor %xmm6, %xmm6, %xmm6
  vpxor %xmm7, %xmm7, %xmm7
  vpxor %xmm8, %xmm8, %xmm8
  vpxor %xmm9, %xmm9, %xmm9
  vpxor %xmm10, %xmm10, %xmm10
  vpxor %xmm11, %xmm11, %xmm11
  vpxor %xmm12, %xmm12, %xmm12
  vpxor %xmm13, %xmm13, %xmm13
  vpxor %xmm14, %xmm14, %xmm14
  vpxor %xmm15, %xmm15, %xmm15
  vpxord %xmm16, %xmm16, %xmm16
  vpxord %xmm17, %xmm17, %xmm17
  vpxord %xmm18, %xmm18, %xmm18
  vpxord %xmm19, %xmm19, %xmm19
  vpxord %xmm20, %xmm20, %xmm20
  vpxord %xmm21, %xmm21, %xmm21
  vpxord %xmm22, %xmm22, %xmm22
  vpxord %xmm23, %xmm23, %xmm23
  vpxord %xmm24, %xmm24, %xmm24
  vpxord %xmm25, %xmm25, %xmm25
  vpxord %xmm26, %xmm26, %xmm26
  vpxord %xmm27, %xmm27, %xmm27
  vpxord %xmm28, %xmm28, %xmm28
  vpxord %xmm29, %xmm29, %xmm29
  vpxord %xmm30, %xmm30, %xmm30
  vpxord %xmm31, %xmm31, %xmm31
  kxorq %k0, %k0, %k0
  kxorq %k1, %k1, %k1
  kxorq %k2, %k2, %k2
  kxorq %k3, %k3, %k3
  kxorq %k4, %k4, %k4
  kxorq %k5, %k5, %k5
  kxorq %k6, %k6, %k6
  kxorq %k7, %k7, %k7
  vzeroupper
  xorl %ecx, %ecx
  xorl %edx, %edx
  xorl %esi, %esi
  xorl %edi, %edi
  xorl %r8d, %r8d
  xorl %r9d, %r9d
  xorl %r10d, %r10d
  xorl %r11d, %r11d
  retq
FASTP_END fastpq_edge_leave_avx512

FASTP_TEXT fastpq_edge_copy_avx2
/* void copy(void *to, const void *from, size_t bytes): bytes >= 32; to may lie 32 or more below from. */
  .p2align 6
FASTP_LOCAL fastpq_edge_copy_avx2
  vmovdqu -32(%rsi,%rdx,1), %ymm1
  subq $32, %rdx
  xorl %eax, %eax
Lfastpq_edge_copy_avx2_more:
  vmovdqu (%rsi,%rax,1), %ymm0
  vmovdqu %ymm0, (%rdi,%rax,1)
  addq $32, %rax
  cmpq %rdx, %rax
  jb Lfastpq_edge_copy_avx2_more
  vmovdqu %ymm1, (%rdi,%rdx,1)
  retq
FASTP_END fastpq_edge_copy_avx2

FASTP_TEXT
