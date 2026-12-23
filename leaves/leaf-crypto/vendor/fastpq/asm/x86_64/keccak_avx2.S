#include "fastp_asm.h"
/* Written by gen/main.py.
 * Keccak with AVX2 and BMI. */

FASTP_TEXT fastpq_keccak_seed4_avx2
/* (s, bits, seed, tail): restarts slots from 4 words of seed and tail[j]. Byte 0 of bits selects slots; bytes 1, 2
 * and 3 select those whose blocks end after 72, 136 and 168 bytes. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_seed4_avx2
  vmovq %rsi, %xmm0
  vpbroadcastq Lkeccak_avx2_top(%rip), %ymm1
  vpbroadcastq Lkeccak_avx2_top(%rip), %ymm2
  vpxor %xmm3, %xmm3, %xmm3
  vpbroadcastq %xmm0, %ymm0
  vpbroadcastq Lkeccak_avx2_top(%rip), %ymm4
  vpbroadcastq (%rdx), %ymm5
  vpsllvq Lkeccak_avx2_up8(%rip), %ymm0, %ymm6
  vpsllvq Lkeccak_avx2_up16(%rip), %ymm0, %ymm7
  vpsllvq Lkeccak_avx2_up24(%rip), %ymm0, %ymm8
  vpsllvq Lkeccak_avx2_up0(%rip), %ymm0, %ymm0
  vmovdqa (%rdi), %ymm9
  vpbroadcastq 8(%rdx), %ymm10
  vmovdqa 32(%rdi), %ymm11
  vpand %ymm1, %ymm6, %ymm6
  vpand %ymm2, %ymm7, %ymm7
  vpbroadcastq 16(%rdx), %ymm1
  vmovdqa 64(%rdi), %ymm2
  vpand %ymm4, %ymm8, %ymm8
  vpbroadcastq 24(%rdx), %ymm4
  vmovdqa 96(%rdi), %ymm12
  vblendvpd %ymm0, %ymm5, %ymm9, %ymm9
  vblendvpd %ymm0, %ymm10, %ymm11, %ymm11
  vmovdqa %ymm9, (%rdi)
  vmovdqa (%rcx), %ymm5
  vmovdqa 128(%rdi), %ymm9
  vmovdqa %ymm11, 32(%rdi)
  vmovdqa 160(%rdi), %ymm10
  vblendvpd %ymm0, %ymm1, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm4, %ymm12, %ymm12
  vmovdqa %ymm2, 64(%rdi)
  vmovdqa 192(%rdi), %ymm1
  vmovdqa 224(%rdi), %ymm2
  vblendvpd %ymm0, %ymm5, %ymm9, %ymm9
  vmovdqa %ymm12, 96(%rdi)
  vmovdqa 256(%rdi), %ymm4
  vblendvpd %ymm0, %ymm3, %ymm10, %ymm10
  vmovdqa %ymm9, 128(%rdi)
  vmovdqa 288(%rdi), %ymm5
  vmovdqa %ymm10, 160(%rdi)
  vmovdqa 320(%rdi), %ymm9
  vblendvpd %ymm0, %ymm3, %ymm1, %ymm1
  vblendvpd %ymm0, %ymm3, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm6, %ymm4, %ymm4
  vmovdqa %ymm1, 192(%rdi)
  vmovdqa 352(%rdi), %ymm1
  vmovdqa %ymm2, 224(%rdi)
  vmovdqa 384(%rdi), %ymm2
  vblendvpd %ymm0, %ymm3, %ymm5, %ymm5
  vmovdqa %ymm4, 256(%rdi)
  vmovdqa 416(%rdi), %ymm4
  vblendvpd %ymm0, %ymm3, %ymm9, %ymm9
  vmovdqa %ymm5, 288(%rdi)
  vmovdqa 448(%rdi), %ymm5
  vmovdqa %ymm9, 320(%rdi)
  vmovdqa 480(%rdi), %ymm6
  vblendvpd %ymm0, %ymm3, %ymm1, %ymm1
  vblendvpd %ymm0, %ymm3, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm3, %ymm4, %ymm4
  vmovdqa %ymm1, 352(%rdi)
  vmovdqa 512(%rdi), %ymm1
  vblendvpd %ymm0, %ymm3, %ymm5, %ymm5
  vmovdqa %ymm2, 384(%rdi)
  vmovdqa 544(%rdi), %ymm2
  vmovdqa %ymm4, 416(%rdi)
  vmovdqa 576(%rdi), %ymm4
  vblendvpd %ymm0, %ymm3, %ymm6, %ymm6
  vmovdqa %ymm5, 448(%rdi)
  vmovdqa 608(%rdi), %ymm5
  vmovdqa %ymm6, 480(%rdi)
  vmovdqa 640(%rdi), %ymm6
  vblendvpd %ymm0, %ymm7, %ymm1, %ymm1
  vblendvpd %ymm0, %ymm3, %ymm2, %ymm2
  vmovdqa %ymm1, 512(%rdi)
  vmovdqa 672(%rdi), %ymm1
  vblendvpd %ymm0, %ymm3, %ymm4, %ymm4
  vblendvpd %ymm0, %ymm3, %ymm5, %ymm5
  vmovdqa %ymm2, 544(%rdi)
  vmovdqa 704(%rdi), %ymm2
  vblendvpd %ymm0, %ymm8, %ymm6, %ymm6
  vmovdqa %ymm4, 576(%rdi)
  vmovdqa 736(%rdi), %ymm4
  vmovdqa %ymm5, 608(%rdi)
  vmovdqa 768(%rdi), %ymm5
  vmovdqa %ymm6, 640(%rdi)
  vblendvpd %ymm0, %ymm3, %ymm1, %ymm1
  vblendvpd %ymm0, %ymm3, %ymm2, %ymm2
  vmovdqa %ymm1, 672(%rdi)
  vblendvpd %ymm0, %ymm3, %ymm4, %ymm4
  vmovdqa %ymm2, 704(%rdi)
  vblendvpd %ymm0, %ymm3, %ymm5, %ymm5
  vmovdqa %ymm4, 736(%rdi)
  vmovdqa %ymm5, 768(%rdi)
  retq
FASTP_END fastpq_keccak_seed4_avx2

FASTP_TEXT fastpq_keccak_seed8_avx2
/* (s, bits, seed, tail): restarts slots from 8 words of seed and tail[j]. Byte 0 of bits selects slots; bytes 1, 2
 * and 3 select those whose blocks end after 72, 136 and 168 bytes. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_seed8_avx2
  vmovq %rsi, %xmm0
  vpbroadcastq Lkeccak_avx2_top(%rip), %ymm1
  vpbroadcastq Lkeccak_avx2_top(%rip), %ymm2
  vpxor %xmm3, %xmm3, %xmm3
  vpbroadcastq %xmm0, %ymm0
  vpbroadcastq Lkeccak_avx2_top(%rip), %ymm4
  vpbroadcastq (%rdx), %ymm5
  vpsllvq Lkeccak_avx2_up8(%rip), %ymm0, %ymm6
  vpsllvq Lkeccak_avx2_up16(%rip), %ymm0, %ymm7
  vpsllvq Lkeccak_avx2_up24(%rip), %ymm0, %ymm8
  vpsllvq Lkeccak_avx2_up0(%rip), %ymm0, %ymm0
  vmovdqa (%rdi), %ymm9
  vpbroadcastq 8(%rdx), %ymm10
  vmovdqa 32(%rdi), %ymm11
  vpand %ymm1, %ymm6, %ymm6
  vpand %ymm2, %ymm7, %ymm7
  vpbroadcastq 16(%rdx), %ymm1
  vmovdqa 64(%rdi), %ymm2
  vpand %ymm4, %ymm8, %ymm8
  vpbroadcastq 24(%rdx), %ymm4
  vmovdqa 96(%rdi), %ymm12
  vblendvpd %ymm0, %ymm5, %ymm9, %ymm9
  vblendvpd %ymm0, %ymm10, %ymm11, %ymm11
  vmovdqa %ymm9, (%rdi)
  vpbroadcastq 32(%rdx), %ymm5
  vmovdqa 128(%rdi), %ymm9
  vmovdqa %ymm11, 32(%rdi)
  vpbroadcastq 40(%rdx), %ymm10
  vmovdqa 160(%rdi), %ymm11
  vblendvpd %ymm0, %ymm1, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm4, %ymm12, %ymm12
  vmovdqa %ymm2, 64(%rdi)
  vpbroadcastq 48(%rdx), %ymm1
  vmovdqa 192(%rdi), %ymm2
  vblendvpd %ymm0, %ymm5, %ymm9, %ymm9
  vmovdqa %ymm12, 96(%rdi)
  vpbroadcastq 56(%rdx), %ymm4
  vmovdqa 224(%rdi), %ymm5
  vblendvpd %ymm0, %ymm10, %ymm11, %ymm11
  vmovdqa %ymm9, 128(%rdi)
  vmovdqa (%rcx), %ymm9
  vmovdqa 256(%rdi), %ymm10
  vmovdqa %ymm11, 160(%rdi)
  vmovdqa 288(%rdi), %ymm11
  vblendvpd %ymm0, %ymm1, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm4, %ymm5, %ymm5
  vmovdqa %ymm2, 192(%rdi)
  vmovdqa 320(%rdi), %ymm1
  vpxor %ymm9, %ymm6, %ymm6
  vmovdqa %ymm5, 224(%rdi)
  vmovdqa 352(%rdi), %ymm2
  vmovdqa 384(%rdi), %ymm4
  vblendvpd %ymm0, %ymm6, %ymm10, %ymm10
  vblendvpd %ymm0, %ymm3, %ymm11, %ymm11
  vmovdqa %ymm10, 256(%rdi)
  vmovdqa 416(%rdi), %ymm5
  vmovdqa %ymm11, 288(%rdi)
  vmovdqa 448(%rdi), %ymm6
  vblendvpd %ymm0, %ymm3, %ymm1, %ymm1
  vblendvpd %ymm0, %ymm3, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm3, %ymm4, %ymm4
  vmovdqa %ymm1, 320(%rdi)
  vmovdqa 480(%rdi), %ymm1
  vmovdqa %ymm2, 352(%rdi)
  vmovdqa 512(%rdi), %ymm2
  vmovdqa %ymm4, 384(%rdi)
  vmovdqa 544(%rdi), %ymm4
  vblendvpd %ymm0, %ymm3, %ymm5, %ymm5
  vblendvpd %ymm0, %ymm3, %ymm6, %ymm6
  vmovdqa %ymm5, 416(%rdi)
  vmovdqa 576(%rdi), %ymm5
  vmovdqa %ymm6, 448(%rdi)
  vmovdqa 608(%rdi), %ymm6
  vblendvpd %ymm0, %ymm3, %ymm1, %ymm1
  vblendvpd %ymm0, %ymm7, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm3, %ymm4, %ymm4
  vmovdqa %ymm1, 480(%rdi)
  vmovdqa 640(%rdi), %ymm1
  vmovdqa %ymm2, 512(%rdi)
  vmovdqa 672(%rdi), %ymm2
  vmovdqa %ymm4, 544(%rdi)
  vmovdqa 704(%rdi), %ymm4
  vblendvpd %ymm0, %ymm3, %ymm5, %ymm5
  vblendvpd %ymm0, %ymm3, %ymm6, %ymm6
  vmovdqa %ymm5, 576(%rdi)
  vmovdqa 736(%rdi), %ymm5
  vmovdqa %ymm6, 608(%rdi)
  vmovdqa 768(%rdi), %ymm6
  vblendvpd %ymm0, %ymm8, %ymm1, %ymm1
  vblendvpd %ymm0, %ymm3, %ymm2, %ymm2
  vblendvpd %ymm0, %ymm3, %ymm4, %ymm4
  vmovdqa %ymm1, 640(%rdi)
  vmovdqa %ymm2, 672(%rdi)
  vmovdqa %ymm4, 704(%rdi)
  vblendvpd %ymm0, %ymm3, %ymm5, %ymm5
  vblendvpd %ymm0, %ymm3, %ymm6, %ymm6
  vmovdqa %ymm5, 736(%rdi)
  vmovdqa %ymm6, 768(%rdi)
  retq
FASTP_END fastpq_keccak_seed8_avx2

FASTP_TEXT keccak_permute4_avx2
/* Permutes the four states at rdi - 128; ymm0 to 4 hold the column parities and ymm5 to 9 row 4. */
  .p2align 6
