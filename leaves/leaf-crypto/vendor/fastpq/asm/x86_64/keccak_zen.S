#include "fastp_asm.h"
/* Written by gen/main.py.
 * Keccak with AVX-512 for AMD's cores. */

FASTP_TEXT keccak_permute8_zen
/* Permutes the 8 states in vector registers 0 to 24. */
  .p2align 6
FASTP_STATIC keccak_permute8_zen
  leaq Lkeccak_zen_late+384(%rip), %rax
  movq $-384, %r10
  .p2align 5
Lkeccak_permute8_zen_round:
  vpxorq %zmm5, %zmm0, %zmm28
  vpxorq %zmm7, %zmm2, %zmm27
  vpxorq %zmm9, %zmm4, %zmm26
  vpxorq %zmm14, %zmm26, %zmm26
  vpxorq %zmm12, %zmm27, %zmm27
  vpternlogq $150, %zmm24, %zmm19, %zmm26
  vpxorq %zmm6, %zmm1, %zmm25
  vprolq $1, %zmm26, %zmm31
  vpxorq %zmm11, %zmm25, %zmm25
  vpxorq %zmm8, %zmm3, %zmm30
  vpxorq %zmm13, %zmm30, %zmm29
  vpternlogq $150, %zmm21, %zmm16, %zmm25
  vprolq $1, %zmm25, %zmm30
  vpxorq %zmm26, %zmm30, %zmm30
  vpxorq %zmm10, %zmm28, %zmm28
  vpternlogq $150, (%rax,%r10,1){1to8}, %zmm30, %zmm0
  vpternlogq $150, %zmm22, %zmm17, %zmm27
  vpxorq %zmm27, %zmm31, %zmm26
  vprolq $1, %zmm27, %zmm27
  vpternlogq $150, %zmm20, %zmm15, %zmm28
  vpternlogq $150, (%rax,%r10,1){1to8}, %zmm28, %zmm27
  vprolq $1, %zmm28, %zmm28
  vpternlogq $150, %zmm23, %zmm18, %zmm29
  vpternlogq $150, 8(%rax,%r10,1){1to8}, %zmm29, %zmm28
  vpxorq %zmm27, %zmm6, %zmm6
  vprolq $1, %zmm29, %zmm29
  vpxorq %zmm25, %zmm29, %zmm29
  vpxorq %zmm28, %zmm24, %zmm24
  vprolq $44, %zmm6, %zmm25
  vpxorq %zmm28, %zmm19, %zmm19
  vpxorq %zmm26, %zmm18, %zmm31
  vprolq $14, %zmm24, %zmm18
  vpxorq %zmm29, %zmm12, %zmm24
  vmovdqa64 %zmm25, %zmm12
  vprolq $43, %zmm24, %zmm24
  vpxorq %zmm28, %zmm4, %zmm4
  vprolq $21, %zmm31, %zmm6
  vpternlogq $210, %zmm6, %zmm24, %zmm12
  vpxorq %zmm28, %zmm14, %zmm14
  vpxorq %zmm28, %zmm9, %zmm28
  vpxorq %zmm30, %zmm10, %zmm31
  vpxorq %zmm29, %zmm22, %zmm9
  vprolq $3, %zmm31, %zmm10
  vpxorq %zmm30, %zmm20, %zmm20
  vpxorq %zmm26, %zmm3, %zmm31
  vprolq $20, %zmm28, %zmm3
  vmovdqa64 %zmm24, %zmm22
  vprolq $18, %zmm20, %zmm20
  vpxorq %zmm27, %zmm16, %zmm28
  vprolq $28, %zmm31, %zmm16
  vpxorq %zmm26, %zmm23, %zmm31
  vpxorq %zmm27, %zmm1, %zmm1
  vpternlogq $210, %zmm18, %zmm6, %zmm24
  vpternlogq $210, %zmm0, %zmm18, %zmm6
  vprolq $61, %zmm9, %zmm9
  vpternlogq $210, %zmm25, %zmm0, %zmm18
  vpternlogq $210, %zmm22, %zmm25, %zmm0
  vprolq $45, %zmm28, %zmm25
  vprolq $1, %zmm1, %zmm28
  vpxorq %zmm29, %zmm7, %zmm7
  vmovdqa64 %zmm25, %zmm22
  vpxorq %zmm30, %zmm15, %zmm15
  vprolq $41, %zmm15, %zmm15
  vpxorq %zmm26, %zmm13, %zmm1
  vpshufb Lkeccak_zen_bytes1(%rip), %zmm19, %zmm13
  vpternlogq $210, %zmm16, %zmm9, %zmm22
  vprolq $25, %zmm1, %zmm1
  vpxorq %zmm29, %zmm17, %zmm17
  vprolq $6, %zmm7, %zmm19
  vprolq $27, %zmm4, %zmm23
  vprolq $15, %zmm17, %zmm4
  vpxorq %zmm26, %zmm8, %zmm8
  vmovdqa64 %zmm9, %zmm7
  vpxorq %zmm27, %zmm11, %zmm11
  vprolq $10, %zmm11, %zmm26
  vpternlogq $210, %zmm3, %zmm16, %zmm9
  vpternlogq $210, %zmm10, %zmm3, %zmm16
  vpternlogq $210, %zmm25, %zmm10, %zmm3
  vpternlogq $210, %zmm7, %zmm25, %zmm10
  vmovdqa64 %zmm26, %zmm17
  vpxorq %zmm30, %zmm5, %zmm5
  vprolq $36, %zmm5, %zmm5
  vpshufb Lkeccak_zen_bytes7(%rip), %zmm31, %zmm11
  vmovdqa64 %zmm19, %zmm31
  vpxorq %zmm27, %zmm21, %zmm27
  vprolq $55, %zmm8, %zmm21
  vmovdqa64 %zmm28, %zmm7
  vpxorq %zmm29, %zmm2, %zmm2
  vpternlogq $210, %zmm1, %zmm19, %zmm7
  vpternlogq $210, %zmm13, %zmm1, %zmm19
  vpternlogq $210, %zmm20, %zmm13, %zmm1
  vpternlogq $210, %zmm28, %zmm20, %zmm13
  vprolq $39, %zmm14, %zmm8
  vprolq $62, %zmm2, %zmm14
  vpternlogq $210, %zmm11, %zmm4, %zmm17
  vpternlogq $210, %zmm31, %zmm28, %zmm20
  vmovdqa64 %zmm4, %zmm28
  vpternlogq $210, %zmm23, %zmm11, %zmm4
  vpternlogq $210, %zmm5, %zmm23, %zmm11
  vpternlogq $210, %zmm26, %zmm5, %zmm23
  vpternlogq $210, %zmm28, %zmm26, %zmm5
  vprolq $2, %zmm27, %zmm30
  vmovdqa64 %zmm30, %zmm2
  vpxorq %zmm9, %zmm18, %zmm27
  vpternlogq $210, %zmm21, %zmm14, %zmm2
  vmovdqa64 %zmm14, %zmm26
  vpternlogq $210, %zmm8, %zmm21, %zmm14
  vpternlogq $210, %zmm15, %zmm8, %zmm21
  vpxorq %zmm3, %zmm12, %zmm31
  vpternlogq $210, %zmm30, %zmm15, %zmm8
  vpxorq %zmm16, %zmm0, %zmm28
  vpxorq %zmm19, %zmm31, %zmm25
  vpternlogq $150, %zmm21, %zmm5, %zmm25
  vprolq $1, %zmm25, %zmm29
  vpternlogq $210, %zmm26, %zmm30, %zmm15
  vpxorq %zmm20, %zmm27, %zmm31
  vpxorq %zmm10, %zmm24, %zmm26
  vpternlogq $150, %zmm2, %zmm11, %zmm31
  vpxorq %zmm31, %zmm29, %zmm30
  vpxorq %zmm1, %zmm26, %zmm29
  vpternlogq $150, %zmm8, %zmm17, %zmm29
  vprolq $1, %zmm29, %zmm27
  vprolq $1, %zmm31, %zmm26
  vpxorq %zmm22, %zmm6, %zmm31
  vpxorq %zmm29, %zmm26, %zmm26
  vpxorq %zmm13, %zmm31, %zmm29
  vpxorq %zmm7, %zmm28, %zmm31
  vpternlogq $150, %zmm15, %zmm4, %zmm29
  vpternlogq $150, %zmm14, %zmm23, %zmm31
  vprolq $1, %zmm31, %zmm28
  vpternlogq $150, 16(%rax,%r10,1){1to8}, %zmm31, %zmm27
  vprolq $1, %zmm29, %zmm31
  vpternlogq $150, 24(%rax,%r10,1){1to8}, %zmm29, %zmm28
  vpxorq %zmm25, %zmm31, %zmm29
  vpxorq %zmm27, %zmm3, %zmm25
  vpxorq %zmm29, %zmm1, %zmm31
  vpternlogq $150, 16(%rax,%r10,1){1to8}, %zmm30, %zmm0
  vpxorq %zmm26, %zmm4, %zmm3
  vpxorq %zmm28, %zmm2, %zmm4
  vprolq $43, %zmm31, %zmm2
  vprolq $21, %zmm3, %zmm3
  vprolq $44, %zmm25, %zmm25
  vmovdqa64 %zmm25, %zmm1
  vpternlogq $210, %zmm3, %zmm2, %zmm1
  vprolq $14, %zmm4, %zmm4
  vmovdqa64 %zmm2, %zmm31
  vpxorq %zmm30, %zmm14, %zmm14
  vpxorq %zmm30, %zmm7, %zmm7
  vpternlogq $210, %zmm4, %zmm3, %zmm2
  vpternlogq $210, %zmm0, %zmm4, %zmm3
  vpternlogq $210, %zmm25, %zmm0, %zmm4
  vpxorq %zmm26, %zmm6, %zmm6
  vpternlogq $210, %zmm31, %zmm25, %zmm0
  vpxorq %zmm27, %zmm5, %zmm25
  vprolq $28, %zmm6, %zmm5
  vprolq $45, %zmm25, %zmm31
  vpxorq %zmm28, %zmm9, %zmm6
  vprolq $20, %zmm6, %zmm6
  vpxorq %zmm29, %zmm8, %zmm9
  vprolq $61, %zmm9, %zmm9
  vpxorq %zmm27, %zmm12, %zmm8
  vprolq $3, %zmm7, %zmm7
  vpxorq %zmm29, %zmm17, %zmm17
  vpxorq %zmm30, %zmm16, %zmm16
  vpxorq %zmm26, %zmm13, %zmm12
  vpxorq %zmm28, %zmm11, %zmm13
  vpxorq %zmm29, %zmm10, %zmm25
  vprolq $6, %zmm25, %zmm11
  vpxorq %zmm26, %zmm15, %zmm10
  vprolq $25, %zmm12, %zmm12
  vmovdqa64 %zmm9, %zmm25
  vpxorq %zmm30, %zmm23, %zmm30
  vprolq $1, %zmm8, %zmm23
  vpxorq %zmm27, %zmm19, %zmm19
  vpxorq %zmm27, %zmm21, %zmm21
  vmovdqa64 %zmm31, %zmm8
  vpshufb Lkeccak_zen_bytes1(%rip), %zmm13, %zmm13
  vprolq $18, %zmm14, %zmm14
  vpternlogq $210, %zmm5, %zmm9, %zmm8
  vpternlogq $210, %zmm6, %zmm5, %zmm9
  vpternlogq $210, %zmm7, %zmm6, %zmm5
  vpternlogq $210, %zmm31, %zmm7, %zmm6
  vpxorq %zmm28, %zmm18, %zmm27
  vprolq $15, %zmm17, %zmm18
  vprolq $27, %zmm27, %zmm15
  vpxorq %zmm29, %zmm24, %zmm24
  vprolq $36, %zmm16, %zmm16
  vprolq $10, %zmm19, %zmm29
  vpxorq %zmm28, %zmm20, %zmm28
  vprolq $62, %zmm24, %zmm20
  vmovdqa64 %zmm29, %zmm17
  vpshufb Lkeccak_zen_bytes7(%rip), %zmm10, %zmm19
  vpternlogq $210, %zmm25, %zmm31, %zmm7
  vmovdqa64 %zmm18, %zmm25
  vprolq $2, %zmm21, %zmm27
  vpxorq %zmm26, %zmm22, %zmm21
  vprolq $39, %zmm28, %zmm22
  vmovdqa64 %zmm23, %zmm10
  vpternlogq $210, %zmm12, %zmm11, %zmm10
  vmovdqa64 %zmm11, %zmm28
  vpternlogq $210, %zmm13, %zmm12, %zmm11
  vpternlogq $210, %zmm14, %zmm13, %zmm12
  vpternlogq $210, %zmm23, %zmm14, %zmm13
  vpternlogq $210, %zmm28, %zmm23, %zmm14
  vmovdqa64 %zmm27, %zmm24
  vprolq $55, %zmm21, %zmm21
  vmovdqa64 %zmm20, %zmm31
  vpternlogq $210, %zmm21, %zmm20, %zmm24
  vpternlogq $210, %zmm19, %zmm18, %zmm17
  vpternlogq $210, %zmm15, %zmm19, %zmm18
  vpternlogq $210, %zmm16, %zmm15, %zmm19
  vprolq $41, %zmm30, %zmm23
  vpternlogq $210, %zmm29, %zmm16, %zmm15
  vpternlogq $210, %zmm25, %zmm29, %zmm16
  vpternlogq $210, %zmm22, %zmm21, %zmm20
  vpternlogq $210, %zmm23, %zmm22, %zmm21
  vpternlogq $210, %zmm27, %zmm23, %zmm22
  vpternlogq $210, %zmm31, %zmm27, %zmm23
  addq $32, %r10
  jne Lkeccak_permute8_zen_round
  vpxorq Lkeccak_zen_last(%rip){1to8}, %zmm0, %zmm0
  retq
