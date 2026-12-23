#include "fastp_asm.h"
/* Written by gen/main.py.
 * Keccak with AVX-512 for Intel's cores. */

FASTP_TEXT fastpq_keccak_seed4_avx512
/* (s, bits, seed, tail): restarts slots from 4 words of seed and tail[j]. Byte 0 of bits selects slots; bytes 1, 2
 * and 3 select those whose blocks end after 72, 136 and 168 bytes. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_seed4_avx512
  kmovb %esi, %k1
  shrl $8, %esi
  vpbroadcastq (%rdx), %zmm0
  vmovdqa64 (%rdi), %zmm1
  kmovb %esi, %k2
  shrl $8, %esi
  vpbroadcastq 8(%rdx), %zmm2
  vmovdqa64 64(%rdi), %zmm3
  kmovb %esi, %k3
  shrl $8, %esi
  vpbroadcastq Lkeccak_avx512_top(%rip), %zmm4{%k2}{z}
  vpbroadcastq 16(%rdx), %zmm5
  kmovb %esi, %k2
  vpbroadcastq Lkeccak_avx512_top(%rip), %zmm6{%k3}{z}
  vmovdqa64 128(%rdi), %zmm7
  vpxor %xmm8, %xmm8, %xmm8
  vpbroadcastq Lkeccak_avx512_top(%rip), %zmm9{%k2}{z}
  vpbroadcastq 24(%rdx), %zmm10
  vmovdqa64 192(%rdi), %zmm11
  vmovdqa64 (%rcx), %zmm12
  vmovdqa64 256(%rdi), %zmm13
  vmovdqa64 320(%rdi), %zmm14
  vmovdqa64 %zmm0, %zmm1{%k1}
  vmovdqa64 384(%rdi), %zmm0
  vmovdqa64 448(%rdi), %zmm15
  vmovdqa64 %zmm2, %zmm3{%k1}
  vmovdqa64 %zmm1, (%rdi)
  vmovdqa64 512(%rdi), %zmm1
  vmovdqa64 %zmm3, 64(%rdi)
  vmovdqa64 576(%rdi), %zmm2
  vmovdqa64 %zmm5, %zmm7{%k1}
  vmovdqa64 %zmm7, 128(%rdi)
  vmovdqa64 640(%rdi), %zmm3
  vmovdqa64 %zmm10, %zmm11{%k1}
  vmovdqa64 704(%rdi), %zmm5
  vmovdqa64 %zmm12, %zmm13{%k1}
  vmovdqa64 %zmm8, %zmm14{%k1}
  vmovdqa64 %zmm11, 192(%rdi)
  vmovdqa64 768(%rdi), %zmm7
  vmovdqa64 %zmm8, %zmm0{%k1}
  vmovdqa64 %zmm8, %zmm15{%k1}
  vmovdqa64 %zmm13, 256(%rdi)
  vmovdqa64 832(%rdi), %zmm10
  vmovdqa64 %zmm4, %zmm1{%k1}
  vmovdqa64 %zmm8, %zmm2{%k1}
  vmovdqa64 %zmm14, 320(%rdi)
  vmovdqa64 896(%rdi), %zmm4
  vmovdqa64 %zmm0, 384(%rdi)
  vmovdqa64 960(%rdi), %zmm0
  vmovdqa64 %zmm15, 448(%rdi)
  vmovdqa64 1024(%rdi), %zmm11
  vmovdqa64 %zmm8, %zmm3{%k1}
  vmovdqa64 %zmm1, 512(%rdi)
  vmovdqa64 1088(%rdi), %zmm1
  vmovdqa64 %zmm2, 576(%rdi)
  vmovdqa64 1152(%rdi), %zmm2
  vmovdqa64 %zmm8, %zmm5{%k1}
  vmovdqa64 %zmm3, 640(%rdi)
  vmovdqa64 1216(%rdi), %zmm3
  vmovdqa64 %zmm8, %zmm7{%k1}
  vmovdqa64 %zmm5, 704(%rdi)
  vmovdqa64 1280(%rdi), %zmm5
  vmovdqa64 %zmm8, %zmm10{%k1}
  vmovdqa64 %zmm7, 768(%rdi)
  vmovdqa64 1344(%rdi), %zmm7
  vmovdqa64 %zmm8, %zmm4{%k1}
  vmovdqa64 %zmm10, 832(%rdi)
  vmovdqa64 1408(%rdi), %zmm10
  vmovdqa64 %zmm8, %zmm0{%k1}
  vmovdqa64 %zmm6, %zmm11{%k1}
  vmovdqa64 %zmm4, 896(%rdi)
  vmovdqa64 1472(%rdi), %zmm4
  vmovdqa64 %zmm8, %zmm1{%k1}
  vmovdqa64 %zmm0, 960(%rdi)
  vmovdqa64 1536(%rdi), %zmm0
  vmovdqa64 %zmm11, 1024(%rdi)
  vmovdqa64 %zmm8, %zmm2{%k1}
  vmovdqa64 %zmm8, %zmm3{%k1}
  vmovdqa64 %zmm1, 1088(%rdi)
  vmovdqa64 %zmm9, %zmm5{%k1}
  vmovdqa64 %zmm2, 1152(%rdi)
  vmovdqa64 %zmm3, 1216(%rdi)
  vmovdqa64 %zmm8, %zmm7{%k1}
  vmovdqa64 %zmm5, 1280(%rdi)
  vmovdqa64 %zmm8, %zmm10{%k1}
  vmovdqa64 %zmm7, 1344(%rdi)
  vmovdqa64 %zmm8, %zmm4{%k1}
  vmovdqa64 %zmm10, 1408(%rdi)
  vmovdqa64 %zmm8, %zmm0{%k1}
  vmovdqa64 %zmm4, 1472(%rdi)
  vmovdqa64 %zmm0, 1536(%rdi)
  retq
FASTP_END fastpq_keccak_seed4_avx512

FASTP_TEXT fastpq_keccak_seed8_avx512
/* (s, bits, seed, tail): restarts slots from 8 words of seed and tail[j]. Byte 0 of bits selects slots; bytes 1, 2
 * and 3 select those whose blocks end after 72, 136 and 168 bytes. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_seed8_avx512
  kmovb %esi, %k1
  shrl $8, %esi
  vpbroadcastq (%rdx), %zmm0
  vmovdqa64 (%rdi), %zmm1
  kmovb %esi, %k2
  shrl $8, %esi
  vpbroadcastq 8(%rdx), %zmm2
  vmovdqa64 64(%rdi), %zmm3
  kmovb %esi, %k3
  shrl $8, %esi
  vpbroadcastq Lkeccak_avx512_top(%rip), %zmm4{%k2}{z}
  vpbroadcastq 16(%rdx), %zmm5
  kmovb %esi, %k2
  vpbroadcastq Lkeccak_avx512_top(%rip), %zmm6{%k3}{z}
  vmovdqa64 128(%rdi), %zmm7
  vpxor %xmm8, %xmm8, %xmm8
  vpbroadcastq Lkeccak_avx512_top(%rip), %zmm9{%k2}{z}
  vpbroadcastq 24(%rdx), %zmm10
  vmovdqa64 192(%rdi), %zmm11
  vpbroadcastq 32(%rdx), %zmm12
  vmovdqa64 256(%rdi), %zmm13
  vpbroadcastq 40(%rdx), %zmm14
  vmovdqa64 %zmm0, %zmm1{%k1}
  vmovdqa64 320(%rdi), %zmm0
  vpbroadcastq 48(%rdx), %zmm15
  vmovdqa64 %zmm2, %zmm3{%k1}
  vmovdqa64 %zmm1, (%rdi)
  vmovdqa64 384(%rdi), %zmm1
  vpbroadcastq 56(%rdx), %zmm2
  vmovdqa64 %zmm3, 64(%rdi)
  vmovdqa64 (%rcx), %zmm3
  vmovdqa64 448(%rdi), %zmm16
  vmovdqa64 %zmm5, %zmm7{%k1}
  vmovdqa64 512(%rdi), %zmm5
  vmovdqa64 %zmm7, 128(%rdi)
  vmovdqa64 576(%rdi), %zmm7
  vmovdqa64 %zmm10, %zmm11{%k1}
  vmovdqa64 %zmm12, %zmm13{%k1}
  vmovdqa64 %zmm11, 192(%rdi)
  vmovdqa64 640(%rdi), %zmm10
  vmovdqa64 %zmm14, %zmm0{%k1}
  vmovdqa64 %zmm13, 256(%rdi)
  vmovdqa64 704(%rdi), %zmm11
  vmovdqa64 768(%rdi), %zmm12
  vmovdqa64 %zmm15, %zmm1{%k1}
  vmovdqa64 %zmm0, 320(%rdi)
  vmovdqa64 832(%rdi), %zmm0
  vpxorq %zmm3, %zmm4, %zmm4
  vmovdqa64 %zmm2, %zmm16{%k1}
  vmovdqa64 %zmm1, 384(%rdi)
  vmovdqa64 896(%rdi), %zmm1
  vmovdqa64 %zmm4, %zmm5{%k1}
  vmovdqa64 %zmm8, %zmm7{%k1}
  vmovdqa64 %zmm16, 448(%rdi)
  vmovdqa64 960(%rdi), %zmm2
  vmovdqa64 1024(%rdi), %zmm3
  vmovdqa64 %zmm5, 512(%rdi)
  vmovdqa64 1088(%rdi), %zmm4
  vmovdqa64 %zmm7, 576(%rdi)
  vmovdqa64 1152(%rdi), %zmm5
  vmovdqa64 %zmm8, %zmm10{%k1}
  vmovdqa64 %zmm8, %zmm11{%k1}
  vmovdqa64 %zmm8, %zmm12{%k1}
  vmovdqa64 %zmm10, 640(%rdi)
  vmovdqa64 1216(%rdi), %zmm7
  vmovdqa64 %zmm8, %zmm0{%k1}
  vmovdqa64 %zmm11, 704(%rdi)
  vmovdqa64 1280(%rdi), %zmm10
  vmovdqa64 %zmm12, 768(%rdi)
  vmovdqa64 1344(%rdi), %zmm11
  vmovdqa64 %zmm8, %zmm1{%k1}
  vmovdqa64 %zmm0, 832(%rdi)
  vmovdqa64 1408(%rdi), %zmm0
  vmovdqa64 %zmm8, %zmm2{%k1}
  vmovdqa64 %zmm1, 896(%rdi)
  vmovdqa64 1472(%rdi), %zmm1
  vmovdqa64 %zmm6, %zmm3{%k1}
  vmovdqa64 %zmm8, %zmm4{%k1}
  vmovdqa64 %zmm2, 960(%rdi)
  vmovdqa64 1536(%rdi), %zmm2
  vmovdqa64 %zmm8, %zmm5{%k1}
  vmovdqa64 %zmm3, 1024(%rdi)
  vmovdqa64 %zmm4, 1088(%rdi)
  vmovdqa64 %zmm8, %zmm7{%k1}
  vmovdqa64 %zmm5, 1152(%rdi)
  vmovdqa64 %zmm9, %zmm10{%k1}
  vmovdqa64 %zmm7, 1216(%rdi)
  vmovdqa64 %zmm8, %zmm11{%k1}
  vmovdqa64 %zmm8, %zmm0{%k1}
  vmovdqa64 %zmm10, 1280(%rdi)
  vmovdqa64 %zmm8, %zmm1{%k1}
  vmovdqa64 %zmm11, 1344(%rdi)
  vmovdqa64 %zmm0, 1408(%rdi)
  vmovdqa64 %zmm8, %zmm2{%k1}
  vmovdqa64 %zmm1, 1472(%rdi)
  vmovdqa64 %zmm2, 1536(%rdi)
  retq
FASTP_END fastpq_keccak_seed8_avx512

FASTP_TEXT keccak_permute8_avx512
/* Permutes the 8 states in vector registers 0 to 24. */
  .p2align 6
FASTP_STATIC keccak_permute8_avx512
  leaq Lkeccak_avx512_rc+192(%rip), %rax
  movq $-192, %r10
  .p2align 5