FASTP_STATIC keccak_permute4_avx2
  leaq Lkeccak_avx2_rc4+768(%rip), %rax
  movq $-768, %r10
  .p2align 5
Lkeccak_permute4_avx2_round:
  vpsrlq $63, %ymm0, %ymm14
  vpsrlq $63, %ymm4, %ymm11
  vpsrlq $63, %ymm3, %ymm12
  vpxor %ymm3, %ymm14, %ymm10
  vpaddq %ymm0, %ymm0, %ymm13
  vpxor %ymm13, %ymm10, %ymm13
  vpsrlq $63, %ymm1, %ymm10
  vpaddq %ymm3, %ymm3, %ymm14
  vpxor %ymm1, %ymm12, %ymm3
  vpsrlq $63, %ymm2, %ymm12
  vpxor %ymm0, %ymm12, %ymm12
  vpaddq %ymm2, %ymm2, %ymm0
  vpxor %ymm0, %ymm12, %ymm12
  vpxor %ymm13, %ymm9, %ymm0
  vpxor %ymm2, %ymm11, %ymm2
  vpaddq %ymm1, %ymm1, %ymm11
  vpxor %ymm14, %ymm3, %ymm14
  vpxor %ymm4, %ymm10, %ymm10
  vpsllq $50, %ymm0, %ymm9
  vpsrlq $14, %ymm0, %ymm1
  vpxor %ymm11, %ymm10, %ymm10
  vpaddq %ymm4, %ymm4, %ymm11
  vpxor %ymm11, %ymm2, %ymm11
  vpor %ymm1, %ymm9, %ymm4
  vpxor 448(%rdi), %ymm11, %ymm0
  vpsrlq $7, %ymm0, %ymm3
  vpxor 256(%rdi), %ymm14, %ymm9
  vpxor -128(%rdi), %ymm10, %ymm1
  vpsllq $36, %ymm1, %ymm2
  vpsllq $57, %ymm0, %ymm0
  vpor %ymm3, %ymm0, %ymm3
  vpsrlq $28, %ymm1, %ymm1
  vpor %ymm1, %ymm2, %ymm0
  vpxor 64(%rdi), %ymm12, %ymm1
  vpsllq $15, %ymm9, %ymm2
  vpsrlq $49, %ymm9, %ymm9
  vpor %ymm9, %ymm2, %ymm2
  vpshufb Lkeccak_avx2_bytes2(%rip), %ymm1, %ymm1
  vpandn %ymm2, %ymm1, %ymm9
  vpxor %ymm0, %ymm9, %ymm9
  vpxor (%rax,%r10,1), %ymm9, %ymm9
  vmovdqa %ymm9, -128(%rdi)
  vpandn %ymm3, %ymm2, %ymm9
  vpxor %ymm1, %ymm9, %ymm9
  vmovdqa %ymm9, 256(%rdi)
  vpandn %ymm1, %ymm0, %ymm9
  vpxor %ymm4, %ymm9, %ymm9
  vpxor 160(%rdi), %ymm13, %ymm1
  vpandn %ymm0, %ymm4, %ymm0
  vpandn %ymm4, %ymm3, %ymm4
  vpxor %ymm3, %ymm0, %ymm0
  vmovdqa %ymm0, 64(%rdi)
  vpshufb Lkeccak_avx2_bytes7(%rip), %ymm1, %ymm0
  vmovdqa %ymm9, 448(%rdi)
  vpxor 384(%rdi), %ymm12, %ymm3
  vpxor %ymm2, %ymm4, %ymm2
  vpxor %ymm14, %ymm7, %ymm9
  vpsllq $17, %ymm3, %ymm7
  vpsrlq $31, %ymm9, %ymm4
  vpsllq $33, %ymm9, %ymm9
  vpxor 192(%rdi), %ymm10, %ymm1
  vpor %ymm4, %ymm9, %ymm4
  vpsrlq $47, %ymm3, %ymm3
  vpor %ymm3, %ymm7, %ymm7
  vmovdqa %ymm2, 640(%rdi)
  vpsllq $39, %ymm1, %ymm2
  vpandn %ymm4, %ymm7, %ymm9
  vpsrlq $25, %ymm1, %ymm3
  vpor %ymm3, %ymm2, %ymm2
  vpandn %ymm2, %ymm0, %ymm1
  vpxor %ymm2, %ymm9, %ymm9
  vpandn %ymm7, %ymm2, %ymm3
  vpxor -32(%rdi), %ymm11, %ymm2
  vpxor %ymm2, %ymm1, %ymm1
  vmovdqa %ymm1, 384(%rdi)
  vpxor -96(%rdi), %ymm12, %ymm1
  vmovdqa %ymm9, 192(%rdi)
  vpandn %ymm0, %ymm2, %ymm9
  vpandn %ymm2, %ymm4, %ymm2
  vpxor %ymm7, %ymm2, %ymm2
  vpxor %ymm0, %ymm3, %ymm7
  vpxor %ymm4, %ymm9, %ymm9
  vpxor %ymm10, %ymm5, %ymm5
  vpsrlq $10, %ymm5, %ymm4
  vpsllq $54, %ymm5, %ymm5
  vmovdqa %ymm9, 160(%rdi)
  vpxor %ymm11, %ymm8, %ymm8
  vpxor 288(%rdi), %ymm11, %ymm0
  vmovdqa %ymm2, 576(%rdi)
  vpsllq $61, %ymm0, %ymm9
  vpxor 96(%rdi), %ymm14, %ymm2
  vpxor 480(%rdi), %ymm13, %ymm3
  vmovdqa %ymm7, -32(%rdi)
  vpsllq $44, %ymm3, %ymm7
  vpxor %ymm12, %ymm6, %ymm6
  vpor %ymm4, %ymm5, %ymm5
  vpsrlq $3, %ymm0, %ymm4
  vpsrlq $20, %ymm3, %ymm0
  vpor %ymm4, %ymm9, %ymm3
  vpsllq $42, %ymm2, %ymm4
  vpsrlq $22, %ymm2, %ymm9
  vpor %ymm9, %ymm4, %ymm4
  vpor %ymm0, %ymm7, %ymm7
  vpsrlq $27, %ymm1, %ymm0
  vpsllq $37, %ymm1, %ymm2
  vpandn %ymm5, %ymm7, %ymm1
  vpxor %ymm3, %ymm1, %ymm1
  vmovdqa %ymm1, -96(%rdi)
  vpandn %ymm7, %ymm3, %ymm9
  vpandn %ymm3, %ymm4, %ymm3
  vpor %ymm0, %ymm2, %ymm2
  vpxor %ymm4, %ymm9, %ymm1
  vmovdqa %ymm1, 480(%rdi)
  vpxor 224(%rdi), %ymm12, %ymm9
  vpandn %ymm2, %ymm5, %ymm12
  vpxor %ymm7, %ymm12, %ymm12
  vmovdqa %ymm12, 288(%rdi)
  vpxor 416(%rdi), %ymm14, %ymm7
  vpandn %ymm4, %ymm2, %ymm4
  vpxor %ymm5, %ymm4, %ymm4
  vpxor %ymm2, %ymm3, %ymm0
  vpsllq $46, %ymm9, %ymm3
  vpsllq $51, %ymm7, %ymm12
  vpsrlq $18, %ymm9, %ymm1
  vpsrlq $13, %ymm7, %ymm5
  vpsllq $28, %ymm8, %ymm7
  vpsrlq $36, %ymm8, %ymm9
  vpsllq $38, %ymm6, %ymm8
  vpsrlq $26, %ymm6, %ymm6
  vpxor (%rdi), %ymm13, %ymm2
  vmovdqa %ymm0, 96(%rdi)
  vpor %ymm9, %ymm7, %ymm7
  vpsrlq $1, %ymm2, %ymm0
  vpsllq $63, %ymm2, %ymm9
  vpxor 32(%rdi), %ymm10, %ymm2
  vpor %ymm5, %ymm12, %ymm5
  vmovdqa %ymm4, 512(%rdi)
  vpor %ymm1, %ymm3, %ymm3
  vpor %ymm0, %ymm9, %ymm4
  vpshufb Lkeccak_avx2_bytes1(%rip), %ymm2, %ymm0
  vpxor 352(%rdi), %ymm10, %ymm1
  vpxor -64(%rdi), %ymm14, %ymm9
  vpsllq $34, %ymm9, %ymm14
  vpsllq $13, %ymm1, %ymm12
  vpsrlq $51, %ymm1, %ymm1
  vpxor 128(%rdi), %ymm11, %ymm10
  vpsllq $27, %ymm10, %ymm2
  vpor %ymm1, %ymm12, %ymm1
  vpsrlq $37, %ymm10, %ymm12
  vpor %ymm12, %ymm2, %ymm12
  vpandn %ymm3, %ymm0, %ymm2
  vpxor 320(%rdi), %ymm13, %ymm10
  vpandn %ymm7, %ymm5, %ymm13
  vpxor %ymm3, %ymm13, %ymm13
  vpsrlq $30, %ymm9, %ymm9
  vpor %ymm9, %ymm14, %ymm14
  vpandn %ymm5, %ymm3, %ymm9
  vpxor %ymm0, %ymm9, %ymm9
  vpandn %ymm0, %ymm4, %ymm11
  vpor %ymm6, %ymm8, %ymm0
  vmovdqa %ymm9, 32(%rdi)
  vmovdqa %ymm13, 416(%rdi)
  vpsrlq $53, %ymm10, %ymm8
  vpsllq $11, %ymm10, %ymm6
  vpor %ymm8, %ymm6, %ymm8
  vpandn %ymm4, %ymm7, %ymm3
  vpxor %ymm4, %ymm2, %ymm10
  vpxor %ymm5, %ymm3, %ymm2
  vpxor 64(%rdi), %ymm2, %ymm4
  vpxor %ymm7, %ymm11, %ymm11
  vpxor 640(%rdi), %ymm13, %ymm5
  vpandn %ymm0, %ymm1, %ymm13
  vpxor 256(%rdi), %ymm9, %ymm6
  vmovdqa %ymm2, (%rdi)
  vpxor %ymm8, %ymm13, %ymm7
  vpandn %ymm1, %ymm8, %ymm13
  vmovdqa %ymm11, 224(%rdi)
  vmovdqa %ymm10, 608(%rdi)
  vpxor 448(%rdi), %ymm11, %ymm2
  vpxor 192(%rdi), %ymm5, %ymm9
  vpxor -128(%rdi), %ymm10, %ymm5
  vpxor 576(%rdi), %ymm4, %ymm4
  vpandn %ymm8, %ymm12, %ymm10
  vpxor 288(%rdi), %ymm4, %ymm4
  vpandn %ymm14, %ymm0, %ymm3
  vpxor %ymm1, %ymm3, %ymm8
  vpxor -32(%rdi), %ymm6, %ymm11
  vpxor %ymm8, %ymm4, %ymm3
  vpxor 384(%rdi), %ymm5, %ymm6
  vpxor 480(%rdi), %ymm11, %ymm1
  vpxor -96(%rdi), %ymm9, %ymm9
  vpxor 96(%rdi), %ymm6, %ymm11
  vpxor %ymm12, %ymm13, %ymm6
  vpxor %ymm14, %ymm10, %ymm5
  vpxor %ymm6, %ymm1, %ymm4
  vpsrlq $63, %ymm3, %ymm1
  vpaddq %ymm3, %ymm3, %ymm10
  vpxor %ymm4, %ymm1, %ymm1
  vpxor %ymm5, %ymm11, %ymm13
  vpandn %ymm12, %ymm14, %ymm11
  vpxor 160(%rdi), %ymm2, %ymm14
  vpxor %ymm7, %ymm9, %ymm12
  vpxor 512(%rdi), %ymm14, %ymm2
  vpxor %ymm10, %ymm1, %ymm14
  vpsrlq $63, %ymm12, %ymm1
  vpxor %ymm0, %ymm11, %ymm9
  vpxor %ymm9, %ymm2, %ymm0
  vpsrlq $63, %ymm13, %ymm11
  vpxor %ymm3, %ymm11, %ymm11
  vpsrlq $63, %ymm4, %ymm3
  vpxor %ymm13, %ymm1, %ymm2
  vpaddq %ymm13, %ymm13, %ymm1
  vpxor %ymm1, %ymm11, %ymm13
  vpaddq %ymm12, %ymm12, %ymm1
  vpsrlq $63, %ymm0, %ymm11
  vpaddq %ymm4, %ymm4, %ymm4
  vpxor %ymm0, %ymm3, %ymm10
  vpaddq %ymm0, %ymm0, %ymm3
  vpxor %ymm12, %ymm11, %ymm11
  vpxor %ymm3, %ymm11, %ymm11
  vpxor %ymm4, %ymm10, %ymm10
  vpxor %ymm1, %ymm2, %ymm12
  vpxor -96(%rdi), %ymm14, %ymm0
  vpsllq $7, %ymm0, %ymm4
  vpxor (%rdi), %ymm11, %ymm1
  vpsrlq $15, %ymm1, %ymm3
  vpsllq $49, %ymm1, %ymm1
  vpsrlq $57, %ymm0, %ymm2
  vpor %ymm3, %ymm1, %ymm3
  vpxor %ymm13, %ymm9, %ymm1
  vpor %ymm2, %ymm4, %ymm2
  vpsllq $42, %ymm1, %ymm9
  vpsrlq $22, %ymm1, %ymm4
  vpxor -32(%rdi), %ymm12, %ymm1
  vpor %ymm4, %ymm9, %ymm4
  vpxor -128(%rdi), %ymm10, %ymm0
  vpsrlq $36, %ymm0, %ymm9
  vpsllq $28, %ymm0, %ymm0
  vpor %ymm9, %ymm0, %ymm0
  vpshufb Lkeccak_avx2_bytes1(%rip), %ymm1, %ymm1
  vpandn %ymm2, %ymm1, %ymm9
  vpxor %ymm0, %ymm9, %ymm9
  vpxor 32(%rax,%r10,1), %ymm9, %ymm9
  vmovdqa %ymm9, -128(%rdi)
  vpandn %ymm3, %ymm2, %ymm9
  vpxor %ymm1, %ymm9, %ymm9
  vmovdqa %ymm9, -96(%rdi)
  vpandn %ymm0, %ymm4, %ymm9
  vpandn %ymm1, %ymm0, %ymm1
  vpxor %ymm4, %ymm1, %ymm1
  vmovdqa %ymm1, (%rdi)
  vpxor 96(%rdi), %ymm10, %ymm1
  vpandn %ymm4, %ymm3, %ymm4
  vpxor %ymm2, %ymm4, %ymm0
  vpxor %ymm3, %ymm9, %ymm3
  vmovdqa %ymm0, -64(%rdi)
  vpsrlq $33, %ymm1, %ymm0
  vpsllq $31, %ymm1, %ymm1
  vpxor %ymm14, %ymm7, %ymm4
  vpsrlq $39, %ymm4, %ymm2
  vpxor 32(%rdi), %ymm12, %ymm9
  vpsllq $9, %ymm9, %ymm7
  vmovdqa %ymm3, -32(%rdi)
  vpsllq $25, %ymm4, %ymm4
  vpsrlq $55, %ymm9, %ymm3
  vpor %ymm3, %ymm7, %ymm3
  vpor %ymm0, %ymm1, %ymm9
  vpxor 160(%rdi), %ymm13, %ymm0
  vpshufb Lkeccak_avx2_bytes6(%rip), %ymm0, %ymm7
  vpandn %ymm3, %ymm9, %ymm1
  vpor %ymm2, %ymm4, %ymm4
  vpxor %ymm7, %ymm1, %ymm2
  vpxor 64(%rdi), %ymm11, %ymm0
  vpshufb Lkeccak_avx2_bytes7(%rip), %ymm0, %ymm0
  vmovdqa %ymm2, 64(%rdi)
  vpandn %ymm9, %ymm7, %ymm1
  vpandn %ymm7, %ymm0, %ymm7
  vpxor %ymm4, %ymm7, %ymm7
  vpxor %ymm0, %ymm1, %ymm1
  vpandn %ymm0, %ymm4, %ymm0
  vpandn %ymm4, %ymm3, %ymm4
  vmovdqa %ymm7, 160(%rdi)
  vpxor 192(%rdi), %ymm14, %ymm2
  vmovdqa %ymm1, 32(%rdi)
  vpsrlq $30, %ymm2, %ymm1
  vpxor %ymm9, %ymm4, %ymm9
  vpxor 288(%rdi), %ymm11, %ymm7
  vmovdqa %ymm9, 96(%rdi)
  vpxor 480(%rdi), %ymm12, %ymm9
  vpxor %ymm3, %ymm0, %ymm0
  vpxor 256(%rdi), %ymm12, %ymm4
  vpxor %ymm12, %ymm6, %ymm12
  vpsllq $29, %ymm4, %ymm6
  vpxor %ymm10, %ymm5, %ymm3
  vpsllq $34, %ymm2, %ymm5
  vpsrlq $35, %ymm4, %ymm2
  vmovdqa %ymm0, 128(%rdi)
  vpsrlq $11, %ymm7, %ymm4
  vpor %ymm2, %ymm6, %ymm0
  vpsllq $53, %ymm7, %ymm2
  vpor %ymm1, %ymm5, %ymm1
  vpor %ymm4, %ymm2, %ymm7
  vpsrlq $18, %ymm3, %ymm4
  vpsllq $46, %ymm3, %ymm3
  vpsrlq $26, %ymm9, %ymm5
  vpxor 224(%rdi), %ymm13, %ymm6
  vpsllq $36, %ymm6, %ymm2
  vpsrlq $28, %ymm6, %ymm6
  vpor %ymm4, %ymm3, %ymm3
  vpor %ymm6, %ymm2, %ymm4
  vpandn %ymm7, %ymm1, %ymm6
  vpsllq $38, %ymm9, %ymm9
  vpandn %ymm3, %ymm4, %ymm2
  vpxor %ymm0, %ymm6, %ymm6
  vmovdqa %ymm6, 192(%rdi)
  vpxor %ymm11, %ymm8, %ymm6
  vpandn %ymm1, %ymm0, %ymm8
  vpxor %ymm3, %ymm8, %ymm8
  vpandn %ymm0, %ymm3, %ymm0
  vpor %ymm5, %ymm9, %ymm3
  vpxor 448(%rdi), %ymm13, %ymm9
  vpxor %ymm7, %ymm2, %ymm2
  vpandn %ymm4, %ymm7, %ymm5
  vmovdqa %ymm2, 256(%rdi)
  vpxor 416(%rdi), %ymm14, %ymm2
  vpxor %ymm4, %ymm0, %ymm0
  vpxor %ymm1, %ymm5, %ymm5
  vmovdqa %ymm5, 224(%rdi)
  vmovdqa %ymm0, 288(%rdi)
  vpsrlq $9, %ymm9, %ymm7
  vpsllq $55, %ymm9, %ymm9
  vpsllq $20, %ymm6, %ymm0
  vpsrlq $21, %ymm2, %ymm4
  vpxor 576(%rdi), %ymm11, %ymm1
  vpsrlq $44, %ymm6, %ymm5
  vpsllq $43, %ymm2, %ymm6
  vpsllq $19, %ymm1, %ymm11
  vmovdqa %ymm8, 320(%rdi)
  vpor %ymm5, %ymm0, %ymm8
  vpsrlq $45, %ymm1, %ymm5
  vpsrlq $34, %ymm12, %ymm1
  vpxor 512(%rdi), %ymm13, %ymm2
  vpsllq $3, %ymm2, %ymm13
  vpsllq $30, %ymm12, %ymm12
  vpor %ymm7, %ymm9, %ymm0
  vpor %ymm5, %ymm11, %ymm11
  vpor %ymm1, %ymm12, %ymm12
  vpxor 384(%rdi), %ymm10, %ymm1
  vpor %ymm4, %ymm6, %ymm9
  vpandn %ymm1, %ymm0, %ymm4
  vpandn %ymm3, %ymm1, %ymm6
  vpxor %ymm0, %ymm6, %ymm6
  vpandn %ymm0, %ymm8, %ymm5
  vpxor 640(%rdi), %ymm14, %ymm14
  vpxor 608(%rdi), %ymm10, %ymm10
  vpandn %ymm9, %ymm3, %ymm0
  vpsrlq $38, %ymm14, %ymm7
  vpxor %ymm9, %ymm5, %ymm5
  vpandn %ymm8, %ymm9, %ymm9
  vpxor %ymm1, %ymm0, %ymm0
  vpxor %ymm3, %ymm9, %ymm9
  vpxor -128(%rdi), %ymm6, %ymm3
  vpsrlq $61, %ymm2, %ymm1
  vpor %ymm1, %ymm13, %ymm13
  vpsllq $26, %ymm14, %ymm14
  vmovdqa %ymm0, 384(%rdi)
  vpsllq $5, %ymm10, %ymm1
  vpsrlq $59, %ymm10, %ymm10
  vpxor %ymm8, %ymm4, %ymm4
  vmovdqa %ymm6, 352(%rdi)
  vpor %ymm7, %ymm14, %ymm8
  vpxor -64(%rdi), %ymm9, %ymm6
  vmovdqa %ymm5, 448(%rdi)
  vpxor -32(%rdi), %ymm5, %ymm2
  vpxor 32(%rdi), %ymm3, %ymm7
  vpxor 192(%rdi), %ymm7, %ymm7
  vpor %ymm10, %ymm1, %ymm14
  vpandn %ymm13, %ymm11, %ymm5
  vpxor (%rdi), %ymm4, %ymm3
  vpxor %ymm8, %ymm5, %ymm5
  vpxor -96(%rdi), %ymm0, %ymm1
  vpxor 64(%rdi), %ymm1, %ymm10
  vpxor 160(%rdi), %ymm3, %ymm3
  vpxor %ymm5, %ymm7, %ymm0
  vpandn %ymm11, %ymm8, %ymm1
  vmovdqa %ymm9, 416(%rdi)
  vpxor %ymm12, %ymm1, %ymm9
  vpxor 320(%rdi), %ymm3, %ymm3
  vpxor 96(%rdi), %ymm6, %ymm6
  vmovdqa %ymm4, 480(%rdi)
  vpandn %ymm12, %ymm14, %ymm7
  vpxor %ymm9, %ymm3, %ymm4
  vpxor 128(%rdi), %ymm2, %ymm1
  vpxor 256(%rdi), %ymm6, %ymm2
  vpxor 288(%rdi), %ymm1, %ymm3
  vpandn %ymm14, %ymm13, %ymm1
  vpxor %ymm13, %ymm7, %ymm7
  vpandn %ymm8, %ymm12, %ymm8
  vpxor 224(%rdi), %ymm10, %ymm10
  vpxor %ymm11, %ymm1, %ymm6
  vpxor %ymm6, %ymm10, %ymm1
  vpxor %ymm7, %ymm2, %ymm2
  vpxor %ymm14, %ymm8, %ymm8
  vpxor %ymm8, %ymm3, %ymm3
  addq $64, %r10
  jne Lkeccak_permute4_avx2_round
  retq