FASTP_END keccak_permute8_zen

FASTP_TEXT fastpq_keccak_run8_zen
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0 and to slot 1, permutes slots 0 to 7,
 * writes 168 bytes of slot j to out + 896 j and advances out by step.
 * Bits 8 and 9 of count skip in0 and in1. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run8_zen
  vmovdqa64 832(%rdi), %zmm13
  movl $1, %r11d
  vmovdqa64 1344(%rdi), %zmm21
  vmovdqa64 960(%rdi), %zmm15
  vmovdqa64 1088(%rdi), %zmm17
  vmovdqa64 576(%rdi), %zmm9
  vmovdqa64 64(%rdi), %zmm1
  vmovdqa64 320(%rdi), %zmm5
  vmovdqa64 (%rdi), %zmm0
  vmovdqa64 1152(%rdi), %zmm18
  vmovdqa64 384(%rdi), %zmm6
  vmovdqa64 1024(%rdi), %zmm16
  vmovdqa64 128(%rdi), %zmm2
  vmovdqa64 448(%rdi), %zmm7
  movl $2, %eax
  vmovdqa64 512(%rdi), %zmm8
  vmovdqa64 768(%rdi), %zmm12
  vmovdqa64 256(%rdi), %zmm4
  vmovdqa64 640(%rdi), %zmm10
  vmovdqa64 192(%rdi), %zmm3
  vmovdqa64 704(%rdi), %zmm11
  vmovdqa64 896(%rdi), %zmm14
  kmovw %r11d, %k1
  vmovdqa64 1408(%rdi), %zmm22
  vmovdqa64 1216(%rdi), %zmm19
  kmovw %eax, %k2
  vmovdqa64 1472(%rdi), %zmm23
  vmovdqa64 1280(%rdi), %zmm20
  vmovdqa64 1536(%rdi), %zmm24
Lfastpq_keccak_run8_zen_block:
  testl $256, %r8d
  jne Lfastpq_keccak_run8_zen_no0
  vpxorq (%rdx){1to8}, %zmm0, %zmm0{%k1}
  vpxorq 8(%rdx){1to8}, %zmm1, %zmm1{%k1}
  vpxorq 16(%rdx){1to8}, %zmm2, %zmm2{%k1}
  vpxorq 24(%rdx){1to8}, %zmm3, %zmm3{%k1}
  vpxorq 32(%rdx){1to8}, %zmm4, %zmm4{%k1}
  vpxorq 40(%rdx){1to8}, %zmm5, %zmm5{%k1}
  vpxorq 48(%rdx){1to8}, %zmm6, %zmm6{%k1}
  vpxorq 56(%rdx){1to8}, %zmm7, %zmm7{%k1}
  vpxorq 64(%rdx){1to8}, %zmm8, %zmm8{%k1}
  vpxorq 72(%rdx){1to8}, %zmm9, %zmm9{%k1}
  vpxorq 80(%rdx){1to8}, %zmm10, %zmm10{%k1}
  vpxorq 88(%rdx){1to8}, %zmm11, %zmm11{%k1}
  vpxorq 96(%rdx){1to8}, %zmm12, %zmm12{%k1}
  vpxorq 104(%rdx){1to8}, %zmm13, %zmm13{%k1}
  vpxorq 112(%rdx){1to8}, %zmm14, %zmm14{%k1}
  vpxorq 120(%rdx){1to8}, %zmm15, %zmm15{%k1}
  vpxorq 128(%rdx){1to8}, %zmm16, %zmm16{%k1}
  addq $136, %rdx