Lkeccak_permute8_avx512_round:
  vmovdqa64 %zmm3, %zmm29
  vmovdqa64 %zmm0, %zmm30
  vmovdqa64 %zmm1, %zmm28
  vpternlogq $150, %zmm10, %zmm5, %zmm30
  vpternlogq $150, %zmm20, %zmm15, %zmm30
  vpternlogq $150, %zmm11, %zmm6, %zmm28
  vmovdqa64 %zmm4, %zmm27
  vpternlogq $150, %zmm14, %zmm9, %zmm27
  vpternlogq $150, %zmm13, %zmm8, %zmm29
  vpternlogq $150, %zmm23, %zmm18, %zmm29
  vmovdqa64 %zmm2, %zmm26
  vpternlogq $150, %zmm24, %zmm19, %zmm27
  vpternlogq $150, %zmm12, %zmm7, %zmm26
  vpternlogq $150, %zmm22, %zmm17, %zmm26
  vprolq $1, %zmm26, %zmm25
  vpternlogq $150, %zmm25, %zmm30, %zmm6
  vpternlogq $150, %zmm25, %zmm30, %zmm1
  vpternlogq $150, %zmm21, %zmm16, %zmm28
  vpternlogq $150, %zmm25, %zmm30, %zmm21
  vpternlogq $150, %zmm25, %zmm30, %zmm11
  vpternlogq $150, %zmm25, %zmm30, %zmm16
  vprolq $1, %zmm30, %zmm25
  vprolq $1, %zmm27, %zmm30
  vpternlogq $150, %zmm30, %zmm26, %zmm8
  vpternlogq $150, %zmm30, %zmm26, %zmm18
  vpternlogq $150, %zmm25, %zmm29, %zmm9
  vpternlogq $150, %zmm25, %zmm29, %zmm14
  vpternlogq $150, %zmm25, %zmm29, %zmm24
  vpternlogq $150, %zmm25, %zmm29, %zmm19
  vpternlogq $150, %zmm25, %zmm29, %zmm4
  vprolq $1, %zmm29, %zmm25
  vpternlogq $150, %zmm30, %zmm26, %zmm23
  vpternlogq $150, %zmm25, %zmm28, %zmm7
  vprolq $1, %zmm28, %zmm29
  vpternlogq $150, %zmm29, %zmm27, %zmm20
  vpternlogq $150, %zmm30, %zmm26, %zmm3
  vpternlogq $150, %zmm25, %zmm28, %zmm17
  vpternlogq $150, %zmm30, %zmm26, %zmm13
  vpternlogq $150, %zmm29, %zmm27, %zmm0
  vprolq $44, %zmm6, %zmm30
  vpternlogq $150, %zmm25, %zmm28, %zmm2
  vpternlogq $150, %zmm25, %zmm28, %zmm12
  vprolq $21, %zmm18, %zmm6
  vprolq $14, %zmm24, %zmm18
  vprolq $43, %zmm12, %zmm24
  vmovdqa64 %zmm30, %zmm12
  vpternlogq $150, %zmm25, %zmm28, %zmm22
  vprolq $45, %zmm16, %zmm25
  vprolq $28, %zmm3, %zmm16
  vprolq $20, %zmm9, %zmm3
  vprolq $61, %zmm22, %zmm9
  vpternlogq $150, %zmm29, %zmm27, %zmm10
  vprolq $3, %zmm10, %zmm10
  vprolq $1, %zmm1, %zmm28
  vprolq $25, %zmm13, %zmm1
  vpshufb Lkeccak_avx512_bytes1(%rip), %zmm19, %zmm13
  vpternlogq $150, %zmm29, %zmm27, %zmm15
  vprolq $41, %zmm15, %zmm15
  vprolq $6, %zmm7, %zmm19
  vpternlogq $150, %zmm29, %zmm27, %zmm5
  vprolq $10, %zmm11, %zmm29
  vmovdqa64 %zmm24, %zmm26
  vpternlogq $210, %zmm6, %zmm24, %zmm12
  vpshufb Lkeccak_avx512_bytes7(%rip), %zmm23, %zmm11
  vprolq $27, %zmm4, %zmm23
  vpternlogq $210, %zmm18, %zmm6, %zmm24
  vpternlogq $210, %zmm0, %zmm18, %zmm6
  vmovdqa64 %zmm28, %zmm7
  vpternlogq $210, %zmm1, %zmm19, %zmm7
  vmovdqa64 %zmm9, %zmm27
  vpternlogq $210, %zmm30, %zmm0, %zmm18
  vpternlogq $210, %zmm26, %zmm30, %zmm0
  vpxorq (%rax,%r10,1){1to8}, %zmm0, %zmm0
  vmovdqa64 %zmm25, %zmm22
  vprolq $18, %zmm20, %zmm20
  vprolq $2, %zmm21, %zmm30
  vprolq $15, %zmm17, %zmm4
  vpternlogq $210, %zmm16, %zmm9, %zmm22
  vpternlogq $210, %zmm3, %zmm16, %zmm9
  vprolq $55, %zmm8, %zmm21
  vpternlogq $210, %zmm10, %zmm3, %zmm16
  vmovdqa64 %zmm19, %zmm17
  vprolq $36, %zmm5, %zmm5
  vprolq $39, %zmm14, %zmm8
  vprolq $62, %zmm2, %zmm14
  vpternlogq $210, %zmm13, %zmm1, %zmm19
  vpternlogq $210, %zmm20, %zmm13, %zmm1
  vpternlogq $210, %zmm25, %zmm10, %zmm3
  vmovdqa64 %zmm4, %zmm26
  vpternlogq $210, %zmm28, %zmm20, %zmm13
  vpternlogq $210, %zmm17, %zmm28, %zmm20
  vmovdqa64 %zmm12, %zmm28
  vmovdqa64 %zmm30, %zmm2
  vpternlogq $210, %zmm27, %zmm25, %zmm10
  vmovdqa64 %zmm0, %zmm25
  vpternlogq $150, %zmm7, %zmm16, %zmm25
  vmovdqa64 %zmm29, %zmm17
  vpternlogq $150, %zmm19, %zmm3, %zmm28
  vmovdqa64 %zmm14, %zmm27
  vpternlogq $210, %zmm11, %zmm4, %zmm17
  vpternlogq $210, %zmm23, %zmm11, %zmm4
  vpternlogq $210, %zmm5, %zmm23, %zmm11
  vpternlogq $210, %zmm29, %zmm5, %zmm23
  vpternlogq $210, %zmm26, %zmm29, %zmm5
  vmovdqa64 %zmm6, %zmm29
  vpternlogq $210, %zmm21, %zmm14, %zmm2
  vpternlogq $210, %zmm8, %zmm21, %zmm14
  vpternlogq $210, %zmm15, %zmm8, %zmm21
  vpternlogq $210, %zmm30, %zmm15, %zmm8
  vpternlogq $150, %zmm14, %zmm23, %zmm25
  vpternlogq $150, %zmm13, %zmm22, %zmm29
  vpternlogq $210, %zmm27, %zmm30, %zmm15
  vpternlogq $150, %zmm21, %zmm5, %zmm28
  vmovdqa64 %zmm18, %zmm27
  vmovdqa64 %zmm24, %zmm26
  vpternlogq $150, %zmm20, %zmm9, %zmm27
  vpternlogq $150, %zmm1, %zmm10, %zmm26
  vpternlogq $150, %zmm8, %zmm17, %zmm26
  vprolq $1, %zmm26, %zmm30
  vpternlogq $150, %zmm2, %zmm11, %zmm27
  vpternlogq $150, %zmm15, %zmm4, %zmm29
  vpternlogq $150, %zmm30, %zmm25, %zmm3
  vpternlogq $150, %zmm30, %zmm25, %zmm19
  vpternlogq $150, %zmm30, %zmm25, %zmm5
  vpternlogq $150, %zmm30, %zmm25, %zmm12
  vpternlogq $150, %zmm30, %zmm25, %zmm21
  vprolq $1, %zmm27, %zmm30
  vpternlogq $150, %zmm30, %zmm26, %zmm13
  vpternlogq $150, %zmm30, %zmm26, %zmm4
  vpternlogq $150, %zmm30, %zmm26, %zmm6
  vpternlogq $150, %zmm30, %zmm26, %zmm15
  vpternlogq $150, %zmm30, %zmm26, %zmm22
  vprolq $1, %zmm29, %zmm30
  vprolq $1, %zmm28, %zmm26
  vpternlogq $150, %zmm30, %zmm28, %zmm8
  vpternlogq $150, %zmm26, %zmm27, %zmm16
  vpternlogq $150, %zmm26, %zmm27, %zmm0
  vpternlogq $150, %zmm26, %zmm27, %zmm14
  vpternlogq $150, %zmm26, %zmm27, %zmm7
  vpternlogq $150, %zmm26, %zmm27, %zmm23
  vprolq $1, %zmm25, %zmm27
  vprolq $45, %zmm5, %zmm25
  vpternlogq $150, %zmm27, %zmm29, %zmm9
  vprolq $44, %zmm3, %zmm26
  vprolq $28, %zmm6, %zmm5
  vprolq $20, %zmm9, %zmm6
  vprolq $3, %zmm7, %zmm7
  vpternlogq $150, %zmm27, %zmm29, %zmm2
  vprolq $61, %zmm8, %zmm9
  vpternlogq $150, %zmm27, %zmm29, %zmm11
  vmovdqa64 %zmm25, %zmm8
  vpternlogq $210, %zmm5, %zmm9, %zmm8
  vpternlogq $150, %zmm27, %zmm29, %zmm18
  vpternlogq $150, %zmm30, %zmm28, %zmm17
  vprolq $21, %zmm4, %zmm3
  vprolq $14, %zmm2, %zmm4
  vprolq $18, %zmm14, %zmm14
  vpternlogq $150, %zmm30, %zmm28, %zmm1
  vpternlogq $150, %zmm30, %zmm28, %zmm10
  vprolq $43, %zmm1, %zmm2
  vpternlogq $150, %zmm27, %zmm29, %zmm20
  vprolq $10, %zmm19, %zmm29
  vprolq $36, %zmm16, %zmm16
  vpternlogq $150, %zmm30, %zmm28, %zmm24
  vprolq $1, %zmm12, %zmm28
  vmovdqa64 %zmm26, %zmm1
  vprolq $25, %zmm13, %zmm12
  vprolq $41, %zmm23, %zmm23
  vpternlogq $210, %zmm3, %zmm2, %zmm1
  vpshufb Lkeccak_avx512_bytes1(%rip), %zmm11, %zmm13
  vprolq $6, %zmm10, %zmm11
  vprolq $2, %zmm21, %zmm27
  vprolq $55, %zmm22, %zmm21
  vmovdqa64 %zmm9, %zmm30
  vprolq $39, %zmm20, %zmm22
  vprolq $62, %zmm24, %zmm20
  vmovdqa64 %zmm27, %zmm24
  vpternlogq $210, %zmm6, %zmm5, %zmm9
  vpternlogq $210, %zmm7, %zmm6, %zmm5
  vmovdqa64 %zmm2, %zmm10
  vpternlogq $210, %zmm4, %zmm3, %zmm2
  vpternlogq $210, %zmm0, %zmm4, %zmm3
  vpternlogq $210, %zmm26, %zmm0, %zmm4
  vpternlogq $210, %zmm21, %zmm20, %zmm24
  vpternlogq $210, %zmm10, %zmm26, %zmm0
  vpternlogq $210, %zmm25, %zmm7, %zmm6
  vmovdqa64 %zmm28, %zmm10
  vpternlogq $210, %zmm12, %zmm11, %zmm10
  vpternlogq $210, %zmm30, %zmm25, %zmm7
  vmovdqa64 %zmm11, %zmm25
  vpshufb Lkeccak_avx512_bytes7(%rip), %zmm15, %zmm19
  vprolq $27, %zmm18, %zmm15
  vprolq $15, %zmm17, %zmm18
  vmovdqa64 %zmm29, %zmm17
  vpternlogq $210, %zmm19, %zmm18, %zmm17
  vpternlogq $210, %zmm13, %zmm12, %zmm11
  vpternlogq $210, %zmm14, %zmm13, %zmm12
  vpternlogq $210, %zmm28, %zmm14, %zmm13
  vmovdqa64 %zmm18, %zmm30
  vmovdqa64 %zmm20, %zmm26
  vpternlogq $210, %zmm15, %zmm19, %zmm18
  vpternlogq $210, %zmm16, %zmm15, %zmm19
  vpternlogq $210, %zmm25, %zmm28, %zmm14
  vpternlogq $210, %zmm22, %zmm21, %zmm20
  vpternlogq $210, %zmm29, %zmm16, %zmm15
  vpxorq 8(%rax,%r10,1){1to8}, %zmm0, %zmm0
  vpternlogq $210, %zmm30, %zmm29, %zmm16
  vpternlogq $210, %zmm23, %zmm22, %zmm21
  vpternlogq $210, %zmm27, %zmm23, %zmm22
  vpternlogq $210, %zmm26, %zmm27, %zmm23
  addq $16, %r10
  jne Lkeccak_permute8_avx512_round
  retq
FASTP_END keccak_permute8_avx512

FASTP_TEXT fastpq_keccak_run8_avx512
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0 and to slot 1, permutes slots 0 to 7,
 * writes 168 bytes of slot j to out + 896 j and advances out by step.
 * Bits 8 and 9 of count skip in0 and in1. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run8_avx512
  vmovdqa64 512(%rdi), %zmm8
  vmovdqa64 1024(%rdi), %zmm16
  vmovdqa64 1472(%rdi), %zmm23
  vmovdqa64 896(%rdi), %zmm14
  movl $2, %eax
  vmovdqa64 192(%rdi), %zmm3
  vmovdqa64 (%rdi), %zmm0
  vmovdqa64 1280(%rdi), %zmm20
  vmovdqa64 320(%rdi), %zmm5
  vmovdqa64 256(%rdi), %zmm4
  vmovdqa64 832(%rdi), %zmm13
  vmovdqa64 1344(%rdi), %zmm21
  vmovdqa64 704(%rdi), %zmm11
  movl $1, %r10d
  vmovdqa64 1152(%rdi), %zmm18
  vmovdqa64 640(%rdi), %zmm10
  vmovdqa64 128(%rdi), %zmm2
  vmovdqa64 960(%rdi), %zmm15
  kmovw %eax, %k2
  vmovdqa64 64(%rdi), %zmm1
  vmovdqa64 384(%rdi), %zmm6
  vmovdqa64 576(%rdi), %zmm9
  vmovdqa64 1088(%rdi), %zmm17
  vmovdqa64 448(%rdi), %zmm7
  vmovdqa64 1536(%rdi), %zmm24
  vmovdqa64 1408(%rdi), %zmm22
  vmovdqa64 768(%rdi), %zmm12
  vmovdqa64 1216(%rdi), %zmm19
  kmovw %r10d, %k1
Lfastpq_keccak_run8_avx512_block:
  testl $256, %r8d
  jne Lfastpq_keccak_run8_avx512_no0
  vpxorq 40(%rdx){1to8}, %zmm5, %zmm5{%k1}
  vpxorq 32(%rdx){1to8}, %zmm4, %zmm4{%k1}
  vpxorq (%rdx){1to8}, %zmm0, %zmm0{%k1}
  vpxorq 72(%rdx){1to8}, %zmm9, %zmm9{%k1}
  vpxorq 80(%rdx){1to8}, %zmm10, %zmm10{%k1}
  vpxorq 16(%rdx){1to8}, %zmm2, %zmm2{%k1}
  vpxorq 48(%rdx){1to8}, %zmm6, %zmm6{%k1}
  vpxorq 128(%rdx){1to8}, %zmm16, %zmm16{%k1}
  vpxorq 56(%rdx){1to8}, %zmm7, %zmm7{%k1}
  vpxorq 120(%rdx){1to8}, %zmm15, %zmm15{%k1}
  vpxorq 96(%rdx){1to8}, %zmm12, %zmm12{%k1}
  vpxorq 88(%rdx){1to8}, %zmm11, %zmm11{%k1}
  vpxorq 64(%rdx){1to8}, %zmm8, %zmm8{%k1}
  vpxorq 104(%rdx){1to8}, %zmm13, %zmm13{%k1}
  vpxorq 112(%rdx){1to8}, %zmm14, %zmm14{%k1}
  vpxorq 24(%rdx){1to8}, %zmm3, %zmm3{%k1}
  vpxorq 8(%rdx){1to8}, %zmm1, %zmm1{%k1}
  addq $136, %rdx