FASTP_END keccak_permute4_avx2

FASTP_TEXT fastpq_keccak_run4_avx2
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0 and to slot 1, permutes slots 0 to 3,
 * writes 168 bytes of slot j to out + 896 j and advances out by step.
 * Bit 8 of count skips both inputs. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run4_avx2
  subq $-128, %rdi
  vmovdqa 512(%rdi), %ymm5
  vmovdqa 544(%rdi), %ymm6
  vmovdqa 576(%rdi), %ymm7
  vmovdqa 608(%rdi), %ymm8
  vmovdqa 640(%rdi), %ymm9
  vpxor -128(%rdi), %ymm5, %ymm0
  vpxor -96(%rdi), %ymm6, %ymm1
  vpxor -64(%rdi), %ymm7, %ymm2
  vpxor -32(%rdi), %ymm8, %ymm3
  vpxor (%rdi), %ymm9, %ymm4
  vpxor 32(%rdi), %ymm0, %ymm0
  vpxor 64(%rdi), %ymm1, %ymm1
  vpxor 96(%rdi), %ymm2, %ymm2
  vpxor 128(%rdi), %ymm3, %ymm3
  vpxor 160(%rdi), %ymm4, %ymm4
  vpxor 192(%rdi), %ymm0, %ymm0
  vpxor 224(%rdi), %ymm1, %ymm1
  vpxor 256(%rdi), %ymm2, %ymm2
  vpxor 288(%rdi), %ymm3, %ymm3
  vpxor 320(%rdi), %ymm4, %ymm4
  vpxor 352(%rdi), %ymm0, %ymm0
  vpxor 384(%rdi), %ymm1, %ymm1
  vpxor 416(%rdi), %ymm2, %ymm2
  vpxor 448(%rdi), %ymm3, %ymm3
  vpxor 480(%rdi), %ymm4, %ymm4