Lfastpq_keccak_run8_zen_no0:
  testl $512, %r8d
  jne Lfastpq_keccak_run8_zen_no1
  vpxorq (%rcx){1to8}, %zmm0, %zmm0{%k2}
  vpxorq 8(%rcx){1to8}, %zmm1, %zmm1{%k2}
  vpxorq 16(%rcx){1to8}, %zmm2, %zmm2{%k2}
  vpxorq 24(%rcx){1to8}, %zmm3, %zmm3{%k2}
  vpxorq 32(%rcx){1to8}, %zmm4, %zmm4{%k2}
  vpxorq 40(%rcx){1to8}, %zmm5, %zmm5{%k2}
  vpxorq 48(%rcx){1to8}, %zmm6, %zmm6{%k2}
  vpxorq 56(%rcx){1to8}, %zmm7, %zmm7{%k2}
  vpxorq 64(%rcx){1to8}, %zmm8, %zmm8{%k2}
  vpxorq 72(%rcx){1to8}, %zmm9, %zmm9{%k2}
  vpxorq 80(%rcx){1to8}, %zmm10, %zmm10{%k2}
  vpxorq 88(%rcx){1to8}, %zmm11, %zmm11{%k2}
  vpxorq 96(%rcx){1to8}, %zmm12, %zmm12{%k2}
  vpxorq 104(%rcx){1to8}, %zmm13, %zmm13{%k2}
  vpxorq 112(%rcx){1to8}, %zmm14, %zmm14{%k2}
  vpxorq 120(%rcx){1to8}, %zmm15, %zmm15{%k2}
  vpxorq 128(%rcx){1to8}, %zmm16, %zmm16{%k2}
  addq $136, %rcx
Lfastpq_keccak_run8_zen_no1:
  callq keccak_permute8_zen
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm31
  vpunpckhqdq %zmm3, %zmm2, %zmm27
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm26
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm28
  vpunpcklqdq %zmm1, %zmm0, %zmm30
  vpunpcklqdq %zmm3, %zmm2, %zmm29
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm25
  vpermi2q %zmm29, %zmm30, %zmm28
  vpermi2q %zmm29, %zmm30, %zmm31
  vpunpckhqdq %zmm1, %zmm0, %zmm30
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm29
  vmovdqu64 %ymm31, 3584(%rsi)
  vpermi2q %zmm27, %zmm30, %zmm29
  vextracti64x4 $1, %zmm28, 1792(%rsi)
  vpermi2q %zmm27, %zmm30, %zmm25
  vpunpcklqdq %zmm5, %zmm4, %zmm27
  vpunpcklqdq %zmm7, %zmm6, %zmm30
  vextracti64x4 $1, %zmm25, 2688(%rsi)
  vpermi2q %zmm30, %zmm27, %zmm26
  vmovdqu64 %ymm29, 4480(%rsi)
  vmovdqu64 %ymm26, 3616(%rsi)
  vextracti64x4 $1, %zmm26, 5408(%rsi)
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm26
  vpermi2q %zmm30, %zmm27, %zmm26
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm30
  vmovdqu64 %ymm25, 896(%rsi)
  vpunpckhqdq %zmm7, %zmm6, %zmm25
  vpunpckhqdq %zmm5, %zmm4, %zmm27
  vpermi2q %zmm25, %zmm27, %zmm30
  vextracti64x4 $1, %zmm26, 1824(%rsi)
  vextracti64x4 $1, %zmm30, 2720(%rsi)
  vextracti64x4 $1, %zmm29, 6272(%rsi)
  vmovdqu64 %ymm30, 928(%rsi)
  vpunpckhqdq %zmm9, %zmm8, %zmm29
  vmovdqu64 %ymm28, (%rsi)
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm28
  vmovdqu64 %ymm26, 32(%rsi)
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm26
  vpermi2q %zmm25, %zmm27, %zmm28
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm27
  vpunpckhqdq %zmm11, %zmm10, %zmm25
  vmovdqu64 %ymm28, 4512(%rsi)
  vpunpcklqdq %zmm11, %zmm10, %zmm30
  vextracti64x4 $1, %zmm28, 6304(%rsi)
  vpunpcklqdq %zmm9, %zmm8, %zmm28
  vpermi2q %zmm30, %zmm28, %zmm26
  vpermi2q %zmm30, %zmm28, %zmm27
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm30
  vpermi2q %zmm25, %zmm29, %zmm30
  vextracti64x4 $1, %zmm27, 5440(%rsi)
  vextracti64x4 $1, %zmm30, 6336(%rsi)
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm28
  vpermi2q %zmm25, %zmm29, %zmm28
  vextracti64x4 $1, %zmm28, 2752(%rsi)
  vmovdqu64 %ymm30, 4544(%rsi)
  vpunpcklqdq %zmm15, %zmm14, %zmm29
  vpunpckhqdq %zmm15, %zmm14, %zmm25
  vmovdqu64 %ymm26, 64(%rsi)
  vmovdqu64 %ymm27, 3648(%rsi)
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm27
  vmovdqu64 %ymm28, 960(%rsi)
  vpunpcklqdq %zmm13, %zmm12, %zmm30
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm28
  vpermi2q %zmm29, %zmm30, %zmm28
  vpermi2q %zmm29, %zmm30, %zmm27
  vmovdqu64 %ymm27, 3680(%rsi)
  vextracti64x4 $1, %zmm28, 1888(%rsi)
  vpunpcklqdq %zmm19, %zmm18, %zmm29
  vmovdqu64 %ymm28, 96(%rsi)
  vextracti64x4 $1, %zmm27, 5472(%rsi)
  vextracti64x4 $1, %zmm31, 5376(%rsi)
  vpunpckhqdq %zmm13, %zmm12, %zmm30
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm31
  vpermi2q %zmm25, %zmm30, %zmm31
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm28
  vpermi2q %zmm25, %zmm30, %zmm28
  vmovdqu64 %ymm31, 992(%rsi)
  vextracti64x4 $1, %zmm31, 2784(%rsi)
  vpunpcklqdq %zmm17, %zmm16, %zmm25
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm27
  vpermi2q %zmm29, %zmm25, %zmm27
  vmovdqu64 %ymm28, 4576(%rsi)
  vextracti64x4 $1, %zmm27, 5504(%rsi)
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm31
  vmovdqu64 %ymm27, 3712(%rsi)
  vpermi2q %zmm29, %zmm25, %zmm31
  vextracti64x4 $1, %zmm31, 1920(%rsi)
  vpunpcklqdq %zmm20, %zmm19, %zmm25
  vextracti64x2 $1, %zmm25, 1944(%rsi)
  vmovdqu64 %ymm31, 128(%rsi)
  vmovdqa64 Lkeccak_zen_join0(%rip), %zmm29
  vextracti64x4 $1, %zmm28, 6368(%rsi)
  vpunpckhqdq %zmm17, %zmm16, %zmm30
  vpunpckhqdq %zmm19, %zmm18, %zmm31
  vpermi2q %zmm31, %zmm30, %zmm29
  vmovdqu64 %xmm25, 152(%rsi)
  vextracti64x4 $1, %zmm26, 1856(%rsi)
  vmovdqa64 Lkeccak_zen_join1(%rip), %zmm26
  vextracti64x4 $1, %zmm29, 2816(%rsi)
  vpermi2q %zmm31, %zmm30, %zmm26
  vmovdqu64 %ymm26, 4608(%rsi)
  vextracti64x4 $1, %zmm26, 6400(%rsi)
  vextracti64x2 $2, %zmm25, 3736(%rsi)
  vmovdqu64 %ymm29, 1024(%rsi)
  vpunpckhqdq %zmm20, %zmm19, %zmm28
  vmovdqu64 %xmm28, 1048(%rsi)
  vextracti64x2 $3, %zmm28, 6424(%rsi)
  vextracti64x2 $1, %zmm28, 2840(%rsi)
  vextracti64x2 $2, %zmm28, 4632(%rsi)
  vextracti64x2 $3, %zmm25, 5528(%rsi)
  addq %r9, %rsi
  decb %r8b
  jne Lfastpq_keccak_run8_zen_block
  vmovdqa64 %zmm5, 320(%rdi)
  vmovdqa64 %zmm12, 768(%rdi)
  vmovdqa64 %zmm22, 1408(%rdi)
  vmovdqa64 %zmm19, 1216(%rdi)
  vmovdqa64 %zmm1, 64(%rdi)
  vmovdqa64 %zmm15, 960(%rdi)
  vmovdqa64 %zmm8, 512(%rdi)
  vmovdqa64 %zmm0, (%rdi)
  vmovdqa64 %zmm6, 384(%rdi)
  vmovdqa64 %zmm11, 704(%rdi)
  vmovdqa64 %zmm16, 1024(%rdi)
  vmovdqa64 %zmm3, 192(%rdi)
  vmovdqa64 %zmm13, 832(%rdi)
  vmovdqa64 %zmm7, 448(%rdi)
  vmovdqa64 %zmm18, 1152(%rdi)
  vmovdqa64 %zmm9, 576(%rdi)
  vmovdqa64 %zmm14, 896(%rdi)
  vmovdqa64 %zmm21, 1344(%rdi)
  vmovdqa64 %zmm23, 1472(%rdi)
  vmovdqa64 %zmm2, 128(%rdi)
  vmovdqa64 %zmm4, 256(%rdi)
  vmovdqa64 %zmm24, 1536(%rdi)
  vmovdqa64 %zmm10, 640(%rdi)
  vmovdqa64 %zmm17, 1088(%rdi)
  vmovdqa64 %zmm20, 1280(%rdi)
  retq
FASTP_END fastpq_keccak_run8_zen

FASTP_TEXT keccak_permute4_zen
/* Permutes the 4 states in vector registers 0 to 24. */
  .p2align 6