Lfastpq_keccak_run8_avx512_no0:
  testl $512, %r8d
  jne Lfastpq_keccak_run8_avx512_no1
  vpxorq 32(%rcx){1to8}, %zmm4, %zmm4{%k2}
  vpxorq 24(%rcx){1to8}, %zmm3, %zmm3{%k2}
  vpxorq 96(%rcx){1to8}, %zmm12, %zmm12{%k2}
  vpxorq 88(%rcx){1to8}, %zmm11, %zmm11{%k2}
  vpxorq 120(%rcx){1to8}, %zmm15, %zmm15{%k2}
  vpxorq 64(%rcx){1to8}, %zmm8, %zmm8{%k2}
  vpxorq 112(%rcx){1to8}, %zmm14, %zmm14{%k2}
  vpxorq (%rcx){1to8}, %zmm0, %zmm0{%k2}
  vpxorq 104(%rcx){1to8}, %zmm13, %zmm13{%k2}
  vpxorq 16(%rcx){1to8}, %zmm2, %zmm2{%k2}
  vpxorq 40(%rcx){1to8}, %zmm5, %zmm5{%k2}
  vpxorq 72(%rcx){1to8}, %zmm9, %zmm9{%k2}
  vpxorq 48(%rcx){1to8}, %zmm6, %zmm6{%k2}
  vpxorq 8(%rcx){1to8}, %zmm1, %zmm1{%k2}
  vpxorq 56(%rcx){1to8}, %zmm7, %zmm7{%k2}
  vpxorq 80(%rcx){1to8}, %zmm10, %zmm10{%k2}
  vpxorq 128(%rcx){1to8}, %zmm16, %zmm16{%k2}
  addq $136, %rcx
Lfastpq_keccak_run8_avx512_no1:
  callq keccak_permute8_avx512
  vpunpcklqdq %zmm7, %zmm6, %zmm28
  vpunpcklqdq %zmm3, %zmm2, %zmm25
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm30
  vpunpcklqdq %zmm1, %zmm0, %zmm26
  vpermi2q %zmm25, %zmm26, %zmm30
  vmovdqu64 %ymm30, 3584(%rsi)
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm29
  vpermi2q %zmm25, %zmm26, %zmm29
  vmovdqu64 %ymm29, (%rsi)
  vextracti64x4 $1, %zmm29, 1792(%rsi)
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm26
  vpunpckhqdq %zmm1, %zmm0, %zmm25
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm31
  vextracti64x4 $1, %zmm30, 5376(%rsi)
  vpunpckhqdq %zmm3, %zmm2, %zmm29
  vpermi2q %zmm29, %zmm25, %zmm31
  vmovdqu64 %ymm31, 4480(%rsi)
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm27
  vextracti64x4 $1, %zmm31, 6272(%rsi)
  vpunpcklqdq %zmm5, %zmm4, %zmm30
  vpermi2q %zmm28, %zmm30, %zmm26
  vmovdqu64 %ymm26, 32(%rsi)
  vpermi2q %zmm29, %zmm25, %zmm27
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm29
  vextracti64x4 $1, %zmm27, 2688(%rsi)
  vpermi2q %zmm28, %zmm30, %zmm29
  vpunpckhqdq %zmm17, %zmm16, %zmm28
  vpunpckhqdq %zmm11, %zmm10, %zmm31
  vextracti64x4 $1, %zmm29, 5408(%rsi)
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm25
  vmovdqu64 %ymm29, 3616(%rsi)
  vpunpckhqdq %zmm9, %zmm8, %zmm29
  vpermi2q %zmm31, %zmm29, %zmm25
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm30
  vpermi2q %zmm31, %zmm29, %zmm30
  vmovdqu64 %ymm25, 4544(%rsi)
  vmovdqu64 %ymm27, 896(%rsi)
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm27
  vpunpckhqdq %zmm19, %zmm18, %zmm29
  vextracti64x4 $1, %zmm25, 6336(%rsi)
  vpermi2q %zmm29, %zmm28, %zmm27
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm31
  vpermi2q %zmm29, %zmm28, %zmm31
  vpunpckhqdq %zmm5, %zmm4, %zmm29
  vmovdqu64 %ymm31, 4608(%rsi)
  vextracti64x4 $1, %zmm27, 2816(%rsi)
  vextracti64x4 $1, %zmm31, 6400(%rsi)
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm28
  vmovdqu64 %ymm27, 1024(%rsi)
  vpunpckhqdq %zmm7, %zmm6, %zmm27
  vextracti64x4 $1, %zmm30, 2752(%rsi)
  vpunpckhqdq %zmm20, %zmm19, %zmm25
  vpunpcklqdq %zmm9, %zmm8, %zmm31
  vextracti64x4 $1, %zmm26, 1824(%rsi)
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm26
  vmovdqu64 %ymm30, 960(%rsi)
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm30
  vpermi2q %zmm27, %zmm29, %zmm30
  vmovdqu64 %ymm30, 928(%rsi)
  vextracti64x4 $1, %zmm30, 2720(%rsi)
  vpunpcklqdq %zmm19, %zmm18, %zmm30
  vextracti64x2 $2, %zmm25, 4632(%rsi)
  vmovdqu64 %xmm25, 1048(%rsi)
  vextracti64x2 $1, %zmm25, 2840(%rsi)
  vpermi2q %zmm27, %zmm29, %zmm28
  vextracti64x4 $1, %zmm28, 6304(%rsi)
  vpunpcklqdq %zmm11, %zmm10, %zmm27
  vpermi2q %zmm27, %zmm31, %zmm26
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm29
  vpermi2q %zmm27, %zmm31, %zmm29
  vextracti64x4 $1, %zmm29, 1856(%rsi)
  vpunpcklqdq %zmm17, %zmm16, %zmm27
  vmovdqu64 %ymm29, 64(%rsi)
  vpunpcklqdq %zmm15, %zmm14, %zmm29
  vmovdqu64 %ymm28, 4512(%rsi)
  vextracti64x2 $3, %zmm25, 6424(%rsi)
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm31
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm28
  vmovdqu64 %ymm26, 3648(%rsi)
  vpermi2q %zmm30, %zmm27, %zmm31
  vmovdqu64 %ymm31, 128(%rsi)
  vpermi2q %zmm30, %zmm27, %zmm28
  vpunpcklqdq %zmm13, %zmm12, %zmm30
  vpunpckhqdq %zmm15, %zmm14, %zmm25
  vextracti64x4 $1, %zmm31, 1920(%rsi)
  vextracti64x4 $1, %zmm26, 5440(%rsi)
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm27
  vpunpcklqdq %zmm20, %zmm19, %zmm26
  vmovdqa64 Lkeccak_avx512_join0(%rip), %zmm31
  vpermi2q %zmm29, %zmm30, %zmm31
  vextracti64x2 $1, %zmm26, 1944(%rsi)
  vextracti64x4 $1, %zmm31, 1888(%rsi)
  vextracti64x4 $1, %zmm28, 5504(%rsi)
  vextracti64x2 $3, %zmm26, 5528(%rsi)
  vmovdqu64 %ymm28, 3712(%rsi)
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm28
  vpermi2q %zmm29, %zmm30, %zmm28
  vmovdqa64 Lkeccak_avx512_join1(%rip), %zmm29
  vmovdqu64 %xmm26, 152(%rsi)
  vextracti64x4 $1, %zmm28, 5472(%rsi)
  vpunpckhqdq %zmm13, %zmm12, %zmm30
  vmovdqu64 %ymm28, 3680(%rsi)
  vpermi2q %zmm25, %zmm30, %zmm29
  vpermi2q %zmm25, %zmm30, %zmm27
  vmovdqu64 %ymm31, 96(%rsi)
  vmovdqu64 %ymm29, 4576(%rsi)
  vmovdqu64 %ymm27, 992(%rsi)
  vextracti64x4 $1, %zmm27, 2784(%rsi)
  vextracti64x2 $2, %zmm26, 3736(%rsi)
  vextracti64x4 $1, %zmm29, 6368(%rsi)
  addq %r9, %rsi
  decb %r8b
  jne Lfastpq_keccak_run8_avx512_block
  vmovdqa64 %zmm11, 704(%rdi)
  vmovdqa64 %zmm21, 1344(%rdi)
  vmovdqa64 %zmm0, (%rdi)
  vmovdqa64 %zmm16, 1024(%rdi)
  vmovdqa64 %zmm5, 320(%rdi)
  vmovdqa64 %zmm4, 256(%rdi)
  vmovdqa64 %zmm13, 832(%rdi)
  vmovdqa64 %zmm19, 1216(%rdi)
  vmovdqa64 %zmm3, 192(%rdi)
  vmovdqa64 %zmm2, 128(%rdi)
  vmovdqa64 %zmm6, 384(%rdi)
  vmovdqa64 %zmm23, 1472(%rdi)
  vmovdqa64 %zmm12, 768(%rdi)
  vmovdqa64 %zmm7, 448(%rdi)
  vmovdqa64 %zmm14, 896(%rdi)
  vmovdqa64 %zmm1, 64(%rdi)
  vmovdqa64 %zmm9, 576(%rdi)
  vmovdqa64 %zmm17, 1088(%rdi)
  vmovdqa64 %zmm18, 1152(%rdi)
  vmovdqa64 %zmm15, 960(%rdi)
  vmovdqa64 %zmm24, 1536(%rdi)
  vmovdqa64 %zmm22, 1408(%rdi)
  vmovdqa64 %zmm8, 512(%rdi)
  vmovdqa64 %zmm10, 640(%rdi)
  vmovdqa64 %zmm20, 1280(%rdi)
  retq
FASTP_END fastpq_keccak_run8_avx512

FASTP_TEXT keccak_permute4_avx512
/* Permutes the 4 states in vector registers 0 to 24. */
  .p2align 6
FASTP_STATIC keccak_permute4_avx512
  leaq Lkeccak_avx512_rc+192(%rip), %rax
  movq $-192, %r10
  .p2align 5