Lfastpq_keccak_run4_avx2_block:
  testl $256, %r8d
  jne Lfastpq_keccak_run4_avx2_none
  vmovq (%rdx), %xmm10
  vmovq 8(%rdx), %xmm11
  vmovq 16(%rdx), %xmm12
  vmovhps (%rcx), %xmm10, %xmm10
  vmovhps 8(%rcx), %xmm11, %xmm11
  vmovhps 16(%rcx), %xmm12, %xmm12
  vpxor %ymm10, %ymm0, %ymm0
  vpxor %ymm11, %ymm1, %ymm1
  vpxor -128(%rdi), %ymm10, %ymm10
  vmovq 24(%rdx), %xmm13
  vpxor %ymm12, %ymm2, %ymm2
  vpxor -96(%rdi), %ymm11, %ymm11
  vpxor -64(%rdi), %ymm12, %ymm12
  vmovdqa %ymm10, -128(%rdi)
  vmovq 32(%rdx), %xmm10
  vmovhps 24(%rcx), %xmm13, %xmm13
  vmovdqa %ymm11, -96(%rdi)
  vmovq 40(%rdx), %xmm11
  vmovdqa %ymm12, -64(%rdi)
  vmovhps 32(%rcx), %xmm10, %xmm10
  vpxor %ymm13, %ymm3, %ymm3
  vpxor -32(%rdi), %ymm13, %ymm13
  vmovq 48(%rdx), %xmm12
  vmovhps 40(%rcx), %xmm11, %xmm11
  vpxor %ymm10, %ymm4, %ymm4
  vpxor (%rdi), %ymm10, %ymm10
  vpxor %ymm11, %ymm0, %ymm0
  vpxor 32(%rdi), %ymm11, %ymm11
  vmovdqa %ymm13, -32(%rdi)
  vmovq 56(%rdx), %xmm13
  vmovhps 48(%rcx), %xmm12, %xmm12
  vmovdqa %ymm10, (%rdi)
  vmovq 64(%rdx), %xmm10
  vmovhps 56(%rcx), %xmm13, %xmm13
  vpxor %ymm12, %ymm1, %ymm1
  vpxor 64(%rdi), %ymm12, %ymm12
  vmovdqa %ymm11, 32(%rdi)
  vmovq 72(%rdx), %xmm11
  vmovhps 64(%rcx), %xmm10, %xmm10
  vpxor %ymm13, %ymm2, %ymm2
  vpxor 96(%rdi), %ymm13, %ymm13
  vmovdqa %ymm12, 64(%rdi)
  vmovq 80(%rdx), %xmm12
  vmovhps 72(%rcx), %xmm11, %xmm11
  vpxor %ymm10, %ymm3, %ymm3
  vpxor 128(%rdi), %ymm10, %ymm10
  vmovdqa %ymm13, 96(%rdi)
  vmovq 88(%rdx), %xmm13
  vmovhps 80(%rcx), %xmm12, %xmm12
  vpxor %ymm11, %ymm4, %ymm4
  vpxor 160(%rdi), %ymm11, %ymm11
  vmovdqa %ymm10, 128(%rdi)
  vmovq 96(%rdx), %xmm10
  vmovhps 88(%rcx), %xmm13, %xmm13
  vpxor %ymm12, %ymm0, %ymm0
  vpxor 192(%rdi), %ymm12, %ymm12
  vmovdqa %ymm11, 160(%rdi)
  vmovq 104(%rdx), %xmm11
  vmovhps 96(%rcx), %xmm10, %xmm10
  vpxor %ymm13, %ymm1, %ymm1
  vpxor 224(%rdi), %ymm13, %ymm13
  vmovdqa %ymm12, 192(%rdi)
  vmovq 112(%rdx), %xmm12
  vmovhps 104(%rcx), %xmm11, %xmm11
  vpxor %ymm10, %ymm2, %ymm2
  vpxor 256(%rdi), %ymm10, %ymm10
  vmovdqa %ymm13, 224(%rdi)
  vmovq 120(%rdx), %xmm13
  vmovhps 112(%rcx), %xmm12, %xmm12
  vpxor %ymm11, %ymm3, %ymm3
  vpxor 288(%rdi), %ymm11, %ymm11
  vmovdqa %ymm10, 256(%rdi)
  vmovq 128(%rdx), %xmm10
  vmovhps 120(%rcx), %xmm13, %xmm13
  vpxor %ymm12, %ymm4, %ymm4
  vpxor 320(%rdi), %ymm12, %ymm12
  vmovdqa %ymm11, 288(%rdi)
  addq $136, %rdx
  vmovhps 128(%rcx), %xmm10, %xmm10
  vpxor %ymm13, %ymm0, %ymm0
  vpxor 352(%rdi), %ymm13, %ymm13
  vmovdqa %ymm12, 320(%rdi)
  addq $136, %rcx
  vpxor %ymm10, %ymm1, %ymm1
  vpxor 384(%rdi), %ymm10, %ymm10
  vmovdqa %ymm13, 352(%rdi)
  vmovdqa %ymm10, 384(%rdi)
Lfastpq_keccak_run4_avx2_none:
  callq keccak_permute4_avx2
  vmovdqa -128(%rdi), %ymm10
  vmovdqa -64(%rdi), %ymm11
  vpunpcklqdq -96(%rdi), %ymm10, %ymm12
  vpunpckhqdq -96(%rdi), %ymm10, %ymm10
  vpunpcklqdq -32(%rdi), %ymm11, %ymm13
  vpunpckhqdq -32(%rdi), %ymm11, %ymm11
  vmovdqu %xmm12, (%rsi)
  vmovdqa (%rdi), %ymm14
  vextracti128 $1, %ymm12, 1792(%rsi)
  vmovdqu %xmm10, 896(%rsi)
  vextracti128 $1, %ymm10, 2688(%rsi)
  vmovdqu %xmm13, 16(%rsi)
  vmovdqa 64(%rdi), %ymm10
  vextracti128 $1, %ymm13, 1808(%rsi)
  vmovdqu %xmm11, 912(%rsi)
  vextracti128 $1, %ymm11, 2704(%rsi)
  vpunpcklqdq 32(%rdi), %ymm14, %ymm11
  vpunpckhqdq 32(%rdi), %ymm14, %ymm12
  vpunpcklqdq 96(%rdi), %ymm10, %ymm13
  vpunpckhqdq 96(%rdi), %ymm10, %ymm10
  vmovdqu %xmm11, 32(%rsi)
  vmovdqa 128(%rdi), %ymm14
  vextracti128 $1, %ymm11, 1824(%rsi)
  vmovdqu %xmm12, 928(%rsi)
  vextracti128 $1, %ymm12, 2720(%rsi)
  vmovdqu %xmm13, 48(%rsi)
  vmovdqa 192(%rdi), %ymm11
  vextracti128 $1, %ymm13, 1840(%rsi)
  vmovdqu %xmm10, 944(%rsi)
  vextracti128 $1, %ymm10, 2736(%rsi)
  vpunpcklqdq 160(%rdi), %ymm14, %ymm10
  vpunpckhqdq 160(%rdi), %ymm14, %ymm12
  vpunpcklqdq 224(%rdi), %ymm11, %ymm13
  vpunpckhqdq 224(%rdi), %ymm11, %ymm11
  vmovdqu %xmm10, 64(%rsi)
  vmovdqa 256(%rdi), %ymm14
  vextracti128 $1, %ymm10, 1856(%rsi)
  vmovdqu %xmm12, 960(%rsi)
  vextracti128 $1, %ymm12, 2752(%rsi)
  vmovdqu %xmm13, 80(%rsi)
  vmovdqa 320(%rdi), %ymm10
  vextracti128 $1, %ymm13, 1872(%rsi)
  vmovdqu %xmm11, 976(%rsi)
  vextracti128 $1, %ymm11, 2768(%rsi)
  vpunpcklqdq 288(%rdi), %ymm14, %ymm11
  vpunpckhqdq 288(%rdi), %ymm14, %ymm12
  vpunpcklqdq 352(%rdi), %ymm10, %ymm13
  vpunpckhqdq 352(%rdi), %ymm10, %ymm10
  vmovdqu %xmm11, 96(%rsi)
  vmovdqa 384(%rdi), %ymm14
  vextracti128 $1, %ymm11, 1888(%rsi)
  vmovdqu %xmm12, 992(%rsi)
  vextracti128 $1, %ymm12, 2784(%rsi)
  vmovdqu %xmm13, 112(%rsi)
  vmovdqa 448(%rdi), %ymm11
  vextracti128 $1, %ymm13, 1904(%rsi)
  vmovdqu %xmm10, 1008(%rsi)
  vextracti128 $1, %ymm10, 2800(%rsi)
  vpunpcklqdq 416(%rdi), %ymm14, %ymm10
  vpunpckhqdq 416(%rdi), %ymm14, %ymm12
  vpunpcklqdq 480(%rdi), %ymm11, %ymm13
  vpunpckhqdq 480(%rdi), %ymm11, %ymm11
  vmovdqu %xmm10, 128(%rsi)
  vmovdqa 480(%rdi), %ymm14
  vextracti128 $1, %ymm10, 1920(%rsi)
  vmovdqu %xmm12, 1024(%rsi)
  vextracti128 $1, %ymm12, 2816(%rsi)
  vmovdqu %xmm13, 144(%rsi)
  vextracti128 $1, %ymm13, 1936(%rsi)
  vmovdqu %xmm11, 1040(%rsi)
  vextracti128 $1, %ymm11, 2832(%rsi)
  vpunpcklqdq %ymm5, %ymm14, %ymm10
  vpunpckhqdq %ymm5, %ymm14, %ymm11
  vmovdqu %xmm10, 152(%rsi)
  vextracti128 $1, %ymm10, 1944(%rsi)
  vmovdqu %xmm11, 1048(%rsi)
  vextracti128 $1, %ymm11, 2840(%rsi)
  addq %r9, %rsi
  decb %r8b
  jne Lfastpq_keccak_run4_avx2_block
  vmovdqa %ymm5, 512(%rdi)
  vmovdqa %ymm6, 544(%rdi)
  vmovdqa %ymm7, 576(%rdi)
  vmovdqa %ymm8, 608(%rdi)
  vmovdqa %ymm9, 640(%rdi)
  retq
FASTP_END fastpq_keccak_run4_avx2

FASTP_TEXT keccak_permute1_avx2
/* Permutes the state at rdi - 96; rcx, rdx, rsi, r8 and r9 hold the column parities. */
  .p2align 6
FASTP_STATIC keccak_permute1_avx2
  leaq Lkeccak_avx2_rc(%rip), %rax
  .p2align 5