FASTP_STATIC keccak_permute4_zen
  leaq Lkeccak_zen_late+384(%rip), %rax
  movq $-384, %r10
  .p2align 5
Lkeccak_permute4_zen_round:
  vpxorq %ymm8, %ymm3, %ymm28
  vpxorq %ymm9, %ymm4, %ymm31
  vpxorq %ymm5, %ymm0, %ymm25
  vpxorq %ymm7, %ymm2, %ymm26
  vpxorq %ymm14, %ymm31, %ymm29
  vpternlogq $150, %ymm24, %ymm19, %ymm29
  vpxorq %ymm6, %ymm1, %ymm27
  vpxorq %ymm13, %ymm28, %ymm31
  vpxorq %ymm10, %ymm25, %ymm28
  vpxorq %ymm12, %ymm26, %ymm30
  vpternlogq $150, %ymm22, %ymm17, %ymm30
  vprolq $1, %ymm29, %ymm26
  vpxorq %ymm11, %ymm27, %ymm25
  vpternlogq $150, %ymm23, %ymm18, %ymm31
  vpternlogq $150, %ymm20, %ymm15, %ymm28
  vpxorq %ymm30, %ymm26, %ymm26
  vprolq $1, %ymm30, %ymm27
  vpternlogq $150, (%rax,%r10,1){1to4}, %ymm28, %ymm27
  vprolq $1, %ymm28, %ymm28
  vpternlogq $150, %ymm21, %ymm16, %ymm25
  vprolq $1, %ymm25, %ymm30
  vpxorq %ymm29, %ymm30, %ymm30
  vpxorq %ymm30, %ymm10, %ymm10
  vprolq $3, %ymm10, %ymm10
  vpternlogq $150, (%rax,%r10,1){1to4}, %ymm30, %ymm0
  vpternlogq $150, 8(%rax,%r10,1){1to4}, %ymm31, %ymm28
  vprolq $1, %ymm31, %ymm31
  vpxorq %ymm28, %ymm19, %ymm19
  vpxorq %ymm25, %ymm31, %ymm29
  vpxorq %ymm28, %ymm24, %ymm25
  vpxorq %ymm27, %ymm6, %ymm31
  vpxorq %ymm29, %ymm12, %ymm12
  vprolq $43, %ymm12, %ymm24
  vpxorq %ymm26, %ymm18, %ymm18
  vprolq $21, %ymm18, %ymm6
  vprolq $14, %ymm25, %ymm18
  vprolq $44, %ymm31, %ymm25
  vmovdqa64 %ymm24, %ymm31
  vmovdqa64 %ymm25, %ymm12
  vpternlogq $210, %ymm6, %ymm24, %ymm12
  vpternlogq $210, %ymm18, %ymm6, %ymm24
  vpxorq %ymm29, %ymm22, %ymm22
  vpxorq %ymm28, %ymm9, %ymm9
  vpternlogq $210, %ymm0, %ymm18, %ymm6
  vpternlogq $210, %ymm25, %ymm0, %ymm18
  vpternlogq $210, %ymm31, %ymm25, %ymm0
  vpxorq %ymm27, %ymm16, %ymm31
  vpxorq %ymm26, %ymm3, %ymm16
  vprolq $20, %ymm9, %ymm3
  vprolq $45, %ymm31, %ymm25
  vprolq $61, %ymm22, %ymm9
  vmovdqa64 %ymm9, %ymm31
  vprolq $28, %ymm16, %ymm16
  vmovdqa64 %ymm25, %ymm22
  vpternlogq $210, %ymm16, %ymm9, %ymm22
  vpternlogq $210, %ymm3, %ymm16, %ymm9
  vpternlogq $210, %ymm10, %ymm3, %ymm16
  vpternlogq $210, %ymm25, %ymm10, %ymm3
  vpternlogq $210, %ymm31, %ymm25, %ymm10
  vpxorq %ymm26, %ymm13, %ymm31
  vpxorq %ymm27, %ymm1, %ymm25
  vprolq $25, %ymm31, %ymm1
  vpxorq %ymm29, %ymm7, %ymm7
  vpxorq %ymm30, %ymm20, %ymm20
  vpxorq %ymm26, %ymm23, %ymm31
  vpshufb Lkeccak_zen_bytes1(%rip), %ymm19, %ymm13
  vprolq $6, %ymm7, %ymm19
  vprolq $18, %ymm20, %ymm20
  vprolq $1, %ymm25, %ymm25
  vpxorq %ymm30, %ymm5, %ymm7
  vprolq $36, %ymm7, %ymm5
  vpxorq %ymm28, %ymm4, %ymm23
  vpxorq %ymm29, %ymm17, %ymm4
  vpxorq %ymm30, %ymm15, %ymm7
  vpxorq %ymm27, %ymm11, %ymm11
  vprolq $10, %ymm11, %ymm30
  vprolq $27, %ymm23, %ymm23
  vpshufb Lkeccak_zen_bytes7(%rip), %ymm31, %ymm11
  vmovdqa64 %ymm30, %ymm17
  vprolq $15, %ymm4, %ymm4
  vpxorq %ymm27, %ymm21, %ymm27
  vprolq $2, %ymm27, %ymm27
  vmovdqa64 %ymm19, %ymm31
  vpxorq %ymm29, %ymm2, %ymm29
  vmovdqa64 %ymm27, %ymm2
  vpxorq %ymm26, %ymm8, %ymm26
  vpxorq %ymm28, %ymm14, %ymm28
  vprolq $41, %ymm7, %ymm15
  vmovdqa64 %ymm25, %ymm7
  vprolq $39, %ymm28, %ymm8
  vprolq $62, %ymm29, %ymm14
  vpternlogq $210, %ymm1, %ymm19, %ymm7
  vprolq $55, %ymm26, %ymm21
  vpternlogq $210, %ymm13, %ymm1, %ymm19
  vpternlogq $210, %ymm20, %ymm13, %ymm1
  vpternlogq $210, %ymm25, %ymm20, %ymm13
  vpternlogq $210, %ymm31, %ymm25, %ymm20
  vpxorq %ymm10, %ymm24, %ymm29
  vpxorq %ymm22, %ymm6, %ymm31
  vpternlogq $210, %ymm11, %ymm4, %ymm17
  vmovdqa64 %ymm4, %ymm25
  vpternlogq $210, %ymm23, %ymm11, %ymm4
  vpternlogq $210, %ymm5, %ymm23, %ymm11
  vpternlogq $210, %ymm30, %ymm5, %ymm23
  vpternlogq $210, %ymm21, %ymm14, %ymm2
  vmovdqa64 %ymm14, %ymm28
  vpternlogq $210, %ymm8, %ymm21, %ymm14
  vpxorq %ymm9, %ymm18, %ymm26
  vpternlogq $210, %ymm15, %ymm8, %ymm21
  vpternlogq $210, %ymm27, %ymm15, %ymm8
  vpternlogq $210, %ymm25, %ymm30, %ymm5
  vpxorq %ymm3, %ymm12, %ymm30
  vpternlogq $210, %ymm28, %ymm27, %ymm15
  vpxorq %ymm16, %ymm0, %ymm28
  vpxorq %ymm1, %ymm29, %ymm29
  vpxorq %ymm13, %ymm31, %ymm31
  vpxorq %ymm20, %ymm26, %ymm26
  vpxorq %ymm19, %ymm30, %ymm25
  vpternlogq $150, %ymm8, %ymm17, %ymm29
  vpxorq %ymm7, %ymm28, %ymm28
  vpternlogq $150, %ymm21, %ymm5, %ymm25
  vpternlogq $150, %ymm14, %ymm23, %ymm28
  vprolq $1, %ymm29, %ymm27
  vpternlogq $150, %ymm15, %ymm4, %ymm31
  vpternlogq $150, %ymm2, %ymm11, %ymm26
  vprolq $1, %ymm25, %ymm30
  vpxorq %ymm26, %ymm30, %ymm30
  vprolq $1, %ymm26, %ymm26
  vpxorq %ymm30, %ymm7, %ymm7
  vpternlogq $150, 16(%rax,%r10,1){1to4}, %ymm28, %ymm27
  vpxorq %ymm29, %ymm26, %ymm26
  vprolq $1, %ymm31, %ymm29
  vpxorq %ymm25, %ymm29, %ymm29
  vpxorq %ymm29, %ymm1, %ymm1
  vprolq $3, %ymm7, %ymm7
  vpxorq %ymm27, %ymm3, %ymm25
  vprolq $1, %ymm28, %ymm28
  vpternlogq $150, 24(%rax,%r10,1){1to4}, %ymm31, %ymm28
  vprolq $44, %ymm25, %ymm25
  vpxorq %ymm28, %ymm9, %ymm9
  vpxorq %ymm26, %ymm4, %ymm3
  vpxorq %ymm28, %ymm2, %ymm2
  vprolq $14, %ymm2, %ymm4
  vprolq $43, %ymm1, %ymm2
  vmovdqa64 %ymm2, %ymm31
  vmovdqa64 %ymm25, %ymm1
  vprolq $21, %ymm3, %ymm3
  vpternlogq $210, %ymm3, %ymm2, %ymm1
  vpternlogq $150, 16(%rax,%r10,1){1to4}, %ymm30, %ymm0
  vpternlogq $210, %ymm4, %ymm3, %ymm2
  vpternlogq $210, %ymm0, %ymm4, %ymm3
  vpxorq %ymm26, %ymm6, %ymm6
  vpxorq %ymm30, %ymm16, %ymm16
  vpternlogq $210, %ymm25, %ymm0, %ymm4
  vpternlogq $210, %ymm31, %ymm25, %ymm0
  vpxorq %ymm27, %ymm5, %ymm25
  vpxorq %ymm30, %ymm14, %ymm14
  vpxorq %ymm28, %ymm11, %ymm11
  vprolq $28, %ymm6, %ymm5
  vprolq $20, %ymm9, %ymm6
  vpxorq %ymm29, %ymm8, %ymm31
  vprolq $36, %ymm16, %ymm16
  vprolq $61, %ymm31, %ymm9
  vprolq $45, %ymm25, %ymm25
  vmovdqa64 %ymm25, %ymm8
  vpxorq %ymm27, %ymm12, %ymm12
  vprolq $18, %ymm14, %ymm14
  vpternlogq $210, %ymm5, %ymm9, %ymm8
  vmovdqa64 %ymm9, %ymm31
  vpternlogq $210, %ymm6, %ymm5, %ymm9
  vpternlogq $210, %ymm7, %ymm6, %ymm5
  vpternlogq $210, %ymm25, %ymm7, %ymm6
  vpternlogq $210, %ymm31, %ymm25, %ymm7
  vpxorq %ymm26, %ymm13, %ymm31
  vprolq $1, %ymm12, %ymm25
  vprolq $25, %ymm31, %ymm12
  vpxorq %ymm29, %ymm10, %ymm31
  vmovdqa64 %ymm25, %ymm10
  vpshufb Lkeccak_zen_bytes1(%rip), %ymm11, %ymm13
  vprolq $6, %ymm31, %ymm11
  vpxorq %ymm29, %ymm17, %ymm31
  vpxorq %ymm27, %ymm19, %ymm17
  vpxorq %ymm28, %ymm18, %ymm18
  vpxorq %ymm26, %ymm15, %ymm19
  vpshufb Lkeccak_zen_bytes7(%rip), %ymm19, %ymm19
  vprolq $27, %ymm18, %ymm15
  vprolq $15, %ymm31, %ymm18
  vpxorq %ymm29, %ymm24, %ymm29
  vpxorq %ymm26, %ymm22, %ymm22
  vpxorq %ymm30, %ymm23, %ymm31
  vpxorq %ymm28, %ymm20, %ymm26
  vmovdqa64 %ymm18, %ymm28
  vprolq $10, %ymm17, %ymm30
  vmovdqa64 %ymm11, %ymm23
  vpxorq %ymm27, %ymm21, %ymm17
  vprolq $55, %ymm22, %ymm21
  vprolq $2, %ymm17, %ymm27
  vprolq $62, %ymm29, %ymm20
  vmovdqa64 %ymm27, %ymm24
  vmovdqa64 %ymm30, %ymm17
  vprolq $39, %ymm26, %ymm22
  vpternlogq $210, %ymm12, %ymm11, %ymm10
  vpternlogq $210, %ymm13, %ymm12, %ymm11
  vpternlogq $210, %ymm14, %ymm13, %ymm12
  vpternlogq $210, %ymm25, %ymm14, %ymm13
  vpternlogq $210, %ymm23, %ymm25, %ymm14
  vpternlogq $210, %ymm19, %ymm18, %ymm17
  vpternlogq $210, %ymm21, %ymm20, %ymm24
  vprolq $41, %ymm31, %ymm23
  vmovdqa64 %ymm20, %ymm26
  vpternlogq $210, %ymm22, %ymm21, %ymm20
  vpternlogq $210, %ymm15, %ymm19, %ymm18
  vpternlogq $210, %ymm16, %ymm15, %ymm19
  vpternlogq $210, %ymm23, %ymm22, %ymm21
  vpternlogq $210, %ymm27, %ymm23, %ymm22
  vpternlogq $210, %ymm26, %ymm27, %ymm23
  vpternlogq $210, %ymm30, %ymm16, %ymm15
  vpternlogq $210, %ymm28, %ymm30, %ymm16
  addq $32, %r10
  jne Lkeccak_permute4_zen_round
  vpxorq Lkeccak_zen_last(%rip){1to4}, %ymm0, %ymm0
  retq