Lkeccak_permute4_avx512_round:
  vmovdqa64 %ymm3, %ymm29
  vmovdqa64 %ymm0, %ymm25
  vmovdqa64 %ymm4, %ymm27
  vpternlogq $150, %ymm13, %ymm8, %ymm29
  vmovdqa64 %ymm2, %ymm26
  vmovdqa64 %ymm1, %ymm28
  vpternlogq $150, %ymm10, %ymm5, %ymm25
  vpternlogq $150, %ymm12, %ymm7, %ymm26
  vpternlogq $150, %ymm20, %ymm15, %ymm25
  vpternlogq $150, %ymm11, %ymm6, %ymm28
  vpternlogq $150, %ymm22, %ymm17, %ymm26
  vprolq $1, %ymm26, %ymm30
  vpternlogq $150, %ymm30, %ymm25, %ymm11
  vpternlogq $150, %ymm23, %ymm18, %ymm29
  vpternlogq $150, %ymm14, %ymm9, %ymm27
  vpternlogq $150, %ymm21, %ymm16, %ymm28
  vpternlogq $150, %ymm30, %ymm25, %ymm21
  vpternlogq $150, %ymm30, %ymm25, %ymm1
  vpternlogq $150, %ymm30, %ymm25, %ymm6
  vpternlogq $150, %ymm30, %ymm25, %ymm16
  vprolq $1, %ymm25, %ymm25
  vpternlogq $150, %ymm24, %ymm19, %ymm27
  vpternlogq $150, %ymm25, %ymm29, %ymm19
  vprolq $1, %ymm27, %ymm30
  vpternlogq $150, %ymm30, %ymm26, %ymm23
  vpternlogq $150, %ymm30, %ymm26, %ymm18
  vpternlogq $150, %ymm25, %ymm29, %ymm24
  vpternlogq $150, %ymm30, %ymm26, %ymm13
  vpternlogq $150, %ymm30, %ymm26, %ymm3
  vpternlogq $150, %ymm30, %ymm26, %ymm8
  vprolq $1, %ymm28, %ymm30
  vpternlogq $150, %ymm30, %ymm27, %ymm10
  vpternlogq $150, %ymm30, %ymm27, %ymm20
  vprolq $1, %ymm29, %ymm26
  vpternlogq $150, %ymm30, %ymm27, %ymm5
  vpternlogq $150, %ymm26, %ymm28, %ymm22
  vpternlogq $150, %ymm30, %ymm27, %ymm0
  vpternlogq $150, %ymm30, %ymm27, %ymm15
  vprolq $44, %ymm6, %ymm27
  vprolq $21, %ymm18, %ymm6
  vprolq $14, %ymm24, %ymm18
  vpternlogq $150, %ymm26, %ymm28, %ymm12
  vprolq $10, %ymm11, %ymm30
  vprolq $45, %ymm16, %ymm11
  vpternlogq $150, %ymm25, %ymm29, %ymm9
  vprolq $28, %ymm3, %ymm16
  vprolq $20, %ymm9, %ymm3
  vprolq $43, %ymm12, %ymm24
  vprolq $18, %ymm20, %ymm20
  vprolq $3, %ymm10, %ymm10
  vpternlogq $150, %ymm25, %ymm29, %ymm4
  vpternlogq $150, %ymm25, %ymm29, %ymm14
  vprolq $1, %ymm1, %ymm29
  vprolq $61, %ymm22, %ymm9
  vprolq $25, %ymm13, %ymm1
  vpshufb Lkeccak_avx512_bytes1(%rip), %ymm19, %ymm13
  vpternlogq $150, %ymm26, %ymm28, %ymm7
  vprolq $41, %ymm15, %ymm15
  vprolq $6, %ymm7, %ymm19
  vmovdqa64 %ymm11, %ymm22
  vpternlogq $210, %ymm16, %ymm9, %ymm22
  vpternlogq $150, %ymm26, %ymm28, %ymm2
  vpternlogq $150, %ymm26, %ymm28, %ymm17
  vprolq $2, %ymm21, %ymm28
  vmovdqa64 %ymm24, %ymm7
  vmovdqa64 %ymm27, %ymm12
  vprolq $55, %ymm8, %ymm21
  vpternlogq $210, %ymm6, %ymm24, %ymm12
  vpternlogq $210, %ymm18, %ymm6, %ymm24
  vpternlogq $210, %ymm0, %ymm18, %ymm6
  vmovdqa64 %ymm9, %ymm26
  vpternlogq $210, %ymm27, %ymm0, %ymm18
  vpternlogq $210, %ymm3, %ymm16, %ymm9
  vpternlogq $210, %ymm10, %ymm3, %ymm16
  vpternlogq $210, %ymm11, %ymm10, %ymm3
  vpternlogq $210, %ymm26, %ymm11, %ymm10
  vpshufb Lkeccak_avx512_bytes7(%rip), %ymm23, %ymm11
  vmovdqa64 %ymm19, %ymm25
  vprolq $27, %ymm4, %ymm23
  vmovdqa64 %ymm24, %ymm26
  vprolq $15, %ymm17, %ymm4
  vmovdqa64 %ymm30, %ymm17
  vprolq $39, %ymm14, %ymm8
  vpternlogq $210, %ymm7, %ymm27, %ymm0
  vmovdqa64 %ymm29, %ymm7
  vpternlogq $210, %ymm1, %ymm19, %ymm7
  vpternlogq $210, %ymm13, %ymm1, %ymm19
  vpternlogq $210, %ymm20, %ymm13, %ymm1
  vpternlogq $210, %ymm29, %ymm20, %ymm13
  vprolq $62, %ymm2, %ymm14
  vmovdqa64 %ymm28, %ymm2
  vpternlogq $210, %ymm21, %ymm14, %ymm2
  vpternlogq $210, %ymm11, %ymm4, %ymm17
  vpternlogq $150, %ymm1, %ymm10, %ymm26
  vpxorq (%rax,%r10,1){1to4}, %ymm0, %ymm0
  vpternlogq $210, %ymm25, %ymm29, %ymm20
  vmovdqa64 %ymm4, %ymm25
  vprolq $36, %ymm5, %ymm5
  vmovdqa64 %ymm18, %ymm27
  vpternlogq $210, %ymm23, %ymm11, %ymm4
  vpternlogq $210, %ymm5, %ymm23, %ymm11
  vpternlogq $210, %ymm30, %ymm5, %ymm23
  vpternlogq $210, %ymm25, %ymm30, %ymm5
  vmovdqa64 %ymm14, %ymm29
  vpternlogq $150, %ymm20, %ymm9, %ymm27
  vpternlogq $210, %ymm8, %ymm21, %ymm14
  vmovdqa64 %ymm0, %ymm25
  vpternlogq $210, %ymm15, %ymm8, %ymm21
  vpternlogq $210, %ymm28, %ymm15, %ymm8
  vpternlogq $210, %ymm29, %ymm28, %ymm15
  vmovdqa64 %ymm12, %ymm28
  vpternlogq $150, %ymm8, %ymm17, %ymm26
  vpternlogq $150, %ymm7, %ymm16, %ymm25
  vprolq $1, %ymm26, %ymm29
  vpternlogq $150, %ymm2, %ymm11, %ymm27
  vpternlogq $150, %ymm19, %ymm3, %ymm28
  vprolq $1, %ymm27, %ymm30
  vpternlogq $150, %ymm21, %ymm5, %ymm28
  vpternlogq $150, %ymm14, %ymm23, %ymm25
  vpternlogq $150, %ymm29, %ymm25, %ymm12
  vpternlogq $150, %ymm29, %ymm25, %ymm19
  vpternlogq $150, %ymm29, %ymm25, %ymm21
  vpternlogq $150, %ymm29, %ymm25, %ymm5
  vpternlogq $150, %ymm29, %ymm25, %ymm3
  vmovdqa64 %ymm6, %ymm29
  vpternlogq $150, %ymm30, %ymm26, %ymm6
  vpternlogq $150, %ymm13, %ymm22, %ymm29
  vprolq $1, %ymm25, %ymm25
  vpternlogq $150, %ymm15, %ymm4, %ymm29
  vpternlogq $150, %ymm30, %ymm26, %ymm4
  vpternlogq $150, %ymm25, %ymm29, %ymm2
  vpternlogq $150, %ymm30, %ymm26, %ymm15
  vpternlogq $150, %ymm30, %ymm26, %ymm13
  vpternlogq $150, %ymm30, %ymm26, %ymm22
  vprolq $2, %ymm21, %ymm30
  vprolq $1, %ymm28, %ymm21
  vpternlogq $150, %ymm25, %ymm29, %ymm18
  vpternlogq $150, %ymm21, %ymm27, %ymm0
  vprolq $1, %ymm29, %ymm26
  vpternlogq $150, %ymm21, %ymm27, %ymm7
  vprolq $3, %ymm7, %ymm7
  vpternlogq $150, %ymm26, %ymm28, %ymm8
  vpternlogq $150, %ymm26, %ymm28, %ymm17
  vpternlogq $150, %ymm21, %ymm27, %ymm23
  vpternlogq $150, %ymm21, %ymm27, %ymm14
  vpternlogq $150, %ymm21, %ymm27, %ymm16
  vprolq $44, %ymm3, %ymm21
  vpternlogq $150, %ymm25, %ymm29, %ymm20
  vprolq $1, %ymm12, %ymm27
  vpternlogq $150, %ymm25, %ymm29, %ymm11
  vprolq $21, %ymm4, %ymm3
  vprolq $14, %ymm2, %ymm4
  vpternlogq $150, %ymm26, %ymm28, %ymm1
  vprolq $43, %ymm1, %ymm2
  vpternlogq $150, %ymm25, %ymm29, %ymm9
  vprolq $10, %ymm19, %ymm29
  vpshufb Lkeccak_avx512_bytes7(%rip), %ymm15, %ymm19
  vprolq $45, %ymm5, %ymm25
  vprolq $28, %ymm6, %ymm5
  vprolq $20, %ymm9, %ymm6
  vprolq $27, %ymm18, %ymm15
  vprolq $61, %ymm8, %ymm9
  vprolq $15, %ymm17, %ymm18
  vprolq $25, %ymm13, %ymm12
  vpternlogq $150, %ymm26, %ymm28, %ymm24
  vpshufb Lkeccak_avx512_bytes1(%rip), %ymm11, %ymm13
  vpternlogq $150, %ymm26, %ymm28, %ymm10
  vprolq $6, %ymm10, %ymm11
  vmovdqa64 %ymm2, %ymm10
  vmovdqa64 %ymm9, %ymm28
  vmovdqa64 %ymm25, %ymm8
  vprolq $18, %ymm14, %ymm14
  vmovdqa64 %ymm21, %ymm1
  vmovdqa64 %ymm11, %ymm26
  vpternlogq $210, %ymm3, %ymm2, %ymm1
  vpternlogq $210, %ymm4, %ymm3, %ymm2
  vpternlogq $210, %ymm0, %ymm4, %ymm3
  vpternlogq $210, %ymm21, %ymm0, %ymm4
  vpternlogq $210, %ymm5, %ymm9, %ymm8
  vpternlogq $210, %ymm6, %ymm5, %ymm9
  vpternlogq $210, %ymm7, %ymm6, %ymm5
  vpternlogq $210, %ymm10, %ymm21, %ymm0
  vprolq $55, %ymm22, %ymm21
  vprolq $39, %ymm20, %ymm22
  vmovdqa64 %ymm27, %ymm10
  vpternlogq $210, %ymm12, %ymm11, %ymm10
  vprolq $41, %ymm23, %ymm23
  vpternlogq $210, %ymm13, %ymm12, %ymm11
  vpternlogq $210, %ymm14, %ymm13, %ymm12
  vprolq $62, %ymm24, %ymm20
  vmovdqa64 %ymm30, %ymm24
  vpternlogq $210, %ymm27, %ymm14, %ymm13
  vmovdqa64 %ymm29, %ymm17
  vpternlogq $210, %ymm26, %ymm27, %ymm14
  vpternlogq $210, %ymm25, %ymm7, %ymm6
  vpternlogq $210, %ymm21, %ymm20, %ymm24
  vmovdqa64 %ymm18, %ymm26
  vpternlogq $210, %ymm19, %ymm18, %ymm17
  vpternlogq $210, %ymm15, %ymm19, %ymm18
  vmovdqa64 %ymm20, %ymm27
  vpternlogq $210, %ymm22, %ymm21, %ymm20
  vpternlogq $210, %ymm23, %ymm22, %ymm21
  vpternlogq $210, %ymm28, %ymm25, %ymm7
  vpternlogq $210, %ymm30, %ymm23, %ymm22
  vpternlogq $210, %ymm27, %ymm30, %ymm23
  vprolq $36, %ymm16, %ymm16
  vpternlogq $210, %ymm16, %ymm15, %ymm19
  vpternlogq $210, %ymm29, %ymm16, %ymm15
  vpternlogq $210, %ymm26, %ymm29, %ymm16
  vpxorq 8(%rax,%r10,1){1to4}, %ymm0, %ymm0
  addq $16, %r10
  jne Lkeccak_permute4_avx512_round
  retq
FASTP_END keccak_permute4_avx512

FASTP_TEXT fastpq_keccak_run4_avx512
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0 and to slot 1, permutes slots 0 to 3,
 * writes 168 bytes of slot j to out + 896 j and advances out by step.
 * Bits 8 and 9 of count skip in0 and in1. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run4_avx512
  vmovdqa64 576(%rdi), %ymm9
  vmovdqa64 1536(%rdi), %ymm24
  vmovdqa64 512(%rdi), %ymm8
  vmovdqa64 1216(%rdi), %ymm19
  vmovdqa64 384(%rdi), %ymm6
  vmovdqa64 1152(%rdi), %ymm18
  movl $1, %r10d
  vmovdqa64 1088(%rdi), %ymm17
  vmovdqa64 832(%rdi), %ymm13
  vmovdqa64 640(%rdi), %ymm10
  vmovdqa64 192(%rdi), %ymm3
  vmovdqa64 896(%rdi), %ymm14
  vmovdqa64 448(%rdi), %ymm7
  vmovdqa64 768(%rdi), %ymm12
  vmovdqa64 960(%rdi), %ymm15
  vmovdqa64 704(%rdi), %ymm11
  vmovdqa64 (%rdi), %ymm0
  vmovdqa64 1344(%rdi), %ymm21
  vmovdqa64 128(%rdi), %ymm2
  movl $2, %eax
  vmovdqa64 1472(%rdi), %ymm23
  kmovw %eax, %k2
  vmovdqa64 1408(%rdi), %ymm22
  kmovw %r10d, %k1
  vmovdqa64 1280(%rdi), %ymm20
  vmovdqa64 1024(%rdi), %ymm16
  vmovdqa64 320(%rdi), %ymm5
  vmovdqa64 256(%rdi), %ymm4
  vmovdqa64 64(%rdi), %ymm1
Lfastpq_keccak_run4_avx512_block:
  testl $256, %r8d
  jne Lfastpq_keccak_run4_avx512_no0
  vpxorq 16(%rdx){1to4}, %ymm2, %ymm2{%k1}
  vpxorq 48(%rdx){1to4}, %ymm6, %ymm6{%k1}
  vpxorq 8(%rdx){1to4}, %ymm1, %ymm1{%k1}
  vpxorq 80(%rdx){1to4}, %ymm10, %ymm10{%k1}
  vpxorq 112(%rdx){1to4}, %ymm14, %ymm14{%k1}
  vpxorq 120(%rdx){1to4}, %ymm15, %ymm15{%k1}
  vpxorq 32(%rdx){1to4}, %ymm4, %ymm4{%k1}
  vpxorq 64(%rdx){1to4}, %ymm8, %ymm8{%k1}
  vpxorq 88(%rdx){1to4}, %ymm11, %ymm11{%k1}
  vpxorq 72(%rdx){1to4}, %ymm9, %ymm9{%k1}
  vpxorq 56(%rdx){1to4}, %ymm7, %ymm7{%k1}
  vpxorq 40(%rdx){1to4}, %ymm5, %ymm5{%k1}
  vpxorq 24(%rdx){1to4}, %ymm3, %ymm3{%k1}
  vpxorq 104(%rdx){1to4}, %ymm13, %ymm13{%k1}
  vpxorq 96(%rdx){1to4}, %ymm12, %ymm12{%k1}
  vpxorq 128(%rdx){1to4}, %ymm16, %ymm16{%k1}
  vpxorq (%rdx){1to4}, %ymm0, %ymm0{%k1}
  addq $136, %rdx
Lfastpq_keccak_run4_avx512_no0:
  testl $512, %r8d
  jne Lfastpq_keccak_run4_avx512_no1
  vpxorq 24(%rcx){1to4}, %ymm3, %ymm3{%k2}
  vpxorq (%rcx){1to4}, %ymm0, %ymm0{%k2}
  vpxorq 120(%rcx){1to4}, %ymm15, %ymm15{%k2}
  vpxorq 64(%rcx){1to4}, %ymm8, %ymm8{%k2}
  vpxorq 8(%rcx){1to4}, %ymm1, %ymm1{%k2}
  vpxorq 16(%rcx){1to4}, %ymm2, %ymm2{%k2}
  vpxorq 32(%rcx){1to4}, %ymm4, %ymm4{%k2}
  vpxorq 40(%rcx){1to4}, %ymm5, %ymm5{%k2}
  vpxorq 72(%rcx){1to4}, %ymm9, %ymm9{%k2}
  vpxorq 104(%rcx){1to4}, %ymm13, %ymm13{%k2}
  vpxorq 128(%rcx){1to4}, %ymm16, %ymm16{%k2}
  vpxorq 80(%rcx){1to4}, %ymm10, %ymm10{%k2}
  vpxorq 88(%rcx){1to4}, %ymm11, %ymm11{%k2}
  vpxorq 112(%rcx){1to4}, %ymm14, %ymm14{%k2}
  vpxorq 48(%rcx){1to4}, %ymm6, %ymm6{%k2}
  vpxorq 56(%rcx){1to4}, %ymm7, %ymm7{%k2}
  vpxorq 96(%rcx){1to4}, %ymm12, %ymm12{%k2}
  addq $136, %rcx