Lkeccak_permute1_avx2_round:
  rorxq $63, %rcx, %rbp
  rorxq $63, %r8, %r12
  rorxq $63, %rsi, %r10
  xorq %rcx, %r10
  rorxq $63, %r9, %rbx
  xorq %rdx, %r12
  rorxq $63, %rdx, %r11
  movq %r10, %r13
  xorq %r8, %rbp
  xorq %r9, %r11
  movq %rbp, %r15
  xorq 96(%rdi), %r15
  rorxq $50, %r15, %r8
  xorq %rsi, %rbx
  movq %rbx, %r14
  xorq 48(%rdi), %r14
  rorxq $43, %r14, %rdx
  movq %r12, %r9
  xorq (%rdi), %r9
  movq %r11, %r14
  andnq %r8, %rdx, %rsi
  xorq -48(%rdi), %r13
  xorq -96(%rdi), %r14
  rorxq $21, %r9, %r9
  rorxq $20, %r13, %r13
  andnq %r14, %r8, %rcx
  xorq %rdx, %rcx
  movq %rcx, -48(%rdi)
  andnq %rdx, %r9, %rcx
  xorq %r9, %rsi
  movq %rsi, 96(%rdi)
  movq %rbp, %r15
  andnq %r9, %r13, %rdx
  andnq %r13, %r14, %r9
  xorq -24(%rdi), %r15
  xorq %r13, %rcx
  xorq %r14, %rdx
  movq %rcx, (%rdi)
  movq %rbx, %rcx
  xorq -72(%rdi), %rcx
  rorxq $36, %rcx, %rsi
  movq %r10, %r14
  xorq %r8, %r9
  xorq 32(%rdi), %r14
  rorxq $19, %r14, %r14
  movq %r12, %r13
  movq %r9, 48(%rdi)
  xorq 80(%rdi), %r13
  rorxq $44, %r15, %r8
  andnq %r8, %rsi, %r9
  xorq (%rax), %rdx
  movq %rdx, -96(%rdi)
  movq %r11, %rcx
  xorq -16(%rdi), %rcx
  rorxq $61, %rcx, %rdx
  andnq %r14, %rdx, %r15
  xorq %r8, %r15
  rorxq $3, %r13, %r13
  xorq %r13, %r9
  movq %r9, -24(%rdi)
  andnq %rsi, %r13, %rcx
  andnq %r13, %r14, %r13
  movq %r10, %r9
  xorq -88(%rdi), %r9
  xorq %r14, %rcx
  movq %r15, -72(%rdi)
  movq %r12, %r14
  xorq -40(%rdi), %r14
  movq %rcx, 80(%rdi)
  xorq %rdx, %r13
  andnq %rdx, %r8, %rdx
  movq %rbp, %r15
  xorq 56(%rdi), %r15
  movq %rbx, %rcx
  xorq 8(%rdi), %rcx
  rorxq $63, %r9, %r9
  movq %r13, -16(%rdi)
  xorq %rsi, %rdx
  rorxq $56, %r15, %rsi
  movq %r11, %r15
  xorq 64(%rdi), %r15
  rorxq $46, %r15, %r15
  rorxq $39, %rcx, %r8
  movq %rbp, %r13
  xorq 16(%rdi), %rbp
  rorxq $58, %r14, %r14
  andnq %r14, %r9, %rcx
  xorq %r15, %rcx
  movq %rcx, 64(%rdi)
  movq %rdx, 32(%rdi)
  andnq %r15, %rsi, %rdx
  xorq %r8, %rdx
  andnq %rsi, %r8, %rcx
  xorq %r14, %rcx
  andnq %r8, %r14, %r8
  rorxq $25, %rbp, %rbp
  xorq %r9, %r8
  movq %r8, -40(%rdi)
  xorq -64(%rdi), %r13
  movq %r11, %r14
  xorq 24(%rdi), %r11
  andnq %r9, %r15, %r9
  rorxq $37, %r13, %r15
  movq %rbx, %r8
  xorq 88(%rdi), %r8
  movq %r12, %r13
  xorq 40(%rdi), %r13
  rorxq $49, %r13, %r13
  xorq %rsi, %r9
  movq %rcx, 56(%rdi)
  movq %r10, %rcx
  xorq -80(%rdi), %r12
  xorq 72(%rdi), %r10
  rorxq $8, %r8, %rsi
  andnq %r15, %rsi, %r8
  xorq -8(%rdi), %rcx
  rorxq $54, %rcx, %rcx
  xorq -56(%rdi), %r14
  movq %r9, 8(%rdi)
  movq %rdx, -88(%rdi)
  xorq %r13, %r8
  movq %r8, -64(%rdi)
  rorxq $28, %r14, %r14
  andnq %r14, %r15, %r9
  andnq %r13, %rcx, %rdx
  xorq %r14, %rdx
  xorq %rsi, %r9
  xorq -32(%rdi), %rbx
  andnq %rsi, %r13, %rsi
  rorxq $62, %r10, %r13
  xorq %rcx, %rsi
  andnq %rcx, %r14, %rcx
  rorxq $23, %r11, %r14
  movq %r9, -8(%rdi)
  rorxq $9, %rbx, %r10
  movq %rsi, 40(%rdi)
  xorq -48(%rdi), %r8
  xorq 48(%rdi), %r9
  xorq 96(%rdi), %rsi
  rorxq $2, %r12, %r12
  andnq %r12, %r13, %rbx
  xorq %r15, %rcx
  xorq 80(%rdi), %r8
  xorq 8(%rdi), %r8
  xorq %r14, %rbx
  movq %rdx, -56(%rdi)
  xorq (%rdi), %rdx
  andnq %rbp, %r10, %r15
  xorq -24(%rdi), %r9
  xorq -16(%rdi), %rsi
  andnq %r13, %r14, %r11
  andnq %r14, %rbp, %r14
  xorq %r10, %r14
  andnq %r10, %r12, %r10
  xorq -72(%rdi), %rdx
  xorq 64(%rdi), %r9
  xorq %r13, %r10
  movq %r10, -80(%rdi)
  xorq %rbp, %r11
  xorq 56(%rdi), %rdx
  xorq %r14, %rdx
  movq %r14, 72(%rdi)
  xorq -88(%rdi), %rsi
  xorq %r12, %r15
  movq %rcx, 88(%rdi)
  xorq -96(%rdi), %rcx
  xorq %rbx, %r8
  xorq %r11, %rsi
  rorxq $63, %r8, %r12
  xorq %r10, %r9
  xorq 32(%rdi), %rcx
  xorq -40(%rdi), %rcx
  xorq %r15, %rcx
  rorxq $63, %rcx, %rbp
  rorxq $63, %rsi, %r10
  movq %rbx, 24(%rdi)
  movq %r11, -32(%rdi)
  xorq %rcx, %r10
  rorxq $63, %r9, %rbx
  xorq %rdx, %r12
  xorq %rsi, %rbx
  movq %r10, %r13
  xorq -72(%rdi), %r13
  movq %rbx, %rcx
  movq %r15, 16(%rdi)
  rorxq $63, %rdx, %r11
  xorq %r9, %r11
  xorq %r8, %rbp
  movq %rbp, %r15
  rorxq $20, %r13, %r9
  movq %rbp, %rdx
  xorq -24(%rdi), %rdx
  movq %r12, %r13
  xorq -80(%rdi), %r15
  xorq -88(%rdi), %r13
  movq %r11, %r14
  xorq -96(%rdi), %r14
  andnq %r9, %r14, %rsi
  xorq -64(%rdi), %rcx
  rorxq $43, %rcx, %r8
  rorxq $21, %r13, %r13
  rorxq $50, %r15, %rcx
  xorq %rcx, %rsi
  andnq %r13, %r9, %r15
  movq %rsi, -64(%rdi)
  xorq %r14, %r15
  xorq 8(%rax), %r15
  andnq %r14, %rcx, %r14
  xorq %r8, %r14
  movq %rbx, %rsi
  xorq -48(%rdi), %rsi
  movq %r15, -96(%rdi)
  andnq %r8, %r13, %r15
  xorq %r9, %r15
  andnq %rcx, %r8, %r8
  movq %r14, -72(%rdi)
  xorq %r13, %r8
  movq %r8, -80(%rdi)
  movq %r11, %r9
  rorxq $36, %rsi, %r13
  xorq -40(%rdi), %r9
  rorxq $61, %r9, %rsi
  rorxq $44, %rdx, %rdx
  andnq %rsi, %rdx, %r14
  xorq %r13, %r14
  movq %r12, %rcx
  movq %r10, %r9
  xorq -56(%rdi), %r9
  xorq -32(%rdi), %rcx
  movq %r15, -88(%rdi)
  rorxq $3, %rcx, %r15
  andnq %r13, %r15, %rcx
  andnq %rdx, %r13, %r13
  xorq %r15, %r13
  movq %r13, -24(%rdi)
  rorxq $19, %r9, %r9
  xorq %r9, %rcx
  andnq %r15, %r9, %r13
  movq %rcx, -32(%rdi)
  xorq %rsi, %r13
  movq %r10, %r8
  andnq %r9, %rsi, %r9
  xorq (%rdi), %r8
  movq %r12, %r15
  xorq -16(%rdi), %r15
  rorxq $58, %r15, %r15
  rorxq $63, %r8, %rcx
  movq %r14, -56(%rdi)
  movq %rbx, %rsi
  movq %r13, -40(%rdi)
  xorq %rdx, %r9
  xorq 8(%rdi), %rsi
  rorxq $39, %rsi, %r13
  andnq %r13, %r15, %rdx
  xorq %rcx, %rdx
  movq %rbp, %r8
  xorq -8(%rdi), %r8
  movq %r11, %rsi
  xorq 16(%rdi), %rsi
  rorxq $46, %rsi, %r14
  movq %r9, -48(%rdi)
  andnq %rcx, %r14, %r9
  addq $16, %rax
  rorxq $56, %r8, %r8
  andnq %r8, %r13, %rsi
  xorq %r8, %r9
  movq %r9, 8(%rdi)
  xorq %r15, %rsi
  movq %rsi, -8(%rdi)
  movq %rdx, -16(%rdi)
  andnq %r15, %rcx, %rcx
  movq %r11, %r9
  movq %rbp, %r15
  xorq 64(%rdi), %rbp
  xorq %r14, %rcx
  movq %rcx, 16(%rdi)
  xorq 48(%rdi), %r15
  andnq %r14, %r8, %rdx
  xorq 32(%rdi), %r9
  xorq 88(%rdi), %r11
  movq %rbx, %r8
  xorq %r13, %rdx
  rorxq $37, %r15, %r14
  xorq 24(%rdi), %r8
  rorxq $25, %rbp, %rbp
  rorxq $8, %r8, %r15
  andnq %r14, %r15, %r8
  movq %r10, %rcx
  movq %r12, %rsi
  xorq 40(%rdi), %rsi
  rorxq $28, %r9, %r13
  rorxq $49, %rsi, %r9
  xorq %r9, %r8
  movq %rdx, (%rdi)
  xorq 56(%rdi), %rcx
  rorxq $54, %rcx, %rcx
  andnq %r15, %r9, %rsi
  andnq %r9, %rcx, %rdx
  andnq %r13, %r14, %r9
  xorq %rcx, %rsi
  andnq %rcx, %r13, %rcx
  xorq %r14, %rcx
  movq %rcx, 24(%rdi)
  xorq 80(%rdi), %rbx
  xorq 96(%rdi), %r12
  movq %rsi, 40(%rdi)
  xorq -80(%rdi), %rsi
  xorq %r15, %r9
  rorxq $23, %r11, %r15
  xorq %r13, %rdx
  movq %rdx, 32(%rdi)
  rorxq $2, %r12, %r12
  xorq 72(%rdi), %r10
  rorxq $62, %r10, %r11
  rorxq $9, %rbx, %r10
  andnq %r12, %r11, %r14
  xorq -96(%rdi), %rcx
  andnq %r10, %r12, %rbx
  xorq -40(%rdi), %rsi
  xorq %r11, %rbx
  xorq %r15, %r14
  andnq %r11, %r15, %r13
  xorq -56(%rdi), %rcx
  movq %r9, 56(%rdi)
  xorq %rbp, %r13
  andnq %r15, %rbp, %r15
  xorq %r10, %r15
  movq %r15, 72(%rdi)
  movq %r8, 48(%rdi)
  xorq -64(%rdi), %r9
  xorq -88(%rdi), %rdx
  xorq -48(%rdi), %rdx
  xorq -8(%rdi), %rdx
  xorq -24(%rdi), %r9
  xorq 16(%rdi), %r9
  xorq %rbx, %r9
  andnq %rbp, %r10, %r11
  xorq -16(%rdi), %rcx
  xorq %r12, %r11
  movq %r11, 64(%rdi)
  xorq %r11, %rcx
  xorq -72(%rdi), %r8
  xorq -32(%rdi), %r8
  movq %r13, 80(%rdi)
  movq %rbx, 96(%rdi)
  xorq (%rdi), %rsi
  xorq %r13, %rsi
  xorq 8(%rdi), %r8
  xorq %r15, %rdx
  movq %r14, 88(%rdi)
  xorq %r14, %r8
  cmpb $8, -8(%rax)
  jne Lkeccak_permute1_avx2_round
  retq