FASTP_END keccak_permute4_zen

FASTP_TEXT fastpq_keccak_run4_zen
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0 and to slot 1, permutes slots 0 to 3,
 * writes 168 bytes of slot j to out + 896 j and advances out by step.
 * Bits 8 and 9 of count skip in0 and in1. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run4_zen
  vmovdqa64 1024(%rdi), %ymm16
  vmovdqa64 192(%rdi), %ymm3
  movl $1, %r10d
  vmovdqa64 768(%rdi), %ymm12
  vmovdqa64 1472(%rdi), %ymm23
  vmovdqa64 576(%rdi), %ymm9
  vmovdqa64 640(%rdi), %ymm10
  vmovdqa64 832(%rdi), %ymm13
  vmovdqa64 1536(%rdi), %ymm24
  kmovw %r10d, %k1
  vmovdqa64 512(%rdi), %ymm8
  vmovdqa64 1216(%rdi), %ymm19
  vmovdqa64 1152(%rdi), %ymm18
  vmovdqa64 1344(%rdi), %ymm21
  vmovdqa64 320(%rdi), %ymm5
  vmovdqa64 960(%rdi), %ymm15
  movl $2, %r11d
  vmovdqa64 384(%rdi), %ymm6
  vmovdqa64 1408(%rdi), %ymm22
  vmovdqa64 1280(%rdi), %ymm20
  vmovdqa64 1088(%rdi), %ymm17
  vmovdqa64 256(%rdi), %ymm4
  vmovdqa64 704(%rdi), %ymm11
  vmovdqa64 128(%rdi), %ymm2
  vmovdqa64 64(%rdi), %ymm1
  vmovdqa64 (%rdi), %ymm0
  vmovdqa64 896(%rdi), %ymm14
  vmovdqa64 448(%rdi), %ymm7
  kmovw %r11d, %k2
Lfastpq_keccak_run4_zen_block:
  testl $256, %r8d
  jne Lfastpq_keccak_run4_zen_no0
  vpxorq (%rdx){1to4}, %ymm0, %ymm0{%k1}
  vpxorq 8(%rdx){1to4}, %ymm1, %ymm1{%k1}
  vpxorq 16(%rdx){1to4}, %ymm2, %ymm2{%k1}
  vpxorq 24(%rdx){1to4}, %ymm3, %ymm3{%k1}
  vpxorq 32(%rdx){1to4}, %ymm4, %ymm4{%k1}
  vpxorq 40(%rdx){1to4}, %ymm5, %ymm5{%k1}
  vpxorq 48(%rdx){1to4}, %ymm6, %ymm6{%k1}
  vpxorq 56(%rdx){1to4}, %ymm7, %ymm7{%k1}
  vpxorq 64(%rdx){1to4}, %ymm8, %ymm8{%k1}
  vpxorq 72(%rdx){1to4}, %ymm9, %ymm9{%k1}
  vpxorq 80(%rdx){1to4}, %ymm10, %ymm10{%k1}
  vpxorq 88(%rdx){1to4}, %ymm11, %ymm11{%k1}
  vpxorq 96(%rdx){1to4}, %ymm12, %ymm12{%k1}
  vpxorq 104(%rdx){1to4}, %ymm13, %ymm13{%k1}
  vpxorq 112(%rdx){1to4}, %ymm14, %ymm14{%k1}
  vpxorq 120(%rdx){1to4}, %ymm15, %ymm15{%k1}
  vpxorq 128(%rdx){1to4}, %ymm16, %ymm16{%k1}
  addq $136, %rdx
Lfastpq_keccak_run4_zen_no0:
  testl $512, %r8d
  jne Lfastpq_keccak_run4_zen_no1
  vpxorq (%rcx){1to4}, %ymm0, %ymm0{%k2}
  vpxorq 8(%rcx){1to4}, %ymm1, %ymm1{%k2}
  vpxorq 16(%rcx){1to4}, %ymm2, %ymm2{%k2}
  vpxorq 24(%rcx){1to4}, %ymm3, %ymm3{%k2}
  vpxorq 32(%rcx){1to4}, %ymm4, %ymm4{%k2}
  vpxorq 40(%rcx){1to4}, %ymm5, %ymm5{%k2}
  vpxorq 48(%rcx){1to4}, %ymm6, %ymm6{%k2}
  vpxorq 56(%rcx){1to4}, %ymm7, %ymm7{%k2}
  vpxorq 64(%rcx){1to4}, %ymm8, %ymm8{%k2}
  vpxorq 72(%rcx){1to4}, %ymm9, %ymm9{%k2}
  vpxorq 80(%rcx){1to4}, %ymm10, %ymm10{%k2}
  vpxorq 88(%rcx){1to4}, %ymm11, %ymm11{%k2}
  vpxorq 96(%rcx){1to4}, %ymm12, %ymm12{%k2}
  vpxorq 104(%rcx){1to4}, %ymm13, %ymm13{%k2}
  vpxorq 112(%rcx){1to4}, %ymm14, %ymm14{%k2}
  vpxorq 120(%rcx){1to4}, %ymm15, %ymm15{%k2}
  vpxorq 128(%rcx){1to4}, %ymm16, %ymm16{%k2}
  addq $136, %rcx