Lfastpq_keccak_run4_avx512_no1:
  callq keccak_permute4_avx512
  vpunpckhqdq %ymm1, %ymm0, %ymm25
  vpunpcklqdq %ymm13, %ymm12, %ymm30
  vpunpckhqdq %ymm13, %ymm12, %ymm27
  vmovdqu64 %xmm27, 992(%rsi)
  vpunpcklqdq %ymm5, %ymm4, %ymm26
  vextracti64x2 $1, %ymm26, 1824(%rsi)
  vpunpcklqdq %ymm7, %ymm6, %ymm29
  vpunpcklqdq %ymm15, %ymm14, %ymm31
  vpunpcklqdq %ymm19, %ymm18, %ymm28
  vmovdqu64 %xmm26, 32(%rsi)
  vpunpckhqdq %ymm9, %ymm8, %ymm26
  vextracti64x2 $1, %ymm27, 2784(%rsi)
  vextracti64x2 $1, %ymm30, 1888(%rsi)
  vmovdqu64 %xmm30, 96(%rsi)
  vmovdqu64 %xmm28, 144(%rsi)
  vextracti64x2 $1, %ymm31, 1904(%rsi)
  vpunpcklqdq %ymm20, %ymm19, %ymm30
  vmovdqu64 %xmm30, 152(%rsi)
  vmovdqu64 %xmm29, 48(%rsi)
  vpunpcklqdq %ymm11, %ymm10, %ymm27
  vextracti64x2 $1, %ymm28, 1936(%rsi)
  vpunpcklqdq %ymm3, %ymm2, %ymm28
  vextracti64x2 $1, %ymm29, 1840(%rsi)
  vpunpckhqdq %ymm3, %ymm2, %ymm29
  vmovdqu64 %xmm28, 16(%rsi)
  vextracti64x2 $1, %ymm29, 2704(%rsi)
  vextracti64x2 $1, %ymm27, 1872(%rsi)
  vmovdqu64 %xmm29, 912(%rsi)
  vpunpcklqdq %ymm17, %ymm16, %ymm29
  vextracti64x2 $1, %ymm25, 2688(%rsi)
  vextracti64x2 $1, %ymm30, 1944(%rsi)
  vmovdqu64 %xmm25, 896(%rsi)
  vpunpcklqdq %ymm1, %ymm0, %ymm25
  vpunpckhqdq %ymm19, %ymm18, %ymm30
  vextracti64x2 $1, %ymm26, 2752(%rsi)
  vextracti64x2 $1, %ymm30, 2832(%rsi)
  vextracti64x2 $1, %ymm29, 1920(%rsi)
  vmovdqu64 %xmm30, 1040(%rsi)
  vpunpckhqdq %ymm5, %ymm4, %ymm30
  vextracti64x2 $1, %ymm28, 1808(%rsi)
  vpunpckhqdq %ymm7, %ymm6, %ymm28
  vextracti64x2 $1, %ymm25, 1792(%rsi)
  vmovdqu64 %xmm31, 112(%rsi)
  vmovdqu64 %xmm26, 960(%rsi)
  vextracti64x2 $1, %ymm28, 2736(%rsi)
  vpunpckhqdq %ymm11, %ymm10, %ymm26
  vpunpckhqdq %ymm20, %ymm19, %ymm31
  vextracti64x2 $1, %ymm31, 2840(%rsi)
  vmovdqu64 %xmm31, 1048(%rsi)
  vmovdqu64 %xmm28, 944(%rsi)
  vpunpcklqdq %ymm9, %ymm8, %ymm28
  vmovdqu64 %xmm27, 80(%rsi)
  vextracti64x2 $1, %ymm28, 1856(%rsi)
  vmovdqu64 %xmm28, 64(%rsi)
  vmovdqu64 %xmm26, 976(%rsi)
  vpunpckhqdq %ymm17, %ymm16, %ymm27
  vextracti64x2 $1, %ymm30, 2720(%rsi)
  vextracti64x2 $1, %ymm27, 2816(%rsi)
  vmovdqu64 %xmm25, (%rsi)
  vmovdqu64 %xmm29, 128(%rsi)
  vpunpckhqdq %ymm15, %ymm14, %ymm29
  vmovdqu64 %xmm29, 1008(%rsi)
  vmovdqu64 %xmm30, 928(%rsi)
  vextracti64x2 $1, %ymm29, 2800(%rsi)
  vmovdqu64 %xmm27, 1024(%rsi)
  vextracti64x2 $1, %ymm26, 2768(%rsi)
  addq %r9, %rsi
  decb %r8b
  jne Lfastpq_keccak_run4_avx512_block
  vmovdqa64 %ymm6, 384(%rdi)
  vmovdqa64 %ymm12, 768(%rdi)
  vmovdqa64 %ymm18, 1152(%rdi)
  vmovdqa64 %ymm16, 1024(%rdi)
  vmovdqa64 %ymm22, 1408(%rdi)
  vmovdqa64 %ymm13, 832(%rdi)
  vmovdqa64 %ymm14, 896(%rdi)
  vmovdqa64 %ymm1, 64(%rdi)
  vmovdqa64 %ymm19, 1216(%rdi)
  vmovdqa64 %ymm9, 576(%rdi)
  vmovdqa64 %ymm24, 1536(%rdi)
  vmovdqa64 %ymm17, 1088(%rdi)
  vmovdqa64 %ymm3, 192(%rdi)
  vmovdqa64 %ymm0, (%rdi)
  vmovdqa64 %ymm8, 512(%rdi)
  vmovdqa64 %ymm2, 128(%rdi)
  vmovdqa64 %ymm5, 320(%rdi)
  vmovdqa64 %ymm10, 640(%rdi)
  vmovdqa64 %ymm20, 1280(%rdi)
  vmovdqa64 %ymm11, 704(%rdi)
  vmovdqa64 %ymm21, 1344(%rdi)
  vmovdqa64 %ymm7, 448(%rdi)
  vmovdqa64 %ymm23, 1472(%rdi)
  vmovdqa64 %ymm4, 256(%rdi)
  vmovdqa64 %ymm15, 960(%rdi)
  retq
FASTP_END fastpq_keccak_run4_avx512

FASTP_TEXT keccak_permute1_avx512
/* Permutes the state in zmm0 to zmm4, five lanes per register (class Lines of gen/keccak_x86.py). */
  .p2align 6