FASTP_END keccak_permute1_avx2

FASTP_TEXT fastpq_keccak_run1_avx2
/* (s, out, in0, in1, count, step): count times adds 136 bytes to slot 0, permutes it,
 * writes 168 bytes of slot j to out + 896 j and advances out by step.
 * Slot 0 is processed in a copy at words 100 to 124 of s, which remains there. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_run1_avx2
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  pushq %rbp
  .cfi_def_cfa %rsp, 24
  .cfi_offset %rbp, -24
  pushq %r12
  .cfi_def_cfa %rsp, 32
  .cfi_offset %r12, -32
  pushq %r13
  .cfi_def_cfa %rsp, 40
  .cfi_offset %r13, -40
  pushq %r14
  .cfi_def_cfa %rsp, 48
  .cfi_offset %r14, -48
  pushq %r15
  .cfi_def_cfa %rsp, 56
  .cfi_offset %r15, -56
  addq $896, %rdi
  vmovq %rsi, %xmm0
  vmovq %rdx, %xmm1
  vmovq -896(%rdi), %xmm2
  vmovq -832(%rdi), %xmm3
  vmovq %r8, %xmm4
  vmovq %r9, %xmm5
  vmovq -768(%rdi), %xmm6
  vmovq -704(%rdi), %xmm7
  vmovq -640(%rdi), %xmm8
  vmovhps -864(%rdi), %xmm2, %xmm2
  vmovhps -800(%rdi), %xmm3, %xmm3
  vmovhps -736(%rdi), %xmm6, %xmm6
  vmovhps -672(%rdi), %xmm7, %xmm7
  vmovhps -608(%rdi), %xmm8, %xmm8
  vmovdqu %xmm2, -96(%rdi)
  vmovdqu %xmm3, -80(%rdi)
  vmovq -576(%rdi), %xmm2
  vmovq -512(%rdi), %xmm3
  vmovdqu %xmm6, -64(%rdi)
  vmovq -448(%rdi), %xmm6
  vmovdqu %xmm7, -48(%rdi)
  vmovq -384(%rdi), %xmm7
  vmovdqu %xmm8, -32(%rdi)
  vmovq -320(%rdi), %xmm8
  vmovhps -544(%rdi), %xmm2, %xmm2
  vmovhps -480(%rdi), %xmm3, %xmm3
  vmovhps -416(%rdi), %xmm6, %xmm6
  vmovhps -352(%rdi), %xmm7, %xmm7
  vmovhps -288(%rdi), %xmm8, %xmm8
  vmovdqu %xmm2, -16(%rdi)
  vmovdqu %xmm3, (%rdi)
  vmovq -256(%rdi), %xmm2
  vmovq -192(%rdi), %xmm3
  vmovdqu %xmm6, 16(%rdi)
  vmovq -160(%rdi), %xmm6
  vmovdqu %xmm7, 32(%rdi)
  xorl %ecx, %ecx
  xorq -96(%rdi), %rcx
  vmovdqu %xmm8, 48(%rdi)
  xorl %edx, %edx
  xorq -88(%rdi), %rdx
  vmovhps -224(%rdi), %xmm2, %xmm2
  xorl %esi, %esi
  vmovhps -160(%rdi), %xmm3, %xmm3
  vmovhps -128(%rdi), %xmm6, %xmm6
  vmovdqu %xmm2, 64(%rdi)
  xorl %r8d, %r8d
  xorq -80(%rdi), %rsi
  vmovdqu %xmm3, 80(%rdi)
  xorl %r9d, %r9d
  xorq -72(%rdi), %r8
  xorq -56(%rdi), %rcx
  vmovdqu %xmm6, 88(%rdi)
  xorq -64(%rdi), %r9
  xorq -48(%rdi), %rdx
  xorq -40(%rdi), %rsi
  xorq -32(%rdi), %r8
  xorq -16(%rdi), %rcx
  xorq -24(%rdi), %r9
  xorq -8(%rdi), %rdx
  xorq (%rdi), %rsi
  xorq 8(%rdi), %r8
  xorq 24(%rdi), %rcx
  xorq 16(%rdi), %r9
  xorq 32(%rdi), %rdx
  xorq 40(%rdi), %rsi
  xorq 48(%rdi), %r8
  xorq 64(%rdi), %rcx
  xorq 56(%rdi), %r9
  xorq 72(%rdi), %rdx
  xorq 80(%rdi), %rsi
  xorq 88(%rdi), %r8
  xorq 96(%rdi), %r9
Lfastpq_keccak_run1_avx2_block:
  vmovq %xmm1, %rax
  movq (,%rax,1), %r10
  movq 8(,%rax,1), %r11
  movq 16(,%rax,1), %rbx
  movq 24(,%rax,1), %rbp
  movq 32(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r11, %rdx
  xorq %r10, -96(%rdi)
  movq 40(,%rax,1), %r10
  xorq %rbx, %rsi
  xorq %rbp, %r8
  xorq %r11, -88(%rdi)
  movq 48(,%rax,1), %r11
  xorq %r12, %r9
  xorq %rbx, -80(%rdi)
  movq 56(,%rax,1), %rbx
  xorq %rbp, -72(%rdi)
  movq 64(,%rax,1), %rbp
  xorq %r12, -64(%rdi)
  movq 72(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -56(%rdi)
  movq 80(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -48(%rdi)
  movq 88(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, -40(%rdi)
  movq 96(,%rax,1), %rbx
  xorq %rbp, %r8
  xorq %r12, %r9
  xorq %rbp, -32(%rdi)
  movq 104(,%rax,1), %rbp
  xorq %r12, -24(%rdi)
  movq 112(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -16(%rdi)
  movq 120(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -8(%rdi)
  movq 128(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, (%rdi)
  addq $136, %rax
  xorq %rbp, %r8
  xorq %rbp, 8(%rdi)
  vmovq %rax, %xmm1
  xorq %r12, %r9
  xorq %r12, 16(%rdi)
  xorq %r10, %rcx
  xorq %r10, 24(%rdi)
  xorq %r11, %rdx
  xorq %r11, 32(%rdi)
  callq keccak_permute1_avx2
  vmovq -96(%rdi), %xmm2
  vmovq -80(%rdi), %xmm3
  vmovq %xmm0, %rax
  vmovq -64(%rdi), %xmm0
  vmovq -48(%rdi), %xmm6
  vmovq -32(%rdi), %xmm7
  vmovq -16(%rdi), %xmm8
  vmovhps -88(%rdi), %xmm2, %xmm2
  vmovhps -72(%rdi), %xmm3, %xmm3
  vmovhps -56(%rdi), %xmm0, %xmm0
  vmovhps -40(%rdi), %xmm6, %xmm6
  vmovhps -24(%rdi), %xmm7, %xmm7
  vmovhps -8(%rdi), %xmm8, %xmm8
  vinserti128 $1, %xmm3, %ymm2, %ymm2
  vinserti128 $1, %xmm6, %ymm0, %ymm0
  vinserti128 $1, %xmm8, %ymm7, %ymm7
  vmovdqu %ymm2, (%rax)
  vmovq (%rdi), %xmm2
  vmovq 16(%rdi), %xmm3
  vmovdqu %ymm0, 32(%rax)
  vmovq 32(%rdi), %xmm0
  vmovq 48(%rdi), %xmm6
  vmovdqu %ymm7, 64(%rax)
  vmovq 40(%rdi), %xmm7
  vmovq 56(%rdi), %xmm8
  vmovhps 8(%rdi), %xmm2, %xmm2
  vmovhps 24(%rdi), %xmm3, %xmm3
  vmovhps 40(%rdi), %xmm0, %xmm0
  vmovhps 56(%rdi), %xmm6, %xmm6
  vmovhps 48(%rdi), %xmm7, %xmm7
  vmovhps 64(%rdi), %xmm8, %xmm8
  vinserti128 $1, %xmm3, %ymm2, %ymm2
  vinserti128 $1, %xmm6, %ymm0, %ymm0
  vinserti128 $1, %xmm8, %ymm7, %ymm7
  vmovdqu %ymm2, 96(%rax)
  vmovq %xmm5, %r10
  vmovq %xmm4, %r11
  vmovdqu %ymm0, 128(%rax)
  vmovdqu %ymm7, 136(%rax)
  addq %r10, %rax
  vmovq %rax, %xmm0
  decq %r11
  vmovq %r11, %xmm4
  jne Lfastpq_keccak_run1_avx2_block
  vmovq -96(%rdi), %xmm0
  vmovq -88(%rdi), %xmm1
  vmovq -80(%rdi), %xmm2
  vmovq -72(%rdi), %xmm3
  vmovq -64(%rdi), %xmm4
  vmovq -56(%rdi), %xmm5
  vmovq -48(%rdi), %xmm6
  vmovq %xmm0, -896(%rdi)
  vmovq -40(%rdi), %xmm0
  vmovq %xmm1, -864(%rdi)
  vmovq -32(%rdi), %xmm1
  vmovq %xmm2, -832(%rdi)
  vmovq -24(%rdi), %xmm2
  vmovq %xmm3, -800(%rdi)
  vmovq -16(%rdi), %xmm3
  vmovq %xmm4, -768(%rdi)
  vmovq -8(%rdi), %xmm4
  vmovq %xmm5, -736(%rdi)
  vmovq (%rdi), %xmm5
  vmovq %xmm6, -704(%rdi)
  vmovq 8(%rdi), %xmm6
  vmovq %xmm0, -672(%rdi)
  vmovq 16(%rdi), %xmm0
  vmovq %xmm1, -640(%rdi)
  vmovq 24(%rdi), %xmm1
  vmovq %xmm2, -608(%rdi)
  vmovq 32(%rdi), %xmm2
  vmovq %xmm3, -576(%rdi)
  vmovq 40(%rdi), %xmm3
  vmovq %xmm4, -544(%rdi)
  vmovq 48(%rdi), %xmm4
  vmovq %xmm5, -512(%rdi)
  vmovq 56(%rdi), %xmm5
  vmovq %xmm6, -480(%rdi)
  vmovq 64(%rdi), %xmm6
  vmovq %xmm0, -448(%rdi)
  vmovq 72(%rdi), %xmm0
  vmovq %xmm1, -416(%rdi)
  vmovq 80(%rdi), %xmm1
  vmovq %xmm2, -384(%rdi)
  vmovq 88(%rdi), %xmm2
  vmovq %xmm3, -352(%rdi)
  vmovq 96(%rdi), %xmm3
  vmovq %xmm4, -320(%rdi)
  vmovq %xmm5, -288(%rdi)
  vmovq %xmm6, -256(%rdi)
  vmovq %xmm0, -224(%rdi)
  vmovq %xmm1, -192(%rdi)
  vmovq %xmm2, -160(%rdi)
  vmovq %xmm3, -128(%rdi)
  vmovq 40(%rsp), %xmm0
  vmovq %xmm0, %rbx
  vmovq 32(%rsp), %xmm0
  vmovq %xmm0, %rbp
  vmovq 24(%rsp), %xmm0
  vmovq %xmm0, %r12
  vmovq 16(%rsp), %xmm0
  vmovq %xmm0, %r13
  vmovq 8(%rsp), %xmm0
  vmovq %xmm0, %r14
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %r15
  leaq 48(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  .cfi_restore %rbp
  .cfi_restore %r12
  .cfi_restore %r13
  .cfi_restore %r14
  .cfi_restore %r15
  retq
FASTP_END fastpq_keccak_run1_avx2

FASTP_TEXT fastpq_keccak_chain1_avx2
/* (s, out, in, count): count times adds 136 bytes to slot 0 and permutes it; then writes 64 bytes to out.
 * Slot 0 is processed in a copy at words 100 to 124 of s, which remains there. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_chain1_avx2
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  pushq %rbp
  .cfi_def_cfa %rsp, 24
  .cfi_offset %rbp, -24
  pushq %r12
  .cfi_def_cfa %rsp, 32
  .cfi_offset %r12, -32
  pushq %r13
  .cfi_def_cfa %rsp, 40
  .cfi_offset %r13, -40
  pushq %r14
  .cfi_def_cfa %rsp, 48
  .cfi_offset %r14, -48
  pushq %r15
  .cfi_def_cfa %rsp, 56
  .cfi_offset %r15, -56
  addq $896, %rdi
  vmovq %rsi, %xmm0
  vmovq %rdx, %xmm1
  vmovq -896(%rdi), %xmm2
  vmovq -832(%rdi), %xmm3
  vmovq %rcx, %xmm4
  vmovq -768(%rdi), %xmm5
  vmovq -704(%rdi), %xmm6
  vmovq -640(%rdi), %xmm7
  vmovhps -864(%rdi), %xmm2, %xmm2
  vmovhps -800(%rdi), %xmm3, %xmm3
  vmovhps -736(%rdi), %xmm5, %xmm5
  vmovhps -672(%rdi), %xmm6, %xmm6
  vmovhps -608(%rdi), %xmm7, %xmm7
  vmovdqu %xmm2, -96(%rdi)
  vmovdqu %xmm3, -80(%rdi)
  vmovq -576(%rdi), %xmm2
  vmovq -512(%rdi), %xmm3
  vmovdqu %xmm5, -64(%rdi)
  vmovq -448(%rdi), %xmm5
  vmovdqu %xmm6, -48(%rdi)
  vmovq -384(%rdi), %xmm6
  vmovdqu %xmm7, -32(%rdi)
  vmovq -320(%rdi), %xmm7
  vmovhps -544(%rdi), %xmm2, %xmm2
  vmovhps -480(%rdi), %xmm3, %xmm3
  vmovhps -416(%rdi), %xmm5, %xmm5
  vmovhps -352(%rdi), %xmm6, %xmm6
  vmovhps -288(%rdi), %xmm7, %xmm7
  vmovdqu %xmm2, -16(%rdi)
  vmovdqu %xmm3, (%rdi)
  vmovq -256(%rdi), %xmm2
  vmovq -192(%rdi), %xmm3
  vmovdqu %xmm5, 16(%rdi)
  vmovq -160(%rdi), %xmm5
  vmovdqu %xmm6, 32(%rdi)
  xorl %ecx, %ecx
  xorq -96(%rdi), %rcx
  vmovdqu %xmm7, 48(%rdi)
  xorl %edx, %edx
  xorq -88(%rdi), %rdx
  vmovhps -224(%rdi), %xmm2, %xmm2
  xorl %esi, %esi
  vmovhps -160(%rdi), %xmm3, %xmm3
  vmovhps -128(%rdi), %xmm5, %xmm5
  vmovdqu %xmm2, 64(%rdi)
  xorl %r8d, %r8d
  xorq -80(%rdi), %rsi
  vmovdqu %xmm3, 80(%rdi)
  xorl %r9d, %r9d
  xorq -72(%rdi), %r8
  xorq -56(%rdi), %rcx
  vmovdqu %xmm5, 88(%rdi)
  xorq -64(%rdi), %r9
  xorq -48(%rdi), %rdx
  xorq -40(%rdi), %rsi
  xorq -32(%rdi), %r8
  xorq -16(%rdi), %rcx
  xorq -24(%rdi), %r9
  xorq -8(%rdi), %rdx
  xorq (%rdi), %rsi
  xorq 8(%rdi), %r8
  xorq 24(%rdi), %rcx
  xorq 16(%rdi), %r9
  xorq 32(%rdi), %rdx
  xorq 40(%rdi), %rsi
  xorq 48(%rdi), %r8
  xorq 64(%rdi), %rcx
  xorq 56(%rdi), %r9
  xorq 72(%rdi), %rdx
  xorq 80(%rdi), %rsi
  xorq 88(%rdi), %r8
  xorq 96(%rdi), %r9
Lfastpq_keccak_chain1_avx2_block:
  vmovq %xmm1, %rax
  movq (,%rax,1), %r10
  movq 8(,%rax,1), %r11
  movq 16(,%rax,1), %rbx
  movq 24(,%rax,1), %rbp
  movq 32(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r11, %rdx
  xorq %r10, -96(%rdi)
  movq 40(,%rax,1), %r10
  xorq %rbx, %rsi
  xorq %rbp, %r8
  xorq %r11, -88(%rdi)
  movq 48(,%rax,1), %r11
  xorq %r12, %r9
  xorq %rbx, -80(%rdi)
  movq 56(,%rax,1), %rbx
  xorq %rbp, -72(%rdi)
  movq 64(,%rax,1), %rbp
  xorq %r12, -64(%rdi)
  movq 72(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -56(%rdi)
  movq 80(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -48(%rdi)
  movq 88(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, -40(%rdi)
  movq 96(,%rax,1), %rbx
  xorq %rbp, %r8
  xorq %r12, %r9
  xorq %rbp, -32(%rdi)
  movq 104(,%rax,1), %rbp
  xorq %r12, -24(%rdi)
  movq 112(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -16(%rdi)
  movq 120(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -8(%rdi)
  movq 128(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, (%rdi)
  addq $136, %rax
  xorq %rbp, %r8
  xorq %rbp, 8(%rdi)
  vmovq %rax, %xmm1
  xorq %r12, %r9
  xorq %r12, 16(%rdi)
  xorq %r10, %rcx
  xorq %r10, 24(%rdi)
  xorq %r11, %rdx
  xorq %r11, 32(%rdi)
  callq keccak_permute1_avx2
  vmovq %xmm4, %rax
  decq %rax
  vmovq %rax, %xmm4
  jne Lfastpq_keccak_chain1_avx2_block
  vmovq -96(%rdi), %xmm1
  vmovq -80(%rdi), %xmm2
  vmovq %xmm0, %rax
  vmovq -64(%rdi), %xmm0
  vmovq -48(%rdi), %xmm3
  vmovq -96(%rdi), %xmm4
  vmovhps -88(%rdi), %xmm1, %xmm1
  vmovhps -72(%rdi), %xmm2, %xmm2
  vmovhps -56(%rdi), %xmm0, %xmm0
  vmovhps -40(%rdi), %xmm3, %xmm3
  vmovq -88(%rdi), %xmm5
  vmovq %xmm4, -896(%rdi)
  vinserti128 $1, %xmm2, %ymm1, %ymm1
  vmovq -80(%rdi), %xmm2
  vinserti128 $1, %xmm3, %ymm0, %ymm0
  vmovq %xmm5, -864(%rdi)
  vmovdqu %ymm1, (%rax)
  vmovq -72(%rdi), %xmm1
  vmovq -64(%rdi), %xmm3
  vmovq -56(%rdi), %xmm4
  vmovdqu %ymm0, 32(%rax)
  vmovq -48(%rdi), %xmm0
  vmovq -40(%rdi), %xmm5
  vmovq -32(%rdi), %xmm6
  vmovq %xmm2, -832(%rdi)
  vmovq -24(%rdi), %xmm2
  vmovq %xmm1, -800(%rdi)
  vmovq -16(%rdi), %xmm1
  vmovq %xmm3, -768(%rdi)
  vmovq -8(%rdi), %xmm3
  vmovq %xmm4, -736(%rdi)
  vmovq (%rdi), %xmm4
  vmovq %xmm0, -704(%rdi)
  vmovq 8(%rdi), %xmm0
  vmovq %xmm5, -672(%rdi)
  vmovq 16(%rdi), %xmm5
  vmovq %xmm6, -640(%rdi)
  vmovq 24(%rdi), %xmm6
  vmovq %xmm2, -608(%rdi)
  vmovq 32(%rdi), %xmm2
  vmovq %xmm1, -576(%rdi)
  vmovq 40(%rdi), %xmm1
  vmovq %xmm3, -544(%rdi)
  vmovq 48(%rdi), %xmm3
  vmovq %xmm4, -512(%rdi)
  vmovq 56(%rdi), %xmm4
  vmovq %xmm0, -480(%rdi)
  vmovq 64(%rdi), %xmm0
  vmovq %xmm5, -448(%rdi)
  vmovq 72(%rdi), %xmm5
  vmovq %xmm6, -416(%rdi)
  vmovq 80(%rdi), %xmm6
  vmovq %xmm2, -384(%rdi)
  vmovq 88(%rdi), %xmm2
  vmovq %xmm1, -352(%rdi)
  vmovq 96(%rdi), %xmm1
  vmovq %xmm3, -320(%rdi)
  vmovq %xmm4, -288(%rdi)
  vmovq %xmm0, -256(%rdi)
  vmovq %xmm5, -224(%rdi)
  vmovq %xmm6, -192(%rdi)
  vmovq %xmm2, -160(%rdi)
  vmovq %xmm1, -128(%rdi)
  vmovq 40(%rsp), %xmm0
  vmovq %xmm0, %rbx
  vmovq 32(%rsp), %xmm0
  vmovq %xmm0, %rbp
  vmovq 24(%rsp), %xmm0
  vmovq %xmm0, %r12
  vmovq 16(%rsp), %xmm0
  vmovq %xmm0, %r13
  vmovq 8(%rsp), %xmm0
  vmovq %xmm0, %r14
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %r15
  leaq 48(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  .cfi_restore %rbp
  .cfi_restore %r12
  .cfi_restore %r13
  .cfi_restore %r14
  .cfi_restore %r15
  retq
FASTP_END fastpq_keccak_chain1_avx2

FASTP_TEXT fastpq_keccak_one136_avx2
/* (s, in, count): count times adds 136 bytes to the 25 words at s and permutes them. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one136_avx2
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  pushq %rbp
  .cfi_def_cfa %rsp, 24
  .cfi_offset %rbp, -24
  pushq %r12
  .cfi_def_cfa %rsp, 32
  .cfi_offset %r12, -32
  pushq %r13
  .cfi_def_cfa %rsp, 40
  .cfi_offset %r13, -40
  pushq %r14
  .cfi_def_cfa %rsp, 48
  .cfi_offset %r14, -48
  pushq %r15
  .cfi_def_cfa %rsp, 56
  .cfi_offset %r15, -56
  vmovq %rsi, %xmm0
  vmovq %rdx, %xmm1
  subq $-96, %rdi
  xorl %ecx, %ecx
  xorl %edx, %edx
  xorl %esi, %esi
  xorl %r8d, %r8d
  xorl %r9d, %r9d
  xorq -96(%rdi), %rcx
  xorq -88(%rdi), %rdx
  xorq -80(%rdi), %rsi
  xorq -72(%rdi), %r8
  xorq -64(%rdi), %r9
  xorq -56(%rdi), %rcx
  xorq -48(%rdi), %rdx
  xorq -40(%rdi), %rsi
  xorq -32(%rdi), %r8
  xorq -24(%rdi), %r9
  xorq -16(%rdi), %rcx
  xorq -8(%rdi), %rdx
  xorq (%rdi), %rsi
  xorq 8(%rdi), %r8
  xorq 16(%rdi), %r9
  xorq 24(%rdi), %rcx
  xorq 32(%rdi), %rdx
  xorq 40(%rdi), %rsi
  xorq 48(%rdi), %r8
  xorq 56(%rdi), %r9
  xorq 64(%rdi), %rcx
  xorq 72(%rdi), %rdx
  xorq 80(%rdi), %rsi
  xorq 88(%rdi), %r8
  xorq 96(%rdi), %r9
Lfastpq_keccak_one136_avx2_block:
  vmovq %xmm0, %rax
  movq (,%rax,1), %r10
  movq 8(,%rax,1), %r11
  movq 16(,%rax,1), %rbx
  movq 24(,%rax,1), %rbp
  movq 32(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r11, %rdx
  xorq %r10, -96(%rdi)
  movq 40(,%rax,1), %r10
  xorq %rbx, %rsi
  xorq %rbp, %r8
  xorq %r11, -88(%rdi)
  movq 48(,%rax,1), %r11
  xorq %r12, %r9
  xorq %rbx, -80(%rdi)
  movq 56(,%rax,1), %rbx
  xorq %rbp, -72(%rdi)
  movq 64(,%rax,1), %rbp
  xorq %r12, -64(%rdi)
  movq 72(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -56(%rdi)
  movq 80(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -48(%rdi)
  movq 88(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, -40(%rdi)
  movq 96(,%rax,1), %rbx
  xorq %rbp, %r8
  xorq %r12, %r9
  xorq %rbp, -32(%rdi)
  movq 104(,%rax,1), %rbp
  xorq %r12, -24(%rdi)
  movq 112(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -16(%rdi)
  movq 120(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -8(%rdi)
  movq 128(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, (%rdi)
  addq $136, %rax
  xorq %rbp, %r8
  xorq %rbp, 8(%rdi)
  vmovq %rax, %xmm0
  xorq %r12, %r9
  xorq %r12, 16(%rdi)
  xorq %r10, %rcx
  xorq %r10, 24(%rdi)
  xorq %r11, %rdx
  xorq %r11, 32(%rdi)
  callq keccak_permute1_avx2
  vmovq %xmm1, %rax
  decq %rax
  vmovq %rax, %xmm1
  jne Lfastpq_keccak_one136_avx2_block
  vmovq 40(%rsp), %xmm0
  vmovq %xmm0, %rbx
  vmovq 32(%rsp), %xmm0
  vmovq %xmm0, %rbp
  vmovq 24(%rsp), %xmm0
  vmovq %xmm0, %r12
  vmovq 16(%rsp), %xmm0
  vmovq %xmm0, %r13
  vmovq 8(%rsp), %xmm0
  vmovq %xmm0, %r14
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %r15
  leaq 48(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  .cfi_restore %rbp
  .cfi_restore %r12
  .cfi_restore %r13
  .cfi_restore %r14
  .cfi_restore %r15
  retq
FASTP_END fastpq_keccak_one136_avx2

FASTP_TEXT fastpq_keccak_one168_avx2
/* (s, in, count): count times adds 168 bytes to the 25 words at s and permutes them. */
  .p2align 6