Lfastpq_keccak_run4_zen_no1:
  callq keccak_permute4_zen
  vpunpcklqdq %ymm3, %ymm2, %ymm29
  vpunpckhqdq %ymm5, %ymm4, %ymm31
  vextracti64x2 $1, %ymm29, 1808(%rsi)
  vpunpckhqdq %ymm3, %ymm2, %ymm26
  vmovdqu64 %xmm29, 16(%rsi)
  vpunpcklqdq %ymm5, %ymm4, %ymm29
  vmovdqu64 %xmm26, 912(%rsi)
  vpunpckhqdq %ymm1, %ymm0, %ymm28
  vextracti64x2 $1, %ymm26, 2704(%rsi)
  vmovdqu64 %xmm28, 896(%rsi)
  vextracti64x2 $1, %ymm31, 2720(%rsi)
  vpunpcklqdq %ymm1, %ymm0, %ymm26
  vextracti64x2 $1, %ymm26, 1792(%rsi)
  vpunpcklqdq %ymm11, %ymm10, %ymm25
  vpunpckhqdq %ymm7, %ymm6, %ymm30
  vmovdqu64 %xmm31, 928(%rsi)
  vpunpckhqdq %ymm13, %ymm12, %ymm27
  vmovdqu64 %xmm30, 944(%rsi)
  vextracti64x2 $1, %ymm29, 1824(%rsi)
  vextracti64x2 $1, %ymm28, 2688(%rsi)
  vmovdqu64 %xmm29, 32(%rsi)
  vpunpckhqdq %ymm11, %ymm10, %ymm28
  vmovdqu64 %xmm28, 976(%rsi)
  vmovdqu64 %xmm27, 992(%rsi)
  vmovdqu64 %xmm25, 80(%rsi)
  vextracti64x2 $1, %ymm30, 2736(%rsi)
  vpunpcklqdq %ymm7, %ymm6, %ymm31
  vmovdqu64 %xmm31, 48(%rsi)
  vmovdqu64 %xmm26, (%rsi)
  vpunpckhqdq %ymm9, %ymm8, %ymm30
  vpunpcklqdq %ymm9, %ymm8, %ymm26
  vmovdqu64 %xmm26, 64(%rsi)
  vmovdqu64 %xmm30, 960(%rsi)
  vextracti64x2 $1, %ymm31, 1840(%rsi)
  vpunpcklqdq %ymm13, %ymm12, %ymm31
  vextracti64x2 $1, %ymm28, 2768(%rsi)
  vextracti64x2 $1, %ymm30, 2752(%rsi)
  vpunpckhqdq %ymm17, %ymm16, %ymm29
  vpunpcklqdq %ymm15, %ymm14, %ymm28
  vpunpckhqdq %ymm19, %ymm18, %ymm30
  vextracti64x2 $1, %ymm25, 1872(%rsi)
  vmovdqu64 %xmm28, 112(%rsi)
  vpunpcklqdq %ymm19, %ymm18, %ymm25
  vextracti64x2 $1, %ymm31, 1888(%rsi)
  vmovdqu64 %xmm31, 96(%rsi)
  vextracti64x2 $1, %ymm28, 1904(%rsi)
  vextracti64x2 $1, %ymm30, 2832(%rsi)
  vextracti64x2 $1, %ymm29, 2816(%rsi)
  vextracti64x2 $1, %ymm27, 2784(%rsi)
  vmovdqu64 %xmm29, 1024(%rsi)
  vpunpcklqdq %ymm17, %ymm16, %ymm29
  vmovdqu64 %xmm29, 128(%rsi)
  vmovdqu64 %xmm30, 1040(%rsi)
  vpunpckhqdq %ymm15, %ymm14, %ymm30
  vpunpcklqdq %ymm20, %ymm19, %ymm28
  vmovdqu64 %xmm30, 1008(%rsi)
  vpunpckhqdq %ymm20, %ymm19, %ymm27
  vmovdqu64 %xmm25, 144(%rsi)
  vextracti64x2 $1, %ymm25, 1936(%rsi)
  vextracti64x2 $1, %ymm28, 1944(%rsi)
  vextracti64x2 $1, %ymm26, 1856(%rsi)
  vmovdqu64 %xmm28, 152(%rsi)
  vextracti64x2 $1, %ymm29, 1920(%rsi)
  vmovdqu64 %xmm27, 1048(%rsi)
  vextracti64x2 $1, %ymm30, 2800(%rsi)
  vextracti64x2 $1, %ymm27, 2840(%rsi)
  addq %r9, %rsi
  decb %r8b
  jne Lfastpq_keccak_run4_zen_block
  vmovdqa64 %ymm0, (%rdi)
  vmovdqa64 %ymm14, 896(%rdi)
  vmovdqa64 %ymm7, 448(%rdi)
  vmovdqa64 %ymm8, 512(%rdi)
  vmovdqa64 %ymm1, 64(%rdi)
  vmovdqa64 %ymm10, 640(%rdi)
  vmovdqa64 %ymm9, 576(%rdi)
  vmovdqa64 %ymm17, 1088(%rdi)
  vmovdqa64 %ymm6, 384(%rdi)
  vmovdqa64 %ymm18, 1152(%rdi)
  vmovdqa64 %ymm11, 704(%rdi)
  vmovdqa64 %ymm20, 1280(%rdi)
  vmovdqa64 %ymm13, 832(%rdi)
  vmovdqa64 %ymm22, 1408(%rdi)
  vmovdqa64 %ymm16, 1024(%rdi)
  vmovdqa64 %ymm21, 1344(%rdi)
  vmovdqa64 %ymm5, 320(%rdi)
  vmovdqa64 %ymm15, 960(%rdi)
  vmovdqa64 %ymm19, 1216(%rdi)
  vmovdqa64 %ymm3, 192(%rdi)
  vmovdqa64 %ymm24, 1536(%rdi)
  vmovdqa64 %ymm4, 256(%rdi)
  vmovdqa64 %ymm2, 128(%rdi)
  vmovdqa64 %ymm23, 1472(%rdi)
  vmovdqa64 %ymm12, 768(%rdi)
  retq
FASTP_END fastpq_keccak_run4_zen

FASTP_TEXT fastpq_keccak_run1_zen
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0, permutes it,
 * writes 168 bytes of slot j to out + 896 j and advances out by step. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run1_zen
  vmovq (%rdi), %xmm0
  vmovq 64(%rdi), %xmm1
  vmovq 128(%rdi), %xmm2
  vmovq 192(%rdi), %xmm3
  vmovq 256(%rdi), %xmm4
  vmovq 320(%rdi), %xmm5
  vmovq 384(%rdi), %xmm6
  vmovq 448(%rdi), %xmm7
  vmovq 512(%rdi), %xmm8
  vmovq 576(%rdi), %xmm9
  vmovq 640(%rdi), %xmm10
  vmovq 704(%rdi), %xmm11
  vmovq 768(%rdi), %xmm12
  vmovq 832(%rdi), %xmm13
  vmovq 896(%rdi), %xmm14
  vmovq 960(%rdi), %xmm15
  vmovq 1024(%rdi), %xmm16
  vmovq 1088(%rdi), %xmm17
  vmovq 1152(%rdi), %xmm18
  vmovq 1216(%rdi), %xmm19
  vmovq 1280(%rdi), %xmm20
  vmovq 1344(%rdi), %xmm21
  vmovq 1408(%rdi), %xmm22
  vmovq 1472(%rdi), %xmm23
  vmovq 1536(%rdi), %xmm24