FASTP_STATIC keccak_permute1_avx512
  vmovdqa64 Lkeccak_avx512_c4_0_1_2_3(%rip), %zmm8
  vmovdqa64 Lkeccak_avx512_c2_3_4_0_1(%rip), %zmm6
  vmovdqa64 Lkeccak_avx512_c1_2_3_4_0(%rip), %zmm5
  kmovb Lkeccak_avx512_masks+18(%rip), %k3
  leaq Lkeccak_avx512_rc+192(%rip), %rax
  movq $-192, %r10
  kmovb Lkeccak_avx512_masks+1(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c3_4_0_1_2(%rip), %zmm7
  kmovb Lkeccak_avx512_masks+8(%rip), %k2
  .p2align 5
Lkeccak_permute1_avx512_round:
  vmovdqa64 Lkeccak_avx512_c12_8_9_10_3(%rip), %zmm31
  vmovdqa64 %zmm1, %zmm29
  vpternlogq $150, %zmm3, %zmm2, %zmm29
  vpblendmq %zmm2, %zmm0, %zmm22{%k3}
  vpternlogq $150, %zmm0, %zmm4, %zmm29
  vpermq %zmm29, %zmm5, %zmm16
  vprolq $1, %zmm16, %zmm13
  vmovdqa64 Lkeccak_avx512_c9_10_3_12_8(%rip), %zmm27
  vmovdqa64 Lkeccak_avx512_c3_12_8_9_10(%rip), %zmm20
  vpblendmq %zmm4, %zmm2, %zmm2{%k3}
  vpblendmq %zmm3, %zmm1, %zmm25{%k3}
  vpermq %zmm29, %zmm8, %zmm19
  vpternlogq $150, %zmm13, %zmm19, %zmm25
  vprolvq Lkeccak_avx512_c18_10_62_25_20(%rip), %zmm25, %zmm28
  vpblendmq %zmm0, %zmm3, %zmm21{%k3}
  vpternlogq $150, %zmm13, %zmm19, %zmm2
  vprolvq Lkeccak_avx512_c41_44_61_55_27(%rip), %zmm2, %zmm23
  vpternlogq $150, %zmm13, %zmm19, %zmm22
  vprolvq Lkeccak_avx512_c0_45_6_21_39(%rip), %zmm22, %zmm14
  vpermi2q %zmm23, %zmm28, %zmm27
  vmovdqa64 %zmm27, %zmm10
  vpternlogq $150, %zmm13, %zmm19, %zmm21
  vprolvq Lkeccak_avx512_c3_1_15_28_14(%rip), %zmm21, %zmm15
  vpermi2q %zmm15, %zmm23, %zmm31
  vpblendmq %zmm1, %zmm4, %zmm25{%k3}
  vmovdqa64 Lkeccak_avx512_c10_3_12_8_9(%rip), %zmm1
  vpternlogq $150, %zmm13, %zmm19, %zmm25
  vprolvq Lkeccak_avx512_c36_2_43_56_8(%rip), %zmm25, %zmm9
  vpermi2q %zmm28, %zmm14, %zmm20
  vpermi2q %zmm9, %zmm15, %zmm1
  vpblendmq %zmm9, %zmm14, %zmm15{%k2}
  vmovdqa64 %zmm15, %zmm2
  vpternlogq $210, %zmm1, %zmm27, %zmm15
  vpternlogq $210, %zmm20, %zmm1, %zmm27
  vpternlogq $210, %zmm31, %zmm20, %zmm1
  vpternlogq $210, %zmm2, %zmm31, %zmm20
  vpermq %zmm20, %zmm8, %zmm4
  vpermq %zmm27, %zmm7, %zmm17
  vpternlogq $210, %zmm10, %zmm2, %zmm31
  vmovdqa64 %zmm17, %zmm23
  vpermq %zmm1, %zmm5, %zmm24
  vpxorq (%rax,%r10,1){1to8}, %zmm15, %zmm15{%k1}
  vpermq %zmm31, %zmm6, %zmm29
  vpternlogq $150, %zmm4, %zmm24, %zmm23
  vpternlogq $150, %zmm15, %zmm29, %zmm23
  vpermq %zmm23, %zmm6, %zmm26
  vprolq $1, %zmm26, %zmm10
  vpermq %zmm23, %zmm7, %zmm27
  vpternlogq $150, %zmm10, %zmm27, %zmm17
  vprolvq Lkeccak_avx512_c41_56_1_20_43(%rip), %zmm17, %zmm11
  vpternlogq $150, %zmm10, %zmm27, %zmm29
  vprolvq Lkeccak_avx512_c3_21_2_27_6(%rip), %zmm29, %zmm30
  vpternlogq $150, %zmm10, %zmm27, %zmm4
  vprolvq Lkeccak_avx512_c18_28_44_39_15(%rip), %zmm4, %zmm4
  vpternlogq $150, %zmm10, %zmm27, %zmm24
  vprolvq Lkeccak_avx512_c36_25_45_14_62(%rip), %zmm24, %zmm14
  vpermq %zmm4, %zmm6, %zmm1
  vmovdqa64 %zmm1, %zmm16
  vpternlogq $150, %zmm10, %zmm27, %zmm15
  vprolvq Lkeccak_avx512_c0_55_10_8_61(%rip), %zmm15, %zmm9
  vmovdqa64 %zmm9, %zmm29
  vpermq %zmm11, %zmm8, %zmm28
  vpermq %zmm14, %zmm7, %zmm20
  vmovdqa64 Lkeccak_avx512_c12_4_3_9_8(%rip), %zmm4
  vpternlogq $210, %zmm28, %zmm1, %zmm9
  vpermq %zmm30, %zmm5, %zmm27
  vpternlogq $210, %zmm27, %zmm28, %zmm1
  vpternlogq $210, %zmm20, %zmm27, %zmm28
  vpermq %zmm1, %zmm8, %zmm24
  vpermq %zmm28, %zmm7, %zmm10
  vpternlogq $210, %zmm29, %zmm20, %zmm27
  vpermq %zmm27, %zmm6, %zmm14
  vmovdqa64 %zmm24, %zmm11
  vpternlogq $210, %zmm16, %zmm29, %zmm20
  vmovdqa64 Lkeccak_avx512_c0_8_12_2_1(%rip), %zmm0
  vpxorq 8(%rax,%r10,1){1to8}, %zmm9, %zmm9{%k1}
  vpermq %zmm20, %zmm5, %zmm29
  vpternlogq $150, %zmm14, %zmm10, %zmm11
  vpternlogq $150, %zmm9, %zmm29, %zmm11
  vpermq %zmm11, %zmm5, %zmm18
  vpermq %zmm11, %zmm8, %zmm26
  vprolq $1, %zmm18, %zmm22
  vpternlogq $150, %zmm22, %zmm26, %zmm29
  vprolvq Lkeccak_avx512_c18_45_43_55_27(%rip), %zmm29, %zmm11
  vpternlogq $150, %zmm22, %zmm26, %zmm24
  vprolvq Lkeccak_avx512_c36_1_61_21_39(%rip), %zmm24, %zmm16
  vpternlogq $150, %zmm22, %zmm26, %zmm14
  vprolvq Lkeccak_avx512_c41_10_6_28_14(%rip), %zmm14, %zmm12
  vpternlogq $150, %zmm22, %zmm26, %zmm10
  vprolvq Lkeccak_avx512_c3_44_62_56_8(%rip), %zmm10, %zmm24
  vpermq %zmm24, %zmm5, %zmm13
  vmovdqa64 %zmm13, %zmm17
  vpermq %zmm11, %zmm6, %zmm24
  vmovdqa64 Lkeccak_avx512_c3_11_10_0_4(%rip), %zmm3
  vpermq %zmm16, %zmm7, %zmm20
  vpermq %zmm12, %zmm8, %zmm18
  vpternlogq $150, %zmm22, %zmm26, %zmm9
  vprolvq Lkeccak_avx512_c0_2_15_25_20(%rip), %zmm9, %zmm9
  vmovdqa64 %zmm9, %zmm27
  vpternlogq $210, %zmm24, %zmm13, %zmm9
  vpternlogq $210, %zmm20, %zmm24, %zmm13
  vpermi2q %zmm13, %zmm9, %zmm0
  vpternlogq $210, %zmm18, %zmm20, %zmm24
  vpternlogq $210, %zmm27, %zmm18, %zmm20
  vpternlogq $210, %zmm17, %zmm27, %zmm18
  vmovdqa64 Lkeccak_avx512_c1_9_8_3_2(%rip), %zmm1
  vpermi2q %zmm18, %zmm20, %zmm3
  vmovdqa64 Lkeccak_avx512_c2_10_9_4_3(%rip), %zmm2
  vpermi2q %zmm20, %zmm24, %zmm2
  vpermi2q %zmm24, %zmm13, %zmm1
  vpermi2q %zmm18, %zmm9, %zmm4
  vpxorq 16(%rax,%r10,1){1to8}, %zmm0, %zmm0{%k1}
  addq $24, %r10
  jne Lkeccak_permute1_avx512_round
  retq
FASTP_END keccak_permute1_avx512

FASTP_TEXT fastpq_keccak_run1_avx512
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0, permutes it,
 * writes 168 bytes of slot j to out + 896 j and advances out by step. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run1_avx512
  vpbroadcastq (%rdi), %zmm0
  kmovb Lkeccak_avx512_masks+2(%rip), %k1
  vpbroadcastq 1280(%rdi), %zmm1
  kmovb Lkeccak_avx512_masks+2(%rip), %k2
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  kmovb Lkeccak_avx512_masks+4(%rip), %k4
  kmovb Lkeccak_avx512_masks+8(%rip), %k5
  kmovb Lkeccak_avx512_masks+16(%rip), %k6
  vpbroadcastq 64(%rdi), %zmm0{%k1}
  kmovb Lkeccak_avx512_masks+8(%rip), %k1
  vpbroadcastq 1344(%rdi), %zmm1{%k2}
  vpbroadcastq 448(%rdi), %zmm0{%k3}
  kmovb Lkeccak_avx512_masks+16(%rip), %k2
  vpbroadcastq 128(%rdi), %zmm1{%k4}
  vpbroadcastq 1152(%rdi), %zmm0{%k5}
  vpbroadcastq 960(%rdi), %zmm2
  kmovb Lkeccak_avx512_masks+2(%rip), %k3
  vpbroadcastq 832(%rdi), %zmm1{%k1}
  vpbroadcastq 1536(%rdi), %zmm0{%k6}
  vpbroadcastq 640(%rdi), %zmm3
  kmovb Lkeccak_avx512_masks+2(%rip), %k1
  vpbroadcastq 1024(%rdi), %zmm2{%k3}
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  kmovb Lkeccak_avx512_masks+8(%rip), %k4
  kmovb Lkeccak_avx512_masks+16(%rip), %k5
  vpbroadcastq 1216(%rdi), %zmm1{%k2}
  kmovb Lkeccak_avx512_masks+4(%rip), %k2
  kmovb Lkeccak_avx512_masks+8(%rip), %k6
  vpbroadcastq 704(%rdi), %zmm3{%k1}
  vpbroadcastq 1408(%rdi), %zmm2{%k3}
  kmovb Lkeccak_avx512_masks+16(%rip), %k1
  vpbroadcastq 1088(%rdi), %zmm3{%k2}
  vpbroadcastq 512(%rdi), %zmm2{%k4}
  vpbroadcastq 320(%rdi), %zmm4
  kmovb Lkeccak_avx512_masks+2(%rip), %k2
  vpbroadcastq 192(%rdi), %zmm3{%k6}
  vpbroadcastq 896(%rdi), %zmm2{%k5}
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  vpbroadcastq 384(%rdi), %zmm4{%k2}
  kmovb Lkeccak_avx512_masks+8(%rip), %k2
  kmovb Lkeccak_avx512_masks+16(%rip), %k4
  vpbroadcastq 576(%rdi), %zmm3{%k1}
  vpbroadcastq 768(%rdi), %zmm4{%k3}
  vpbroadcastq 1472(%rdi), %zmm4{%k2}
  vpbroadcastq 256(%rdi), %zmm4{%k4}
Lfastpq_keccak_run1_avx512_block:
  vmovdqu64 (%rdx), %zmm5
  vmovdqu64 64(%rdx), %zmm6
  vmovdqu64 72(%rdx), %zmm7
  kmovb Lkeccak_avx512_masks+7(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c0_1_7_0_0(%rip), %zmm8
  kmovb Lkeccak_avx512_masks+12(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c0_0_2_13_0(%rip), %zmm9
  kmovb Lkeccak_avx512_masks+27(%rip), %k3
  vmovdqa64 Lkeccak_avx512_c7_15_0_0_6(%rip), %zmm10
  kmovb Lkeccak_avx512_masks+27(%rip), %k4
  vmovdqa64 Lkeccak_avx512_c10_11_0_3_9(%rip), %zmm11
  vpermq %zmm5, %zmm8, %zmm8{%k1}{z}
  vpermi2q %zmm6, %zmm5, %zmm9{%k2}{z}
  vpermi2q %zmm7, %zmm6, %zmm10{%k3}{z}
  vpermi2q %zmm6, %zmm5, %zmm11{%k4}{z}
  vpxorq %zmm8, %zmm0, %zmm0
  kmovb Lkeccak_avx512_masks+23(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c5_6_12_0_4(%rip), %zmm7
  vpxorq %zmm9, %zmm1, %zmm1
  addq $136, %rdx
  vpxorq %zmm10, %zmm2, %zmm2
  vpxorq %zmm11, %zmm3, %zmm3
  vpermi2q %zmm6, %zmm5, %zmm7{%k1}{z}
  vpxorq %zmm7, %zmm4, %zmm4
  callq keccak_permute1_avx512
  vmovdqa64 Lkeccak_avx512_c0_1_10_0_0_0_0_2(%rip), %zmm5
  vmovdqa64 Lkeccak_avx512_c0_0_0_3_12_8_9_0(%rip), %zmm6
  vmovdqa64 Lkeccak_avx512_c11_0_0_0_0_3_12_8(%rip), %zmm7
  vmovdqa64 Lkeccak_avx512_c0_4_0_1_10_0_0_0(%rip), %zmm8
  kmovb Lkeccak_avx512_masks+120(%rip), %k1
  kmovb Lkeccak_avx512_masks+30(%rip), %k2
  vpermi2q %zmm1, %zmm0, %zmm5
  vmovdqa64 Lkeccak_avx512_c11_0_0_0_0_3_12_8(%rip), %zmm9
  vpermi2q %zmm4, %zmm3, %zmm6
  kmovb Lkeccak_avx512_masks+30(%rip), %k3
  vpermi2q %zmm2, %zmm1, %zmm7
  vpermi2q %zmm4, %zmm3, %zmm8
  vmovdqa64 %zmm6, %zmm5{%k1}
  vmovdqa64 Lkeccak_avx512_c0_4_0_1_10_0_0_0(%rip), %zmm6
  vmovdqu64 %zmm5, (%rsi)
  vpermi2q %zmm1, %zmm0, %zmm9
  vmovdqa64 %zmm8, %zmm7{%k2}
  vmovdqu64 %zmm7, 64(%rsi)
  vpermi2q %zmm3, %zmm2, %zmm6
  vmovdqa64 %zmm6, %zmm9{%k3}
  vmovdqu64 %zmm9, 104(%rsi)
  addq %r9, %rsi
  decq %r8
  jne Lfastpq_keccak_run1_avx512_block
  kmovb Lkeccak_avx512_masks+1(%rip), %k1
  kmovb Lkeccak_avx512_masks+2(%rip), %k2
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  kmovb Lkeccak_avx512_masks+8(%rip), %k4
  kmovb Lkeccak_avx512_masks+16(%rip), %k5
  kmovb Lkeccak_avx512_masks+1(%rip), %k6
  kmovb Lkeccak_avx512_masks+2(%rip), %k7
  vmovdqu64 %zmm0, (%rdi){%k1}
  kmovb Lkeccak_avx512_masks+4(%rip), %k1
  vmovdqu64 %zmm0, 56(%rdi){%k2}
  kmovb Lkeccak_avx512_masks+8(%rip), %k2
  vmovdqu64 %zmm0, 432(%rdi){%k3}
  kmovb Lkeccak_avx512_masks+16(%rip), %k3
  vmovdqu64 %zmm0, 1128(%rdi){%k4}
  kmovb Lkeccak_avx512_masks+1(%rip), %k4
  vmovdqu64 %zmm0, 1504(%rdi){%k5}
  kmovb Lkeccak_avx512_masks+2(%rip), %k5
  vmovdqu64 %zmm1, 1280(%rdi){%k6}
  kmovb Lkeccak_avx512_masks+4(%rip), %k6
  vmovdqu64 %zmm1, 1336(%rdi){%k7}
  kmovb Lkeccak_avx512_masks+8(%rip), %k7
  vmovdqu64 %zmm1, 112(%rdi){%k1}
  kmovb Lkeccak_avx512_masks+16(%rip), %k1
  vmovdqu64 %zmm1, 808(%rdi){%k2}
  kmovb Lkeccak_avx512_masks+1(%rip), %k2
  vmovdqu64 %zmm1, 1184(%rdi){%k3}
  kmovb Lkeccak_avx512_masks+2(%rip), %k3
  vmovdqu64 %zmm2, 960(%rdi){%k4}
  kmovb Lkeccak_avx512_masks+4(%rip), %k4
  vmovdqu64 %zmm2, 1016(%rdi){%k5}
  kmovb Lkeccak_avx512_masks+8(%rip), %k5
  vmovdqu64 %zmm2, 1392(%rdi){%k6}
  kmovb Lkeccak_avx512_masks+16(%rip), %k6
  vmovdqu64 %zmm2, 488(%rdi){%k7}
  kmovb Lkeccak_avx512_masks+1(%rip), %k7
  vmovdqu64 %zmm2, 864(%rdi){%k1}
  kmovb Lkeccak_avx512_masks+2(%rip), %k1
  vmovdqu64 %zmm3, 640(%rdi){%k2}
  kmovb Lkeccak_avx512_masks+4(%rip), %k2
  vmovdqu64 %zmm3, 696(%rdi){%k3}
  kmovb Lkeccak_avx512_masks+8(%rip), %k3
  vmovdqu64 %zmm3, 1072(%rdi){%k4}
  kmovb Lkeccak_avx512_masks+16(%rip), %k4
  vmovdqu64 %zmm3, 168(%rdi){%k5}
  vmovdqu64 %zmm3, 544(%rdi){%k6}
  vmovdqu64 %zmm4, 320(%rdi){%k7}
  vmovdqu64 %zmm4, 376(%rdi){%k1}
  vmovdqu64 %zmm4, 752(%rdi){%k2}
  vmovdqu64 %zmm4, 1448(%rdi){%k3}
  vmovdqu64 %zmm4, 224(%rdi){%k4}
  retq
FASTP_END fastpq_keccak_run1_avx512

FASTP_TEXT fastpq_keccak_chain1_avx512
/* (s, out, in, count): count times adds 136 bytes to slot 0 and permutes it; then writes 64 bytes to out. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_chain1_avx512
  vpbroadcastq (%rdi), %zmm0
  kmovb Lkeccak_avx512_masks+2(%rip), %k1
  vpbroadcastq 1280(%rdi), %zmm1
  kmovb Lkeccak_avx512_masks+2(%rip), %k2
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  kmovb Lkeccak_avx512_masks+4(%rip), %k4
  kmovb Lkeccak_avx512_masks+8(%rip), %k5
  kmovb Lkeccak_avx512_masks+16(%rip), %k6
  vpbroadcastq 64(%rdi), %zmm0{%k1}
  kmovb Lkeccak_avx512_masks+8(%rip), %k1
  vpbroadcastq 1344(%rdi), %zmm1{%k2}
  vpbroadcastq 448(%rdi), %zmm0{%k3}
  kmovb Lkeccak_avx512_masks+16(%rip), %k2
  vpbroadcastq 128(%rdi), %zmm1{%k4}
  vpbroadcastq 1152(%rdi), %zmm0{%k5}
  vpbroadcastq 960(%rdi), %zmm2
  kmovb Lkeccak_avx512_masks+2(%rip), %k3
  vpbroadcastq 832(%rdi), %zmm1{%k1}
  vpbroadcastq 1536(%rdi), %zmm0{%k6}
  vpbroadcastq 640(%rdi), %zmm3
  kmovb Lkeccak_avx512_masks+2(%rip), %k1
  vpbroadcastq 1024(%rdi), %zmm2{%k3}
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  kmovb Lkeccak_avx512_masks+8(%rip), %k4
  kmovb Lkeccak_avx512_masks+16(%rip), %k5
  vpbroadcastq 1216(%rdi), %zmm1{%k2}
  kmovb Lkeccak_avx512_masks+4(%rip), %k2
  kmovb Lkeccak_avx512_masks+8(%rip), %k6
  vpbroadcastq 704(%rdi), %zmm3{%k1}
  vpbroadcastq 1408(%rdi), %zmm2{%k3}
  kmovb Lkeccak_avx512_masks+16(%rip), %k1
  vpbroadcastq 1088(%rdi), %zmm3{%k2}
  vpbroadcastq 512(%rdi), %zmm2{%k4}
  vpbroadcastq 320(%rdi), %zmm4
  kmovb Lkeccak_avx512_masks+2(%rip), %k2
  vpbroadcastq 192(%rdi), %zmm3{%k6}
  vpbroadcastq 896(%rdi), %zmm2{%k5}
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  vpbroadcastq 384(%rdi), %zmm4{%k2}
  kmovb Lkeccak_avx512_masks+8(%rip), %k2
  kmovb Lkeccak_avx512_masks+16(%rip), %k4
  vpbroadcastq 576(%rdi), %zmm3{%k1}
  vpbroadcastq 768(%rdi), %zmm4{%k3}
  vpbroadcastq 1472(%rdi), %zmm4{%k2}
  vpbroadcastq 256(%rdi), %zmm4{%k4}
Lfastpq_keccak_chain1_avx512_block:
  vmovdqu64 (%rdx), %zmm5
  vmovdqu64 64(%rdx), %zmm6
  vmovdqu64 72(%rdx), %zmm7
  kmovb Lkeccak_avx512_masks+7(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c0_1_7_0_0(%rip), %zmm8
  kmovb Lkeccak_avx512_masks+12(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c0_0_2_13_0(%rip), %zmm9
  kmovb Lkeccak_avx512_masks+27(%rip), %k3
  vmovdqa64 Lkeccak_avx512_c7_15_0_0_6(%rip), %zmm10
  kmovb Lkeccak_avx512_masks+27(%rip), %k4
  vmovdqa64 Lkeccak_avx512_c10_11_0_3_9(%rip), %zmm11
  vpermq %zmm5, %zmm8, %zmm8{%k1}{z}
  vpermi2q %zmm6, %zmm5, %zmm9{%k2}{z}
  vpermi2q %zmm7, %zmm6, %zmm10{%k3}{z}
  vpermi2q %zmm6, %zmm5, %zmm11{%k4}{z}
  vpxorq %zmm8, %zmm0, %zmm0
  kmovb Lkeccak_avx512_masks+23(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c5_6_12_0_4(%rip), %zmm7
  vpxorq %zmm9, %zmm1, %zmm1
  addq $136, %rdx
  vpxorq %zmm10, %zmm2, %zmm2
  vpxorq %zmm11, %zmm3, %zmm3
  vpermi2q %zmm6, %zmm5, %zmm7{%k1}{z}
  vpxorq %zmm7, %zmm4, %zmm4
  callq keccak_permute1_avx512
  decq %rcx
  jne Lfastpq_keccak_chain1_avx512_block
  vmovdqa64 Lkeccak_avx512_c0_1_10_0_0_0_0_2(%rip), %zmm5
  vmovdqa64 Lkeccak_avx512_c0_0_0_3_12_8_9_0(%rip), %zmm6
  kmovb Lkeccak_avx512_masks+120(%rip), %k1
  kmovb Lkeccak_avx512_masks+1(%rip), %k2
  kmovb Lkeccak_avx512_masks+2(%rip), %k3
  kmovb Lkeccak_avx512_masks+4(%rip), %k4
  vpermi2q %zmm1, %zmm0, %zmm5
  kmovb Lkeccak_avx512_masks+8(%rip), %k5
  kmovb Lkeccak_avx512_masks+16(%rip), %k6
  vpermi2q %zmm4, %zmm3, %zmm6
  vmovdqu64 %zmm0, (%rdi){%k2}
  vmovdqu64 %zmm0, 56(%rdi){%k3}
  vmovdqu64 %zmm0, 432(%rdi){%k4}
  vmovdqa64 %zmm6, %zmm5{%k1}
  kmovb Lkeccak_avx512_masks+1(%rip), %k1
  vmovdqu64 %zmm5, (%rsi)
  kmovb Lkeccak_avx512_masks+2(%rip), %k2
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  kmovb Lkeccak_avx512_masks+8(%rip), %k4
  kmovb Lkeccak_avx512_masks+16(%rip), %k7
  vmovdqu64 %zmm0, 1128(%rdi){%k5}
  vmovdqu64 %zmm0, 1504(%rdi){%k6}
  kmovb Lkeccak_avx512_masks+1(%rip), %k5
  kmovb Lkeccak_avx512_masks+2(%rip), %k6
  vmovdqu64 %zmm1, 1280(%rdi){%k1}
  kmovb Lkeccak_avx512_masks+4(%rip), %k1
  vmovdqu64 %zmm1, 1336(%rdi){%k2}
  kmovb Lkeccak_avx512_masks+8(%rip), %k2
  vmovdqu64 %zmm1, 112(%rdi){%k3}
  kmovb Lkeccak_avx512_masks+16(%rip), %k3
  vmovdqu64 %zmm1, 808(%rdi){%k4}
  kmovb Lkeccak_avx512_masks+1(%rip), %k4
  vmovdqu64 %zmm1, 1184(%rdi){%k7}
  kmovb Lkeccak_avx512_masks+2(%rip), %k7
  vmovdqu64 %zmm2, 960(%rdi){%k5}
  kmovb Lkeccak_avx512_masks+4(%rip), %k5
  vmovdqu64 %zmm2, 1016(%rdi){%k6}
  kmovb Lkeccak_avx512_masks+8(%rip), %k6
  vmovdqu64 %zmm2, 1392(%rdi){%k1}
  kmovb Lkeccak_avx512_masks+16(%rip), %k1
  vmovdqu64 %zmm2, 488(%rdi){%k2}
  kmovb Lkeccak_avx512_masks+1(%rip), %k2
  vmovdqu64 %zmm2, 864(%rdi){%k3}
  kmovb Lkeccak_avx512_masks+2(%rip), %k3
  vmovdqu64 %zmm3, 640(%rdi){%k4}
  kmovb Lkeccak_avx512_masks+4(%rip), %k4
  vmovdqu64 %zmm3, 696(%rdi){%k7}
  kmovb Lkeccak_avx512_masks+8(%rip), %k7
  vmovdqu64 %zmm3, 1072(%rdi){%k5}
  kmovb Lkeccak_avx512_masks+16(%rip), %k5
  vmovdqu64 %zmm3, 168(%rdi){%k6}
  vmovdqu64 %zmm3, 544(%rdi){%k1}
  vmovdqu64 %zmm4, 320(%rdi){%k2}
  vmovdqu64 %zmm4, 376(%rdi){%k3}
  vmovdqu64 %zmm4, 752(%rdi){%k4}
  vmovdqu64 %zmm4, 1448(%rdi){%k7}
  vmovdqu64 %zmm4, 224(%rdi){%k5}
  retq
FASTP_END fastpq_keccak_chain1_avx512

FASTP_TEXT fastpq_keccak_one136_avx512
/* (s, in, count): count times adds 136 bytes to the 25 words at s and permutes them. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one136_avx512
  vmovdqu64 (%rdi), %zmm5
  vmovdqu64 64(%rdi), %zmm6
  vmovdqu64 128(%rdi), %zmm7
  vmovdqa64 Lkeccak_avx512_c0_1_7_10_0(%rip), %zmm0
  vmovdqa64 Lkeccak_avx512_c0_0_2_13_0(%rip), %zmm1
  vmovdqa64 Lkeccak_avx512_c10_11_0_3_9(%rip), %zmm3
  vmovdqa64 Lkeccak_avx512_c5_6_12_0_4(%rip), %zmm4
  vmovdqu64 136(%rdi), %zmm8
  kmovb Lkeccak_avx512_masks+16(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c0_0_0_0_7(%rip), %zmm9
  kmovb Lkeccak_avx512_masks+19(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c4_5_0_0_3(%rip), %zmm10
  vmovdqa64 Lkeccak_avx512_c7_8_14_0_6(%rip), %zmm2
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  vmovdqa64 Lkeccak_avx512_c0_0_1_0_0(%rip), %zmm11
  kmovb Lkeccak_avx512_masks+8(%rip), %k4
  vpermi2q %zmm7, %zmm5, %zmm0
  vmovdqa64 Lkeccak_avx512_c0_0_0_7_0(%rip), %zmm12
  vpermi2q %zmm6, %zmm5, %zmm1
  vpermi2q %zmm6, %zmm5, %zmm3
  vpermi2q %zmm6, %zmm5, %zmm4
  vpermq %zmm8, %zmm9, %zmm0{%k1}
  vpermq %zmm7, %zmm10, %zmm1{%k2}
  vpermi2q %zmm7, %zmm6, %zmm2
  vpermq %zmm7, %zmm11, %zmm3{%k3}
  vpermq %zmm7, %zmm12, %zmm4{%k4}
Lfastpq_keccak_one136_avx512_block:
  vmovdqu64 (%rsi), %zmm5
  vmovdqu64 64(%rsi), %zmm6
  vmovdqu64 72(%rsi), %zmm7
  kmovb Lkeccak_avx512_masks+7(%rip), %k1
  addq $136, %rsi
  vmovdqa64 Lkeccak_avx512_c0_1_7_0_0(%rip), %zmm8
  kmovb Lkeccak_avx512_masks+12(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c0_0_2_13_0(%rip), %zmm9
  kmovb Lkeccak_avx512_masks+27(%rip), %k3
  vmovdqa64 Lkeccak_avx512_c7_15_0_0_6(%rip), %zmm10
  kmovb Lkeccak_avx512_masks+27(%rip), %k4
  vmovdqa64 Lkeccak_avx512_c10_11_0_3_9(%rip), %zmm11
  kmovb Lkeccak_avx512_masks+23(%rip), %k5
  vmovdqa64 Lkeccak_avx512_c5_6_12_0_4(%rip), %zmm12
  vpermq %zmm5, %zmm8, %zmm8{%k1}{z}
  vpermi2q %zmm6, %zmm5, %zmm9{%k2}{z}
  vpermi2q %zmm7, %zmm6, %zmm10{%k3}{z}
  vpermi2q %zmm6, %zmm5, %zmm11{%k4}{z}
  vpxorq %zmm8, %zmm0, %zmm0
  vpermi2q %zmm6, %zmm5, %zmm12{%k5}{z}
  vpxorq %zmm9, %zmm1, %zmm1
  vpxorq %zmm10, %zmm2, %zmm2
  vpxorq %zmm11, %zmm3, %zmm3
  vpxorq %zmm12, %zmm4, %zmm4
  callq keccak_permute1_avx512
  decq %rdx
  jne Lfastpq_keccak_one136_avx512_block
  vmovdqa64 Lkeccak_avx512_c0_0_3_12_8_9_0_0(%rip), %zmm5
  vmovdqa64 Lkeccak_avx512_c1_10_0_0_0_0_2_0(%rip), %zmm6
  vmovdqa64 Lkeccak_avx512_c0_1_10_0_0_0_0_2(%rip), %zmm7
  vmovdqa64 Lkeccak_avx512_c0_3_12_8_9_0_0_4(%rip), %zmm8
  vmovdqa64 Lkeccak_avx512_c0_0_0_3_12_8_9_0(%rip), %zmm9
  vmovdqa64 Lkeccak_avx512_c11_0_0_0_0_3_12_8(%rip), %zmm10
  vmovdqa64 Lkeccak_avx512_c0_4_0_1_10_0_0_0(%rip), %zmm11
  kmovb Lkeccak_avx512_masks+67(%rip), %k1
  kmovb Lkeccak_avx512_masks+128(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c0_0_0_0_0_0_0_3(%rip), %zmm12
  kmovb Lkeccak_avx512_masks+120(%rip), %k3
  kmovb Lkeccak_avx512_masks+30(%rip), %k4
  vpermi2q %zmm1, %zmm0, %zmm5
  vpermi2q %zmm3, %zmm2, %zmm6
  vpermi2q %zmm1, %zmm0, %zmm7
  vmovdqa64 Lkeccak_avx512_c10_0_0_0_0_2_0_0(%rip), %zmm13
  kmovb Lkeccak_avx512_masks+33(%rip), %k5
  vpermi2q %zmm1, %zmm0, %zmm8
  vpermi2q %zmm4, %zmm3, %zmm9
  vmovdqa64 %zmm6, %zmm5{%k1}
  vpermi2q %zmm2, %zmm1, %zmm10
  vpermi2q %zmm4, %zmm3, %zmm11
  vpermq %zmm4, %zmm12, %zmm5{%k2}
  vmovdqa64 %zmm9, %zmm7{%k3}
  vpermi2q %zmm3, %zmm2, %zmm13
  vmovdqu64 %zmm7, (%rdi)
  kmovb Lkeccak_avx512_masks+64(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c0_0_0_0_0_0_3_0(%rip), %zmm0
  vmovdqa64 %zmm11, %zmm10{%k4}
  vmovdqu64 %zmm10, 64(%rdi)
  vmovdqu64 %zmm5, 128(%rdi)
  vmovdqa64 %zmm13, %zmm8{%k5}
  vpermq %zmm4, %zmm0, %zmm8{%k1}
  vmovdqu64 %zmm8, 136(%rdi)
  retq
FASTP_END fastpq_keccak_one136_avx512

FASTP_TEXT fastpq_keccak_one168_avx512
/* (s, in, count): count times adds 168 bytes to the 25 words at s and permutes them. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one168_avx512
  vmovdqu64 (%rdi), %zmm5
  vmovdqu64 64(%rdi), %zmm6
  vmovdqu64 128(%rdi), %zmm7
  vmovdqa64 Lkeccak_avx512_c0_1_7_10_0(%rip), %zmm0
  vmovdqa64 Lkeccak_avx512_c0_0_2_13_0(%rip), %zmm1
  vmovdqa64 Lkeccak_avx512_c10_11_0_3_9(%rip), %zmm3
  vmovdqa64 Lkeccak_avx512_c5_6_12_0_4(%rip), %zmm4
  vmovdqu64 136(%rdi), %zmm8
  kmovb Lkeccak_avx512_masks+16(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c0_0_0_0_7(%rip), %zmm9
  kmovb Lkeccak_avx512_masks+19(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c4_5_0_0_3(%rip), %zmm10
  vmovdqa64 Lkeccak_avx512_c7_8_14_0_6(%rip), %zmm2
  kmovb Lkeccak_avx512_masks+4(%rip), %k3
  vmovdqa64 Lkeccak_avx512_c0_0_1_0_0(%rip), %zmm11
  kmovb Lkeccak_avx512_masks+8(%rip), %k4
  vpermi2q %zmm7, %zmm5, %zmm0
  vmovdqa64 Lkeccak_avx512_c0_0_0_7_0(%rip), %zmm12
  vpermi2q %zmm6, %zmm5, %zmm1
  vpermi2q %zmm6, %zmm5, %zmm3
  vpermi2q %zmm6, %zmm5, %zmm4
  vpermq %zmm8, %zmm9, %zmm0{%k1}
  vpermq %zmm7, %zmm10, %zmm1{%k2}
  vpermi2q %zmm7, %zmm6, %zmm2
  vpermq %zmm7, %zmm11, %zmm3{%k3}
  vpermq %zmm7, %zmm12, %zmm4{%k4}
Lfastpq_keccak_one168_avx512_block:
  vmovdqu64 (%rsi), %zmm5
  vmovdqu64 64(%rsi), %zmm6
  kmovb Lkeccak_avx512_masks+12(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c0_0_2_13_0(%rip), %zmm7
  vmovdqa64 Lkeccak_avx512_c10_11_0_3_9(%rip), %zmm8
  vmovdqu64 104(%rsi), %zmm9
  kmovb Lkeccak_avx512_masks+15(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c0_1_7_13_0(%rip), %zmm10
  addq $168, %rsi
  kmovb Lkeccak_avx512_masks+17(%rip), %k3
  vmovdqa64 Lkeccak_avx512_c7_0_0_0_6(%rip), %zmm11
  kmovb Lkeccak_avx512_masks+27(%rip), %k4
  vmovdqa64 Lkeccak_avx512_c7_11_0_0_6(%rip), %zmm12
  kmovb Lkeccak_avx512_masks+4(%rip), %k5
  vmovdqa64 Lkeccak_avx512_c0_0_4_0_0(%rip), %zmm13
  kmovb Lkeccak_avx512_masks+23(%rip), %k6
  vmovdqa64 Lkeccak_avx512_c5_6_12_0_4(%rip), %zmm14
  vpermi2q %zmm6, %zmm5, %zmm7{%k1}{z}
  vpermi2q %zmm6, %zmm5, %zmm8
  vpermi2q %zmm9, %zmm5, %zmm10{%k2}{z}
  vpermq %zmm9, %zmm11, %zmm7{%k3}
  vpermi2q %zmm9, %zmm6, %zmm12{%k4}{z}
  vpermq %zmm9, %zmm13, %zmm8{%k5}
  vpxorq %zmm10, %zmm0, %zmm0
  vpermi2q %zmm6, %zmm5, %zmm14{%k6}{z}
  vpxorq %zmm7, %zmm1, %zmm1
  vpxorq %zmm12, %zmm2, %zmm2
  vpxorq %zmm8, %zmm3, %zmm3
  vpxorq %zmm14, %zmm4, %zmm4
  callq keccak_permute1_avx512
  decq %rdx
  jne Lfastpq_keccak_one168_avx512_block
  vmovdqa64 Lkeccak_avx512_c0_0_3_12_8_9_0_0(%rip), %zmm5
  vmovdqa64 Lkeccak_avx512_c1_10_0_0_0_0_2_0(%rip), %zmm6
  vmovdqa64 Lkeccak_avx512_c0_1_10_0_0_0_0_2(%rip), %zmm7
  vmovdqa64 Lkeccak_avx512_c0_3_12_8_9_0_0_4(%rip), %zmm8
  vmovdqa64 Lkeccak_avx512_c0_0_0_3_12_8_9_0(%rip), %zmm9
  vmovdqa64 Lkeccak_avx512_c11_0_0_0_0_3_12_8(%rip), %zmm10
  vmovdqa64 Lkeccak_avx512_c0_4_0_1_10_0_0_0(%rip), %zmm11
  kmovb Lkeccak_avx512_masks+67(%rip), %k1
  kmovb Lkeccak_avx512_masks+128(%rip), %k2
  vmovdqa64 Lkeccak_avx512_c0_0_0_0_0_0_0_3(%rip), %zmm12
  kmovb Lkeccak_avx512_masks+120(%rip), %k3
  kmovb Lkeccak_avx512_masks+30(%rip), %k4
  vpermi2q %zmm1, %zmm0, %zmm5
  vpermi2q %zmm3, %zmm2, %zmm6
  vpermi2q %zmm1, %zmm0, %zmm7
  vmovdqa64 Lkeccak_avx512_c10_0_0_0_0_2_0_0(%rip), %zmm13
  kmovb Lkeccak_avx512_masks+33(%rip), %k5
  vpermi2q %zmm1, %zmm0, %zmm8
  vpermi2q %zmm4, %zmm3, %zmm9
  vmovdqa64 %zmm6, %zmm5{%k1}
  vpermi2q %zmm2, %zmm1, %zmm10
  vpermi2q %zmm4, %zmm3, %zmm11
  vpermq %zmm4, %zmm12, %zmm5{%k2}
  vmovdqa64 %zmm9, %zmm7{%k3}
  vpermi2q %zmm3, %zmm2, %zmm13
  vmovdqu64 %zmm7, (%rdi)
  kmovb Lkeccak_avx512_masks+64(%rip), %k1
  vmovdqa64 Lkeccak_avx512_c0_0_0_0_0_0_3_0(%rip), %zmm0
  vmovdqa64 %zmm11, %zmm10{%k4}
  vmovdqu64 %zmm10, 64(%rdi)
  vmovdqu64 %zmm5, 128(%rdi)
  vmovdqa64 %zmm13, %zmm8{%k5}
  vpermq %zmm4, %zmm0, %zmm8{%k1}
  vmovdqu64 %zmm8, 136(%rdi)
  retq
FASTP_END fastpq_keccak_one168_avx512

FASTP_RODATA keccak_avx512
  .p2align 6, 0
Lkeccak_avx512_top:
  .quad 0x8000000000000000
  .p2align 6, 0
Lkeccak_avx512_rc:
  .quad 0x1, 0x8082, 0x800000000000808a, 0x8000000080008000, 0x808b, 0x80000001, 0x8000000080008081, 0x8000000000008009
  .quad 0x8a, 0x88, 0x80008009, 0x8000000a, 0x8000808b, 0x800000000000008b, 0x8000000000008089, 0x8000000000008003
  .quad 0x8000000000008002, 0x8000000000000080, 0x800a, 0x800000008000000a, 0x8000000080008081, 0x8000000000008080, 0x80000001, 0x8000000080008008
  .p2align 6, 0
Lkeccak_avx512_bytes1:
  .byte 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe
  .p2align 6, 0
Lkeccak_avx512_bytes7:
  .byte 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8
  .p2align 6, 0
Lkeccak_avx512_join0:
  .quad 0x0, 0x1, 0x8, 0x9, 0x2, 0x3, 0xa, 0xb
  .p2align 6, 0
Lkeccak_avx512_join1:
  .quad 0x4, 0x5, 0xc, 0xd, 0x6, 0x7, 0xe, 0xf
  .p2align 6, 0
Lkeccak_avx512_c1_2_3_4_0:
  .quad 0x1, 0x2, 0x3, 0x4, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c2_3_4_0_1:
  .quad 0x2, 0x3, 0x4, 0x0, 0x1, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c3_4_0_1_2:
  .quad 0x3, 0x4, 0x0, 0x1, 0x2, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c4_0_1_2_3:
  .quad 0x4, 0x0, 0x1, 0x2, 0x3, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_masks:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f
  .byte 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x5b, 0x5c, 0x5d, 0x5e, 0x5f, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x7b, 0x7c, 0x7d, 0x7e, 0x7f
  .byte 0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e, 0x8f, 0x90, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9d, 0x9e, 0x9f, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac, 0xad, 0xae, 0xaf, 0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xbb, 0xbc, 0xbd, 0xbe, 0xbf
  .byte 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xcb, 0xcc, 0xcd, 0xce, 0xcf, 0xd0, 0xd1, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xdb, 0xdc, 0xdd, 0xde, 0xdf, 0xe0, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xeb, 0xec, 0xed, 0xee, 0xef, 0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xfb, 0xfc, 0xfd, 0xfe, 0xff
  .p2align 6, 0
Lkeccak_avx512_c0_45_6_21_39:
  .quad 0x0, 0x2d, 0x6, 0x15, 0x27, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c18_10_62_25_20:
  .quad 0x12, 0xa, 0x3e, 0x19, 0x14, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c41_44_61_55_27:
  .quad 0x29, 0x2c, 0x3d, 0x37, 0x1b, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c3_1_15_28_14:
  .quad 0x3, 0x1, 0xf, 0x1c, 0xe, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c36_2_43_56_8:
  .quad 0x24, 0x2, 0x2b, 0x38, 0x8, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c9_10_3_12_8:
  .quad 0x9, 0xa, 0x3, 0xc, 0x8, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c10_3_12_8_9:
  .quad 0xa, 0x3, 0xc, 0x8, 0x9, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c3_12_8_9_10:
  .quad 0x3, 0xc, 0x8, 0x9, 0xa, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c12_8_9_10_3:
  .quad 0xc, 0x8, 0x9, 0xa, 0x3, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_55_10_8_61:
  .quad 0x0, 0x37, 0xa, 0x8, 0x3d, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c41_56_1_20_43:
  .quad 0x29, 0x38, 0x1, 0x14, 0x2b, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c36_25_45_14_62:
  .quad 0x24, 0x19, 0x2d, 0xe, 0x3e, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c18_28_44_39_15:
  .quad 0x12, 0x1c, 0x2c, 0x27, 0xf, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c3_21_2_27_6:
  .quad 0x3, 0x15, 0x2, 0x1b, 0x6, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_2_15_25_20:
  .quad 0x0, 0x2, 0xf, 0x19, 0x14, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c36_1_61_21_39:
  .quad 0x24, 0x1, 0x3d, 0x15, 0x27, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c3_44_62_56_8:
  .quad 0x3, 0x2c, 0x3e, 0x38, 0x8, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c41_10_6_28_14:
  .quad 0x29, 0xa, 0x6, 0x1c, 0xe, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c18_45_43_55_27:
  .quad 0x12, 0x2d, 0x2b, 0x37, 0x1b, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_8_12_2_1:
  .quad 0x0, 0x8, 0xc, 0x2, 0x1, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c1_9_8_3_2:
  .quad 0x1, 0x9, 0x8, 0x3, 0x2, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c2_10_9_4_3:
  .quad 0x2, 0xa, 0x9, 0x4, 0x3, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c3_11_10_0_4:
  .quad 0x3, 0xb, 0xa, 0x0, 0x4, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c12_4_3_9_8:
  .quad 0xc, 0x4, 0x3, 0x9, 0x8, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_1_7_0_0:
  .quad 0x0, 0x1, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_2_13_0:
  .quad 0x0, 0x0, 0x2, 0xd, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c7_15_0_0_6:
  .quad 0x7, 0xf, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c10_11_0_3_9:
  .quad 0xa, 0xb, 0x0, 0x3, 0x9, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c5_6_12_0_4:
  .quad 0x5, 0x6, 0xc, 0x0, 0x4, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_1_10_0_0_0_0_2:
  .quad 0x0, 0x1, 0xa, 0x0, 0x0, 0x0, 0x0, 0x2
  .p2align 6, 0
Lkeccak_avx512_c0_0_0_3_12_8_9_0:
  .quad 0x0, 0x0, 0x0, 0x3, 0xc, 0x8, 0x9, 0x0
  .p2align 6, 0
Lkeccak_avx512_c11_0_0_0_0_3_12_8:
  .quad 0xb, 0x0, 0x0, 0x0, 0x0, 0x3, 0xc, 0x8
  .p2align 6, 0
Lkeccak_avx512_c0_4_0_1_10_0_0_0:
  .quad 0x0, 0x4, 0x0, 0x1, 0xa, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_1_7_10_0:
  .quad 0x0, 0x1, 0x7, 0xa, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_0_0_7:
  .quad 0x0, 0x0, 0x0, 0x0, 0x7, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c4_5_0_0_3:
  .quad 0x4, 0x5, 0x0, 0x0, 0x3, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c7_8_14_0_6:
  .quad 0x7, 0x8, 0xe, 0x0, 0x6, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_1_0_0:
  .quad 0x0, 0x0, 0x1, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_0_7_0:
  .quad 0x0, 0x0, 0x0, 0x7, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_3_12_8_9_0_0:
  .quad 0x0, 0x0, 0x3, 0xc, 0x8, 0x9, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c1_10_0_0_0_0_2_0:
  .quad 0x1, 0xa, 0x0, 0x0, 0x0, 0x0, 0x2, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_0_0_0_0_0_3:
  .quad 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3
  .p2align 6, 0
Lkeccak_avx512_c0_3_12_8_9_0_0_4:
  .quad 0x0, 0x3, 0xc, 0x8, 0x9, 0x0, 0x0, 0x4
  .p2align 6, 0
Lkeccak_avx512_c10_0_0_0_0_2_0_0:
  .quad 0xa, 0x0, 0x0, 0x0, 0x0, 0x2, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_0_0_0_0_3_0:
  .quad 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_1_7_13_0:
  .quad 0x0, 0x1, 0x7, 0xd, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c7_0_0_0_6:
  .quad 0x7, 0x0, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c7_11_0_0_6:
  .quad 0x7, 0xb, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0
  .p2align 6, 0
Lkeccak_avx512_c0_0_4_0_0:
  .quad 0x0, 0x0, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0
FASTP_TEXT