FASTP_LOCAL fastpq_keccak_one168_avx2
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  pushq %rbp
  .cfi_def_cfa %rsp, 24
  .cfi_offset %rbp, -24
  pushq %r12
  .cfi_def_cfa %rsp, 32
  .cfi_offset %r12, -32
  pushq %r13
  .cfi_def_cfa %rsp, 40
  .cfi_offset %r13, -40
  pushq %r14
  .cfi_def_cfa %rsp, 48
  .cfi_offset %r14, -48
  pushq %r15
  .cfi_def_cfa %rsp, 56
  .cfi_offset %r15, -56
  vmovq %rsi, %xmm0
  vmovq %rdx, %xmm1
  subq $-96, %rdi
  xorl %ecx, %ecx
  xorl %edx, %edx
  xorl %esi, %esi
  xorl %r8d, %r8d
  xorl %r9d, %r9d
  xorq -96(%rdi), %rcx
  xorq -88(%rdi), %rdx
  xorq -80(%rdi), %rsi
  xorq -72(%rdi), %r8
  xorq -64(%rdi), %r9
  xorq -56(%rdi), %rcx
  xorq -48(%rdi), %rdx
  xorq -40(%rdi), %rsi
  xorq -32(%rdi), %r8
  xorq -24(%rdi), %r9
  xorq -16(%rdi), %rcx
  xorq -8(%rdi), %rdx
  xorq (%rdi), %rsi
  xorq 8(%rdi), %r8
  xorq 16(%rdi), %r9
  xorq 24(%rdi), %rcx
  xorq 32(%rdi), %rdx
  xorq 40(%rdi), %rsi
  xorq 48(%rdi), %r8
  xorq 56(%rdi), %r9
  xorq 64(%rdi), %rcx
  xorq 72(%rdi), %rdx
  xorq 80(%rdi), %rsi
  xorq 88(%rdi), %r8
  xorq 96(%rdi), %r9