Lfastpq_keccak_run1_zen_block:
  vpxorq (%rdx){1to2}, %xmm0, %xmm0
  vpxorq 8(%rdx){1to2}, %xmm1, %xmm1
  vpxorq 16(%rdx){1to2}, %xmm2, %xmm2
  vpxorq 24(%rdx){1to2}, %xmm3, %xmm3
  vpxorq 32(%rdx){1to2}, %xmm4, %xmm4
  vpxorq 40(%rdx){1to2}, %xmm5, %xmm5
  vpxorq 48(%rdx){1to2}, %xmm6, %xmm6
  vpxorq 56(%rdx){1to2}, %xmm7, %xmm7
  vpxorq 64(%rdx){1to2}, %xmm8, %xmm8
  vpxorq 72(%rdx){1to2}, %xmm9, %xmm9
  vpxorq 80(%rdx){1to2}, %xmm10, %xmm10
  vpxorq 88(%rdx){1to2}, %xmm11, %xmm11
  vpxorq 96(%rdx){1to2}, %xmm12, %xmm12
  vpxorq 104(%rdx){1to2}, %xmm13, %xmm13
  vpxorq 112(%rdx){1to2}, %xmm14, %xmm14
  vpxorq 120(%rdx){1to2}, %xmm15, %xmm15
  vpxorq 128(%rdx){1to2}, %xmm16, %xmm16
  addq $136, %rdx
  callq keccak_permute4_zen
  vpunpcklqdq %xmm1, %xmm0, %xmm25
  vpunpcklqdq %xmm3, %xmm2, %xmm26
  vmovdqu64 %xmm25, (%rsi)
  vpunpcklqdq %xmm5, %xmm4, %xmm25
  vmovdqu64 %xmm26, 16(%rsi)
  vpunpcklqdq %xmm7, %xmm6, %xmm26
  vmovdqu64 %xmm25, 32(%rsi)
  vpunpcklqdq %xmm9, %xmm8, %xmm25
  vmovdqu64 %xmm26, 48(%rsi)
  vpunpcklqdq %xmm11, %xmm10, %xmm26
  vmovdqu64 %xmm25, 64(%rsi)
  vpunpcklqdq %xmm13, %xmm12, %xmm25
  vmovdqu64 %xmm26, 80(%rsi)
  vpunpcklqdq %xmm15, %xmm14, %xmm26
  vmovdqu64 %xmm25, 96(%rsi)
  vpunpcklqdq %xmm17, %xmm16, %xmm25
  vmovdqu64 %xmm26, 112(%rsi)
  vpunpcklqdq %xmm19, %xmm18, %xmm26
  vmovdqu64 %xmm25, 128(%rsi)
  vpunpcklqdq %xmm20, %xmm19, %xmm25
  vmovdqu64 %xmm26, 144(%rsi)
  vmovdqu64 %xmm25, 152(%rsi)
  addq %r9, %rsi
  decq %r8
  jne Lfastpq_keccak_run1_zen_block
  vmovq %xmm0, (%rdi)
  vmovq %xmm1, 64(%rdi)
  vmovq %xmm2, 128(%rdi)
  vmovq %xmm3, 192(%rdi)
  vmovq %xmm4, 256(%rdi)
  vmovq %xmm5, 320(%rdi)
  vmovq %xmm6, 384(%rdi)
  vmovq %xmm7, 448(%rdi)
  vmovq %xmm8, 512(%rdi)
  vmovq %xmm9, 576(%rdi)
  vmovq %xmm10, 640(%rdi)
  vmovq %xmm11, 704(%rdi)
  vmovq %xmm12, 768(%rdi)
  vmovq %xmm13, 832(%rdi)
  vmovq %xmm14, 896(%rdi)
  vmovq %xmm15, 960(%rdi)
  vmovq %xmm16, 1024(%rdi)
  vmovq %xmm17, 1088(%rdi)
  vmovq %xmm18, 1152(%rdi)
  vmovq %xmm19, 1216(%rdi)
  vmovq %xmm20, 1280(%rdi)
  vmovq %xmm21, 1344(%rdi)
  vmovq %xmm22, 1408(%rdi)
  vmovq %xmm23, 1472(%rdi)
  vmovq %xmm24, 1536(%rdi)
  retq
FASTP_END fastpq_keccak_run1_zen