Lfastpq_keccak_one168_avx2_block:
  vmovq %xmm0, %rax
  movq (,%rax,1), %r10
  movq 8(,%rax,1), %r11
  movq 16(,%rax,1), %rbx
  movq 24(,%rax,1), %rbp
  movq 32(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r11, %rdx
  xorq %r10, -96(%rdi)
  movq 40(,%rax,1), %r10
  xorq %rbx, %rsi
  xorq %rbp, %r8
  xorq %r11, -88(%rdi)
  movq 48(,%rax,1), %r11
  xorq %r12, %r9
  xorq %rbx, -80(%rdi)
  movq 56(,%rax,1), %rbx
  xorq %rbp, -72(%rdi)
  movq 64(,%rax,1), %rbp
  xorq %r12, -64(%rdi)
  movq 72(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -56(%rdi)
  movq 80(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -48(%rdi)
  movq 88(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, -40(%rdi)
  movq 96(,%rax,1), %rbx
  xorq %rbp, %r8
  xorq %r12, %r9
  xorq %rbp, -32(%rdi)
  movq 104(,%rax,1), %rbp
  xorq %r12, -24(%rdi)
  movq 112(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, -16(%rdi)
  movq 120(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, -8(%rdi)
  movq 128(,%rax,1), %r11
  xorq %rbx, %rsi
  xorq %rbx, (%rdi)
  movq 136(,%rax,1), %rbx
  xorq %rbp, %r8
  xorq %rbp, 8(%rdi)
  movq 144(,%rax,1), %rbp
  xorq %r12, %r9
  xorq %r12, 16(%rdi)
  movq 152(,%rax,1), %r12
  xorq %r10, %rcx
  xorq %r10, 24(%rdi)
  movq 160(,%rax,1), %r10
  xorq %r11, %rdx
  xorq %r11, 32(%rdi)
  addq $168, %rax
  xorq %rbx, %rsi
  xorq %rbx, 40(%rdi)
  vmovq %rax, %xmm0
  xorq %rbp, %r8
  xorq %rbp, 48(%rdi)
  xorq %r12, %r9
  xorq %r12, 56(%rdi)
  xorq %r10, %rcx
  xorq %r10, 64(%rdi)
  callq keccak_permute1_avx2
  vmovq %xmm1, %rax
  decq %rax
  vmovq %rax, %xmm1
  jne Lfastpq_keccak_one168_avx2_block
  vmovq 40(%rsp), %xmm0
  vmovq %xmm0, %rbx
  vmovq 32(%rsp), %xmm0
  vmovq %xmm0, %rbp
  vmovq 24(%rsp), %xmm0
  vmovq %xmm0, %r12
  vmovq 16(%rsp), %xmm0
  vmovq %xmm0, %r13
  vmovq 8(%rsp), %xmm0
  vmovq %xmm0, %r14
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %r15
  leaq 48(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  .cfi_restore %rbp
  .cfi_restore %r12
  .cfi_restore %r13
  .cfi_restore %r14
  .cfi_restore %r15
  retq
FASTP_END fastpq_keccak_one168_avx2

FASTP_RODATA keccak_avx2
  .p2align 6, 0
Lkeccak_avx2_top:
  .quad 0x8000000000000000
  .p2align 6, 0
Lkeccak_avx2_up0:
  .quad 0x3f, 0x3e, 0x3d, 0x3c
  .p2align 6, 0
Lkeccak_avx2_up8:
  .quad 0x37, 0x36, 0x35, 0x34
  .p2align 6, 0
Lkeccak_avx2_up16:
  .quad 0x2f, 0x2e, 0x2d, 0x2c
  .p2align 6, 0
Lkeccak_avx2_up24:
  .quad 0x27, 0x26, 0x25, 0x24
  .p2align 6, 0
Lkeccak_avx2_rc4:
  .quad 0x1000000000, 0x1000000000, 0x1000000000, 0x1000000000, 0x8082, 0x8082, 0x8082, 0x8082
  .quad 0x808a800000000, 0x808a800000000, 0x808a800000000, 0x808a800000000, 0x8000000080008000, 0x8000000080008000, 0x8000000080008000, 0x8000000080008000
  .quad 0x808b000000000, 0x808b000000000, 0x808b000000000, 0x808b000000000, 0x80000001, 0x80000001, 0x80000001, 0x80000001
  .quad 0x8081800000008, 0x8081800000008, 0x8081800000008, 0x8081800000008, 0x8000000000008009, 0x8000000000008009, 0x8000000000008009, 0x8000000000008009
  .quad 0x8a000000000, 0x8a000000000, 0x8a000000000, 0x8a000000000, 0x88, 0x88, 0x88, 0x88
  .quad 0x8009000000008, 0x8009000000008, 0x8009000000008, 0x8009000000008, 0x8000000a, 0x8000000a, 0x8000000a, 0x8000000a
  .quad 0x808b000000008, 0x808b000000008, 0x808b000000008, 0x808b000000008, 0x800000000000008b, 0x800000000000008b, 0x800000000000008b, 0x800000000000008b
  .quad 0x8089800000000, 0x8089800000000, 0x8089800000000, 0x8089800000000, 0x8000000000008003, 0x8000000000008003, 0x8000000000008003, 0x8000000000008003
  .quad 0x8002800000000, 0x8002800000000, 0x8002800000000, 0x8002800000000, 0x8000000000000080, 0x8000000000000080, 0x8000000000000080, 0x8000000000000080
  .quad 0x800a000000000, 0x800a000000000, 0x800a000000000, 0x800a000000000, 0x800000008000000a, 0x800000008000000a, 0x800000008000000a, 0x800000008000000a
  .quad 0x8081800000008, 0x8081800000008, 0x8081800000008, 0x8081800000008, 0x8000000000008080, 0x8000000000008080, 0x8000000000008080, 0x8000000000008080
  .quad 0x1000000008, 0x1000000008, 0x1000000008, 0x1000000008, 0x8000000080008008, 0x8000000080008008, 0x8000000080008008, 0x8000000080008008
  .p2align 6, 0
Lkeccak_avx2_bytes2:
  .byte 0x6, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xe, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0x6, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0xe, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd
  .p2align 6, 0
Lkeccak_avx2_bytes7:
  .byte 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8
  .p2align 6, 0
Lkeccak_avx2_bytes1:
  .byte 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0xf, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe
  .p2align 6, 0
Lkeccak_avx2_bytes6:
  .byte 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x1, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x9, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x1, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x8, 0x9
  .p2align 6, 0
Lkeccak_avx2_rc:
  .quad 0x1, 0x8082, 0x800000000000808a, 0x8000000080008000, 0x808b, 0x80000001, 0x8000000080008081, 0x8000000000008009
  .quad 0x8a, 0x88, 0x80008009, 0x8000000a, 0x8000808b, 0x800000000000008b, 0x8000000000008089, 0x8000000000008003
  .quad 0x8000000000008002, 0x8000000000000080, 0x800a, 0x800000008000000a, 0x8000000080008081, 0x8000000000008080, 0x80000001, 0x8000000080008008
FASTP_TEXT