FASTP_TEXT fastpq_keccak_chain1_zen
/* (s, out, in, count): count times adds 136 bytes to slot 0 and permutes it; then writes 64 bytes to out. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_chain1_zen
  vmovq (%rdi), %xmm0
  vmovq 64(%rdi), %xmm1
  vmovq 128(%rdi), %xmm2
  vmovq 192(%rdi), %xmm3
  vmovq 256(%rdi), %xmm4
  vmovq 320(%rdi), %xmm5
  vmovq 384(%rdi), %xmm6
  vmovq 448(%rdi), %xmm7
  vmovq 512(%rdi), %xmm8
  vmovq 576(%rdi), %xmm9
  vmovq 640(%rdi), %xmm10
  vmovq 704(%rdi), %xmm11
  vmovq 768(%rdi), %xmm12
  vmovq 832(%rdi), %xmm13
  vmovq 896(%rdi), %xmm14
  vmovq 960(%rdi), %xmm15
  vmovq 1024(%rdi), %xmm16
  vmovq 1088(%rdi), %xmm17
  vmovq 1152(%rdi), %xmm18
  vmovq 1216(%rdi), %xmm19
  vmovq 1280(%rdi), %xmm20
  vmovq 1344(%rdi), %xmm21
  vmovq 1408(%rdi), %xmm22
  vmovq 1472(%rdi), %xmm23
  vmovq 1536(%rdi), %xmm24
Lfastpq_keccak_chain1_zen_block:
  vpxorq (%rdx){1to2}, %xmm0, %xmm0
  vpxorq 8(%rdx){1to2}, %xmm1, %xmm1
  vpxorq 16(%rdx){1to2}, %xmm2, %xmm2
  vpxorq 24(%rdx){1to2}, %xmm3, %xmm3
  vpxorq 32(%rdx){1to2}, %xmm4, %xmm4
  vpxorq 40(%rdx){1to2}, %xmm5, %xmm5
  vpxorq 48(%rdx){1to2}, %xmm6, %xmm6
  vpxorq 56(%rdx){1to2}, %xmm7, %xmm7
  vpxorq 64(%rdx){1to2}, %xmm8, %xmm8
  vpxorq 72(%rdx){1to2}, %xmm9, %xmm9
  vpxorq 80(%rdx){1to2}, %xmm10, %xmm10
  vpxorq 88(%rdx){1to2}, %xmm11, %xmm11
  vpxorq 96(%rdx){1to2}, %xmm12, %xmm12
  vpxorq 104(%rdx){1to2}, %xmm13, %xmm13
  vpxorq 112(%rdx){1to2}, %xmm14, %xmm14
  vpxorq 120(%rdx){1to2}, %xmm15, %xmm15
  vpxorq 128(%rdx){1to2}, %xmm16, %xmm16
  addq $136, %rdx
  callq keccak_permute4_zen
  decq %rcx
  jne Lfastpq_keccak_chain1_zen_block
  vpunpcklqdq %xmm1, %xmm0, %xmm25
  vmovq %xmm0, (%rdi)
  vmovq %xmm1, 64(%rdi)
  vpunpcklqdq %xmm3, %xmm2, %xmm0
  vmovdqu64 %xmm25, (%rsi)
  vmovq %xmm2, 128(%rdi)
  vpunpcklqdq %xmm5, %xmm4, %xmm1
  vmovdqu64 %xmm0, 16(%rsi)
  vmovq %xmm3, 192(%rdi)
  vpunpcklqdq %xmm7, %xmm6, %xmm0
  vmovdqu64 %xmm1, 32(%rsi)
  vmovq %xmm4, 256(%rdi)
  vmovdqu64 %xmm0, 48(%rsi)
  vmovq %xmm5, 320(%rdi)
  vmovq %xmm6, 384(%rdi)
  vmovq %xmm7, 448(%rdi)
  vmovq %xmm8, 512(%rdi)
  vmovq %xmm9, 576(%rdi)
  vmovq %xmm10, 640(%rdi)
  vmovq %xmm11, 704(%rdi)
  vmovq %xmm12, 768(%rdi)
  vmovq %xmm13, 832(%rdi)
  vmovq %xmm14, 896(%rdi)
  vmovq %xmm15, 960(%rdi)
  vmovq %xmm16, 1024(%rdi)
  vmovq %xmm17, 1088(%rdi)
  vmovq %xmm18, 1152(%rdi)
  vmovq %xmm19, 1216(%rdi)
  vmovq %xmm20, 1280(%rdi)
  vmovq %xmm21, 1344(%rdi)
  vmovq %xmm22, 1408(%rdi)
  vmovq %xmm23, 1472(%rdi)
  vmovq %xmm24, 1536(%rdi)
  retq
FASTP_END fastpq_keccak_chain1_zen

FASTP_TEXT fastpq_keccak_one136_zen
/* (s, in, count): count times adds 136 bytes to the 25 words at s and permutes them. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one136_zen
  vmovq (%rdi), %xmm0
  vmovq 8(%rdi), %xmm1
  vmovq 16(%rdi), %xmm2
  vmovq 24(%rdi), %xmm3
  vmovq 32(%rdi), %xmm4
  vmovq 40(%rdi), %xmm5
  vmovq 48(%rdi), %xmm6
  vmovq 56(%rdi), %xmm7
  vmovq 64(%rdi), %xmm8
  vmovq 72(%rdi), %xmm9
  vmovq 80(%rdi), %xmm10
  vmovq 88(%rdi), %xmm11
  vmovq 96(%rdi), %xmm12
  vmovq 104(%rdi), %xmm13
  vmovq 112(%rdi), %xmm14
  vmovq 120(%rdi), %xmm15
  vmovq 128(%rdi), %xmm16
  vmovq 136(%rdi), %xmm17
  vmovq 144(%rdi), %xmm18
  vmovq 152(%rdi), %xmm19
  vmovq 160(%rdi), %xmm20
  vmovq 168(%rdi), %xmm21
  vmovq 176(%rdi), %xmm22
  vmovq 184(%rdi), %xmm23
  vmovq 192(%rdi), %xmm24
Lfastpq_keccak_one136_zen_block:
  vpxorq (%rsi){1to2}, %xmm0, %xmm0
  vpxorq 8(%rsi){1to2}, %xmm1, %xmm1
  vpxorq 16(%rsi){1to2}, %xmm2, %xmm2
  vpxorq 24(%rsi){1to2}, %xmm3, %xmm3
  vpxorq 32(%rsi){1to2}, %xmm4, %xmm4
  vpxorq 40(%rsi){1to2}, %xmm5, %xmm5
  vpxorq 48(%rsi){1to2}, %xmm6, %xmm6
  vpxorq 56(%rsi){1to2}, %xmm7, %xmm7
  vpxorq 64(%rsi){1to2}, %xmm8, %xmm8
  vpxorq 72(%rsi){1to2}, %xmm9, %xmm9
  vpxorq 80(%rsi){1to2}, %xmm10, %xmm10
  vpxorq 88(%rsi){1to2}, %xmm11, %xmm11
  vpxorq 96(%rsi){1to2}, %xmm12, %xmm12
  vpxorq 104(%rsi){1to2}, %xmm13, %xmm13
  vpxorq 112(%rsi){1to2}, %xmm14, %xmm14
  vpxorq 120(%rsi){1to2}, %xmm15, %xmm15
  vpxorq 128(%rsi){1to2}, %xmm16, %xmm16
  addq $136, %rsi
  callq keccak_permute4_zen
  decq %rdx
  jne Lfastpq_keccak_one136_zen_block
  vmovq %xmm0, (%rdi)
  vmovq %xmm1, 8(%rdi)
  vmovq %xmm2, 16(%rdi)
  vmovq %xmm3, 24(%rdi)
  vmovq %xmm4, 32(%rdi)
  vmovq %xmm5, 40(%rdi)
  vmovq %xmm6, 48(%rdi)
  vmovq %xmm7, 56(%rdi)
  vmovq %xmm8, 64(%rdi)
  vmovq %xmm9, 72(%rdi)
  vmovq %xmm10, 80(%rdi)
  vmovq %xmm11, 88(%rdi)
  vmovq %xmm12, 96(%rdi)
  vmovq %xmm13, 104(%rdi)
  vmovq %xmm14, 112(%rdi)
  vmovq %xmm15, 120(%rdi)
  vmovq %xmm16, 128(%rdi)
  vmovq %xmm17, 136(%rdi)
  vmovq %xmm18, 144(%rdi)
  vmovq %xmm19, 152(%rdi)
  vmovq %xmm20, 160(%rdi)
  vmovq %xmm21, 168(%rdi)
  vmovq %xmm22, 176(%rdi)
  vmovq %xmm23, 184(%rdi)
  vmovq %xmm24, 192(%rdi)
  retq
FASTP_END fastpq_keccak_one136_zen

FASTP_TEXT fastpq_keccak_one168_zen
/* (s, in, count): count times adds 168 bytes to the 25 words at s and permutes them. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one168_zen
  vmovq (%rdi), %xmm0
  vmovq 8(%rdi), %xmm1
  vmovq 16(%rdi), %xmm2
  vmovq 24(%rdi), %xmm3
  vmovq 32(%rdi), %xmm4
  vmovq 40(%rdi), %xmm5
  vmovq 48(%rdi), %xmm6
  vmovq 56(%rdi), %xmm7
  vmovq 64(%rdi), %xmm8
  vmovq 72(%rdi), %xmm9
  vmovq 80(%rdi), %xmm10
  vmovq 88(%rdi), %xmm11
  vmovq 96(%rdi), %xmm12
  vmovq 104(%rdi), %xmm13
  vmovq 112(%rdi), %xmm14
  vmovq 120(%rdi), %xmm15
  vmovq 128(%rdi), %xmm16
  vmovq 136(%rdi), %xmm17
  vmovq 144(%rdi), %xmm18
  vmovq 152(%rdi), %xmm19
  vmovq 160(%rdi), %xmm20
  vmovq 168(%rdi), %xmm21
  vmovq 176(%rdi), %xmm22
  vmovq 184(%rdi), %xmm23
  vmovq 192(%rdi), %xmm24
Lfastpq_keccak_one168_zen_block:
  vpxorq (%rsi){1to2}, %xmm0, %xmm0
  vpxorq 8(%rsi){1to2}, %xmm1, %xmm1
  vpxorq 16(%rsi){1to2}, %xmm2, %xmm2
  vpxorq 24(%rsi){1to2}, %xmm3, %xmm3
  vpxorq 32(%rsi){1to2}, %xmm4, %xmm4
  vpxorq 40(%rsi){1to2}, %xmm5, %xmm5
  vpxorq 48(%rsi){1to2}, %xmm6, %xmm6
  vpxorq 56(%rsi){1to2}, %xmm7, %xmm7
  vpxorq 64(%rsi){1to2}, %xmm8, %xmm8
  vpxorq 72(%rsi){1to2}, %xmm9, %xmm9
  vpxorq 80(%rsi){1to2}, %xmm10, %xmm10
  vpxorq 88(%rsi){1to2}, %xmm11, %xmm11
  vpxorq 96(%rsi){1to2}, %xmm12, %xmm12
  vpxorq 104(%rsi){1to2}, %xmm13, %xmm13
  vpxorq 112(%rsi){1to2}, %xmm14, %xmm14
  vpxorq 120(%rsi){1to2}, %xmm15, %xmm15
  vpxorq 128(%rsi){1to2}, %xmm16, %xmm16
  vpxorq 136(%rsi){1to2}, %xmm17, %xmm17
  vpxorq 144(%rsi){1to2}, %xmm18, %xmm18
  vpxorq 152(%rsi){1to2}, %xmm19, %xmm19
  vpxorq 160(%rsi){1to2}, %xmm20, %xmm20
  addq $168, %rsi
  callq keccak_permute4_zen
  decq %rdx
  jne Lfastpq_keccak_one168_zen_block
  vmovq %xmm0, (%rdi)
  vmovq %xmm1, 8(%rdi)
  vmovq %xmm2, 16(%rdi)
  vmovq %xmm3, 24(%rdi)
  vmovq %xmm4, 32(%rdi)
  vmovq %xmm5, 40(%rdi)
  vmovq %xmm6, 48(%rdi)
  vmovq %xmm7, 56(%rdi)
  vmovq %xmm8, 64(%rdi)
  vmovq %xmm9, 72(%rdi)
  vmovq %xmm10, 80(%rdi)
  vmovq %xmm11, 88(%rdi)
  vmovq %xmm12, 96(%rdi)
  vmovq %xmm13, 104(%rdi)
  vmovq %xmm14, 112(%rdi)
  vmovq %xmm15, 120(%rdi)
  vmovq %xmm16, 128(%rdi)
  vmovq %xmm17, 136(%rdi)
  vmovq %xmm18, 144(%rdi)
  vmovq %xmm19, 152(%rdi)
  vmovq %xmm20, 160(%rdi)
  vmovq %xmm21, 168(%rdi)
  vmovq %xmm22, 176(%rdi)
  vmovq %xmm23, 184(%rdi)
  vmovq %xmm24, 192(%rdi)
  retq
FASTP_END fastpq_keccak_one168_zen

FASTP_RODATA keccak_zen
  .p2align 6, 0
Lkeccak_zen_late:
  .quad 0x0, 0x0, 0x1, 0x2, 0x8082, 0x10104, 0x800000000000808a, 0x10115
  .quad 0x8000000080008000, 0x100010001, 0x808b, 0x10116, 0x80000001, 0x100000002, 0x8000000080008081, 0x100010103
  .quad 0x8000000000008009, 0x10013, 0x8a, 0x114, 0x88, 0x110, 0x80008009, 0x100010012
  .quad 0x8000000a, 0x100000014, 0x8000808b, 0x100010116, 0x800000000000008b, 0x117, 0x8000000000008089, 0x10113
  .quad 0x8000000000008003, 0x10007, 0x8000000000008002, 0x10005, 0x8000000000000080, 0x101, 0x800a, 0x10014
  .quad 0x800000008000000a, 0x100000015, 0x8000000080008081, 0x100010103, 0x8000000000008080, 0x10101, 0x80000001, 0x100000002
  .p2align 6, 0
Lkeccak_zen_bytes1:
  .byte 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe
  .p2align 6, 0
Lkeccak_zen_bytes7:
  .byte 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8
  .p2align 6, 0
Lkeccak_zen_last:
  .quad 0x8000000080008008
  .p2align 6, 0
Lkeccak_zen_join0:
  .quad 0x0, 0x1, 0x8, 0x9, 0x2, 0x3, 0xa, 0xb
  .p2align 6, 0
Lkeccak_zen_join1:
  .quad 0x4, 0x5, 0xc, 0xd, 0x6, 0x7, 0xe, 0xf
FASTP_TEXT
