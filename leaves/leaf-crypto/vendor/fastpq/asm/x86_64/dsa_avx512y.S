#include "fastp_asm.h"
/* Written by gen/main.py.
 * ML-DSA: the routines of c/machine_dsa.h. */

FASTP_TEXT fastpq_dsa_sample_avx512y
/* (a, in, blocks, count): RejNTTPoly. Four registers at a time while all candidates are accepted, else eight candidates at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_sample_avx512y
  vmovdqa64 Ldsa_avx512y_c1(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c0(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c3(%rip), %ymm3
  imulq $168, %rdx, %rax
  addq %rsi, %rax
  .p2align 4
Lfastpq_dsa_sample_avx512y_group:
  movl $4, %edx
  cmpq $224, %rcx
  ja Lfastpq_dsa_sample_avx512y_eight
  leaq 96(%rsi), %r8
  cmpq %rax, %r8
  ja Lfastpq_dsa_sample_avx512y_eight
  vmovdqu64 (%rsi), %xmm7
  vmovdqu64 20(%rsi), %ymm19
  vpshufb %ymm3, %ymm19, %ymm5
  kxnorw %k3, %k3, %k3
  vinserti32x4 $1, 12(%rsi), %ymm7, %ymm26
  vpshufb %ymm0, %ymm26, %ymm20
  vmovdqu64 44(%rsi), %ymm29
  vmovdqu64 68(%rsi), %ymm7
  vpandd %ymm1, %ymm20, %ymm13
  vmovdqu64 %ymm13, (%rdi,%rcx,4)
  vpshufb %ymm3, %ymm29, %ymm31
  vpshufb %ymm3, %ymm7, %ymm17
  vpandd %ymm1, %ymm5, %ymm7
  vmovdqu64 %ymm7, 32(%rdi,%rcx,4)
  kxnorw %k5, %k5, %k5
  vpcmpd $1, %ymm2, %ymm13, %k2{%k3}
  vpcmpd $1, %ymm2, %ymm7, %k7{%k5}
  vpandd %ymm1, %ymm17, %ymm24
  vpandd %ymm1, %ymm31, %ymm26
  vpcmpd $1, %ymm2, %ymm24, %k6{%k7}
  vmovdqu64 %ymm26, 64(%rdi,%rcx,4)
  vpcmpd $1, %ymm2, %ymm26, %k2{%k2}
  kandw %k2, %k6, %k1
  vmovdqu64 %ymm24, 96(%rdi,%rcx,4)
  kortestb %k1, %k1
  jnc Lfastpq_dsa_sample_avx512y_eight
  movq %r8, %rsi
  addq $32, %rcx
  jmp Lfastpq_dsa_sample_avx512y_group
Lfastpq_dsa_sample_avx512y_eight:
  cmpq $256, %rcx
  jae Lfastpq_dsa_sample_avx512y_done
  cmpq %rax, %rsi
  jae Lfastpq_dsa_sample_avx512y_done
  vmovdqu64 (%rsi), %xmm28
  vinserti32x4 $1, 12(%rsi), %ymm28, %ymm6
  vpshufb Ldsa_avx512y_c0(%rip), %ymm6, %ymm11
  vpandd Ldsa_avx512y_c1(%rip), %ymm11, %ymm6
  vpcmpd $1, Ldsa_avx512y_c2(%rip), %ymm6, %k6
  kmovw %k6, %r10d
  addq $24, %rsi
  vpcompressd %ymm6, %ymm30{%k6}{z}
  popcntq %r10, %r10
  vmovdqu64 %ymm30, (%rdi,%rcx,4)
  addq %r10, %rcx
  decl %edx
  jne Lfastpq_dsa_sample_avx512y_eight
  jmp Lfastpq_dsa_sample_avx512y_group
Lfastpq_dsa_sample_avx512y_done:
  movl $256, %eax
  cmpq %rax, %rcx
  cmovbq %rcx, %rax
  retq
FASTP_END fastpq_dsa_sample_avx512y

FASTP_TEXT fastpq_dsa_challenge_avx512y
/* (offsets, in, length, tau): SampleInBall.
 * Byte n of two registers is the position of term n, which is drawn at step i = 256 - tau + n. A term at the position that is
 * drawn moves to position i. A rejected byte counts as i, where no term is yet, and is overwritten. Terms not yet drawn hold 255. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_challenge_avx512y
  movl $256, %r8d
  leaq (%rsi,%rdx,1), %rdx
  leaq 8(%rsi), %r9
  vmovdqa64 Ldsa_avx512y_c6(%rip), %ymm0
  subq %rcx, %r8
  vmovdqa64 Ldsa_avx512y_c6(%rip), %ymm1
  xorl %eax, %eax
  vpbroadcastb %r8d, %ymm2
  vpbroadcastb %r8d, %ymm3
  vpaddb Ldsa_avx512y_c4(%rip), %ymm2, %ymm2
  vpaddb Ldsa_avx512y_c5(%rip), %ymm3, %ymm3
  .p2align 4
Lfastpq_dsa_challenge_avx512y_next:
  cmpq %rdx, %r9
  jae Lfastpq_dsa_challenge_avx512y_done
  vpbroadcastb (%r9), %ymm4
  movzbl (%r9), %ecx
  vpbroadcastb %r8d, %ymm5
  incq %r9
  vpcmpeqb %ymm5, %ymm2, %ymm6
  vpcmpeqb %ymm5, %ymm3, %ymm7
  vpminub %ymm4, %ymm5, %ymm4
  cmpq %rcx, %r8
  sbbq $-1, %r8
  vpcmpeqb %ymm4, %ymm0, %ymm8
  vpternlogd $184, %ymm4, %ymm6, %ymm0
  vpcmpeqb %ymm4, %ymm1, %ymm6
  vpternlogd $184, %ymm4, %ymm7, %ymm1
  vpternlogd $184, %ymm5, %ymm8, %ymm0
  vpternlogd $184, %ymm5, %ymm6, %ymm1
  cmpq $256, %r8
  jne Lfastpq_dsa_challenge_avx512y_next
  vpbroadcastw (%rsi), %ymm2
  vpbroadcastw 2(%rsi), %ymm3
  vextracti32x4 $1, %ymm0, %xmm4
  vpbroadcastw 4(%rsi), %ymm5
  vmovdqa64 Ldsa_avx512y_c8(%rip), %ymm6
  vpmovzxbw %xmm0, %ymm0
  vmovdqa64 Ldsa_avx512y_c8(%rip), %ymm7
  vmovdqa64 Ldsa_avx512y_c8(%rip), %ymm8
  vpmovzxbw %xmm1, %ymm9
  vpmovzxbw %xmm4, %ymm4
  vpandd Ldsa_avx512y_c7(%rip), %ymm2, %ymm2
  vpandd Ldsa_avx512y_c7(%rip), %ymm3, %ymm3
  vpandd Ldsa_avx512y_c7(%rip), %ymm5, %ymm5
  vpcmpeqw Ldsa_avx512y_c7(%rip), %ymm2, %ymm2
  vpcmpeqw Ldsa_avx512y_c7(%rip), %ymm3, %ymm3
  vpcmpeqw Ldsa_avx512y_c7(%rip), %ymm5, %ymm5
  vpsllw $8, %ymm2, %ymm2
  vextracti32x4 $1, %ymm1, %xmm1
  vpsllw $8, %ymm3, %ymm3
  vpaddw %ymm2, %ymm0, %ymm0
  vpbroadcastw 6(%rsi), %ymm2
  vpsllw $8, %ymm5, %ymm5
  vpaddw %ymm3, %ymm4, %ymm3
  vpsubw %ymm0, %ymm6, %ymm0
  vpmovzxbw %xmm1, %ymm1
  vpaddw %ymm5, %ymm9, %ymm4
  vpsubw %ymm3, %ymm7, %ymm3
  vmovdqu64 %ymm0, (%rdi)
  vmovdqa64 Ldsa_avx512y_c8(%rip), %ymm0
  vpsubw %ymm4, %ymm8, %ymm4
  vmovdqu64 %ymm3, 32(%rdi)
  movl $1, %eax
  vmovdqu64 %ymm4, 64(%rdi)
  vpandd Ldsa_avx512y_c7(%rip), %ymm2, %ymm2
  vpcmpeqw Ldsa_avx512y_c7(%rip), %ymm2, %ymm2
  vpsllw $8, %ymm2, %ymm2
  vpaddw %ymm2, %ymm1, %ymm1
  vpsubw %ymm1, %ymm0, %ymm0
  vmovdqu64 %ymm0, 96(%rdi)
Lfastpq_dsa_challenge_avx512y_done:
  retq
FASTP_END fastpq_dsa_challenge_avx512y

FASTP_TEXT fastpq_dsa_windows2_avx512y
/* (out, packed): the window, 640 bytes, from BitPack(s, 2, 2); returns 1 if a field is above 4. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows2_avx512y
  vmovdqa64 Ldsa_avx512y_c9(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c13(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c12(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c11(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c10(%rip), %ymm1
  vpxord %ymm5, %ymm5, %ymm5
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_windows2_avx512y_entries:
  vbroadcasti32x4 (%rsi), %ymm6
  vbroadcasti32x4 (%rsi), %ymm7
  vbroadcasti32x4 38(%rsi), %ymm8
  vbroadcasti32x4 44(%rsi), %ymm9
  vpshufb %ymm0, %ymm6, %ymm6
  vpshufb %ymm2, %ymm7, %ymm7
  vpmullw %ymm1, %ymm6, %ymm6
  vpshufb %ymm4, %ymm8, %ymm8
  vpmullw %ymm1, %ymm7, %ymm7
  vpshufb %ymm4, %ymm9, %ymm9
  vpmullw %ymm1, %ymm8, %ymm8
  vpmullw %ymm1, %ymm9, %ymm9
  vpsrlw $13, %ymm6, %ymm6
  vpsrlw $13, %ymm7, %ymm7
  vpsrlw $13, %ymm8, %ymm8
  vpackuswb %ymm7, %ymm6, %ymm6
  vpsrlw $13, %ymm9, %ymm7
  vpermq $216, %ymm6, %ymm6
  vpackuswb %ymm7, %ymm8, %ymm7
  vpermq $216, %ymm7, %ymm7
  vpsubb %ymm6, %ymm3, %ymm8
  vpsllw $4, %ymm6, %ymm9
  vpmaxub %ymm6, %ymm5, %ymm5
  vpsllw $4, %ymm8, %ymm10
  addq $12, %rsi
  vpsubb %ymm7, %ymm3, %ymm11
  vpsllw $4, %ymm7, %ymm12
  vpord %ymm10, %ymm7, %ymm10
  vpsllw $4, %ymm11, %ymm13
  vpord %ymm9, %ymm11, %ymm9
  vpord %ymm12, %ymm6, %ymm6
  vmovdqa64 %ymm10, 384(%rdi)
  vpord %ymm13, %ymm8, %ymm8
  vpmaxub %ymm7, %ymm5, %ymm5
  vmovdqa64 %ymm9, 128(%rdi)
  vmovdqa64 %ymm6, 256(%rdi)
  vmovdqa64 %ymm8, (%rdi)
  vmovdqa64 %ymm8, 512(%rdi)
  addq $32, %rdi
  decl %eax
  jne Lfastpq_dsa_windows2_avx512y_entries
  vpcmpub $6, %ymm3, %ymm5, %k1
  kmovq %k1, %rax
  negq %rax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_windows2_avx512y

FASTP_TEXT fastpq_dsa_product2_avx512y
/* Stores beta + 1 + c s or beta + 1 - c s at r11, from the addresses at r9, each plus r10. The vectors at r8 select the sign
 * and the order. Bytes hold the sums of the 3 rax + 3 terms. rdi, rsi and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_product2_avx512y
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  vmovdqa64 Ldsa_avx512y_c14(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c15(%rip), %ymm1
  vmovq 16(%r9), %xmm11
  vmovq (%r9), %xmm4
  vmovq %xmm4, %rcx
  vmovq %xmm11, %rbx
  vmovq 8(%r9), %xmm3
  addq %r10, %rcx
  vmovdqu64 32(%rcx), %ymm9
  vmovdqu64 (%rcx), %ymm15
  addq $24, %r9
  vmovq %xmm3, %rdx
  addq %r10, %rdx
  addq %r10, %rbx
  vmovdqu64 64(%rcx), %ymm10
  vpaddb 32(%rdx), %ymm9, %ymm7
  vpaddb 64(%rdx), %ymm10, %ymm16
  vpaddb 64(%rbx), %ymm16, %ymm4
  vpaddb (%rdx), %ymm15, %ymm2
  vpaddb (%rbx), %ymm2, %ymm2
  vpsrlw $4, %ymm2, %ymm6
  vmovdqu64 96(%rcx), %ymm5
  vpaddb 96(%rdx), %ymm5, %ymm16
  vpaddb 96(%rbx), %ymm16, %ymm5
  vpaddb 32(%rbx), %ymm7, %ymm3
  vpsrlw $4, %ymm5, %ymm9
  vpsrlw $4, %ymm4, %ymm8
  vpsrlw $4, %ymm3, %ymm7
  .p2align 4
Lfastpq_dsa_product2_avx512y_terms:
  vmovq (%r9), %xmm11
  vmovq %xmm11, %rcx
  vmovq 8(%r9), %xmm12
  vmovq %xmm12, %rdx
  addq %r10, %rcx
  vmovdqu64 32(%rcx), %ymm16
  vmovdqu64 (%rcx), %ymm10
  vmovq 16(%r9), %xmm15
  vmovq %xmm15, %rbx
  addq $24, %r9
  addq %r10, %rbx
  vmovdqu64 96(%rcx), %ymm12
  addq %r10, %rdx
  vpaddb 96(%rdx), %ymm12, %ymm12
  vpaddb 96(%rbx), %ymm12, %ymm14
  vpsrlw $4, %ymm14, %ymm12
  vpaddb %ymm12, %ymm9, %ymm9
  vpaddb 32(%rdx), %ymm16, %ymm16
  vpaddb (%rdx), %ymm10, %ymm10
  vpaddb 32(%rbx), %ymm16, %ymm12
  vpsrlw $4, %ymm12, %ymm13
  vpaddb (%rbx), %ymm10, %ymm15
  vpaddb %ymm13, %ymm7, %ymm7
  vpsrlw $4, %ymm15, %ymm13
  vmovdqu64 64(%rcx), %ymm16
  vpaddb %ymm14, %ymm5, %ymm5
  vpaddb %ymm12, %ymm3, %ymm3
  vpaddb %ymm15, %ymm2, %ymm2
  vpaddb 64(%rdx), %ymm16, %ymm14
  vpaddb 64(%rbx), %ymm14, %ymm15
  vpaddb %ymm13, %ymm6, %ymm6
  vpsrlw $4, %ymm15, %ymm14
  vpaddb %ymm14, %ymm8, %ymm8
  vpaddb %ymm15, %ymm4, %ymm4
  decl %eax
  jne Lfastpq_dsa_product2_avx512y_terms
  vpsrlw $4, %ymm2, %ymm10
  vpandd %ymm0, %ymm10, %ymm10
  vpsrlw $4, %ymm3, %ymm15
  vpsrlw $4, %ymm4, %ymm16
  vpandd %ymm0, %ymm15, %ymm15
  vpsubb %ymm10, %ymm6, %ymm11
  vpsrlw $4, %ymm5, %ymm14
  vpandd %ymm0, %ymm14, %ymm14
  vpsubb %ymm14, %ymm9, %ymm10
  vpsllw $4, %ymm10, %ymm6
  vpxord (%r8), %ymm10, %ymm14
  vpsllw $4, %ymm11, %ymm13
  vpandd %ymm1, %ymm13, %ymm13
  vpandd %ymm0, %ymm16, %ymm16
  vpsubb %ymm16, %ymm8, %ymm16
  vpxord (%r8), %ymm16, %ymm0
  vpsllw $4, %ymm16, %ymm9
  vpxord (%r8), %ymm11, %ymm12
  vpandd %ymm1, %ymm9, %ymm9
  vpaddb 32(%r8), %ymm12, %ymm12
  vpsubb %ymm15, %ymm7, %ymm8
  vpaddb 32(%r8), %ymm14, %ymm14
  vpsubb %ymm13, %ymm2, %ymm13
  vpxord (%r8), %ymm13, %ymm13
  vpaddb 32(%r8), %ymm13, %ymm15
  vpsllw $4, %ymm8, %ymm7
  vpandd %ymm1, %ymm6, %ymm11
  vpaddb 32(%r8), %ymm0, %ymm2
  vpshufb 96(%r8), %ymm2, %ymm0
  vmovdqa64 %ymm0, 192(%r11)
  vpshufb 96(%r8), %ymm12, %ymm12
  vpshufb 96(%r8), %ymm15, %ymm0
  vpandd %ymm1, %ymm7, %ymm10
  vpsubb %ymm10, %ymm3, %ymm6
  vpxord (%r8), %ymm6, %ymm3
  vpaddb 32(%r8), %ymm3, %ymm13
  vmovdqa64 %ymm0, (%r11)
  vpsubb %ymm9, %ymm4, %ymm9
  vpshufb 96(%r8), %ymm14, %ymm14
  vpsubb %ymm11, %ymm5, %ymm6
  vmovdqa64 %ymm12, 128(%r11)
  vpxord (%r8), %ymm6, %ymm6
  vpaddb 32(%r8), %ymm6, %ymm16
  vpshufb 96(%r8), %ymm13, %ymm10
  vpxord (%r8), %ymm8, %ymm8
  vpshufb 96(%r8), %ymm16, %ymm4
  vpxord (%r8), %ymm9, %ymm2
  vmovdqa64 %ymm4, 96(%r11)
  vpaddb 32(%r8), %ymm8, %ymm13
  vpshufb 96(%r8), %ymm13, %ymm4
  vmovdqa64 %ymm4, 160(%r11)
  vpaddb 32(%r8), %ymm2, %ymm3
  vpshufb 96(%r8), %ymm3, %ymm15
  vmovdqa64 %ymm10, 32(%r11)
  vmovdqa64 %ymm15, 64(%r11)
  vmovdqa64 %ymm14, 224(%r11)
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %rbx
  leaq 8(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  retq
FASTP_END fastpq_dsa_product2_avx512y

FASTP_TEXT fastpq_dsa_windows4_avx512y
/* (out, packed): the window, 640 bytes, from BitPack(s, 4, 4); returns 1 if a field is above 8. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows4_avx512y
  vmovdqa64 Ldsa_avx512y_c17(%rip), %ymm0
  vpxord %ymm1, %ymm1, %ymm1
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_windows4_avx512y_entries:
  vpmovzxbw (%rsi), %ymm2
  vpmovzxbw 64(%rsi), %ymm3
  addq $16, %rsi
  vpsllw $4, %ymm2, %ymm4
  vpsllw $4, %ymm3, %ymm5
  vpternlogd $168, Ldsa_avx512y_c16(%rip), %ymm4, %ymm2
  vpternlogd $168, Ldsa_avx512y_c16(%rip), %ymm5, %ymm3
  vpsubb %ymm2, %ymm0, %ymm4
  vpsllw $4, %ymm2, %ymm5
  vpsubb %ymm3, %ymm0, %ymm6
  vpsllw $4, %ymm3, %ymm7
  vpsllw $4, %ymm6, %ymm8
  vpsllw $4, %ymm4, %ymm9
  vpord %ymm5, %ymm6, %ymm5
  vpmaxub %ymm2, %ymm1, %ymm1
  vpord %ymm8, %ymm4, %ymm4
  vpord %ymm7, %ymm2, %ymm2
  vmovdqa64 %ymm5, 128(%rdi)
  vpord %ymm9, %ymm3, %ymm5
  vpmaxub %ymm3, %ymm1, %ymm1
  vmovdqa64 %ymm4, (%rdi)
  vmovdqa64 %ymm4, 512(%rdi)
  vmovdqa64 %ymm2, 256(%rdi)
  vmovdqa64 %ymm5, 384(%rdi)
  addq $32, %rdi
  decl %eax
  jne Lfastpq_dsa_windows4_avx512y_entries
  vpcmpub $6, %ymm0, %ymm1, %k1
  kmovq %k1, %rax
  negq %rax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_windows4_avx512y

FASTP_TEXT fastpq_dsa_product4_avx512y
/* Stores beta + 1 + c s or beta + 1 - c s at r11, from the addresses at r9, each plus r10. The vectors at r8 select the sign
 * and the order. Two bytewise sums are combined in 16 bits. rdi, rsi and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_product4_avx512y
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  vmovdqa64 Ldsa_avx512y_c14(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c15(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c18(%rip), %ymm2
  leaq 200(%r9), %rax
  vmovq (%r9), %xmm11
  vmovq %xmm11, %rdx
  vmovq (%rax), %xmm15
  vmovq %xmm15, %rbx
  addq $8, %r9
  vmovq (%r9), %xmm8
  vmovq %xmm8, %rcx
  addq %r10, %rbx
  addq $8, %rax
  addq %r10, %rdx
  vmovdqu64 64(%rdx), %ymm5
  vmovdqu64 32(%rbx), %ymm16
  vmovdqu64 64(%rbx), %ymm19
  vpsrlw $4, %ymm16, %ymm9
  vmovdqu64 (%rdx), %ymm27
  vmovdqu64 96(%rbx), %ymm20
  vpsrlw $4, %ymm20, %ymm15
  addq %r10, %rcx
  vmovdqu64 32(%rcx), %ymm26
  vmovdqu64 96(%rdx), %ymm28
  vpsrlw $4, %ymm28, %ymm14
  vmovdqu64 (%rcx), %ymm29
  vpsrlw $4, %ymm5, %ymm25
  addq $8, %r9
  vpaddb %ymm29, %ymm27, %ymm3
  vpsrlw $4, %ymm19, %ymm10
  vmovdqu64 96(%rcx), %ymm18
  vpsrlw $4, %ymm29, %ymm21
  vmovdqu64 64(%rcx), %ymm23
  vpsrlw $4, %ymm27, %ymm30
  vmovdqu64 (%rbx), %ymm7
  vpaddb %ymm23, %ymm5, %ymm5
  vpsrlw $4, %ymm7, %ymm8
  movl $23, %ecx
  vmovdqu64 32(%rdx), %ymm24
  vpsrlw $4, %ymm24, %ymm17
  vpaddb %ymm21, %ymm30, %ymm11
  vpsrlw $4, %ymm26, %ymm22
  vpaddb %ymm18, %ymm28, %ymm6
  vpsrlw $4, %ymm23, %ymm13
  vpaddb %ymm13, %ymm25, %ymm13
  vpaddb %ymm26, %ymm24, %ymm4
  vpsrlw $4, %ymm18, %ymm18
  vpaddb %ymm18, %ymm14, %ymm14
  vpaddb %ymm22, %ymm17, %ymm12
  .p2align 4
Lfastpq_dsa_product4_avx512y_terms:
  vmovq (%r9), %xmm17
  vmovq %xmm17, %rbx
  vmovq (%rax), %xmm25
  addq $8, %rax
  addq %r10, %rbx
  vmovdqu64 64(%rbx), %ymm26
  vmovq %xmm25, %rdx
  addq %r10, %rdx
  vmovdqu64 (%rbx), %ymm27
  vmovdqu64 32(%rdx), %ymm25
  addq $8, %r9
  vmovdqu64 (%rdx), %ymm22
  vmovdqu64 32(%rbx), %ymm17
  vpsrlw $4, %ymm17, %ymm21
  vmovdqu64 96(%rbx), %ymm24
  vpaddb %ymm27, %ymm3, %ymm3
  vpsrlw $4, %ymm24, %ymm18
  vpaddb %ymm21, %ymm12, %ymm12
  vpsrlw $4, %ymm26, %ymm23
  vpaddb %ymm24, %ymm6, %ymm6
  vmovdqu64 96(%rdx), %ymm21
  vmovdqu64 64(%rdx), %ymm24
  vpsrlw $4, %ymm27, %ymm28
  vpaddb %ymm28, %ymm11, %ymm11
  vpsrlw $4, %ymm22, %ymm29
  vpaddb %ymm23, %ymm13, %ymm13
  vpsrlw $4, %ymm25, %ymm23
  vpaddb %ymm25, %ymm16, %ymm16
  vpsrlw $4, %ymm24, %ymm27
  vpsrlw $4, %ymm21, %ymm28
  vpaddb %ymm24, %ymm19, %ymm19
  vpaddb %ymm26, %ymm5, %ymm5
  vpaddb %ymm23, %ymm9, %ymm9
  vpaddb %ymm29, %ymm8, %ymm8
  vpaddb %ymm18, %ymm14, %ymm14
  vpaddb %ymm17, %ymm4, %ymm4
  vpaddb %ymm28, %ymm15, %ymm15
  vpaddb %ymm21, %ymm20, %ymm20
  vpaddb %ymm22, %ymm7, %ymm7
  vpaddb %ymm27, %ymm10, %ymm10
  decl %ecx
  jne Lfastpq_dsa_product4_avx512y_terms
  vpsrlw $4, %ymm5, %ymm26
  vpsrlw $4, %ymm19, %ymm27
  vpsrlw $4, %ymm20, %ymm21
  vpandd %ymm0, %ymm21, %ymm21
  vpsrlw $4, %ymm4, %ymm29
  vpandd %ymm0, %ymm29, %ymm30
  vpsrlw $4, %ymm16, %ymm23
  vpandd %ymm0, %ymm26, %ymm25
  vpsubb %ymm30, %ymm12, %ymm29
  vpsrlw $4, %ymm3, %ymm18
  vpandd %ymm0, %ymm18, %ymm18
  vpsubb %ymm21, %ymm15, %ymm26
  vpsubb %ymm25, %ymm13, %ymm15
  vpsrlw $4, %ymm7, %ymm17
  vpandd %ymm0, %ymm17, %ymm24
  vpsubb %ymm24, %ymm8, %ymm28
  vpsrlw $4, %ymm6, %ymm22
  vpandd %ymm0, %ymm22, %ymm25
  vpsubb %ymm18, %ymm11, %ymm17
  vpandd %ymm0, %ymm23, %ymm23
  vpsllw $4, %ymm28, %ymm21
  vpandd %ymm0, %ymm27, %ymm22
  vpsllw $4, %ymm15, %ymm0
  vpsubb %ymm23, %ymm9, %ymm8
  vpsllw $4, %ymm8, %ymm24
  vpandd %ymm1, %ymm21, %ymm27
  vpandd %ymm1, %ymm0, %ymm18
  vpsubb %ymm27, %ymm7, %ymm27
  vpsubb %ymm18, %ymm5, %ymm5
  vpsllw $4, %ymm29, %ymm13
  vpsubb %ymm25, %ymm14, %ymm21
  vpsllw $4, %ymm21, %ymm9
  vpsllw $4, %ymm26, %ymm30
  vpxord (%r8), %ymm17, %ymm23
  vpxord (%r8), %ymm5, %ymm7
  vpandd %ymm1, %ymm13, %ymm25
  vpxord (%r8), %ymm26, %ymm26
  vpsubb %ymm25, %ymm4, %ymm11
  vpsllw $4, %ymm17, %ymm18
  vpandd %ymm1, %ymm18, %ymm18
  vpsubb %ymm22, %ymm10, %ymm17
  vpaddb 32(%r8), %ymm23, %ymm23
  vpermq $216, %ymm23, %ymm23
  vpxord (%r8), %ymm28, %ymm5
  vpxord (%r8), %ymm29, %ymm22
  vpxord (%r8), %ymm11, %ymm0
  vpaddb 32(%r8), %ymm7, %ymm14
  vpermq $216, %ymm14, %ymm13
  vpxord (%r8), %ymm21, %ymm4
  vpaddb 64(%r8), %ymm26, %ymm14
  vpaddb 32(%r8), %ymm4, %ymm10
  vpaddb 32(%r8), %ymm22, %ymm7
  vpermq $216, %ymm10, %ymm28
  vpaddb 32(%r8), %ymm0, %ymm4
  vpaddb 64(%r8), %ymm5, %ymm25
  vpermq $216, %ymm25, %ymm25
  vpxord (%r8), %ymm15, %ymm15
  vpaddb 32(%r8), %ymm15, %ymm12
  vpandd %ymm1, %ymm24, %ymm21
  vpandd %ymm1, %ymm30, %ymm29
  vpxord (%r8), %ymm27, %ymm27
  vpaddb 64(%r8), %ymm27, %ymm27
  vpsubb %ymm21, %ymm16, %ymm26
  vpermq $216, %ymm12, %ymm12
  vpermq $216, %ymm27, %ymm22
  vpshufb 96(%r8), %ymm23, %ymm23
  vpxord (%r8), %ymm26, %ymm15
  vpsubb %ymm18, %ymm3, %ymm3
  vpandd %ymm1, %ymm9, %ymm0
  vpaddb 64(%r8), %ymm15, %ymm9
  vpsllw $4, %ymm17, %ymm5
  vpermq $216, %ymm9, %ymm27
  vpandd %ymm1, %ymm5, %ymm30
  vpsubb %ymm30, %ymm19, %ymm11
  vpxord (%r8), %ymm11, %ymm21
  vpaddb 64(%r8), %ymm21, %ymm16
  vpshufb 96(%r8), %ymm27, %ymm24
  vpshufb 96(%r8), %ymm13, %ymm26
  vpermq $216, %ymm4, %ymm30
  vpsubb %ymm29, %ymm20, %ymm5
  vpshufb 96(%r8), %ymm12, %ymm29
  vpsubb %ymm0, %ymm6, %ymm6
  vpshufb 96(%r8), %ymm25, %ymm0
  vpshufb 96(%r8), %ymm30, %ymm27
  vpermq $216, %ymm14, %ymm30
  vpunpckhbw %ymm24, %ymm27, %ymm18
  vpxord (%r8), %ymm3, %ymm25
  vpermq $216, %ymm16, %ymm3
  vpshufb 96(%r8), %ymm22, %ymm21
  vpxord (%r8), %ymm5, %ymm12
  vpermq $216, %ymm7, %ymm10
  vpxord (%r8), %ymm6, %ymm7
  vpshufb 96(%r8), %ymm3, %ymm11
  vpaddb 32(%r8), %ymm7, %ymm16
  vpermq $216, %ymm16, %ymm19
  vpxord (%r8), %ymm8, %ymm3
  vpunpckhbw %ymm11, %ymm26, %ymm8
  vpunpcklbw %ymm0, %ymm23, %ymm9
  vpaddb 32(%r8), %ymm25, %ymm14
  vpermq $216, %ymm14, %ymm15
  vpshufb 96(%r8), %ymm15, %ymm13
  vpshufb 96(%r8), %ymm28, %ymm28
  vpshufb 96(%r8), %ymm10, %ymm1
  vpunpckhbw %ymm0, %ymm23, %ymm0
  vpxord (%r8), %ymm17, %ymm5
  vpunpcklbw %ymm24, %ymm27, %ymm4
  vpmaddubsw %ymm2, %ymm4, %ymm7
  vpaddb 64(%r8), %ymm5, %ymm22
  vpaddb 64(%r8), %ymm12, %ymm15
  vpermq $216, %ymm15, %ymm24
  vpmaddubsw %ymm2, %ymm8, %ymm8
  vpunpcklbw %ymm21, %ymm13, %ymm12
  vpaddb 64(%r8), %ymm3, %ymm20
  vpermq $216, %ymm20, %ymm15
  vpshufb 96(%r8), %ymm15, %ymm25
  vpunpcklbw %ymm25, %ymm1, %ymm10
  vpermq $216, %ymm22, %ymm5
  vpshufb 96(%r8), %ymm5, %ymm5
  vpunpckhbw %ymm21, %ymm13, %ymm13
  vpunpckhbw %ymm5, %ymm29, %ymm21
  vpmaddubsw %ymm2, %ymm12, %ymm17
  vpunpcklbw %ymm11, %ymm26, %ymm4
  vpmaddubsw %ymm2, %ymm4, %ymm3
  vmovdqa64 %ymm17, (%r11)
  vpshufb 96(%r8), %ymm24, %ymm12
  vpshufb 96(%r8), %ymm19, %ymm22
  vmovdqa64 %ymm8, 160(%r11)
  vpunpckhbw %ymm12, %ymm22, %ymm27
  vpshufb 96(%r8), %ymm30, %ymm14
  vpmaddubsw %ymm2, %ymm27, %ymm20
  vpunpcklbw %ymm12, %ymm22, %ymm12
  vpmaddubsw %ymm2, %ymm0, %ymm24
  vmovdqa64 %ymm24, 288(%r11)
  vpmaddubsw %ymm2, %ymm12, %ymm27
  vpmaddubsw %ymm2, %ymm10, %ymm16
  vmovdqa64 %ymm7, 64(%r11)
  vpunpckhbw %ymm14, %ymm28, %ymm15
  vpmaddubsw %ymm2, %ymm15, %ymm22
  vpunpckhbw %ymm25, %ymm1, %ymm17
  vpunpcklbw %ymm5, %ymm29, %ymm4
  vpmaddubsw %ymm2, %ymm13, %ymm26
  vpmaddubsw %ymm2, %ymm18, %ymm18
  vpmaddubsw %ymm2, %ymm9, %ymm9
  vmovdqa64 %ymm27, 192(%r11)
  vmovdqa64 %ymm22, 480(%r11)
  vpmaddubsw %ymm2, %ymm4, %ymm12
  vmovdqa64 %ymm12, 384(%r11)
  vpunpcklbw %ymm14, %ymm28, %ymm24
  vmovdqa64 %ymm20, 224(%r11)
  vmovdqa64 %ymm18, 96(%r11)
  vpmaddubsw %ymm2, %ymm24, %ymm15
  vmovdqa64 %ymm15, 448(%r11)
  vmovdqa64 %ymm3, 128(%r11)
  vmovdqa64 %ymm9, 256(%r11)
  vpmaddubsw %ymm2, %ymm17, %ymm10
  vpmaddubsw %ymm2, %ymm21, %ymm13
  vmovdqa64 %ymm16, 320(%r11)
  vmovdqa64 %ymm10, 352(%r11)
  vmovdqa64 %ymm13, 416(%r11)
  vmovdqa64 %ymm26, 32(%r11)
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %rbx
  leaq 8(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  retq
FASTP_END fastpq_dsa_product4_avx512y

FASTP_TEXT fastpq_dsa_transform_avx512y
/* Stores hat at rdi, |x| <= 8.2 q; rax and r10 are preserved. The polynomial is at rdi, after two layers, |x| <= 2.1 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_transform_avx512y
  kmovq Ldsa_avx512y_c19(%rip), %k1
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm0
  leaq Ldsa_avx512y_forward(%rip), %rcx
  movl $2, %edx
  .p2align 4
Lfastpq_dsa_transform_avx512y_forward:
  vmovdqa64 192(%rdi), %ymm2
  vmovdqa64 160(%rdi), %ymm10
  vmovdqa64 64(%rdi), %ymm22
  vmovdqa64 480(%rdi), %ymm14
  vmovshdup %ymm14, %ymm16
  vpmuldq (%rcx){1to4}, %ymm10, %ymm19
  vmovdqa64 224(%rdi), %ymm20
  vmovdqa64 448(%rdi), %ymm13
  vmovdqa64 384(%rdi), %ymm7
  vpmuldq (%rcx){1to4}, %ymm2, %ymm1
  vmovshdup %ymm10, %ymm24
  vpmuldq (%rcx){1to4}, %ymm24, %ymm3
  vmovshdup %ymm2, %ymm18
  vpmuldq (%rcx){1to4}, %ymm18, %ymm11
  vpmulld 4(%rcx){1to8}, %ymm10, %ymm4
  vpmuldq 8(%rcx){1to4}, %ymm7, %ymm12
  vpmulld 4(%rcx){1to8}, %ymm2, %ymm18
  vmovshdup %ymm20, %ymm15
  vpmulld 12(%rcx){1to8}, %ymm7, %ymm25
  vpmuldq (%rcx){1to4}, %ymm20, %ymm8
  vmovshdup %ymm1, %ymm11{%k1}
  vmovdqa64 96(%rdi), %ymm1
  vpmuldq (%rcx){1to4}, %ymm15, %ymm5
  vmovshdup %ymm8, %ymm5{%k1}
  vpmulld %ymm0, %ymm5, %ymm2
  vpmuldq 8(%rcx){1to4}, %ymm16, %ymm6
  vmovdqa64 128(%rdi), %ymm21
  vmovshdup %ymm7, %ymm15
  vpmulld %ymm0, %ymm11, %ymm5
  vmovshdup %ymm19, %ymm3{%k1}
  vmovshdup %ymm21, %ymm9
  vpmuldq 8(%rcx){1to4}, %ymm15, %ymm23
  vmovdqa64 416(%rdi), %ymm7
  vpmuldq 8(%rcx){1to4}, %ymm7, %ymm17
  vmovshdup %ymm7, %ymm11
  vpmuldq 8(%rcx){1to4}, %ymm14, %ymm19
  vpmulld %ymm0, %ymm3, %ymm16
  vpsubd %ymm16, %ymm4, %ymm4
  vmovshdup %ymm19, %ymm6{%k1}
  vpsubd %ymm5, %ymm18, %ymm5
  vpmuldq (%rcx){1to4}, %ymm21, %ymm16
  vpmuldq 8(%rcx){1to4}, %ymm13, %ymm19
  vpmuldq 8(%rcx){1to4}, %ymm11, %ymm24
  vpmuldq (%rcx){1to4}, %ymm9, %ymm8
  vmovshdup %ymm12, %ymm23{%k1}
  vpmulld 4(%rcx){1to8}, %ymm20, %ymm15
  vpmulld 12(%rcx){1to8}, %ymm7, %ymm11
  vpaddd %ymm5, %ymm22, %ymm9
  vpsubd %ymm5, %ymm22, %ymm10
  vmovdqa64 352(%rdi), %ymm22
  vmovshdup %ymm17, %ymm24{%k1}
  vpmulld 12(%rcx){1to8}, %ymm14, %ymm20
  vpmulld %ymm0, %ymm6, %ymm18
  vpsubd %ymm2, %ymm15, %ymm6
  vpaddd %ymm6, %ymm1, %ymm3
  vmovshdup %ymm16, %ymm8{%k1}
  vpmuldq 16(%rcx){1to4}, %ymm3, %ymm5
  vmovshdup %ymm3, %ymm12
  vmovshdup %ymm13, %ymm14
  vpmuldq 8(%rcx){1to4}, %ymm14, %ymm2
  vmovshdup %ymm19, %ymm2{%k1}
  vpsubd %ymm18, %ymm20, %ymm20
  vpmuldq 16(%rcx){1to4}, %ymm12, %ymm18
  vmovshdup %ymm10, %ymm16
  vpmuldq 24(%rcx){1to4}, %ymm10, %ymm17
  vpmuldq 24(%rcx){1to4}, %ymm16, %ymm7
  vmovshdup %ymm17, %ymm7{%k1}
  vpmulld %ymm0, %ymm8, %ymm14
  vpmulld %ymm0, %ymm23, %ymm19
  vpsubd %ymm6, %ymm1, %ymm1
  vpmulld 4(%rcx){1to8}, %ymm21, %ymm21
  vpmulld %ymm0, %ymm24, %ymm24
  vmovshdup %ymm5, %ymm18{%k1}
  vpmuldq 16(%rcx){1to4}, %ymm9, %ymm15
  vpmulld 12(%rcx){1to8}, %ymm13, %ymm17
  vmovshdup %ymm1, %ymm6
  vpmulld 20(%rcx){1to8}, %ymm3, %ymm13
  vpsubd %ymm14, %ymm21, %ymm16
  vpmulld %ymm0, %ymm2, %ymm12
  vpsubd %ymm12, %ymm17, %ymm3
  vmovshdup %ymm9, %ymm2
  vpmuldq 16(%rcx){1to4}, %ymm2, %ymm12
  vpsubd %ymm24, %ymm11, %ymm8
  vpmulld %ymm0, %ymm18, %ymm18
  vmovdqa64 32(%rdi), %ymm14
  vpmulld 28(%rcx){1to8}, %ymm10, %ymm5
  vpmuldq 24(%rcx){1to4}, %ymm1, %ymm21
  vpaddd %ymm20, %ymm22, %ymm24
  vpsubd %ymm20, %ymm22, %ymm22
  vmovshdup %ymm22, %ymm11
  vpmulld %ymm0, %ymm7, %ymm17
  vmovshdup %ymm24, %ymm20
  vpmuldq 24(%rcx){1to4}, %ymm6, %ymm23
  vpmulld 28(%rcx){1to8}, %ymm1, %ymm6
  vmovshdup %ymm15, %ymm12{%k1}
  vmovdqa64 288(%rdi), %ymm7
  vpsubd %ymm19, %ymm25, %ymm2
  vpmuldq 32(%rcx){1to4}, %ymm24, %ymm25
  vpmulld %ymm0, %ymm12, %ymm10
  vmovdqa64 320(%rdi), %ymm12
  vmovshdup %ymm21, %ymm23{%k1}
  vpaddd %ymm3, %ymm12, %ymm1
  vpaddd %ymm4, %ymm14, %ymm21
  vpsubd %ymm4, %ymm14, %ymm4
  vpsubd %ymm18, %ymm13, %ymm13
  vpaddd %ymm8, %ymm7, %ymm15
  vpsubd %ymm8, %ymm7, %ymm7
  vpmuldq 32(%rcx){1to4}, %ymm20, %ymm19
  vmovshdup %ymm25, %ymm19{%k1}
  vpsubd %ymm3, %ymm12, %ymm8
  vpaddd %ymm13, %ymm21, %ymm20
  vpmulld %ymm0, %ymm23, %ymm23
  vpmulld 36(%rcx){1to8}, %ymm24, %ymm24
  vmovdqa64 (%rdi), %ymm3
  vpsubd %ymm17, %ymm5, %ymm25
  vpsubd %ymm16, %ymm3, %ymm5
  vpmulld 20(%rcx){1to8}, %ymm9, %ymm18
  vpmulld 36(%rcx){1to8}, %ymm1, %ymm12
  vmovdqa64 256(%rdi), %ymm14
  vpmulld %ymm0, %ymm19, %ymm19
  vpmuldq 40(%rcx){1to4}, %ymm11, %ymm9
  vpaddd %ymm16, %ymm3, %ymm11
  vpsubd %ymm13, %ymm21, %ymm16
  vpmuldq 40(%rcx){1to4}, %ymm22, %ymm17
  vmovshdup %ymm17, %ymm9{%k1}
  vmovshdup %ymm1, %ymm21
  vpmuldq 32(%rcx){1to4}, %ymm21, %ymm17
  vpsubd %ymm10, %ymm18, %ymm3
  vpmuldq 32(%rcx){1to4}, %ymm1, %ymm1
  vmovshdup %ymm1, %ymm17{%k1}
  vmovshdup %ymm20, %ymm21
  vmovshdup %ymm8, %ymm1
  vpmuldq 48(%rcx){1to4}, %ymm21, %ymm18
  vpsubd %ymm23, %ymm6, %ymm6
  vpmulld 44(%rcx){1to8}, %ymm22, %ymm10
  vpmuldq 40(%rcx){1to4}, %ymm8, %ymm23
  vpsubd %ymm19, %ymm24, %ymm19
  vpmuldq 48(%rcx){1to4}, %ymm20, %ymm24
  vpaddd %ymm25, %ymm5, %ymm13
  vpmulld %ymm0, %ymm17, %ymm21
  vpmuldq 56(%rcx){1to4}, %ymm16, %ymm17
  vpmulld %ymm0, %ymm9, %ymm9
  vpsubd %ymm21, %ymm12, %ymm22
  vpmuldq 40(%rcx){1to4}, %ymm1, %ymm1
  vmovshdup %ymm23, %ymm1{%k1}
  vmovshdup %ymm24, %ymm18{%k1}
  vpsubd %ymm25, %ymm5, %ymm5
  vpmulld 60(%rcx){1to8}, %ymm16, %ymm25
  vpaddd %ymm3, %ymm11, %ymm23
  vpmulld %ymm0, %ymm18, %ymm24
  vmovshdup %ymm16, %ymm21
  vpmuldq 56(%rcx){1to4}, %ymm21, %ymm21
  vpsubd %ymm9, %ymm10, %ymm10
  vpmulld 52(%rcx){1to8}, %ymm20, %ymm9
  vpsubd %ymm24, %ymm9, %ymm18
  vpmulld %ymm0, %ymm1, %ymm20
  vpaddd %ymm6, %ymm4, %ymm1
  vpmuldq 64(%rcx){1to4}, %ymm1, %ymm9
  vpsubd %ymm3, %ymm11, %ymm3
  vmovshdup %ymm1, %ymm16
  vpmuldq 64(%rcx){1to4}, %ymm16, %ymm16
  vpsubd %ymm2, %ymm14, %ymm12
  vmovshdup %ymm9, %ymm16{%k1}
  vmovshdup %ymm17, %ymm21{%k1}
  vpsubd %ymm6, %ymm4, %ymm24
  vpmulld %ymm0, %ymm21, %ymm4
  vpaddd %ymm19, %ymm15, %ymm11
  vpmuldq 80(%rcx){1to4}, %ymm11, %ymm17
  vpaddd %ymm2, %ymm14, %ymm21
  vpmulld 68(%rcx){1to8}, %ymm1, %ymm1
  vpsubd %ymm19, %ymm15, %ymm9
  vpaddd %ymm22, %ymm21, %ymm15
  vpsubd %ymm22, %ymm21, %ymm6
  vpsubd %ymm18, %ymm23, %ymm14
  vpmulld 44(%rcx){1to8}, %ymm8, %ymm21
  vpaddd %ymm18, %ymm23, %ymm18
  vpsubd %ymm20, %ymm21, %ymm21
  vpsubd %ymm21, %ymm12, %ymm8
  vpmulld %ymm0, %ymm16, %ymm16
  vmovshdup %ymm24, %ymm19
  vpsubd %ymm4, %ymm25, %ymm2
  vpsubd %ymm2, %ymm3, %ymm22
  vmovshdup %ymm11, %ymm4
  vpaddd %ymm2, %ymm3, %ymm25
  vpmuldq 72(%rcx){1to4}, %ymm19, %ymm23
  vpmuldq 72(%rcx){1to4}, %ymm24, %ymm3
  vmovshdup %ymm3, %ymm23{%k1}
  vpaddd %ymm10, %ymm7, %ymm19
  vpmuldq 88(%rcx){1to4}, %ymm9, %ymm3
  vpsubd %ymm10, %ymm7, %ymm2
  vpaddd %ymm21, %ymm12, %ymm10
  vmovshdup %ymm9, %ymm20
  vpmulld 76(%rcx){1to8}, %ymm24, %ymm21
  vpmuldq 88(%rcx){1to4}, %ymm20, %ymm7
  vpmulld 92(%rcx){1to8}, %ymm9, %ymm20
  vmovshdup %ymm3, %ymm7{%k1}
  vpmuldq 80(%rcx){1to4}, %ymm4, %ymm3
  vpmulld %ymm0, %ymm23, %ymm24
  vpunpckhqdq %ymm22, %ymm25, %ymm12
  vmovshdup %ymm17, %ymm3{%k1}
  vpsubd %ymm16, %ymm1, %ymm9
  vmovshdup %ymm19, %ymm17
  vpmuldq 96(%rcx){1to4}, %ymm17, %ymm4
  vpmuldq 104(%rcx){1to4}, %ymm2, %ymm23
  vpmulld %ymm0, %ymm3, %ymm17
  vpmulld 84(%rcx){1to8}, %ymm11, %ymm1
  vpsubd %ymm24, %ymm21, %ymm24
  vmovshdup %ymm2, %ymm3
  vpmuldq 104(%rcx){1to4}, %ymm3, %ymm21
  vmovshdup %ymm23, %ymm21{%k1}
  vpmulld %ymm0, %ymm7, %ymm7
  vpmuldq 96(%rcx){1to4}, %ymm19, %ymm16
  vpsubd %ymm24, %ymm5, %ymm23
  vmovshdup %ymm16, %ymm4{%k1}
  vpsubd %ymm17, %ymm1, %ymm11
  vpunpcklqdq %ymm22, %ymm25, %ymm3
  vpmuldq 160(%rcx), %ymm12, %ymm25
  vpmulld 108(%rcx){1to8}, %ymm2, %ymm2
  vpsubd %ymm11, %ymm15, %ymm16
  vpunpckhqdq %ymm14, %ymm18, %ymm22
  vpsubd %ymm7, %ymm20, %ymm20
  vpmulld 100(%rcx){1to8}, %ymm19, %ymm1
  vpaddd %ymm11, %ymm15, %ymm7
  vpunpcklqdq %ymm14, %ymm18, %ymm14
  vpmulld %ymm0, %ymm4, %ymm4
  vpsubd %ymm4, %ymm1, %ymm18
  vmovshdup %ymm12, %ymm11
  vpmuldq 160(%rcx), %ymm11, %ymm11
  vmovshdup %ymm22, %ymm17
  vpaddd %ymm20, %ymm6, %ymm4
  vpmulld %ymm0, %ymm21, %ymm21
  vmovshdup %ymm25, %ymm11{%k1}
  vpmuldq 128(%rcx), %ymm17, %ymm17
  vpaddd %ymm9, %ymm13, %ymm1
  vpsubd %ymm9, %ymm13, %ymm25
  vpunpckhqdq %ymm25, %ymm1, %ymm15
  vpunpcklqdq %ymm25, %ymm1, %ymm9
  vpsubd %ymm20, %ymm6, %ymm1
  vpsubd %ymm18, %ymm10, %ymm13
  vpaddd %ymm18, %ymm10, %ymm25
  vpunpckhqdq %ymm16, %ymm7, %ymm19
  vpmuldq 128(%rcx), %ymm22, %ymm6
  vmovshdup %ymm6, %ymm17{%k1}
  vpmuldq 256(%rcx), %ymm19, %ymm6
  vpsubd %ymm21, %ymm2, %ymm2
  vmovshdup 128(%rcx), %ymm20
  vpunpcklqdq %ymm16, %ymm7, %ymm7
  vpunpcklqdq %ymm13, %ymm25, %ymm10
  vpmulld %ymm20, %ymm22, %ymm20
  vmovshdup %ymm15, %ymm22
  vmovshdup 160(%rcx), %ymm18
  vmovshdup 256(%rcx), %ymm16
  vpaddd %ymm24, %ymm5, %ymm5
  vpmulld %ymm0, %ymm11, %ymm21
  vpmulld %ymm0, %ymm17, %ymm11
  vpmulld %ymm16, %ymm19, %ymm17
  vpmulld %ymm18, %ymm12, %ymm16
  vmovshdup 192(%rcx), %ymm24
  vpmuldq 192(%rcx), %ymm15, %ymm12
  vpmulld %ymm24, %ymm15, %ymm18
  vpunpckhqdq %ymm1, %ymm4, %ymm24
  vmovshdup %ymm19, %ymm15
  vpmuldq 256(%rcx), %ymm15, %ymm15
  vpunpckhqdq %ymm13, %ymm25, %ymm19
  vpmuldq 192(%rcx), %ymm22, %ymm22
  vmovshdup %ymm12, %ymm22{%k1}
  vmovshdup %ymm6, %ymm15{%k1}
  vpunpcklqdq %ymm1, %ymm4, %ymm4
  vpunpckhqdq %ymm23, %ymm5, %ymm13
  vmovshdup %ymm24, %ymm6
  vpsubd %ymm2, %ymm8, %ymm25
  vpunpcklqdq %ymm23, %ymm5, %ymm1
  vpmuldq 224(%rcx), %ymm13, %ymm23
  vpsubd %ymm21, %ymm16, %ymm16
  vpsubd %ymm11, %ymm20, %ymm12
  vmovshdup %ymm13, %ymm20
  vpmuldq 224(%rcx), %ymm20, %ymm20
  vmovshdup %ymm23, %ymm20{%k1}
  vpaddd %ymm2, %ymm8, %ymm5
  vpsubd %ymm16, %ymm3, %ymm8
  vpmulld %ymm0, %ymm15, %ymm2
  vpmuldq 288(%rcx), %ymm24, %ymm15
  vpmulld %ymm0, %ymm22, %ymm21
  vpaddd %ymm16, %ymm3, %ymm22
  vmovshdup 224(%rcx), %ymm3
  vmovshdup %ymm19, %ymm11
  vpmuldq 288(%rcx), %ymm6, %ymm23
  vpsubd %ymm2, %ymm17, %ymm17
  vpunpcklqdq %ymm25, %ymm5, %ymm2
  vpunpckhqdq %ymm25, %ymm5, %ymm16
  vpmulld %ymm0, %ymm20, %ymm6
  vpmulld %ymm3, %ymm13, %ymm3
  vmovshdup %ymm16, %ymm13
  vpsubd %ymm21, %ymm18, %ymm20
  vpaddd %ymm12, %ymm14, %ymm21
  vpsubd %ymm12, %ymm14, %ymm25
  vpmuldq 352(%rcx), %ymm13, %ymm13
  vmovshdup %ymm15, %ymm23{%k1}
  vmovshdup 288(%rcx), %ymm15
  vpmulld %ymm15, %ymm24, %ymm24
  vpaddd %ymm20, %ymm9, %ymm12
  vshufi64x2 $3, %ymm25, %ymm21, %ymm5
  vpmuldq 320(%rcx), %ymm19, %ymm18
  vpmuldq 320(%rcx), %ymm11, %ymm11
  vmovshdup 320(%rcx), %ymm14
  vpsubd %ymm20, %ymm9, %ymm9
  vshufi64x2 $3, %ymm9, %ymm12, %ymm15
  vmovshdup %ymm18, %ymm11{%k1}
  vpsubd %ymm6, %ymm3, %ymm18
  vshufi64x2 $0, %ymm9, %ymm12, %ymm6
  vpmulld %ymm14, %ymm19, %ymm3
  vshufi64x2 $0, %ymm25, %ymm21, %ymm21
  vshufi64x2 $3, %ymm8, %ymm22, %ymm25
  vpmulld %ymm0, %ymm23, %ymm20
  vmovshdup %ymm25, %ymm23
  vpmuldq 352(%rcx), %ymm16, %ymm19
  vpmulld %ymm0, %ymm11, %ymm11
  vmovshdup 352(%rcx), %ymm14
  vpmulld %ymm14, %ymm16, %ymm9
  vmovshdup %ymm19, %ymm13{%k1}
  vpsubd %ymm20, %ymm24, %ymm14
  vpaddd %ymm14, %ymm4, %ymm19
  vpsubd %ymm14, %ymm4, %ymm24
  vpsubd %ymm11, %ymm3, %ymm11
  vshufi64x2 $3, %ymm24, %ymm19, %ymm4
  vpsubd %ymm17, %ymm7, %ymm14
  vpmulld %ymm0, %ymm13, %ymm3
  vmovshdup %ymm5, %ymm16
  vpmuldq 384(%rcx), %ymm16, %ymm16
  vpsubd %ymm3, %ymm9, %ymm9
  vpmuldq 416(%rcx), %ymm23, %ymm23
  vpmuldq 384(%rcx), %ymm5, %ymm12
  vmovshdup 416(%rcx), %ymm13
  vshufi64x2 $0, %ymm8, %ymm22, %ymm3
  vpsubd %ymm18, %ymm1, %ymm20
  vpaddd %ymm18, %ymm1, %ymm1
  vpmulld %ymm13, %ymm25, %ymm8
  vpaddd %ymm17, %ymm7, %ymm7
  vmovshdup 448(%rcx), %ymm18
  vpmuldq 416(%rcx), %ymm25, %ymm13
  vmovshdup %ymm15, %ymm25
  vmovshdup %ymm12, %ymm16{%k1}
  vmovshdup %ymm4, %ymm22
  vpmuldq 448(%rcx), %ymm15, %ymm12
  vshufi64x2 $0, %ymm24, %ymm19, %ymm17
  vpmuldq 448(%rcx), %ymm25, %ymm24
  vmovshdup %ymm13, %ymm23{%k1}
  vmovshdup %ymm12, %ymm24{%k1}
  vpmulld %ymm0, %ymm23, %ymm19
  vshufi64x2 $3, %ymm20, %ymm1, %ymm13
  vshufi64x2 $3, %ymm14, %ymm7, %ymm23
  vpaddd %ymm11, %ymm10, %ymm12
  vshufi64x2 $0, %ymm14, %ymm7, %ymm7
  vpmuldq 544(%rcx), %ymm22, %ymm22
  vpmuldq 544(%rcx), %ymm4, %ymm14
  vmovshdup %ymm14, %ymm22{%k1}
  vpmulld %ymm18, %ymm15, %ymm25
  vpsubd %ymm11, %ymm10, %ymm10
  vmovshdup 512(%rcx), %ymm18
  vpmulld %ymm0, %ymm16, %ymm15
  vshufi64x2 $0, %ymm20, %ymm1, %ymm1
  vmovshdup %ymm23, %ymm20
  vpaddd %ymm9, %ymm2, %ymm11
  vpmulld %ymm0, %ymm24, %ymm14
  vpmulld %ymm18, %ymm23, %ymm24
  vpsubd %ymm9, %ymm2, %ymm2
  vshufi64x2 $3, %ymm10, %ymm12, %ymm18
  vshufi64x2 $0, %ymm10, %ymm12, %ymm10
  vshufi64x2 $3, %ymm2, %ymm11, %ymm16
  vmovshdup 384(%rcx), %ymm9
  vpmuldq 512(%rcx), %ymm20, %ymm20
  vpmulld %ymm9, %ymm5, %ymm9
  vpsubd %ymm14, %ymm25, %ymm14
  vpsubd %ymm19, %ymm8, %ymm8
  vpmulld %ymm0, %ymm22, %ymm22
  vpmuldq 512(%rcx), %ymm23, %ymm25
  vmovshdup %ymm25, %ymm20{%k1}
  vpmuldq 480(%rcx), %ymm13, %ymm5
  vpsubd %ymm15, %ymm9, %ymm25
  vpsubd %ymm8, %ymm3, %ymm9
  vmovshdup %ymm13, %ymm23
  vpmuldq 480(%rcx), %ymm23, %ymm12
  vmovshdup 544(%rcx), %ymm19
  vmovshdup %ymm5, %ymm12{%k1}
  vpaddd %ymm25, %ymm21, %ymm15
  vmovshdup %ymm16, %ymm23
  vshufi64x2 $0, %ymm2, %ymm11, %ymm2
  vpsubd %ymm25, %ymm21, %ymm5
  vmovshdup 608(%rcx), %ymm21
  vpaddd %ymm8, %ymm3, %ymm25
  vpmulld %ymm0, %ymm20, %ymm3
  vpmulld %ymm19, %ymm4, %ymm20
  vpmuldq 608(%rcx), %ymm23, %ymm4
  vpsubd %ymm14, %ymm6, %ymm19
  vmovshdup 480(%rcx), %ymm23
  vmovshdup %ymm18, %ymm11
  vpmuldq 576(%rcx), %ymm11, %ymm8
  vpmulld %ymm23, %ymm13, %ymm13
  vpmuldq 576(%rcx), %ymm18, %ymm23
  vpsubd %ymm3, %ymm24, %ymm11
  vmovshdup %ymm23, %ymm8{%k1}
  vpmuldq 608(%rcx), %ymm16, %ymm24
  vmovshdup %ymm24, %ymm4{%k1}
  vpmulld %ymm21, %ymm16, %ymm23
  vpmulld %ymm0, %ymm12, %ymm21
  vpsubd %ymm22, %ymm20, %ymm12
  vmovshdup 576(%rcx), %ymm22
  vshufps $221, %ymm9, %ymm25, %ymm24
  vshufps $136, %ymm9, %ymm25, %ymm3
  vpmulld %ymm22, %ymm18, %ymm18
  vpmuldq 704(%rcx), %ymm24, %ymm22
  vshufps $136, %ymm5, %ymm15, %ymm25
  vshufps $221, %ymm5, %ymm15, %ymm5
  vpsubd %ymm21, %ymm13, %ymm15
  vpaddd %ymm12, %ymm17, %ymm13
  vpaddd %ymm14, %ymm6, %ymm21
  vshufps $136, %ymm19, %ymm21, %ymm6
  vmovshdup 704(%rcx), %ymm14
  vshufps $221, %ymm19, %ymm21, %ymm19
  vpsubd %ymm12, %ymm17, %ymm21
  vpmulld %ymm0, %ymm4, %ymm16
  vmovshdup %ymm24, %ymm20
  vpmuldq %ymm14, %ymm20, %ymm17
  vmovshdup %ymm22, %ymm17{%k1}
  vpmulld 736(%rcx), %ymm24, %ymm24
  vpsubd %ymm15, %ymm1, %ymm12
  vpaddd %ymm15, %ymm1, %ymm15
  vpmulld %ymm0, %ymm8, %ymm22
  vpsubd %ymm22, %ymm18, %ymm18
  vshufps $221, %ymm21, %ymm13, %ymm4
  vshufps $136, %ymm21, %ymm13, %ymm13
  vpmulld 800(%rcx), %ymm19, %ymm21
  vpmuldq 768(%rcx), %ymm19, %ymm8
  vmovshdup %ymm19, %ymm14
  vpmuldq 640(%rcx), %ymm5, %ymm9
  vshufps $136, %ymm12, %ymm15, %ymm1
  vpsubd %ymm16, %ymm23, %ymm23
  vpmulld %ymm0, %ymm17, %ymm17
  vpaddd %ymm23, %ymm2, %ymm20
  vpsubd %ymm23, %ymm2, %ymm2
  vshufps $221, %ymm12, %ymm15, %ymm12
  vpsubd %ymm11, %ymm7, %ymm16
  vpsubd %ymm17, %ymm24, %ymm19
  vmovshdup %ymm5, %ymm24
  vmovshdup 768(%rcx), %ymm22
  vpmuldq %ymm22, %ymm14, %ymm17
  vpaddd %ymm11, %ymm7, %ymm7
  vpsubd %ymm18, %ymm10, %ymm11
  vshufps $221, %ymm16, %ymm7, %ymm22
  vmovshdup %ymm8, %ymm17{%k1}
  vpaddd %ymm18, %ymm10, %ymm14
  vpaddd %ymm19, %ymm3, %ymm10
  vshufps $136, %ymm16, %ymm7, %ymm7
  vmovshdup %ymm12, %ymm8
  vpsubd %ymm19, %ymm3, %ymm16
  vmovshdup 832(%rcx), %ymm18
  vmovdqa64 %ymm16, 96(%rdi)
  vmovshdup 640(%rcx), %ymm15
  vpmuldq %ymm15, %ymm24, %ymm24
  vmovshdup 960(%rcx), %ymm23
  vpmulld 864(%rcx), %ymm12, %ymm3
  vpmulld %ymm0, %ymm17, %ymm17
  vmovshdup %ymm9, %ymm24{%k1}
  vpsubd %ymm17, %ymm21, %ymm21
  vpmulld 672(%rcx), %ymm5, %ymm19
  vpmuldq 832(%rcx), %ymm12, %ymm16
  vpmuldq %ymm18, %ymm8, %ymm8
  vpsubd %ymm21, %ymm6, %ymm12
  vmovdqa64 %ymm12, 160(%rdi)
  vmovshdup 1088(%rcx), %ymm12
  vpmuldq 896(%rcx), %ymm22, %ymm5
  vmovshdup %ymm16, %ymm8{%k1}
  vmovshdup %ymm4, %ymm16
  vpmuldq %ymm23, %ymm16, %ymm15
  vshufps $136, %ymm11, %ymm14, %ymm9
  vshufps $221, %ymm2, %ymm20, %ymm16
  vshufps $136, %ymm2, %ymm20, %ymm20
  vpmulld 992(%rcx), %ymm4, %ymm17
  vmovdqa64 %ymm10, 64(%rdi)
  vmovshdup 1024(%rcx), %ymm10
  vpaddd %ymm21, %ymm6, %ymm6
  vpmuldq 1088(%rcx), %ymm16, %ymm23
  vpmuldq 960(%rcx), %ymm4, %ymm4
  vpmulld %ymm0, %ymm8, %ymm2
  vpmulld %ymm0, %ymm24, %ymm24
  vmovshdup %ymm4, %ymm15{%k1}
  vpsubd %ymm24, %ymm19, %ymm21
  vpsubd %ymm21, %ymm25, %ymm18
  vmovdqa64 %ymm18, 32(%rdi)
  vshufps $221, %ymm11, %ymm14, %ymm14
  vpmuldq 1024(%rcx), %ymm14, %ymm8
  vpaddd %ymm21, %ymm25, %ymm11
  vmovshdup %ymm16, %ymm4
  vmovshdup 896(%rcx), %ymm19
  vmovshdup %ymm22, %ymm24
  vmovdqa64 %ymm6, 128(%rdi)
  vpsubd %ymm2, %ymm3, %ymm2
  vpaddd %ymm2, %ymm1, %ymm6
  vmovshdup %ymm14, %ymm25
  vpmuldq %ymm12, %ymm4, %ymm18
  vmovshdup %ymm23, %ymm18{%k1}
  vpmulld %ymm0, %ymm18, %ymm21
  vpmuldq %ymm10, %ymm25, %ymm25
  vmovshdup %ymm8, %ymm25{%k1}
  vpmulld 1120(%rcx), %ymm16, %ymm8
  vpmuldq %ymm19, %ymm24, %ymm19
  vpmulld 928(%rcx), %ymm22, %ymm18
  vmovdqa64 %ymm11, (%rdi)
  vmovshdup %ymm5, %ymm19{%k1}
  vpmulld 1056(%rcx), %ymm14, %ymm3
  vmovdqa64 %ymm6, 192(%rdi)
  vpmulld %ymm0, %ymm25, %ymm4
  vpsubd %ymm2, %ymm1, %ymm12
  vmovdqa64 %ymm12, 224(%rdi)
  vpmulld %ymm0, %ymm15, %ymm16
  vpmulld %ymm0, %ymm19, %ymm1
  vpsubd %ymm16, %ymm17, %ymm17
  vpsubd %ymm1, %ymm18, %ymm5
  vpaddd %ymm17, %ymm13, %ymm23
  vmovdqa64 %ymm23, 320(%rdi)
  addq $1152, %rcx
  vpaddd %ymm5, %ymm7, %ymm25
  vmovdqa64 %ymm25, 256(%rdi)
  vpsubd %ymm4, %ymm3, %ymm10
  vpaddd %ymm10, %ymm9, %ymm16
  vmovdqa64 %ymm16, 384(%rdi)
  vpsubd %ymm17, %ymm13, %ymm15
  vpsubd %ymm21, %ymm8, %ymm11
  vpsubd %ymm11, %ymm20, %ymm14
  vpaddd %ymm11, %ymm20, %ymm22
  vmovdqa64 %ymm22, 448(%rdi)
  vpsubd %ymm10, %ymm9, %ymm4
  vpsubd %ymm5, %ymm7, %ymm24
  vmovdqa64 %ymm15, 352(%rdi)
  vmovdqa64 %ymm14, 480(%rdi)
  vmovdqa64 %ymm4, 416(%rdi)
  vmovdqa64 %ymm24, 288(%rdi)
  addq $512, %rdi
  decl %edx
  jne Lfastpq_dsa_transform_avx512y_forward
  retq
FASTP_END fastpq_dsa_transform_avx512y

FASTP_TEXT fastpq_dsa_opening_avx512y
/* Two layers on the first 16 vector registers, |x| <= 2^19, stored to rdi, which is advanced. Changes r11 and vector registers below 24. */
  .p2align 6
FASTP_STATIC fastpq_dsa_opening_avx512y
  kmovq Ldsa_avx512y_c19(%rip), %k1
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm16
  leaq Ldsa_avx512y_opening(%rip), %r11
  vpmuldq (%r11){1to4}, %ymm2, %ymm20
  vpmuldq (%r11){1to4}, %ymm3, %ymm18
  vmovshdup %ymm2, %ymm21
  vpmuldq (%r11){1to4}, %ymm6, %ymm17
  vmovshdup %ymm6, %ymm22
  vpmulld 4(%r11){1to8}, %ymm2, %ymm23
  vpmuldq (%r11){1to4}, %ymm22, %ymm2
  vmovshdup %ymm17, %ymm2{%k1}
  vmovshdup %ymm3, %ymm17
  vpmuldq (%r11){1to4}, %ymm17, %ymm17
  vpmuldq (%r11){1to4}, %ymm21, %ymm19
  vmovshdup %ymm20, %ymm19{%k1}
  vpmulld 4(%r11){1to8}, %ymm6, %ymm6
  vmovshdup %ymm7, %ymm22
  vpmuldq (%r11){1to4}, %ymm22, %ymm21
  vpmuldq (%r11){1to4}, %ymm7, %ymm20
  vmovshdup %ymm20, %ymm21{%k1}
  vpmulld 4(%r11){1to8}, %ymm3, %ymm3
  vpmuldq (%r11){1to4}, %ymm10, %ymm22
  vmovshdup %ymm18, %ymm17{%k1}
  vpmulld %ymm16, %ymm17, %ymm17
  vpmulld %ymm16, %ymm2, %ymm20
  vmovshdup %ymm10, %ymm2
  vpmulld %ymm16, %ymm19, %ymm18
  vpmuldq (%r11){1to4}, %ymm2, %ymm19
  vmovshdup %ymm11, %ymm2
  vpmulld 4(%r11){1to8}, %ymm7, %ymm7
  vmovshdup %ymm22, %ymm19{%k1}
  vpmuldq (%r11){1to4}, %ymm2, %ymm2
  vpmuldq (%r11){1to4}, %ymm11, %ymm22
  vpsubd %ymm18, %ymm23, %ymm23
  vpmulld 4(%r11){1to8}, %ymm10, %ymm18
  vpmulld %ymm16, %ymm21, %ymm21
  vpsubd %ymm17, %ymm3, %ymm3
  vpmulld %ymm16, %ymm19, %ymm10
  vpsubd %ymm20, %ymm6, %ymm19
  vmovshdup %ymm22, %ymm2{%k1}
  vmovshdup %ymm14, %ymm6
  vpaddd %ymm3, %ymm1, %ymm17
  vpmuldq (%r11){1to4}, %ymm6, %ymm6
  vpsubd %ymm21, %ymm7, %ymm22
  vpmuldq (%r11){1to4}, %ymm14, %ymm20
  vmovshdup %ymm20, %ymm6{%k1}
  vpmulld 4(%r11){1to8}, %ymm11, %ymm21
  vpmulld %ymm16, %ymm6, %ymm11
  vmovshdup %ymm15, %ymm6
  vpaddd %ymm19, %ymm4, %ymm20
  vpmulld %ymm16, %ymm2, %ymm2
  vpsubd %ymm19, %ymm4, %ymm4
  vpaddd %ymm22, %ymm5, %ymm19
  vpsubd %ymm22, %ymm5, %ymm5
  vpmulld 4(%r11){1to8}, %ymm15, %ymm7
  vpsubd %ymm3, %ymm1, %ymm1
  vpmuldq (%r11){1to4}, %ymm15, %ymm3
  vpsubd %ymm2, %ymm21, %ymm15
  vpsubd %ymm10, %ymm18, %ymm21
  vmovshdup %ymm19, %ymm18
  vpmuldq 8(%r11){1to4}, %ymm18, %ymm10
  vpmuldq (%r11){1to4}, %ymm6, %ymm22
  vmovshdup %ymm3, %ymm22{%k1}
  vpaddd %ymm23, %ymm0, %ymm3
  vpmulld 4(%r11){1to8}, %ymm14, %ymm14
  vpaddd %ymm15, %ymm9, %ymm6
  vpmulld %ymm16, %ymm22, %ymm22
  vpsubd %ymm15, %ymm9, %ymm2
  vpmuldq 8(%r11){1to4}, %ymm17, %ymm15
  vmovshdup %ymm17, %ymm9
  vpmuldq 8(%r11){1to4}, %ymm9, %ymm9
  vpsubd %ymm23, %ymm0, %ymm0
  vpmuldq 8(%r11){1to4}, %ymm19, %ymm18
  vpmulld 12(%r11){1to8}, %ymm17, %ymm17
  vpsubd %ymm22, %ymm7, %ymm7
  vmovshdup %ymm18, %ymm10{%k1}
  vpmulld %ymm16, %ymm10, %ymm23
  vmovshdup %ymm1, %ymm18
  vpmuldq 16(%r11){1to4}, %ymm18, %ymm18
  vpmulld 12(%r11){1to8}, %ymm19, %ymm19
  vpsubd %ymm11, %ymm14, %ymm14
  vpsubd %ymm14, %ymm12, %ymm11
  vpaddd %ymm21, %ymm8, %ymm10
  vpaddd %ymm14, %ymm12, %ymm14
  vpsubd %ymm23, %ymm19, %ymm12
  vpmuldq 16(%r11){1to4}, %ymm5, %ymm19
  vpsubd %ymm21, %ymm8, %ymm8
  vmovshdup %ymm5, %ymm22
  vpmuldq 16(%r11){1to4}, %ymm22, %ymm23
  vpmuldq 16(%r11){1to4}, %ymm1, %ymm22
  vmovshdup %ymm19, %ymm23{%k1}
  vmovshdup %ymm15, %ymm9{%k1}
  vmovshdup %ymm6, %ymm15
  vpmuldq 8(%r11){1to4}, %ymm6, %ymm19
  vpmulld %ymm16, %ymm9, %ymm21
  vpmuldq 8(%r11){1to4}, %ymm15, %ymm9
  vpmulld 12(%r11){1to8}, %ymm6, %ymm6
  vpmulld 20(%r11){1to8}, %ymm1, %ymm1
  vmovshdup %ymm22, %ymm18{%k1}
  vpmulld %ymm16, %ymm18, %ymm22
  vpsubd %ymm21, %ymm17, %ymm21
  vpmulld 20(%r11){1to8}, %ymm5, %ymm17
  vpaddd %ymm7, %ymm13, %ymm18
  vpsubd %ymm12, %ymm20, %ymm5
  vpmulld %ymm16, %ymm23, %ymm23
  vmovdqa64 %ymm5, 288(%rdi)
  vmovshdup %ymm19, %ymm9{%k1}
  vpmuldq 16(%r11){1to4}, %ymm2, %ymm5
  vpaddd %ymm12, %ymm20, %ymm19
  vmovdqa64 %ymm19, 32(%rdi)
  vpsubd %ymm22, %ymm1, %ymm19
  vpsubd %ymm19, %ymm0, %ymm22
  vpmuldq 8(%r11){1to4}, %ymm18, %ymm20
  vpsubd %ymm7, %ymm13, %ymm15
  vpmulld 20(%r11){1to8}, %ymm15, %ymm13
  vpaddd %ymm19, %ymm0, %ymm12
  vmovdqa64 %ymm12, 512(%rdi)
  vmovshdup %ymm18, %ymm19
  vpmuldq 8(%r11){1to4}, %ymm19, %ymm7
  vpaddd %ymm21, %ymm3, %ymm12
  vmovshdup %ymm20, %ymm7{%k1}
  vmovdqa64 %ymm22, 768(%rdi)
  vpsubd %ymm23, %ymm17, %ymm19
  vpmulld %ymm16, %ymm9, %ymm1
  vmovshdup %ymm2, %ymm9
  vpsubd %ymm1, %ymm6, %ymm6
  vpmuldq 16(%r11){1to4}, %ymm9, %ymm0
  vmovshdup %ymm5, %ymm0{%k1}
  vpmulld 20(%r11){1to8}, %ymm2, %ymm5
  vpmuldq 16(%r11){1to4}, %ymm15, %ymm22
  vpmulld %ymm16, %ymm0, %ymm9
  vmovdqa64 %ymm12, (%rdi)
  vpsubd %ymm6, %ymm10, %ymm2
  vmovshdup %ymm15, %ymm17
  vpmuldq 16(%r11){1to4}, %ymm17, %ymm12
  vmovdqa64 %ymm2, 320(%rdi)
  vpmulld 12(%r11){1to8}, %ymm18, %ymm1
  vpaddd %ymm6, %ymm10, %ymm10
  vmovdqa64 %ymm10, 64(%rdi)
  vpmulld %ymm16, %ymm7, %ymm23
  vmovshdup %ymm22, %ymm12{%k1}
  vpsubd %ymm23, %ymm1, %ymm7
  vpaddd %ymm7, %ymm14, %ymm10
  vmovdqa64 %ymm10, 96(%rdi)
  vpsubd %ymm7, %ymm14, %ymm22
  vmovdqa64 %ymm22, 352(%rdi)
  vpaddd %ymm19, %ymm4, %ymm7
  vpsubd %ymm21, %ymm3, %ymm21
  vmovdqa64 %ymm21, 256(%rdi)
  vpsubd %ymm19, %ymm4, %ymm14
  vpsubd %ymm9, %ymm5, %ymm6
  vpmulld %ymm16, %ymm12, %ymm23
  vpaddd %ymm6, %ymm8, %ymm0
  vmovdqa64 %ymm0, 576(%rdi)
  vpsubd %ymm23, %ymm13, %ymm16
  vmovdqa64 %ymm14, 800(%rdi)
  vpsubd %ymm6, %ymm8, %ymm9
  vpsubd %ymm16, %ymm11, %ymm23
  vpaddd %ymm16, %ymm11, %ymm5
  vmovdqa64 %ymm5, 608(%rdi)
  vmovdqa64 %ymm9, 832(%rdi)
  vmovdqa64 %ymm23, 864(%rdi)
  vmovdqa64 %ymm7, 544(%rdi)
  addq $128, %rdi
  retq
FASTP_END fastpq_dsa_opening_avx512y

FASTP_TEXT fastpq_dsa_ntt_small_avx512y
/* (out, s, scratch): the hat of 256 signed bytes. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_ntt_small_avx512y
  vmovdqa64 Ldsa_avx512y_c20(%rip), %ymm0
  vmovdqu64 128(%rsi), %ymm10
  vmovdqu64 192(%rsi), %ymm23
  vpshufb %ymm0, %ymm23, %ymm14
  vmovdqa64 %ymm14, 192(%rdx)
  vmovdqu64 (%rsi), %ymm7
  vmovdqu64 64(%rsi), %ymm27
  vmovdqu64 96(%rsi), %ymm8
  vmovdqu64 224(%rsi), %ymm29
  vpshufb %ymm0, %ymm10, %ymm13
  vpshufb %ymm0, %ymm29, %ymm14
  vmovdqu64 160(%rsi), %ymm15
  vmovdqa64 %ymm14, 224(%rdx)
  vmovdqa64 %ymm13, 128(%rdx)
  vmovdqu64 32(%rsi), %ymm3
  vpshufb %ymm0, %ymm3, %ymm30
  vmovdqa64 %ymm30, 32(%rdx)
  vpshufb %ymm0, %ymm8, %ymm5
  vpshufb %ymm0, %ymm7, %ymm9
  movl $2, %eax
  vmovdqa64 %ymm5, 96(%rdx)
  vpshufb %ymm0, %ymm15, %ymm21
  vmovdqa64 %ymm21, 160(%rdx)
  vpshufb %ymm0, %ymm27, %ymm11
  vmovdqa64 %ymm11, 64(%rdx)
  vmovdqa64 %ymm9, (%rdx)
  .p2align 4
Lfastpq_dsa_ntt_small_avx512y_opening:
  vpmovsxbd 192(%rdx), %ymm3
  vpmovsxbd 152(%rdx), %ymm14
  vpmovsxbd 128(%rdx), %ymm2
  vpmovsxbd 216(%rdx), %ymm15
  vpmovsxbd 200(%rdx), %ymm7
  vpmovsxbd 136(%rdx), %ymm6
  vpmovsxbd 16(%rdx), %ymm8
  vpmovsxbd 64(%rdx), %ymm1
  vpmovsxbd 8(%rdx), %ymm4
  vpmovsxbd 144(%rdx), %ymm10
  vpmovsxbd 88(%rdx), %ymm13
  vpmovsxbd 24(%rdx), %ymm12
  vpmovsxbd (%rdx), %ymm0
  vpmovsxbd 80(%rdx), %ymm9
  vpmovsxbd 208(%rdx), %ymm11
  vpmovsxbd 72(%rdx), %ymm5
  callq fastpq_dsa_opening_avx512y
  addq $32, %rdx
  decl %eax
  jne Lfastpq_dsa_ntt_small_avx512y_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx512y
FASTP_END fastpq_dsa_ntt_small_avx512y

FASTP_TEXT fastpq_dsa_mask_ntt17_avx512y
/* (out, packed, scratch): the hat of 2^17 less fields of 18 bits. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt17_avx512y
  vmovdqa64 Ldsa_avx512y_c21(%rip), %ymm24
  vmovdqa64 Ldsa_avx512y_c24(%rip), %ymm27
  vmovdqa64 Ldsa_avx512y_c23(%rip), %ymm26
  vmovdqa64 Ldsa_avx512y_c22(%rip), %ymm25
  movl $2, %eax
  .p2align 4
Lfastpq_dsa_mask_ntt17_avx512y_opening:
  vmovdqu64 324(%rsi), %xmm4
  vmovdqu64 486(%rsi), %xmm31
  vinserti32x4 $1, 488(%rsi), %ymm31, %ymm3
  vmovdqu64 432(%rsi), %xmm5
  vmovdqu64 162(%rsi), %xmm28
  vinserti32x4 $1, 164(%rsi), %ymm28, %ymm30
  vmovdqu64 306(%rsi), %xmm12
  vpshufb %ymm27, %ymm3, %ymm7
  vpsllvd %ymm25, %ymm7, %ymm2
  vinserti32x4 $1, 436(%rsi), %ymm5, %ymm19
  vmovdqu64 36(%rsi), %xmm11
  vpshufb %ymm24, %ymm19, %ymm23
  vmovdqu64 342(%rsi), %xmm14
  vinserti32x4 $1, 344(%rsi), %ymm14, %ymm28
  vpshufb %ymm27, %ymm28, %ymm18
  vmovdqu64 450(%rsi), %xmm22
  vpsllvd %ymm25, %ymm18, %ymm17
  vinserti32x4 $1, 452(%rsi), %ymm22, %ymm0
  vpshufb %ymm27, %ymm0, %ymm0
  vpsrld $14, %ymm2, %ymm6
  vpsubd %ymm6, %ymm26, %ymm15
  vpshufb %ymm27, %ymm30, %ymm10
  vinserti32x4 $1, 308(%rsi), %ymm12, %ymm30
  vmovdqu64 288(%rsi), %xmm12
  vinserti32x4 $1, 40(%rsi), %ymm11, %ymm9
  vinserti32x4 $1, 292(%rsi), %ymm12, %ymm6
  vpsrld $14, %ymm17, %ymm13
  vpshufb %ymm24, %ymm6, %ymm20
  vpsllvd %ymm25, %ymm20, %ymm3
  vinserti32x4 $1, 328(%rsi), %ymm4, %ymm18
  vpsllvd %ymm25, %ymm10, %ymm28
  vmovdqu64 144(%rsi), %xmm1
  vpshufb %ymm24, %ymm9, %ymm8
  vpsrld $14, %ymm3, %ymm7
  vinserti32x4 $1, 148(%rsi), %ymm1, %ymm1
  vpsllvd %ymm25, %ymm8, %ymm22
  vpsrld $14, %ymm22, %ymm11
  vmovdqu64 198(%rsi), %xmm21
  vpsrld $14, %ymm28, %ymm5
  vpsllvd %ymm25, %ymm0, %ymm9
  vpsrld $14, %ymm9, %ymm19
  vmovdqu64 468(%rsi), %xmm17
  vpshufb %ymm24, %ymm18, %ymm6
  vpsubd %ymm13, %ymm26, %ymm14
  vpsllvd %ymm25, %ymm6, %ymm20
  vinserti32x4 $1, 472(%rsi), %ymm17, %ymm8
  vinserti32x4 $1, 200(%rsi), %ymm21, %ymm0
  vpshufb %ymm24, %ymm8, %ymm4
  vpshufb %ymm27, %ymm0, %ymm31
  vpsubd %ymm7, %ymm26, %ymm2
  vmovdqu64 18(%rsi), %xmm16
  vpsubd %ymm19, %ymm26, %ymm7
  vpsllvd %ymm25, %ymm31, %ymm22
  vpshufb %ymm24, %ymm1, %ymm12
  vpsllvd %ymm25, %ymm23, %ymm17
  vpsrld $14, %ymm22, %ymm28
  vpsrld $14, %ymm20, %ymm18
  vpsubd %ymm18, %ymm26, %ymm10
  vpsllvd %ymm25, %ymm12, %ymm0
  vmovdqu64 54(%rsi), %xmm31
  vpsrld $14, %ymm17, %ymm19
  vpsubd %ymm19, %ymm26, %ymm3
  vmovdqu64 180(%rsi), %xmm12
  vmovdqu64 (%rsi), %xmm21
  vinserti32x4 $1, 20(%rsi), %ymm16, %ymm29
  vpshufb %ymm27, %ymm29, %ymm22
  vinserti32x4 $1, 4(%rsi), %ymm21, %ymm16
  vpsrld $14, %ymm0, %ymm1
  vpsllvd %ymm25, %ymm22, %ymm20
  vpshufb %ymm27, %ymm30, %ymm6
  vpsllvd %ymm25, %ymm6, %ymm22
  vpsrld $14, %ymm22, %ymm6
  vpsllvd %ymm25, %ymm4, %ymm0
  vpsrld $14, %ymm20, %ymm19
  vpsubd %ymm5, %ymm26, %ymm5
  vinserti32x4 $1, 184(%rsi), %ymm12, %ymm23
  vpshufb %ymm24, %ymm23, %ymm23
  vpsllvd %ymm25, %ymm23, %ymm29
  vinserti32x4 $1, 56(%rsi), %ymm31, %ymm9
  vpsrld $14, %ymm0, %ymm17
  vpsrld $14, %ymm29, %ymm21
  vpshufb %ymm27, %ymm9, %ymm18
  vpsllvd %ymm25, %ymm18, %ymm31
  vpsubd %ymm28, %ymm26, %ymm13
  vpsrld $14, %ymm31, %ymm12
  vpsubd %ymm1, %ymm26, %ymm1
  vpsubd %ymm11, %ymm26, %ymm8
  vpsubd %ymm12, %ymm26, %ymm12
  vpshufb %ymm24, %ymm16, %ymm22
  vpsubd %ymm6, %ymm26, %ymm6
  vpsllvd %ymm25, %ymm22, %ymm29
  vpsrld $14, %ymm29, %ymm16
  vpsubd %ymm16, %ymm26, %ymm0
  vpsubd %ymm19, %ymm26, %ymm4
  vpsubd %ymm21, %ymm26, %ymm9
  vpsubd %ymm17, %ymm26, %ymm11
  callq fastpq_dsa_opening_avx512y
  addq $72, %rsi
  decl %eax
  jne Lfastpq_dsa_mask_ntt17_avx512y_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx512y
FASTP_END fastpq_dsa_mask_ntt17_avx512y

FASTP_TEXT fastpq_dsa_z_by17_avx512y
/* (out, packed, scratch): the hat of 2^17 less fields of 18 bits. Returns 1 if an entry is larger than rax. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_z_by17_avx512y
  vmovdqa64 Ldsa_avx512y_c21(%rip), %ymm24
  vmovdqa64 Ldsa_avx512y_c24(%rip), %ymm27
  vmovdqa64 Ldsa_avx512y_c23(%rip), %ymm26
  vmovdqa64 Ldsa_avx512y_c22(%rip), %ymm25
  kxnorw %k2, %k2, %k2
  kxnorw %k3, %k3, %k3
  vpbroadcastd %eax, %ymm28
  movl $2, %eax
  .p2align 4
Lfastpq_dsa_z_by17_avx512y_opening:
  vmovdqu64 288(%rsi), %xmm22
  vmovdqu64 306(%rsi), %xmm18
  vmovdqu64 450(%rsi), %xmm20
  vmovdqu64 486(%rsi), %xmm1
  vinserti32x4 $1, 488(%rsi), %ymm1, %ymm5
  vpshufb %ymm27, %ymm5, %ymm5
  vpsllvd %ymm25, %ymm5, %ymm15
  vmovdqu64 (%rsi), %xmm4
  vmovdqu64 162(%rsi), %xmm7
  vinserti32x4 $1, 452(%rsi), %ymm20, %ymm10
  vinserti32x4 $1, 4(%rsi), %ymm4, %ymm6
  vpshufb %ymm27, %ymm10, %ymm2
  vpsllvd %ymm25, %ymm2, %ymm21
  vmovdqu64 324(%rsi), %xmm23
  vpshufb %ymm24, %ymm6, %ymm10
  vpsllvd %ymm25, %ymm10, %ymm13
  vinserti32x4 $1, 292(%rsi), %ymm22, %ymm1
  vinserti32x4 $1, 164(%rsi), %ymm7, %ymm7
  vpsrld $14, %ymm15, %ymm15
  vpshufb %ymm24, %ymm1, %ymm2
  vmovdqu64 342(%rsi), %xmm19
  vinserti32x4 $1, 308(%rsi), %ymm18, %ymm18
  vinserti32x4 $1, 328(%rsi), %ymm23, %ymm17
  vpshufb %ymm27, %ymm18, %ymm3
  vpshufb %ymm27, %ymm7, %ymm7
  vpsrld $14, %ymm13, %ymm22
  vmovdqu64 144(%rsi), %xmm14
  vpsllvd %ymm25, %ymm3, %ymm8
  vinserti32x4 $1, 344(%rsi), %ymm19, %ymm10
  vmovdqu64 432(%rsi), %xmm9
  vinserti32x4 $1, 148(%rsi), %ymm14, %ymm19
  vpsrld $14, %ymm21, %ymm21
  vinserti32x4 $1, 436(%rsi), %ymm9, %ymm4
  vpshufb %ymm24, %ymm4, %ymm4
  vpsllvd %ymm25, %ymm7, %ymm13
  vpsrld $14, %ymm13, %ymm5
  vpsllvd %ymm25, %ymm2, %ymm1
  vpsrld $14, %ymm1, %ymm2
  vmovdqu64 18(%rsi), %xmm18
  vpsubd %ymm22, %ymm26, %ymm0
  vpsllvd %ymm25, %ymm4, %ymm6
  vpshufb %ymm27, %ymm10, %ymm11
  vpsllvd %ymm25, %ymm11, %ymm12
  vpabsd %ymm0, %ymm9
  vinserti32x4 $1, 20(%rsi), %ymm18, %ymm10
  vpshufb %ymm24, %ymm19, %ymm16
  vpsllvd %ymm25, %ymm16, %ymm3
  vpshufb %ymm27, %ymm10, %ymm7
  vpsllvd %ymm25, %ymm7, %ymm19
  vpsrld $14, %ymm19, %ymm7
  vpsubd %ymm7, %ymm26, %ymm4
  vpsrld $14, %ymm3, %ymm1
  vpsubd %ymm1, %ymm26, %ymm1
  vpsubd %ymm2, %ymm26, %ymm2
  vmovdqu64 36(%rsi), %xmm23
  vpsrld $14, %ymm6, %ymm13
  vpsubd %ymm13, %ymm26, %ymm3
  vpabsd %ymm3, %ymm18
  vpabsd %ymm1, %ymm16
  vpshufb %ymm24, %ymm17, %ymm11
  vpcmpd $2, %ymm28, %ymm16, %k2{%k2}
  vpsllvd %ymm25, %ymm11, %ymm13
  vpsrld $14, %ymm8, %ymm10
  vpsrld $14, %ymm12, %ymm7
  vpsubd %ymm7, %ymm26, %ymm14
  vpabsd %ymm2, %ymm12
  vinserti32x4 $1, 40(%rsi), %ymm23, %ymm7
  vpshufb %ymm24, %ymm7, %ymm11
  vpabsd %ymm4, %ymm16
  vpsllvd %ymm25, %ymm11, %ymm11
  vmovdqu64 468(%rsi), %xmm8
  vmovdqu64 54(%rsi), %xmm19
  vpcmpd $2, %ymm28, %ymm9, %k1{%k3}
  vinserti32x4 $1, 56(%rsi), %ymm19, %ymm19
  vpcmpd $2, %ymm28, %ymm12, %k3{%k1}
  vinserti32x4 $1, 472(%rsi), %ymm8, %ymm8
  vpshufb %ymm24, %ymm8, %ymm23
  vmovdqu64 180(%rsi), %xmm22
  vinserti32x4 $1, 184(%rsi), %ymm22, %ymm9
  vpsllvd %ymm25, %ymm23, %ymm12
  vpsrld $14, %ymm12, %ymm23
  vpabsd %ymm14, %ymm20
  vpshufb %ymm27, %ymm19, %ymm12
  vpsrld $14, %ymm11, %ymm22
  vpsubd %ymm5, %ymm26, %ymm5
  vpcmpd $2, %ymm28, %ymm18, %k2{%k2}
  vpsubd %ymm10, %ymm26, %ymm6
  vpsubd %ymm15, %ymm26, %ymm15
  vpabsd %ymm15, %ymm18
  vpsllvd %ymm25, %ymm12, %ymm17
  vpsrld $14, %ymm13, %ymm12
  vpsubd %ymm22, %ymm26, %ymm8
  vpabsd %ymm8, %ymm13
  vpabsd %ymm5, %ymm22
  vpsubd %ymm21, %ymm26, %ymm7
  vmovdqu64 198(%rsi), %xmm10
  vpcmpd $2, %ymm28, %ymm16, %k3{%k3}
  vpabsd %ymm6, %ymm21
  vpsrld $14, %ymm17, %ymm19
  vpabsd %ymm7, %ymm17
  vinserti32x4 $1, 200(%rsi), %ymm10, %ymm10
  vpcmpd $2, %ymm28, %ymm21, %k3{%k3}
  vpsubd %ymm23, %ymm26, %ymm11
  vpabsd %ymm11, %ymm16
  vpshufb %ymm27, %ymm10, %ymm23
  vpsubd %ymm12, %ymm26, %ymm10
  vpsllvd %ymm25, %ymm23, %ymm23
  vpsubd %ymm19, %ymm26, %ymm12
  vpcmpd $2, %ymm28, %ymm22, %k1{%k2}
  vpcmpd $2, %ymm28, %ymm17, %k2{%k1}
  vpcmpd $2, %ymm28, %ymm13, %k3{%k3}
  vpshufb %ymm24, %ymm9, %ymm9
  vpsllvd %ymm25, %ymm9, %ymm22
  vpsrld $14, %ymm22, %ymm17
  vpsubd %ymm17, %ymm26, %ymm9
  vpabsd %ymm12, %ymm21
  vpabsd %ymm10, %ymm19
  vpcmpd $2, %ymm28, %ymm19, %k3{%k3}
  vpsrld $14, %ymm23, %ymm22
  vpabsd %ymm9, %ymm23
  vpcmpd $2, %ymm28, %ymm21, %k3{%k3}
  vpcmpd $2, %ymm28, %ymm20, %k3{%k3}
  vpsubd %ymm22, %ymm26, %ymm13
  vpabsd %ymm13, %ymm19
  vpcmpd $2, %ymm28, %ymm23, %k2{%k2}
  vpcmpd $2, %ymm28, %ymm16, %k1{%k2}
  vpcmpd $2, %ymm28, %ymm19, %k2{%k1}
  vpcmpd $2, %ymm28, %ymm18, %k2{%k2}
  callq fastpq_dsa_opening_avx512y
  addq $72, %rsi
  decl %eax
  jne Lfastpq_dsa_z_by17_avx512y_opening
  kandw %k3, %k2, %k2
  subq $256, %rdi
  knotb %k2, %k2
  kmovw %k2, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  jmp fastpq_dsa_transform_avx512y
FASTP_END fastpq_dsa_z_by17_avx512y

FASTP_TEXT fastpq_dsa_mask_ntt19_avx512y
/* (out, packed, scratch): the hat of 2^19 less fields of 20 bits. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt19_avx512y
  vmovdqa64 Ldsa_avx512y_c25(%rip), %ymm24
  vmovdqa64 Ldsa_avx512y_c28(%rip), %ymm27
  vmovdqa64 Ldsa_avx512y_c27(%rip), %ymm26
  vmovdqa64 Ldsa_avx512y_c26(%rip), %ymm25
  movl $2, %eax
  .p2align 4
Lfastpq_dsa_mask_ntt19_avx512y_opening:
  vmovdqu64 540(%rsi), %xmm15
  vmovdqu64 360(%rsi), %xmm8
  vmovdqu64 520(%rsi), %xmm20
  vmovdqu64 320(%rsi), %xmm5
  vinserti32x4 $1, 325(%rsi), %ymm5, %ymm2
  vinserti32x4 $1, 525(%rsi), %ymm20, %ymm10
  vpshufb %ymm24, %ymm10, %ymm19
  vmovdqu64 340(%rsi), %xmm29
  vinserti32x4 $1, 344(%rsi), %ymm29, %ymm1
  vinserti32x4 $1, 365(%rsi), %ymm8, %ymm30
  vpshufb %ymm24, %ymm30, %ymm7
  vpshufb %ymm24, %ymm2, %ymm4
  vpsllvd %ymm25, %ymm4, %ymm6
  vmovdqu64 500(%rsi), %xmm23
  vmovdqu64 220(%rsi), %xmm0
  vinserti32x4 $1, 504(%rsi), %ymm23, %ymm31
  vpshufb %ymm27, %ymm31, %ymm3
  vmovdqu64 200(%rsi), %xmm21
  vmovdqu64 480(%rsi), %xmm16
  vinserti32x4 $1, 544(%rsi), %ymm15, %ymm22
  vinserti32x4 $1, 485(%rsi), %ymm16, %ymm15
  vinserti32x4 $1, 224(%rsi), %ymm0, %ymm0
  vmovdqu64 380(%rsi), %xmm18
  vpshufb %ymm24, %ymm15, %ymm16
  vinserti32x4 $1, 384(%rsi), %ymm18, %ymm18
  vpsllvd %ymm25, %ymm7, %ymm7
  vpsrld $12, %ymm7, %ymm8
  vpshufb %ymm27, %ymm18, %ymm18
  vpsrld $12, %ymm6, %ymm2
  vpsubd %ymm2, %ymm26, %ymm2
  vpshufb %ymm27, %ymm0, %ymm11
  vpshufb %ymm27, %ymm1, %ymm9
  vpsllvd %ymm25, %ymm19, %ymm23
  vmovdqu64 20(%rsi), %xmm1
  vinserti32x4 $1, 205(%rsi), %ymm21, %ymm30
  vinserti32x4 $1, 24(%rsi), %ymm1, %ymm6
  vmovdqu64 160(%rsi), %xmm20
  vpsubd %ymm8, %ymm26, %ymm10
  vpsllvd %ymm25, %ymm18, %ymm21
  vmovdqu64 180(%rsi), %xmm1
  vpshufb %ymm24, %ymm30, %ymm28
  vpsllvd %ymm25, %ymm9, %ymm12
  vpsllvd %ymm25, %ymm16, %ymm13
  vpsrld $12, %ymm13, %ymm13
  vpsllvd %ymm25, %ymm3, %ymm18
  vinserti32x4 $1, 165(%rsi), %ymm20, %ymm4
  vpshufb %ymm24, %ymm4, %ymm5
  vmovdqu64 40(%rsi), %xmm3
  vinserti32x4 $1, 45(%rsi), %ymm3, %ymm29
  vpshufb %ymm27, %ymm22, %ymm22
  vpshufb %ymm24, %ymm29, %ymm31
  vpsllvd %ymm25, %ymm31, %ymm31
  vpsrld $12, %ymm18, %ymm30
  vpsrld $12, %ymm12, %ymm17
  vpsllvd %ymm25, %ymm28, %ymm8
  vpsrld $12, %ymm8, %ymm8
  vpsllvd %ymm25, %ymm22, %ymm20
  vpsrld $12, %ymm23, %ymm22
  vpsrld $12, %ymm20, %ymm20
  vpsubd %ymm8, %ymm26, %ymm9
  vpsrld $12, %ymm31, %ymm29
  vpsubd %ymm20, %ymm26, %ymm15
  vpsubd %ymm29, %ymm26, %ymm8
  vpshufb %ymm27, %ymm6, %ymm12
  vpsllvd %ymm25, %ymm5, %ymm0
  vpsllvd %ymm25, %ymm12, %ymm18
  vpsrld $12, %ymm18, %ymm18
  vpsubd %ymm17, %ymm26, %ymm6
  vpsubd %ymm30, %ymm26, %ymm7
  vmovdqu64 60(%rsi), %xmm19
  vinserti32x4 $1, 184(%rsi), %ymm1, %ymm23
  vpshufb %ymm27, %ymm23, %ymm4
  vpsubd %ymm13, %ymm26, %ymm3
  vpsllvd %ymm25, %ymm4, %ymm28
  vpsrld $12, %ymm28, %ymm29
  vpsrld $12, %ymm21, %ymm16
  vpsrld $12, %ymm0, %ymm30
  vpsubd %ymm29, %ymm26, %ymm5
  vmovdqu64 (%rsi), %xmm20
  vpsllvd %ymm25, %ymm11, %ymm14
  vpsubd %ymm22, %ymm26, %ymm11
  vpsubd %ymm30, %ymm26, %ymm1
  vpsrld $12, %ymm14, %ymm31
  vpsubd %ymm31, %ymm26, %ymm13
  vinserti32x4 $1, 64(%rsi), %ymm19, %ymm22
  vpshufb %ymm27, %ymm22, %ymm30
  vinserti32x4 $1, 5(%rsi), %ymm20, %ymm4
  vpshufb %ymm24, %ymm4, %ymm21
  vpsllvd %ymm25, %ymm21, %ymm0
  vpsubd %ymm18, %ymm26, %ymm4
  vpsrld $12, %ymm0, %ymm19
  vpsubd %ymm16, %ymm26, %ymm14
  vpsllvd %ymm25, %ymm30, %ymm22
  vpsrld $12, %ymm22, %ymm23
  vpsubd %ymm23, %ymm26, %ymm12
  vpsubd %ymm19, %ymm26, %ymm0
  callq fastpq_dsa_opening_avx512y
  addq $80, %rsi
  decl %eax
  jne Lfastpq_dsa_mask_ntt19_avx512y_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx512y
FASTP_END fastpq_dsa_mask_ntt19_avx512y

FASTP_TEXT fastpq_dsa_z_by19_avx512y
/* (out, packed, scratch): the hat of 2^19 less fields of 20 bits. Returns 1 if an entry is larger than rax. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_z_by19_avx512y
  vmovdqa64 Ldsa_avx512y_c25(%rip), %ymm24
  vmovdqa64 Ldsa_avx512y_c28(%rip), %ymm27
  vmovdqa64 Ldsa_avx512y_c27(%rip), %ymm26
  vmovdqa64 Ldsa_avx512y_c26(%rip), %ymm25
  kxnorw %k2, %k2, %k2
  kxnorw %k3, %k3, %k3
  vpbroadcastd %eax, %ymm28
  movl $2, %eax
  .p2align 4
Lfastpq_dsa_z_by19_avx512y_opening:
  vmovdqu64 340(%rsi), %xmm15
  vmovdqu64 360(%rsi), %xmm9
  vinserti32x4 $1, 365(%rsi), %ymm9, %ymm11
  vmovdqu64 320(%rsi), %xmm22
  vmovdqu64 20(%rsi), %xmm3
  vinserti32x4 $1, 325(%rsi), %ymm22, %ymm5
  vpshufb %ymm24, %ymm5, %ymm0
  vinserti32x4 $1, 344(%rsi), %ymm15, %ymm2
  vinserti32x4 $1, 24(%rsi), %ymm3, %ymm10
  vpshufb %ymm27, %ymm10, %ymm18
  vmovdqu64 (%rsi), %xmm9
  vmovdqu64 160(%rsi), %xmm12
  vinserti32x4 $1, 165(%rsi), %ymm12, %ymm3
  vmovdqu64 540(%rsi), %xmm14
  vpshufb %ymm27, %ymm2, %ymm2
  vpsllvd %ymm25, %ymm2, %ymm15
  vinserti32x4 $1, 5(%rsi), %ymm9, %ymm2
  vinserti32x4 $1, 544(%rsi), %ymm14, %ymm4
  vmovdqu64 200(%rsi), %xmm13
  vinserti32x4 $1, 205(%rsi), %ymm13, %ymm23
  vpshufb %ymm24, %ymm2, %ymm9
  vmovdqu64 500(%rsi), %xmm21
  vpshufb %ymm24, %ymm3, %ymm10
  vpsllvd %ymm25, %ymm18, %ymm19
  vmovdqu64 520(%rsi), %xmm7
  vinserti32x4 $1, 504(%rsi), %ymm21, %ymm14
  vmovdqu64 480(%rsi), %xmm20
  vinserti32x4 $1, 485(%rsi), %ymm20, %ymm12
  vpsrld $12, %ymm15, %ymm22
  vpsllvd %ymm25, %ymm9, %ymm1
  vpshufb %ymm24, %ymm11, %ymm8
  vpshufb %ymm27, %ymm4, %ymm16
  vpshufb %ymm24, %ymm12, %ymm12
  vpsubd %ymm22, %ymm26, %ymm6
  vpabsd %ymm6, %ymm20
  vinserti32x4 $1, 525(%rsi), %ymm7, %ymm7
  vpsrld $12, %ymm1, %ymm18
  vpsrld $12, %ymm19, %ymm13
  vpsubd %ymm13, %ymm26, %ymm4
  vpsllvd %ymm25, %ymm0, %ymm11
  vpsllvd %ymm25, %ymm12, %ymm3
  vpsrld $12, %ymm11, %ymm9
  vpsubd %ymm9, %ymm26, %ymm2
  vpabsd %ymm2, %ymm13
  vpsllvd %ymm25, %ymm10, %ymm1
  vmovdqu64 180(%rsi), %xmm22
  vpsubd %ymm18, %ymm26, %ymm0
  vpabsd %ymm0, %ymm11
  vmovdqu64 220(%rsi), %xmm18
  vpcmpd $2, %ymm28, %ymm11, %k3{%k3}
  vpsllvd %ymm25, %ymm8, %ymm5
  vmovdqu64 380(%rsi), %xmm17
  vpsrld $12, %ymm5, %ymm10
  vinserti32x4 $1, 184(%rsi), %ymm22, %ymm22
  vpsrld $12, %ymm1, %ymm21
  vpshufb %ymm24, %ymm7, %ymm7
  vinserti32x4 $1, 384(%rsi), %ymm17, %ymm17
  vpshufb %ymm27, %ymm17, %ymm17
  vpsllvd %ymm25, %ymm17, %ymm17
  vpsubd %ymm21, %ymm26, %ymm1
  vpshufb %ymm24, %ymm23, %ymm23
  vpshufb %ymm27, %ymm14, %ymm21
  vpabsd %ymm1, %ymm12
  vpsrld $12, %ymm3, %ymm14
  vpsllvd %ymm25, %ymm23, %ymm11
  vpsllvd %ymm25, %ymm16, %ymm15
  vpcmpd $2, %ymm28, %ymm13, %k3{%k3}
  vmovdqu64 40(%rsi), %xmm9
  vpsllvd %ymm25, %ymm7, %ymm8
  vpsrld $12, %ymm8, %ymm19
  vinserti32x4 $1, 45(%rsi), %ymm9, %ymm16
  vpshufb %ymm27, %ymm22, %ymm5
  vinserti32x4 $1, 224(%rsi), %ymm18, %ymm13
  vpsllvd %ymm25, %ymm5, %ymm5
  vpsubd %ymm10, %ymm26, %ymm10
  vpcmpd $2, %ymm28, %ymm12, %k2{%k2}
  vpsllvd %ymm25, %ymm21, %ymm22
  vpsubd %ymm14, %ymm26, %ymm3
  vpabsd %ymm3, %ymm8
  vpsrld $12, %ymm22, %ymm23
  vpsubd %ymm23, %ymm26, %ymm7
  vpshufb %ymm24, %ymm16, %ymm21
  vpsllvd %ymm25, %ymm21, %ymm14
  vpshufb %ymm27, %ymm13, %ymm13
  vpcmpd $2, %ymm28, %ymm8, %k1{%k2}
  vpsrld $12, %ymm17, %ymm16
  vpabsd %ymm4, %ymm22
  vpsrld $12, %ymm11, %ymm9
  vpsubd %ymm19, %ymm26, %ymm11
  vpcmpd $2, %ymm28, %ymm22, %k3{%k3}
  vmovdqu64 60(%rsi), %xmm18
  vpsubd %ymm9, %ymm26, %ymm9
  vpabsd %ymm9, %ymm23
  vpsrld $12, %ymm15, %ymm19
  vpsrld $12, %ymm14, %ymm14
  vpabsd %ymm11, %ymm21
  vpsllvd %ymm25, %ymm13, %ymm22
  vpsrld $12, %ymm22, %ymm13
  vpcmpd $2, %ymm28, %ymm20, %k3{%k3}
  vpsubd %ymm13, %ymm26, %ymm13
  vpabsd %ymm10, %ymm17
  vpsrld $12, %ymm5, %ymm5
  vpsubd %ymm19, %ymm26, %ymm15
  vpsubd %ymm5, %ymm26, %ymm5
  vpabsd %ymm5, %ymm22
  vinserti32x4 $1, 64(%rsi), %ymm18, %ymm12
  vpabsd %ymm15, %ymm19
  vpsubd %ymm14, %ymm26, %ymm8
  vpsubd %ymm16, %ymm26, %ymm14
  vpcmpd $2, %ymm28, %ymm22, %k2{%k1}
  vpabsd %ymm8, %ymm16
  vpabsd %ymm7, %ymm22
  vpabsd %ymm14, %ymm20
  vpcmpd $2, %ymm28, %ymm16, %k1{%k3}
  vpcmpd $2, %ymm28, %ymm22, %k2{%k2}
  vpshufb %ymm27, %ymm12, %ymm12
  vpcmpd $2, %ymm28, %ymm23, %k2{%k2}
  vpcmpd $2, %ymm28, %ymm21, %k2{%k2}
  vpcmpd $2, %ymm28, %ymm17, %k1{%k1}
  vpabsd %ymm13, %ymm18
  vpcmpd $2, %ymm28, %ymm18, %k2{%k2}
  vpsllvd %ymm25, %ymm12, %ymm12
  vpsrld $12, %ymm12, %ymm16
  vpsubd %ymm16, %ymm26, %ymm12
  vpabsd %ymm12, %ymm18
  vpcmpd $2, %ymm28, %ymm19, %k2{%k2}
  vpcmpd $2, %ymm28, %ymm18, %k3{%k1}
  vpcmpd $2, %ymm28, %ymm20, %k3{%k3}
  callq fastpq_dsa_opening_avx512y
  addq $80, %rsi
  decl %eax
  jne Lfastpq_dsa_z_by19_avx512y_opening
  kandw %k3, %k2, %k2
  subq $256, %rdi
  knotb %k2, %k2
  kmovw %k2, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  jmp fastpq_dsa_transform_avx512y
FASTP_END fastpq_dsa_z_by19_avx512y

FASTP_TEXT fastpq_dsa_prepare_t1_avx512y
/* (out, packed, scratch): the hat of fields of 10 bits. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t1_avx512y
  vmovdqa64 Ldsa_avx512y_c29(%rip), %ymm24
  vmovdqa64 Ldsa_avx512y_c22(%rip), %ymm25
  vmovdqa64 Ldsa_avx512y_c30(%rip), %ymm26
  movl $2, %eax
  .p2align 4
Lfastpq_dsa_prepare_t1_avx512y_opening:
  vbroadcasti32x4 104(%rsi), %ymm18
  vbroadcasti32x4 180(%rsi), %ymm31
  vbroadcasti32x4 244(%rsi), %ymm19
  vbroadcasti32x4 264(%rsi), %ymm15
  vpshufb %ymm26, %ymm15, %ymm14
  vbroadcasti32x4 260(%rsi), %ymm29
  vpshufb %ymm24, %ymm29, %ymm17
  vpsllvd %ymm25, %ymm17, %ymm1
  vpsrld $22, %ymm1, %ymm11
  vpshufb %ymm26, %ymm18, %ymm5
  vpsllvd %ymm25, %ymm14, %ymm12
  vpshufb %ymm26, %ymm19, %ymm19
  vpsllvd %ymm25, %ymm19, %ymm23
  vpsrld $22, %ymm23, %ymm7
  vpsrld $22, %ymm12, %ymm15
  vpshufb %ymm24, %ymm31, %ymm21
  vbroadcasti32x4 184(%rsi), %ymm4
  vbroadcasti32x4 80(%rsi), %ymm0
  vbroadcasti32x4 164(%rsi), %ymm20
  vpshufb %ymm24, %ymm0, %ymm1
  vbroadcasti32x4 (%rsi), %ymm3
  vpshufb %ymm26, %ymm20, %ymm27
  vpshufb %ymm26, %ymm4, %ymm28
  vpsllvd %ymm25, %ymm28, %ymm14
  vbroadcasti32x4 160(%rsi), %ymm12
  vpshufb %ymm24, %ymm3, %ymm16
  vpshufb %ymm24, %ymm12, %ymm29
  vpsllvd %ymm25, %ymm21, %ymm20
  vbroadcasti32x4 20(%rsi), %ymm30
  vpsrld $22, %ymm20, %ymm10
  vpshufb %ymm24, %ymm30, %ymm9
  vpsrld $22, %ymm14, %ymm14
  vpsllvd %ymm25, %ymm27, %ymm18
  vpsllvd %ymm25, %ymm5, %ymm2
  vpsrld $22, %ymm18, %ymm6
  vpsllvd %ymm25, %ymm16, %ymm16
  vpsrld $22, %ymm2, %ymm13
  vpsllvd %ymm25, %ymm29, %ymm22
  vbroadcasti32x4 100(%rsi), %ymm27
  vbroadcasti32x4 24(%rsi), %ymm31
  vpsrld $22, %ymm22, %ymm2
  vpshufb %ymm26, %ymm31, %ymm31
  vpsllvd %ymm25, %ymm1, %ymm1
  vpsllvd %ymm25, %ymm31, %ymm28
  vbroadcasti32x4 84(%rsi), %ymm20
  vpsllvd %ymm25, %ymm9, %ymm22
  vpshufb %ymm26, %ymm20, %ymm23
  vpsrld $22, %ymm22, %ymm8
  vpsllvd %ymm25, %ymm23, %ymm29
  vpsrld $22, %ymm29, %ymm5
  vpsrld $22, %ymm28, %ymm12
  vpshufb %ymm24, %ymm27, %ymm31
  vbroadcasti32x4 240(%rsi), %ymm21
  vpsllvd %ymm25, %ymm31, %ymm3
  vpsrld $22, %ymm3, %ymm9
  vpshufb %ymm24, %ymm21, %ymm18
  vbroadcasti32x4 4(%rsi), %ymm19
  vpsllvd %ymm25, %ymm18, %ymm18
  vpsrld $22, %ymm1, %ymm1
  vpsrld $22, %ymm18, %ymm3
  vpshufb %ymm26, %ymm19, %ymm19
  vpsllvd %ymm25, %ymm19, %ymm4
  vpsrld $22, %ymm4, %ymm4
  vpsrld $22, %ymm16, %ymm0
  callq fastpq_dsa_opening_avx512y
  addq $40, %rsi
  decl %eax
  jne Lfastpq_dsa_prepare_t1_avx512y_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx512y
FASTP_END fastpq_dsa_prepare_t1_avx512y

FASTP_TEXT fastpq_dsa_prepare_t0_avx512y
/* (out, packed): the tail t0, -t0, t0, 1536 bytes. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t0_avx512y
  vmovdqa64 Ldsa_avx512y_c33(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c32(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c31(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c34(%rip), %ymm3
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_prepare_t0_avx512y_entries:
  vbroadcasti32x4 88(%rsi), %ymm25
  vbroadcasti32x4 (%rsi), %ymm19
  vbroadcasti32x4 36(%rsi), %ymm31
  vbroadcasti32x4 10(%rsi), %ymm23
  vpshufb %ymm2, %ymm23, %ymm10
  vbroadcasti32x4 62(%rsi), %ymm7
  vpshufb %ymm0, %ymm19, %ymm29
  vbroadcasti32x4 75(%rsi), %ymm13
  vbroadcasti32x4 23(%rsi), %ymm21
  vpshufb %ymm2, %ymm31, %ymm22
  vpsllvd %ymm1, %ymm10, %ymm30
  vbroadcasti32x4 49(%rsi), %ymm9
  vpsllvd %ymm1, %ymm29, %ymm19
  vpshufb %ymm2, %ymm21, %ymm5
  vpsrld $19, %ymm19, %ymm12
  addq $104, %rsi
  vpshufb %ymm2, %ymm9, %ymm9
  vpsrld $19, %ymm30, %ymm26
  vpsllvd %ymm1, %ymm5, %ymm8
  vpshufb %ymm2, %ymm7, %ymm5
  vpsllvd %ymm1, %ymm5, %ymm10
  vpackusdw %ymm26, %ymm12, %ymm18
  vpermq $216, %ymm18, %ymm27
  vpsubw %ymm27, %ymm3, %ymm7
  vmovdqa64 %ymm7, (%rdi)
  vpsllvd %ymm1, %ymm22, %ymm22
  vmovdqa64 %ymm7, 1024(%rdi)
  vpsrld $19, %ymm22, %ymm6
  vpsrld $19, %ymm8, %ymm11
  vpackusdw %ymm6, %ymm11, %ymm21
  vpermq $216, %ymm21, %ymm21
  vpsubw %ymm21, %ymm3, %ymm31
  vmovdqa64 %ymm31, 1056(%rdi)
  vpshufb %ymm2, %ymm25, %ymm22
  vpsubw %ymm3, %ymm21, %ymm18
  vpsllvd %ymm1, %ymm9, %ymm7
  vpshufb %ymm2, %ymm13, %ymm20
  vpsrld $19, %ymm7, %ymm14
  vpsrld $19, %ymm10, %ymm10
  vpsllvd %ymm1, %ymm20, %ymm28
  vmovdqa64 %ymm18, 544(%rdi)
  vpsllvd %ymm1, %ymm22, %ymm26
  vpsrld $19, %ymm26, %ymm12
  vpackusdw %ymm10, %ymm14, %ymm8
  vpermq $216, %ymm8, %ymm9
  vpsubw %ymm9, %ymm3, %ymm6
  vmovdqa64 %ymm6, 1088(%rdi)
  vpsrld $19, %ymm28, %ymm28
  vpsubw %ymm3, %ymm9, %ymm8
  vmovdqa64 %ymm8, 576(%rdi)
  vpackusdw %ymm12, %ymm28, %ymm11
  vmovdqa64 %ymm31, 32(%rdi)
  vpermq $216, %ymm11, %ymm20
  vpsubw %ymm20, %ymm3, %ymm18
  vpsubw %ymm3, %ymm20, %ymm19
  vmovdqa64 %ymm19, 608(%rdi)
  vmovdqa64 %ymm18, 96(%rdi)
  vmovdqa64 %ymm6, 64(%rdi)
  vpsubw %ymm3, %ymm27, %ymm30
  vmovdqa64 %ymm30, 512(%rdi)
  vmovdqa64 %ymm18, 1120(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_prepare_t0_avx512y_entries
  retq
FASTP_END fastpq_dsa_prepare_t0_avx512y

FASTP_TEXT fastpq_dsa_tail_product_avx512y
/* Stores -c t0 in 32 bits at r11, from the r8 + 7 rax addresses at r9, each plus r10; r8 <= 7. rdi, rsi and rdx are preserved, r11 is advanced.
 * Seven terms fit in 16 bits. Over such groups g, the sum of g modulo 2^16 and the sum of g >> 4 determine the full sum. */
  .p2align 6
FASTP_STATIC fastpq_dsa_tail_product_avx512y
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
  vmovdqa64 Ldsa_avx512y_c35(%rip), %ymm0
  movl $4, %ecx
  .p2align 4
Lfastpq_dsa_tail_product_avx512y_part:
  vpxord %ymm1, %ymm1, %ymm1
  movq %r9, %rbx
  vpxord %ymm4, %ymm4, %ymm4
  vpxord %ymm3, %ymm3, %ymm3
  vpxord %ymm2, %ymm2, %ymm2
  movq %r8, %rbp
  .p2align 4
Lfastpq_dsa_tail_product_avx512y_first:
  vmovq (%rbx), %xmm8
  vmovq %xmm8, %r12
  addq $8, %rbx
  addq %r10, %r12
  vpaddw (%r12), %ymm1, %ymm1
  vpaddw 96(%r12), %ymm4, %ymm4
  vpaddw 64(%r12), %ymm3, %ymm3
  vpaddw 32(%r12), %ymm2, %ymm2
  decl %ebp
  jne Lfastpq_dsa_tail_product_avx512y_first
  movq %rax, %rbp
  vpsraw $4, %ymm1, %ymm5
  vpsraw $4, %ymm3, %ymm7
  vpsraw $4, %ymm4, %ymm8
  vpsraw $4, %ymm2, %ymm6
  .p2align 4
Lfastpq_dsa_tail_product_avx512y_group:
  vmovq (%rbx), %xmm13
  vmovq 8(%rbx), %xmm12
  vmovq %xmm12, %r13
  vmovq 16(%rbx), %xmm10
  vmovq %xmm13, %r12
  addq %r10, %r12
  vmovdqu64 (%r12), %ymm11
  vmovq 32(%rbx), %xmm12
  vmovq %xmm10, %r14
  addq %r10, %r14
  vmovq 24(%rbx), %xmm14
  vmovq %xmm14, %r15
  addq %r10, %r13
  vmovdqu64 32(%r12), %ymm13
  vpaddw (%r13), %ymm11, %ymm15
  vmovdqu64 96(%r12), %ymm11
  vpaddw 32(%r13), %ymm13, %ymm9
  vpaddw (%r14), %ymm15, %ymm14
  vmovdqu64 64(%r12), %ymm15
  vpaddw 96(%r13), %ymm11, %ymm13
  vpaddw 96(%r14), %ymm13, %ymm11
  vmovq 48(%rbx), %xmm13
  vpaddw 64(%r13), %ymm15, %ymm15
  addq %r10, %r15
  vpaddw (%r15), %ymm14, %ymm14
  vmovq 40(%rbx), %xmm10
  vmovq %xmm12, %r12
  addq %r10, %r12
  vpaddw (%r12), %ymm14, %ymm14
  addq $56, %rbx
  vmovq %xmm10, %r13
  vpaddw 32(%r14), %ymm9, %ymm9
  vpaddw 32(%r15), %ymm9, %ymm10
  vpaddw 32(%r12), %ymm10, %ymm9
  vpaddw 64(%r14), %ymm15, %ymm15
  addq %r10, %r13
  vmovq %xmm13, %r14
  vpaddw 32(%r13), %ymm9, %ymm9
  addq %r10, %r14
  vpaddw 32(%r14), %ymm9, %ymm10
  vpsraw $4, %ymm10, %ymm9
  vpaddw %ymm9, %ymm6, %ymm6
  vpaddw 96(%r15), %ymm11, %ymm12
  vpaddw (%r13), %ymm14, %ymm14
  vpaddw (%r14), %ymm14, %ymm14
  vpsraw $4, %ymm14, %ymm9
  vpaddw %ymm9, %ymm5, %ymm5
  vpaddw %ymm14, %ymm1, %ymm1
  vpaddw 96(%r12), %ymm12, %ymm11
  vpaddw %ymm10, %ymm2, %ymm2
  vpaddw 96(%r13), %ymm11, %ymm10
  vpaddw 96(%r14), %ymm10, %ymm10
  vpsraw $4, %ymm10, %ymm11
  vpaddw %ymm11, %ymm8, %ymm8
  vpaddw %ymm10, %ymm4, %ymm4
  vpaddw 64(%r15), %ymm15, %ymm9
  vpaddw 64(%r12), %ymm9, %ymm15
  vpaddw 64(%r13), %ymm15, %ymm12
  vpaddw 64(%r14), %ymm12, %ymm15
  vpsraw $4, %ymm15, %ymm10
  vpaddw %ymm15, %ymm3, %ymm3
  vpaddw %ymm10, %ymm7, %ymm7
  decl %ebp
  jne Lfastpq_dsa_tail_product_avx512y_group
  vpermq $216, %ymm6, %ymm10
  vpermq $216, %ymm7, %ymm14
  vpsllw $4, %ymm5, %ymm11
  vpsubw %ymm11, %ymm1, %ymm11
  vpsllw $4, %ymm6, %ymm13
  vpsllw $4, %ymm7, %ymm15
  vpsubw %ymm13, %ymm2, %ymm2
  vpsllw $4, %ymm8, %ymm13
  vpermq $216, %ymm5, %ymm9
  vpermq $216, %ymm11, %ymm11
  vpunpcklwd %ymm9, %ymm11, %ymm1
  vpmaddwd %ymm0, %ymm1, %ymm1
  vmovdqa64 %ymm1, (%r11)
  vpunpckhwd %ymm9, %ymm11, %ymm1
  vpsubw %ymm13, %ymm4, %ymm9
  vpmaddwd %ymm0, %ymm1, %ymm1
  vmovdqa64 %ymm1, 32(%r11)
  vpermq $216, %ymm9, %ymm1
  vpsubw %ymm15, %ymm3, %ymm6
  addq $128, %r10
  vpermq $216, %ymm2, %ymm5
  vpunpckhwd %ymm10, %ymm5, %ymm11
  vpmaddwd %ymm0, %ymm11, %ymm12
  vpunpcklwd %ymm10, %ymm5, %ymm15
  vpermq $216, %ymm6, %ymm4
  vpunpcklwd %ymm14, %ymm4, %ymm7
  vpmaddwd %ymm0, %ymm7, %ymm10
  vpermq $216, %ymm8, %ymm13
  vpunpckhwd %ymm14, %ymm4, %ymm2
  vpmaddwd %ymm0, %ymm2, %ymm11
  vpmaddwd %ymm0, %ymm15, %ymm6
  vpunpckhwd %ymm13, %ymm1, %ymm9
  vpmaddwd %ymm0, %ymm9, %ymm4
  vmovdqa64 %ymm11, 160(%r11)
  vmovdqa64 %ymm6, 64(%r11)
  vmovdqa64 %ymm10, 128(%r11)
  vpunpcklwd %ymm13, %ymm1, %ymm3
  vpmaddwd %ymm0, %ymm3, %ymm15
  vmovdqa64 %ymm12, 96(%r11)
  vmovdqa64 %ymm4, 224(%r11)
  vmovdqa64 %ymm15, 192(%r11)
  addq $256, %r11
  decl %ecx
  jne Lfastpq_dsa_tail_product_avx512y_part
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
FASTP_END fastpq_dsa_tail_product_avx512y

FASTP_TEXT fastpq_dsa_verify_c_avx512y
/* (out, unused, tails, scratch, terms): the transform of -2^13 c as poly, followed by the address tails. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_c_avx512y
  vmovdqa64 Ldsa_avx512y_c20(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c36(%rip), %ymm24
  vmovdqu64 (%r8), %ymm1
  vmovdqu64 32(%r8), %ymm2
  movq %rdx, 1024(%rdi)
  movq %rdi, %r10
  vmovdqu64 64(%r8), %ymm3
  vmovdqu64 96(%r8), %ymm4
  movl $2, %eax
  vmovdqu64 128(%r8), %ymm5
  vmovdqu64 160(%r8), %ymm6
  vmovdqu64 192(%r8), %ymm7
  vmovdqu64 224(%r8), %ymm8
  vpshufb %ymm0, %ymm1, %ymm1
  vpshufb %ymm0, %ymm2, %ymm2
  vmovdqa64 %ymm1, (%rcx)
  vpshufb %ymm0, %ymm3, %ymm1
  vmovdqa64 %ymm2, 32(%rcx)
  vpshufb %ymm0, %ymm4, %ymm2
  vmovdqa64 %ymm1, 64(%rcx)
  vpshufb %ymm0, %ymm5, %ymm1
  vmovdqa64 %ymm2, 96(%rcx)
  vpshufb %ymm0, %ymm6, %ymm2
  vmovdqa64 %ymm1, 128(%rcx)
  vpshufb %ymm0, %ymm7, %ymm1
  vmovdqa64 %ymm2, 160(%rcx)
  vpshufb %ymm0, %ymm8, %ymm0
  vmovdqa64 %ymm1, 192(%rcx)
  vmovdqa64 %ymm0, 224(%rcx)
  .p2align 4
Lfastpq_dsa_verify_c_avx512y_opening:
  vpmovsxbd (%rcx), %ymm0
  vpmovsxbd 64(%rcx), %ymm1
  vpmovsxbd 128(%rcx), %ymm2
  vpmovsxbd 192(%rcx), %ymm3
  vpmovsxbd 8(%rcx), %ymm4
  vpmovsxbd 72(%rcx), %ymm5
  vpmovsxbd 136(%rcx), %ymm6
  vpmovsxbd 200(%rcx), %ymm7
  vpmovsxbd 16(%rcx), %ymm8
  vpmovsxbd 80(%rcx), %ymm9
  vpmulld %ymm24, %ymm0, %ymm0
  vpmovsxbd 144(%rcx), %ymm10
  vpmulld %ymm24, %ymm1, %ymm1
  vpmovsxbd 208(%rcx), %ymm11
  vpmulld %ymm24, %ymm2, %ymm2
  vpmovsxbd 24(%rcx), %ymm12
  vpmulld %ymm24, %ymm3, %ymm3
  vpmovsxbd 88(%rcx), %ymm13
  vpmulld %ymm24, %ymm4, %ymm4
  vpmovsxbd 152(%rcx), %ymm14
  vpmulld %ymm24, %ymm5, %ymm5
  vpmovsxbd 216(%rcx), %ymm15
  vpmulld %ymm24, %ymm6, %ymm6
  vpmulld %ymm24, %ymm7, %ymm7
  vpmulld %ymm24, %ymm8, %ymm8
  vpmulld %ymm24, %ymm9, %ymm9
  vpmulld %ymm24, %ymm10, %ymm10
  vpmulld %ymm24, %ymm11, %ymm11
  vpmulld %ymm24, %ymm12, %ymm12
  vpmulld %ymm24, %ymm13, %ymm13
  vpmulld %ymm24, %ymm14, %ymm14
  vpmulld %ymm24, %ymm15, %ymm15
  callq fastpq_dsa_opening_avx512y
  addq $32, %rcx
  decl %eax
  jne Lfastpq_dsa_verify_c_avx512y_opening
  subq $256, %rdi
  callq fastpq_dsa_transform_avx512y
  kmovq Ldsa_avx512y_c37(%rip), %k1
  kmovq Ldsa_avx512y_c19(%rip), %k2
  movl $16, %eax
  .p2align 4
Lfastpq_dsa_verify_c_avx512y_pairs:
  vmovdqa64 (%r10), %ymm0
  vmovdqa64 32(%r10), %ymm1
  vmovdqa64 %ymm0, %ymm2
  vmovsldup %ymm1, %ymm2{%k1}
  vmovshdup %ymm0, %ymm1{%k2}
  vmovdqa64 %ymm2, (%r10)
  vmovdqa64 %ymm1, 32(%r10)
  addq $64, %r10
  decl %eax
  jne Lfastpq_dsa_verify_c_avx512y_pairs
  retq
FASTP_END fastpq_dsa_verify_c_avx512y

FASTP_TEXT fastpq_dsa_aim_avx512y
/* (out, offsets, first): 64 addresses, first plus the offset. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_aim_avx512y
  vpbroadcastq %rdx, %ymm0
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_aim_avx512y_terms:
  vpmovzxwq (%rsi), %ymm1
  vpmovzxwq 8(%rsi), %ymm2
  vpmovzxwq 16(%rsi), %ymm3
  vpmovzxwq 24(%rsi), %ymm4
  addq $32, %rsi
  vpaddq %ymm0, %ymm1, %ymm1
  vpaddq %ymm0, %ymm2, %ymm2
  vmovdqa64 %ymm1, (%rdi)
  vpaddq %ymm0, %ymm3, %ymm1
  vmovdqa64 %ymm2, 32(%rdi)
  vpaddq %ymm0, %ymm4, %ymm2
  vmovdqa64 %ymm1, 64(%rdi)
  vmovdqa64 %ymm2, 96(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_aim_avx512y_terms
  lfence
  retq
FASTP_END fastpq_dsa_aim_avx512y

FASTP_TEXT fastpq_dsa_hint_c_avx512y
/* (out, offsets, first): 64 addresses, first plus twice the offset. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_hint_c_avx512y
  vpbroadcastq %rdx, %ymm0
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_hint_c_avx512y_terms:
  vpmovzxwq (%rsi), %ymm1
  vpmovzxwq 8(%rsi), %ymm2
  vpmovzxwq 16(%rsi), %ymm3
  vpmovzxwq 24(%rsi), %ymm4
  addq $32, %rsi
  vpaddq %ymm1, %ymm1, %ymm1
  vpaddq %ymm2, %ymm2, %ymm2
  vpaddq %ymm0, %ymm1, %ymm1
  vpaddq %ymm3, %ymm3, %ymm3
  vpaddq %ymm0, %ymm2, %ymm2
  vmovdqa64 %ymm1, (%rdi)
  vpaddq %ymm4, %ymm4, %ymm1
  vpaddq %ymm0, %ymm3, %ymm3
  vmovdqa64 %ymm2, 32(%rdi)
  vpaddq %ymm0, %ymm1, %ymm1
  vmovdqa64 %ymm3, 64(%rdi)
  vmovdqa64 %ymm1, 96(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_hint_c_avx512y_terms
  lfence
  retq
FASTP_END fastpq_dsa_hint_c_avx512y

FASTP_TEXT fastpq_dsa_row_avx512y
/* The inverse transform of the product of poly at r8 by hat at r9, plus rcx more from rdi and rsi onward, to rdx.
 * Results lie in [0, 1.6 q]. rax, rdx, r10 and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_row_avx512y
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
  vmovdqa64 Ldsa_avx512y_c38(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c39(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm1
  kmovq Ldsa_avx512y_c19(%rip), %k1
  leaq Ldsa_avx512y_products(%rip), %rbx
  movl $8, %ebp
  .p2align 4
Lfastpq_dsa_row_avx512y_products:
  movq %rdi, %r13
  vmovdqu64 32(%r9), %ymm24
  vmovshdup 64(%r8), %ymm17
  vmovdqu64 (%r9), %ymm23
  vpmuldq (%r8), %ymm23, %ymm3
  vmovdqu64 64(%r9), %ymm9
  vmovdqu64 96(%r9), %ymm15
  vmovshdup %ymm15, %ymm14
  vmovshdup 96(%r8), %ymm12
  vpmuldq %ymm12, %ymm14, %ymm8
  vmovshdup %ymm23, %ymm26
  vmovshdup %ymm24, %ymm19
  vmovshdup (%r8), %ymm20
  movq %rsi, %r14
  vmovshdup %ymm9, %ymm5
  vpmuldq %ymm17, %ymm15, %ymm6
  vmovshdup 32(%r8), %ymm22
  movq %rcx, %r12
  vpmuldq 96(%r8), %ymm5, %ymm5
  vpmuldq %ymm22, %ymm19, %ymm7
  vpmuldq %ymm20, %ymm24, %ymm4
  vpmuldq 64(%r8), %ymm9, %ymm13
  vpmuldq 32(%r8), %ymm26, %ymm11
  .p2align 4
Lfastpq_dsa_row_avx512y_terms:
  vmovdqu64 96(%r14), %ymm27
  vmovdqu64 64(%r14), %ymm25
  vmovshdup 64(%r13), %ymm17
  vpmuldq 64(%r13), %ymm25, %ymm24
  vmovdqu64 32(%r14), %ymm16
  vmovshdup %ymm25, %ymm19
  vpmuldq %ymm17, %ymm27, %ymm18
  vmovshdup (%r13), %ymm10
  vmovshdup 96(%r13), %ymm9
  vmovshdup %ymm27, %ymm22
  vmovshdup %ymm16, %ymm17
  vmovdqu64 (%r14), %ymm12
  addq $1024, %r14
  vpmuldq (%r13), %ymm12, %ymm26
  vpmuldq 96(%r13), %ymm19, %ymm23
  vmovshdup %ymm12, %ymm28
  vpmuldq 32(%r13), %ymm28, %ymm15
  vpmuldq %ymm10, %ymm16, %ymm21
  vpaddq %ymm21, %ymm4, %ymm4
  vpaddq %ymm15, %ymm11, %ymm11
  vmovshdup 32(%r13), %ymm10
  vpmuldq %ymm10, %ymm17, %ymm14
  vpmuldq %ymm9, %ymm22, %ymm9
  vpaddq %ymm24, %ymm13, %ymm13
  addq $1024, %r13
  vpaddq %ymm18, %ymm6, %ymm6
  vpaddq %ymm14, %ymm7, %ymm7
  vpaddq %ymm9, %ymm8, %ymm8
  vpaddq %ymm23, %ymm5, %ymm5
  vpaddq %ymm26, %ymm3, %ymm3
  decq %r12
  jne Lfastpq_dsa_row_avx512y_terms
  vpsubq %ymm8, %ymm5, %ymm25
  vpsubq %ymm6, %ymm13, %ymm22
  vpmuldq %ymm0, %ymm22, %ymm16
  vpsubq %ymm4, %ymm3, %ymm15
  vpmuldq %ymm0, %ymm25, %ymm17
  vpaddq %ymm8, %ymm5, %ymm10
  vpsubq %ymm7, %ymm11, %ymm19
  vpmuldq %ymm0, %ymm15, %ymm5
  vpmuldq %ymm0, %ymm19, %ymm9
  vpmuldq %ymm1, %ymm9, %ymm28
  vpmuldq %ymm1, %ymm17, %ymm23
  vpsubq %ymm23, %ymm25, %ymm20
  vpaddq %ymm4, %ymm3, %ymm4
  vpmuldq %ymm1, %ymm16, %ymm26
  vpsubq %ymm28, %ymm19, %ymm14
  addq $128, %rsi
  vpsubq %ymm26, %ymm22, %ymm18
  vshufps $221, %ymm20, %ymm18, %ymm22
  vmovshdup %ymm22, %ymm17
  addq $128, %r8
  vpaddq %ymm6, %ymm13, %ymm28
  vpmuldq %ymm1, %ymm5, %ymm26
  vpsubq %ymm26, %ymm15, %ymm20
  addq $128, %r9
  vpmuldq %ymm0, %ymm28, %ymm12
  vpmuldq %ymm0, %ymm4, %ymm27
  vpmuldq %ymm1, %ymm27, %ymm13
  vshufps $221, %ymm14, %ymm20, %ymm25
  vmovshdup %ymm25, %ymm14
  vpmuldq (%rbx), %ymm25, %ymm5
  vpmuldq 64(%rbx), %ymm22, %ymm20
  addq $128, %rdi
  vmovshdup (%rbx), %ymm16
  vpmuldq %ymm16, %ymm14, %ymm18
  vpmuldq %ymm1, %ymm12, %ymm24
  vpsubq %ymm24, %ymm28, %ymm16
  vmovshdup %ymm5, %ymm18{%k1}
  vpaddq %ymm7, %ymm11, %ymm15
  vmovshdup 64(%rbx), %ymm21
  vpmuldq %ymm21, %ymm17, %ymm17
  vpmuldq %ymm0, %ymm15, %ymm11
  vpmuldq %ymm0, %ymm10, %ymm14
  vpmuldq %ymm1, %ymm11, %ymm11
  vmovshdup %ymm20, %ymm17{%k1}
  vpsubq %ymm13, %ymm4, %ymm12
  vpmulld 96(%rbx), %ymm22, %ymm22
  vpsubq %ymm11, %ymm15, %ymm3
  vpmuldq %ymm1, %ymm14, %ymm23
  vpsubq %ymm23, %ymm10, %ymm21
  vshufps $221, %ymm3, %ymm12, %ymm6
  vshufps $221, %ymm21, %ymm16, %ymm21
  vpmulld 32(%rbx), %ymm25, %ymm8
  vpmulld %ymm1, %ymm18, %ymm7
  vmovdqa64 %ymm6, (%rdx)
  vpmulld %ymm1, %ymm17, %ymm11
  addq $128, %rbx
  vpsubd %ymm11, %ymm22, %ymm4
  vmovdqa64 %ymm21, 64(%rdx)
  vpsubd %ymm7, %ymm8, %ymm21
  vmovdqa64 %ymm21, 32(%rdx)
  vmovdqa64 %ymm4, 96(%rdx)
  addq $128, %rdx
  decl %ebp
  jne Lfastpq_dsa_row_avx512y_products
  subq $1024, %rdx
  leaq Ldsa_avx512y_backward(%rip), %rcx
  movl $2, %esi
  .p2align 4
Lfastpq_dsa_row_avx512y_backward:
  vmovdqa64 64(%rdx), %ymm23
  vmovdqa64 32(%rdx), %ymm11
  vmovdqa64 160(%rdx), %ymm18
  vmovdqa64 (%rdx), %ymm15
  vmovdqa64 128(%rdx), %ymm17
  vshufps $221, %ymm11, %ymm15, %ymm21
  vmovdqa64 96(%rdx), %ymm5
  vshufps $136, %ymm18, %ymm17, %ymm16
  vshufps $221, %ymm18, %ymm17, %ymm27
  vpsubd %ymm27, %ymm16, %ymm13
  vmovdqa64 352(%rdx), %ymm26
  vshufps $136, %ymm11, %ymm15, %ymm3
  vmovshdup 192(%rcx), %ymm24
  vmovdqa64 416(%rdx), %ymm20
  vpmuldq 192(%rcx), %ymm13, %ymm12
  vpsubd %ymm21, %ymm3, %ymm25
  vpaddd %ymm21, %ymm3, %ymm0
  vmovshdup 64(%rcx), %ymm18
  vmovdqa64 256(%rdx), %ymm10
  vmovshdup %ymm13, %ymm6
  vpmuldq %ymm24, %ymm6, %ymm22
  vmovshdup %ymm25, %ymm11
  vshufps $136, %ymm5, %ymm23, %ymm4
  vmovdqa64 480(%rdx), %ymm14
  vpmuldq 64(%rcx), %ymm25, %ymm17
  vpmuldq %ymm18, %ymm11, %ymm19
  vshufps $221, %ymm5, %ymm23, %ymm5
  vpsubd %ymm5, %ymm4, %ymm28
  vmovdqa64 288(%rdx), %ymm8
  vshufps $136, %ymm8, %ymm10, %ymm9
  vmovshdup %ymm12, %ymm22{%k1}
  vmovshdup %ymm17, %ymm19{%k1}
  vpmulld %ymm1, %ymm19, %ymm11
  vpaddd %ymm5, %ymm4, %ymm3
  vshufps $221, %ymm8, %ymm10, %ymm10
  vmovdqa64 320(%rdx), %ymm18
  vmovshdup %ymm28, %ymm8
  vshufps $136, %ymm26, %ymm18, %ymm24
  vpsubd %ymm10, %ymm9, %ymm23
  vmovdqa64 448(%rdx), %ymm5
  vpmuldq 320(%rcx), %ymm23, %ymm4
  vpmulld 96(%rcx), %ymm25, %ymm6
  vpaddd %ymm27, %ymm16, %ymm25
  vmovdqa64 224(%rdx), %ymm19
  vpmulld 224(%rcx), %ymm13, %ymm17
  vshufps $221, %ymm26, %ymm18, %ymm7
  vpmulld %ymm1, %ymm22, %ymm22
  vmovdqa64 384(%rdx), %ymm13
  vpsubd %ymm22, %ymm17, %ymm12
  vshufps $136, %ymm20, %ymm13, %ymm26
  vshufps $221, %ymm20, %ymm13, %ymm15
  vpmuldq 128(%rcx), %ymm28, %ymm22
  vpsubd %ymm15, %ymm26, %ymm21
  vmovshdup 128(%rcx), %ymm17
  vmovshdup %ymm21, %ymm18
  vpaddd %ymm15, %ymm26, %ymm13
  vpmuldq %ymm17, %ymm8, %ymm27
  vmovshdup 320(%rcx), %ymm26
  vpmulld 160(%rcx), %ymm28, %ymm28
  vmovshdup %ymm23, %ymm15
  vmovshdup 448(%rcx), %ymm8
  vpsubd %ymm7, %ymm24, %ymm20
  vmovdqa64 192(%rdx), %ymm16
  vpaddd %ymm7, %ymm24, %ymm24
  vpmuldq %ymm8, %ymm18, %ymm17
  vshufps $136, %ymm19, %ymm16, %ymm18
  vpsubd %ymm11, %ymm6, %ymm6
  vpmulld 352(%rcx), %ymm23, %ymm23
  vmovshdup %ymm22, %ymm27{%k1}
  vshufps $221, %ymm14, %ymm5, %ymm22
  vshufps $136, %ymm14, %ymm5, %ymm11
  vpaddd %ymm10, %ymm9, %ymm14
  vpmuldq %ymm26, %ymm15, %ymm10
  vshufps $221, %ymm19, %ymm16, %ymm7
  vshufi64x2 $3, %ymm12, %ymm25, %ymm16
  vpsubd %ymm7, %ymm18, %ymm9
  vmovshdup %ymm9, %ymm19
  vpmulld %ymm1, %ymm27, %ymm8
  vpsubd %ymm22, %ymm11, %ymm26
  vpaddd %ymm22, %ymm11, %ymm27
  vmovshdup %ymm4, %ymm10{%k1}
  vshufi64x2 $0, %ymm12, %ymm25, %ymm4
  vpmuldq 448(%rcx), %ymm21, %ymm22
  vmovshdup 256(%rcx), %ymm5
  vpmuldq 256(%rcx), %ymm9, %ymm15
  vpaddd %ymm7, %ymm18, %ymm7
  vshufi64x2 $0, %ymm6, %ymm0, %ymm25
  vpmulld %ymm1, %ymm10, %ymm18
  vmovshdup 576(%rcx), %ymm10
  vmovshdup %ymm22, %ymm17{%k1}
  vpmuldq %ymm5, %ymm19, %ymm22
  vpmuldq 384(%rcx), %ymm20, %ymm19
  vpsubd %ymm8, %ymm28, %ymm11
  vpmulld 416(%rcx), %ymm20, %ymm8
  vpmulld %ymm1, %ymm17, %ymm12
  vpmulld 288(%rcx), %ymm9, %ymm9
  vpsubd %ymm18, %ymm23, %ymm18
  vpmulld 480(%rcx), %ymm21, %ymm28
  vmovshdup %ymm15, %ymm22{%k1}
  vshufi64x2 $0, %ymm18, %ymm14, %ymm15
  vmovshdup %ymm20, %ymm17
  vshufi64x2 $3, %ymm6, %ymm0, %ymm23
  vpsubd %ymm12, %ymm28, %ymm12
  vmovshdup 512(%rcx), %ymm6
  vshufi64x2 $0, %ymm11, %ymm3, %ymm20
  vmovshdup 384(%rcx), %ymm21
  vpmuldq %ymm21, %ymm17, %ymm5
  vshufi64x2 $3, %ymm11, %ymm3, %ymm11
  vpmulld %ymm1, %ymm22, %ymm22
  vmovshdup %ymm26, %ymm3
  vpmuldq 512(%rcx), %ymm26, %ymm28
  vpaddd %ymm23, %ymm25, %ymm0
  vpmuldq %ymm6, %ymm3, %ymm6
  vpsubd %ymm22, %ymm9, %ymm9
  vmovshdup %ymm19, %ymm5{%k1}
  vpsubd %ymm11, %ymm20, %ymm19
  vpaddd %ymm11, %ymm20, %ymm3
  vmovshdup %ymm28, %ymm6{%k1}
  vpsubd %ymm16, %ymm4, %ymm28
  vpsubd %ymm23, %ymm25, %ymm11
  vmovshdup 704(%rcx), %ymm25
  vshufi64x2 $0, %ymm9, %ymm7, %ymm23
  vmovshdup %ymm11, %ymm21
  vpaddd %ymm16, %ymm4, %ymm4
  vshufi64x2 $3, %ymm9, %ymm7, %ymm9
  vmovshdup %ymm28, %ymm22
  vshufi64x2 $0, %ymm12, %ymm13, %ymm16
  vpmulld %ymm1, %ymm5, %ymm20
  vpsubd %ymm20, %ymm8, %ymm7
  vshufi64x2 $0, %ymm7, %ymm24, %ymm8
  vpsubd %ymm9, %ymm23, %ymm17
  vpaddd %ymm9, %ymm23, %ymm5
  vshufi64x2 $3, %ymm12, %ymm13, %ymm9
  vpmulld %ymm1, %ymm6, %ymm6
  vshufi64x2 $3, %ymm7, %ymm24, %ymm20
  vmovshdup %ymm17, %ymm24
  vpmulld 544(%rcx), %ymm26, %ymm12
  vpsubd %ymm9, %ymm16, %ymm26
  vpsubd %ymm6, %ymm12, %ymm6
  vpmuldq 704(%rcx), %ymm28, %ymm23
  vpmuldq %ymm10, %ymm21, %ymm21
  vpmuldq 576(%rcx), %ymm11, %ymm13
  vmovshdup %ymm13, %ymm21{%k1}
  vpmulld 608(%rcx), %ymm11, %ymm11
  vshufi64x2 $3, %ymm18, %ymm14, %ymm10
  vmovshdup %ymm19, %ymm12
  vpmuldq %ymm25, %ymm22, %ymm22
  vpmulld 736(%rcx), %ymm28, %ymm25
  vmovshdup 640(%rcx), %ymm28
  vpmulld 800(%rcx), %ymm17, %ymm14
  vmovshdup %ymm23, %ymm22{%k1}
  vshufi64x2 $0, %ymm6, %ymm27, %ymm23
  vpaddd %ymm9, %ymm16, %ymm7
  vmovshdup 832(%rcx), %ymm16
  vpmulld %ymm1, %ymm21, %ymm13
  vmovshdup 768(%rcx), %ymm9
  vpmuldq %ymm9, %ymm24, %ymm21
  vpmuldq 768(%rcx), %ymm17, %ymm24
  vpaddd %ymm10, %ymm15, %ymm9
  vpsubd %ymm10, %ymm15, %ymm18
  vmovshdup %ymm18, %ymm17
  vpmulld %ymm1, %ymm22, %ymm22
  vpsubd %ymm22, %ymm25, %ymm15
  vmovshdup %ymm26, %ymm25
  vpsubd %ymm13, %ymm11, %ymm13
  vpmuldq %ymm16, %ymm17, %ymm17
  vpmuldq %ymm28, %ymm12, %ymm16
  vpmuldq 832(%rcx), %ymm18, %ymm10
  vmovshdup %ymm10, %ymm17{%k1}
  vpaddd %ymm20, %ymm8, %ymm10
  vmovshdup %ymm24, %ymm21{%k1}
  vpmulld %ymm1, %ymm21, %ymm22
  vpmuldq 640(%rcx), %ymm19, %ymm21
  vpsubd %ymm20, %ymm8, %ymm28
  vshufi64x2 $3, %ymm6, %ymm27, %ymm6
  vpmulld 864(%rcx), %ymm18, %ymm20
  vshufps $221, %ymm13, %ymm0, %ymm27
  vmovshdup 896(%rcx), %ymm11
  vpmuldq 960(%rcx), %ymm26, %ymm8
  vshufps $136, %ymm13, %ymm0, %ymm13
  vpaddd %ymm27, %ymm13, %ymm0
  vpsubd %ymm22, %ymm14, %ymm14
  vmovshdup %ymm28, %ymm24
  vmovshdup 1024(%rcx), %ymm22
  vpmuldq 896(%rcx), %ymm28, %ymm18
  vmovshdup %ymm21, %ymm16{%k1}
  vpmulld %ymm1, %ymm16, %ymm16
  vpmulld 672(%rcx), %ymm19, %ymm12
  vmovshdup 960(%rcx), %ymm19
  vpmuldq %ymm11, %ymm24, %ymm11
  vpmuldq %ymm19, %ymm25, %ymm24
  vmovshdup %ymm8, %ymm24{%k1}
  vpsubd %ymm27, %ymm13, %ymm25
  vmovshdup 1152(%rcx), %ymm8
  vpmulld 992(%rcx), %ymm26, %ymm19
  vpmulld 928(%rcx), %ymm28, %ymm21
  vpaddd %ymm6, %ymm23, %ymm28
  vmovshdup %ymm18, %ymm11{%k1}
  vpmulld %ymm1, %ymm11, %ymm11
  vpsubd %ymm6, %ymm23, %ymm23
  vmovshdup %ymm23, %ymm6
  vpmuldq 1024(%rcx), %ymm23, %ymm18
  vpsubd %ymm11, %ymm21, %ymm21
  vpmulld %ymm1, %ymm17, %ymm11
  vpsubd %ymm11, %ymm20, %ymm27
  vpsubd %ymm16, %ymm12, %ymm17
  vshufps $136, %ymm17, %ymm3, %ymm12
  vpmuldq %ymm22, %ymm6, %ymm26
  vmovshdup %ymm18, %ymm26{%k1}
  vshufps $136, %ymm15, %ymm4, %ymm13
  vshufps $221, %ymm17, %ymm3, %ymm6
  vshufps $221, %ymm14, %ymm5, %ymm17
  vpaddd %ymm6, %ymm12, %ymm16
  vpsubd %ymm6, %ymm12, %ymm12
  vshufps $221, %ymm15, %ymm4, %ymm4
  vpmulld %ymm1, %ymm24, %ymm15
  vpmulld %ymm1, %ymm26, %ymm22
  vpmuldq 1152(%rcx), %ymm12, %ymm26
  vpmuldq 1088(%rcx), %ymm25, %ymm11
  vpmulld 1056(%rcx), %ymm23, %ymm6
  vmovshdup %ymm25, %ymm18
  vpmulld 1120(%rcx), %ymm25, %ymm25
  vmovshdup 1088(%rcx), %ymm3
  vpmuldq %ymm3, %ymm18, %ymm20
  vpmulld 1184(%rcx), %ymm12, %ymm24
  vmovshdup %ymm12, %ymm23
  vpsubd %ymm22, %ymm6, %ymm22
  vmovshdup %ymm11, %ymm20{%k1}
  vpsubd %ymm4, %ymm13, %ymm3
  vpmuldq %ymm8, %ymm23, %ymm6
  vpaddd %ymm4, %ymm13, %ymm4
  vmovshdup %ymm3, %ymm13
  vshufps $221, %ymm21, %ymm10, %ymm11
  vshufps $136, %ymm21, %ymm10, %ymm21
  vshufps $136, %ymm27, %ymm9, %ymm10
  vmovshdup 1216(%rcx), %ymm12
  vmovshdup %ymm26, %ymm6{%k1}
  vshufps $136, %ymm14, %ymm5, %ymm8
  vpmuldq %ymm12, %ymm13, %ymm14
  vmovshdup 1536(%rcx), %ymm12
  vshufps $221, %ymm27, %ymm9, %ymm23
  vshufps $136, %ymm22, %ymm28, %ymm26
  vshufps $221, %ymm22, %ymm28, %ymm27
  vpsubd %ymm15, %ymm19, %ymm28
  vpsubd %ymm23, %ymm10, %ymm13
  vpsubd %ymm17, %ymm8, %ymm18
  vpaddd %ymm17, %ymm8, %ymm5
  vpaddd %ymm23, %ymm10, %ymm9
  vpsubd %ymm16, %ymm0, %ymm22
  vpmulld %ymm1, %ymm6, %ymm23
  vpsubd %ymm23, %ymm24, %ymm23
  vpaddd %ymm27, %ymm26, %ymm6
  vpsubd %ymm27, %ymm26, %ymm26
  vpaddd %ymm16, %ymm0, %ymm0
  vpmuldq 1216(%rcx), %ymm3, %ymm10
  vmovshdup %ymm18, %ymm19
  vpsubd %ymm11, %ymm21, %ymm24
  vpmuldq 1408(%rcx), %ymm24, %ymm17
  vmovshdup %ymm10, %ymm14{%k1}
  vpmulld %ymm1, %ymm14, %ymm8
  vmovshdup 1280(%rcx), %ymm15
  vpmuldq %ymm15, %ymm19, %ymm15
  vmovshdup %ymm26, %ymm27
  vpmuldq %ymm12, %ymm27, %ymm27
  vpmulld 1248(%rcx), %ymm3, %ymm3
  vmovshdup %ymm13, %ymm19
  vpmulld %ymm1, %ymm20, %ymm20
  vpsubd %ymm8, %ymm3, %ymm8
  vshufps $221, %ymm28, %ymm7, %ymm12
  vpaddd %ymm11, %ymm21, %ymm10
  vmovshdup 1600(%rcx), %ymm21
  vpmuldq 1536(%rcx), %ymm26, %ymm3
  vpsubd %ymm20, %ymm25, %ymm11
  vmovshdup 1344(%rcx), %ymm25
  vpmuldq %ymm25, %ymm19, %ymm19
  vpmuldq 1344(%rcx), %ymm13, %ymm16
  vpmulld 1376(%rcx), %ymm13, %ymm13
  vmovshdup %ymm3, %ymm27{%k1}
  vmovshdup 1408(%rcx), %ymm25
  vshufps $136, %ymm28, %ymm7, %ymm14
  vmovshdup %ymm24, %ymm28
  vpmuldq %ymm25, %ymm28, %ymm3
  vmovshdup %ymm22, %ymm28
  vpaddd %ymm12, %ymm14, %ymm7
  vpsubd %ymm12, %ymm14, %ymm20
  vpmulld 1504(%rcx), %ymm20, %ymm12
  vmovshdup %ymm16, %ymm19{%k1}
  vpmuldq 1280(%rcx), %ymm18, %ymm16
  vmovshdup %ymm20, %ymm14
  vmovshdup %ymm16, %ymm15{%k1}
  vpmulld %ymm1, %ymm19, %ymm16
  vpmuldq 1600(%rcx), %ymm22, %ymm19
  vpmulld %ymm1, %ymm15, %ymm15
  vpmulld 1312(%rcx), %ymm18, %ymm18
  vmovshdup %ymm17, %ymm3{%k1}
  vpmuldq 1472(%rcx), %ymm20, %ymm25
  vpaddd %ymm10, %ymm9, %ymm20
  vpsubd %ymm10, %ymm9, %ymm17
  vpmulld 1440(%rcx), %ymm24, %ymm9
  vpsubd %ymm15, %ymm18, %ymm10
  vpmuldq %ymm21, %ymm28, %ymm21
  vpsubd %ymm16, %ymm13, %ymm13
  vpmulld %ymm1, %ymm3, %ymm16
  vmovshdup 1472(%rcx), %ymm28
  vpmuldq %ymm28, %ymm14, %ymm28
  vmovshdup %ymm19, %ymm21{%k1}
  vpsubd %ymm10, %ymm8, %ymm19
  vmovshdup 1664(%rcx), %ymm24
  vpaddd %ymm10, %ymm8, %ymm8
  vpsubd %ymm5, %ymm4, %ymm3
  vmovshdup %ymm25, %ymm28{%k1}
  vpmulld %ymm1, %ymm27, %ymm18
  vpsubd %ymm23, %ymm11, %ymm14
  vpaddd %ymm23, %ymm11, %ymm11
  vpmulld 1632(%rcx), %ymm22, %ymm23
  vpmulld 1568(%rcx), %ymm26, %ymm15
  vpsubd %ymm18, %ymm15, %ymm18
  vpsubd %ymm16, %ymm9, %ymm22
  vmovshdup %ymm17, %ymm9
  vpaddd %ymm5, %ymm4, %ymm4
  vpmulld %ymm1, %ymm28, %ymm10
  vpsubd %ymm22, %ymm13, %ymm16
  vmovshdup %ymm16, %ymm25
  vpmuldq 1664(%rcx), %ymm3, %ymm26
  vpaddd %ymm4, %ymm0, %ymm28
  vpmulld %ymm1, %ymm21, %ymm15
  vpsubd %ymm15, %ymm23, %ymm15
  vpmuldq 16(%rcx){1to4}, %ymm25, %ymm23
  vmovshdup %ymm3, %ymm5
  vpsubd %ymm10, %ymm12, %ymm12
  vpsubd %ymm18, %ymm12, %ymm25
  vpsubd %ymm6, %ymm7, %ymm27
  vmovdqa64 %ymm28, (%rdx)
  vpmuldq %ymm24, %ymm5, %ymm24
  vmovshdup %ymm26, %ymm24{%k1}
  vmovshdup %ymm19, %ymm5
  vpmuldq 8(%rcx){1to4}, %ymm19, %ymm28
  vpsubd %ymm4, %ymm0, %ymm26
  vpmuldq 8(%rcx){1to4}, %ymm5, %ymm5
  vmovshdup %ymm28, %ymm5{%k1}
  vpmuldq 16(%rcx){1to4}, %ymm16, %ymm21
  vpmulld 20(%rcx){1to8}, %ymm16, %ymm16
  vpmuldq 1856(%rcx), %ymm26, %ymm4
  vpaddd %ymm6, %ymm7, %ymm7
  vmovshdup %ymm21, %ymm23{%k1}
  vmovshdup %ymm14, %ymm21
  vpaddd %ymm18, %ymm12, %ymm28
  vpmulld %ymm1, %ymm5, %ymm6
  vpaddd %ymm7, %ymm20, %ymm5
  vmovdqa64 %ymm5, 256(%rdx)
  vpmuldq (%rcx){1to4}, %ymm14, %ymm0
  vpmulld 1696(%rcx), %ymm3, %ymm3
  vmovshdup %ymm25, %ymm12
  vpmuldq (%rcx){1to4}, %ymm21, %ymm10
  vmovshdup %ymm0, %ymm10{%k1}
  vpmulld 12(%rcx){1to8}, %ymm19, %ymm21
  vpmuldq 24(%rcx){1to4}, %ymm12, %ymm19
  vpsubd %ymm6, %ymm21, %ymm5
  vmovshdup 1728(%rcx), %ymm0
  vpmulld %ymm1, %ymm24, %ymm18
  vpmuldq %ymm0, %ymm9, %ymm24
  vmovshdup 1792(%rcx), %ymm21
  vpsubd %ymm7, %ymm20, %ymm7
  vpaddd %ymm8, %ymm11, %ymm20
  vpmuldq 24(%rcx){1to4}, %ymm25, %ymm6
  vpsubd %ymm18, %ymm3, %ymm18
  vpaddd %ymm22, %ymm13, %ymm13
  vmovshdup %ymm6, %ymm19{%k1}
  vpsubd %ymm18, %ymm15, %ymm3
  vpaddd %ymm18, %ymm15, %ymm18
  vmovshdup 1856(%rcx), %ymm9
  vpmulld %ymm1, %ymm10, %ymm0
  vmovshdup %ymm26, %ymm6
  vpmuldq %ymm9, %ymm6, %ymm10
  vmovshdup %ymm4, %ymm10{%k1}
  vmovshdup %ymm3, %ymm22
  vpsubd %ymm8, %ymm11, %ymm6
  vmovdqa64 %ymm18, 64(%rdx)
  vpmuldq 1728(%rcx), %ymm17, %ymm9
  vpmulld 4(%rcx){1to8}, %ymm14, %ymm18
  vpmulld %ymm1, %ymm19, %ymm19
  vpmulld %ymm1, %ymm23, %ymm12
  vpmuldq 1792(%rcx), %ymm27, %ymm23
  vpsubd %ymm0, %ymm18, %ymm14
  vpmulld %ymm1, %ymm10, %ymm0
  vpmulld 28(%rcx){1to8}, %ymm25, %ymm10
  vpmuldq 32(%rcx){1to4}, %ymm6, %ymm25
  vmovshdup %ymm9, %ymm24{%k1}
  vpmulld 1760(%rcx), %ymm17, %ymm9
  vpmulld 36(%rcx){1to8}, %ymm3, %ymm17
  vmovdqa64 %ymm20, 32(%rdx)
  vmovshdup %ymm27, %ymm15
  vpmuldq %ymm21, %ymm15, %ymm18
  vpaddd %ymm28, %ymm13, %ymm11
  vpmuldq 32(%rcx){1to4}, %ymm22, %ymm21
  vmovdqa64 %ymm11, 288(%rdx)
  vpmuldq 32(%rcx){1to4}, %ymm3, %ymm4
  vpsubd %ymm28, %ymm13, %ymm28
  vpmuldq 1920(%rcx), %ymm7, %ymm22
  vpmulld %ymm1, %ymm24, %ymm13
  vmovshdup %ymm23, %ymm18{%k1}
  vmovshdup %ymm6, %ymm8
  vpmulld %ymm1, %ymm18, %ymm23
  vpmuldq 32(%rcx){1to4}, %ymm8, %ymm11
  vpsubd %ymm5, %ymm14, %ymm18
  vpsubd %ymm12, %ymm16, %ymm24
  vmovshdup %ymm4, %ymm21{%k1}
  vmovshdup %ymm25, %ymm11{%k1}
  vpmulld 1824(%rcx), %ymm27, %ymm3
  vpmulld %ymm1, %ymm11, %ymm16
  vpsubd %ymm19, %ymm10, %ymm10
  vpaddd %ymm10, %ymm24, %ymm20
  vpmulld 36(%rcx){1to8}, %ymm6, %ymm12
  vmovshdup %ymm7, %ymm6
  vpmulld %ymm1, %ymm21, %ymm25
  vpmulld 1952(%rcx), %ymm7, %ymm27
  vpsubd %ymm25, %ymm17, %ymm17
  vmovdqa64 %ymm17, 192(%rdx)
  vpsubd %ymm16, %ymm12, %ymm12
  vpsubd %ymm10, %ymm24, %ymm25
  vpsubd %ymm23, %ymm3, %ymm4
  vmovshdup %ymm25, %ymm8
  vpmuldq 40(%rcx){1to4}, %ymm8, %ymm8
  vpsubd %ymm13, %ymm9, %ymm24
  vpsubd %ymm4, %ymm24, %ymm16
  vpmuldq 40(%rcx){1to4}, %ymm28, %ymm10
  vpmuldq 40(%rcx){1to4}, %ymm25, %ymm21
  vpmulld 44(%rcx){1to8}, %ymm16, %ymm9
  vmovdqa64 %ymm12, 160(%rdx)
  vpmuldq 40(%rcx){1to4}, %ymm16, %ymm17
  vmovshdup %ymm16, %ymm13
  vmovshdup 1920(%rcx), %ymm11
  vpmuldq %ymm11, %ymm6, %ymm19
  vmovshdup %ymm21, %ymm8{%k1}
  vpmuldq 32(%rcx){1to4}, %ymm18, %ymm15
  vpmulld 1888(%rcx), %ymm26, %ymm23
  vmovshdup %ymm22, %ymm19{%k1}
  vmovshdup %ymm18, %ymm26
  vpsubd %ymm0, %ymm23, %ymm23
  vpmuldq 32(%rcx){1to4}, %ymm26, %ymm3
  vpmuldq 40(%rcx){1to4}, %ymm13, %ymm12
  vmovshdup %ymm17, %ymm12{%k1}
  vmovshdup %ymm15, %ymm3{%k1}
  vmovdqa64 %ymm20, 352(%rdx)
  vpmulld 44(%rcx){1to8}, %ymm25, %ymm16
  vpaddd %ymm4, %ymm24, %ymm13
  vmovshdup %ymm28, %ymm21
  vpmulld %ymm1, %ymm19, %ymm0
  vpmulld %ymm1, %ymm8, %ymm22
  vmovdqa64 %ymm13, 320(%rdx)
  vmovdqa64 %ymm23, 128(%rdx)
  vpsubd %ymm22, %ymm16, %ymm4
  vpmuldq 40(%rcx){1to4}, %ymm21, %ymm20
  vmovshdup %ymm10, %ymm20{%k1}
  vpmulld %ymm1, %ymm12, %ymm22
  vpmulld %ymm1, %ymm20, %ymm25
  vpmulld 36(%rcx){1to8}, %ymm18, %ymm11
  vpmulld 44(%rcx){1to8}, %ymm28, %ymm24
  vpsubd %ymm25, %ymm24, %ymm6
  vpsubd %ymm22, %ymm9, %ymm7
  vmovdqa64 %ymm6, 416(%rdx)
  vpsubd %ymm0, %ymm27, %ymm26
  vpaddd %ymm5, %ymm14, %ymm12
  vmovdqa64 %ymm12, 96(%rdx)
  vpmulld %ymm1, %ymm3, %ymm12
  vpsubd %ymm12, %ymm11, %ymm11
  vmovdqa64 %ymm7, 448(%rdx)
  vmovdqa64 %ymm26, 384(%rdx)
  vmovdqa64 %ymm4, 480(%rdx)
  vmovdqa64 %ymm11, 224(%rdx)
  addq $512, %rdx
  addq $1984, %rcx
  decl %esi
  jne Lfastpq_dsa_row_avx512y_backward
  subq $1024, %rdx
  leaq Ldsa_avx512y_closing(%rip), %rcx
  movl $2, %esi
  .p2align 4
Lfastpq_dsa_row_avx512y_closing:
  vmovdqa64 832(%rdx), %ymm11
  vmovdqa64 768(%rdx), %ymm17
  vmovdqa64 800(%rdx), %ymm8
  vmovdqa64 512(%rdx), %ymm14
  vmovdqa64 352(%rdx), %ymm9
  vmovshdup 64(%rcx), %ymm10
  vpaddd %ymm17, %ymm14, %ymm16
  vmovdqa64 288(%rdx), %ymm23
  vmovdqa64 256(%rdx), %ymm25
  vpsubd %ymm17, %ymm14, %ymm20
  vmovdqa64 576(%rdx), %ymm26
  vmovdqa64 32(%rdx), %ymm7
  vpaddd %ymm23, %ymm7, %ymm5
  vmovdqa64 320(%rdx), %ymm19
  vpmuldq 128(%rcx), %ymm20, %ymm6
  vmovdqa64 (%rdx), %ymm21
  vpaddd %ymm25, %ymm21, %ymm18
  vpsubd %ymm25, %ymm21, %ymm28
  vmovdqa64 544(%rdx), %ymm17
  vmovshdup %ymm28, %ymm27
  vpsubd %ymm23, %ymm7, %ymm3
  vpmuldq (%rcx){1to4}, %ymm3, %ymm25
  vmovshdup %ymm3, %ymm24
  vmovdqa64 64(%rdx), %ymm13
  vpaddd %ymm19, %ymm13, %ymm4
  vpsubd %ymm19, %ymm13, %ymm23
  vpsubd %ymm11, %ymm26, %ymm22
  vpmuldq 8(%rcx){1to4}, %ymm22, %ymm13
  vmovshdup %ymm20, %ymm12
  vpmuldq %ymm10, %ymm27, %ymm27
  vpmuldq 64(%rcx), %ymm28, %ymm0
  vmovshdup %ymm22, %ymm10
  vpmuldq 8(%rcx){1to4}, %ymm10, %ymm10
  vmovshdup %ymm23, %ymm21
  vpmuldq (%rcx){1to4}, %ymm24, %ymm14
  vmovdqa64 96(%rdx), %ymm15
  vmovshdup %ymm25, %ymm14{%k1}
  vpaddd %ymm11, %ymm26, %ymm7
  vmovshdup %ymm0, %ymm27{%k1}
  vpmulld %ymm1, %ymm27, %ymm11
  vmovshdup %ymm13, %ymm10{%k1}
  vmovshdup 128(%rcx), %ymm24
  vpmuldq %ymm24, %ymm12, %ymm26
  vmovshdup %ymm6, %ymm26{%k1}
  vpaddd %ymm2, %ymm5, %ymm0
  vpmulld %ymm1, %ymm14, %ymm14
  vpsubd %ymm8, %ymm17, %ymm24
  vpmulld 160(%rcx), %ymm20, %ymm13
  vpmulld 4(%rcx){1to8}, %ymm3, %ymm6
  vpsubd %ymm14, %ymm6, %ymm14
  vmovshdup %ymm24, %ymm12
  vpmuldq (%rcx){1to4}, %ymm21, %ymm19
  vpmulld %ymm1, %ymm26, %ymm20
  vpaddd %ymm2, %ymm18, %ymm5
  vpaddd %ymm9, %ymm15, %ymm26
  vpsubd %ymm9, %ymm15, %ymm25
  vpaddd %ymm16, %ymm5, %ymm15
  vpaddd %ymm8, %ymm17, %ymm27
  vpmuldq 8(%rcx){1to4}, %ymm12, %ymm9
  vpmulld 96(%rcx), %ymm28, %ymm21
  vpmuldq (%rcx){1to4}, %ymm23, %ymm28
  vpsubd %ymm11, %ymm21, %ymm11
  vpmuldq 8(%rcx){1to4}, %ymm24, %ymm3
  vpmulld %ymm1, %ymm10, %ymm10
  vpmuludq 256(%rcx), %ymm15, %ymm21
  vpsubd %ymm20, %ymm13, %ymm12
  vpmulld 12(%rcx){1to8}, %ymm24, %ymm13
  vmovshdup %ymm28, %ymm19{%k1}
  vpmulld %ymm1, %ymm19, %ymm19
  vpsubd %ymm16, %ymm5, %ymm8
  vpmulld 12(%rcx){1to8}, %ymm22, %ymm16
  vpaddd %ymm2, %ymm26, %ymm22
  vmovshdup %ymm3, %ymm9{%k1}
  vpmulld 4(%rcx){1to8}, %ymm23, %ymm18
  vpmuludq 192(%rcx), %ymm8, %ymm20
  vmovdqa64 864(%rdx), %ymm3
  vpmulld %ymm1, %ymm9, %ymm23
  vmovshdup %ymm15, %ymm9
  vmovshdup 256(%rcx), %ymm6
  vpmuludq %ymm6, %ymm9, %ymm6
  vpsubd %ymm19, %ymm18, %ymm5
  vpmulld 288(%rcx), %ymm15, %ymm24
  vpaddd %ymm2, %ymm11, %ymm18
  vpmuldq (%rcx){1to4}, %ymm25, %ymm9
  vpsubd %ymm12, %ymm18, %ymm26
  vpsubd %ymm23, %ymm13, %ymm28
  vpmulld 224(%rcx), %ymm8, %ymm13
  vmovshdup %ymm25, %ymm23
  vmovshdup %ymm21, %ymm6{%k1}
  vpaddd %ymm12, %ymm18, %ymm11
  vmovshdup 192(%rcx), %ymm12
  vpaddd %ymm27, %ymm0, %ymm21
  vpsubd %ymm10, %ymm16, %ymm16
  vpaddd %ymm2, %ymm14, %ymm19
  vmovshdup %ymm26, %ymm10
  vmovshdup %ymm8, %ymm17
  vpaddd %ymm2, %ymm5, %ymm5
  vpmuludq %ymm12, %ymm17, %ymm12
  vpsubd %ymm27, %ymm0, %ymm27
  vpmulld %ymm1, %ymm6, %ymm6
  vpmulld 4(%rcx){1to8}, %ymm25, %ymm15
  vpmuldq (%rcx){1to4}, %ymm23, %ymm25
  vmovshdup %ymm9, %ymm25{%k1}
  vmovdqa64 608(%rdx), %ymm0
  vpmuludq 16(%rcx){1to4}, %ymm10, %ymm9
  vmovshdup %ymm27, %ymm8
  vpsubd %ymm3, %ymm0, %ymm18
  vmovshdup %ymm18, %ymm17
  vpaddd %ymm3, %ymm0, %ymm14
  vpmuldq 8(%rcx){1to4}, %ymm17, %ymm10
  vpsubd %ymm6, %ymm24, %ymm6
  vpsrld $23, %ymm21, %ymm0
  vpmuldq 8(%rcx){1to4}, %ymm18, %ymm17
  vmovshdup %ymm17, %ymm10{%k1}
  vmovshdup %ymm20, %ymm12{%k1}
  vpmulld %ymm1, %ymm0, %ymm20
  vpaddd %ymm16, %ymm5, %ymm24
  vpmuludq 16(%rcx){1to4}, %ymm26, %ymm23
  vmovshdup %ymm23, %ymm9{%k1}
  vmovdqa64 %ymm6, (%rdx)
  vpmuludq 16(%rcx){1to4}, %ymm8, %ymm6
  vpmulld %ymm1, %ymm25, %ymm3
  vpsrld $23, %ymm11, %ymm17
  vpmulld %ymm1, %ymm17, %ymm8
  vpmulld %ymm1, %ymm12, %ymm17
  vpsubd %ymm3, %ymm15, %ymm15
  vpsubd %ymm16, %ymm5, %ymm23
  vpmulld 20(%rcx){1to8}, %ymm27, %ymm0
  vpsubd %ymm8, %ymm11, %ymm8
  vmovdqa64 %ymm8, 256(%rdx)
  vpsubd %ymm28, %ymm19, %ymm16
  vpmuludq 16(%rcx){1to4}, %ymm27, %ymm25
  vpmuludq 16(%rcx){1to4}, %ymm16, %ymm27
  vmovshdup %ymm16, %ymm5
  vmovshdup %ymm25, %ymm6{%k1}
  vpmulld 20(%rcx){1to8}, %ymm26, %ymm11
  vpaddd %ymm2, %ymm4, %ymm12
  vpsubd %ymm14, %ymm22, %ymm4
  vpaddd %ymm14, %ymm22, %ymm8
  vpmulld %ymm1, %ymm9, %ymm9
  vpaddd %ymm28, %ymm19, %ymm3
  vpmuludq 16(%rcx){1to4}, %ymm5, %ymm28
  vpsubd %ymm9, %ymm11, %ymm26
  vpmulld %ymm1, %ymm10, %ymm9
  vpmulld 12(%rcx){1to8}, %ymm18, %ymm18
  vpmulld %ymm1, %ymm6, %ymm6
  vpmulld 20(%rcx){1to8}, %ymm16, %ymm10
  vpaddd %ymm2, %ymm15, %ymm15
  vpsubd %ymm9, %ymm18, %ymm11
  vpaddd %ymm7, %ymm12, %ymm19
  vmovshdup %ymm27, %ymm28{%k1}
  vpsubd %ymm11, %ymm15, %ymm14
  vpsubd %ymm17, %ymm13, %ymm16
  vmovdqa64 %ymm26, 768(%rdx)
  vpsrld $23, %ymm24, %ymm18
  vmovdqa64 %ymm16, 512(%rdx)
  vpsubd %ymm7, %ymm12, %ymm7
  vpsubd %ymm20, %ymm21, %ymm27
  vmovshdup %ymm7, %ymm20
  vmovdqa64 %ymm27, 32(%rdx)
  vpsrld $23, %ymm8, %ymm25
  vpaddd %ymm11, %ymm15, %ymm13
  vmovshdup %ymm14, %ymm11
  vpmuludq 16(%rcx){1to4}, %ymm7, %ymm26
  vpmuludq 16(%rcx){1to4}, %ymm23, %ymm22
  vmovshdup %ymm23, %ymm17
  vpmuludq 16(%rcx){1to4}, %ymm17, %ymm16
  vpsrld $23, %ymm19, %ymm5
  vmovshdup %ymm4, %ymm9
  vpmulld %ymm1, %ymm5, %ymm5
  vpmuludq 16(%rcx){1to4}, %ymm9, %ymm17
  vpmulld %ymm1, %ymm25, %ymm27
  vmovshdup %ymm22, %ymm16{%k1}
  vpmulld %ymm1, %ymm18, %ymm12
  vpsubd %ymm5, %ymm19, %ymm21
  vpmulld 20(%rcx){1to8}, %ymm23, %ymm5
  vpmuludq 16(%rcx){1to4}, %ymm20, %ymm23
  vpmulld %ymm1, %ymm16, %ymm9
  vpmuludq 16(%rcx){1to4}, %ymm4, %ymm25
  vpmuludq 16(%rcx){1to4}, %ymm11, %ymm11
  vpmuludq 16(%rcx){1to4}, %ymm14, %ymm15
  vpsubd %ymm27, %ymm8, %ymm27
  vmovshdup %ymm25, %ymm17{%k1}
  vpmulld %ymm1, %ymm28, %ymm19
  vmovdqa64 %ymm21, 64(%rdx)
  vpmulld %ymm1, %ymm17, %ymm17
  vpmulld 20(%rcx){1to8}, %ymm7, %ymm22
  vpsrld $23, %ymm13, %ymm18
  vpsubd %ymm6, %ymm0, %ymm6
  vpmulld 20(%rcx){1to8}, %ymm4, %ymm4
  vpsubd %ymm12, %ymm24, %ymm20
  vpmulld 20(%rcx){1to8}, %ymm14, %ymm14
  addq $320, %rcx
  vmovshdup %ymm26, %ymm23{%k1}
  vmovdqa64 %ymm6, 544(%rdx)
  vpsubd %ymm17, %ymm4, %ymm12
  vmovshdup %ymm15, %ymm11{%k1}
  vpmulld %ymm1, %ymm11, %ymm24
  vpmulld %ymm1, %ymm18, %ymm16
  vpsrld $23, %ymm3, %ymm15
  vpmulld %ymm1, %ymm15, %ymm28
  vpsubd %ymm24, %ymm14, %ymm0
  vpmulld %ymm1, %ymm23, %ymm25
  vpsubd %ymm25, %ymm22, %ymm18
  vmovdqa64 %ymm18, 576(%rdx)
  vmovdqa64 %ymm27, 96(%rdx)
  vpsubd %ymm16, %ymm13, %ymm16
  vmovdqa64 %ymm16, 352(%rdx)
  vpsubd %ymm28, %ymm3, %ymm24
  vmovdqa64 %ymm24, 288(%rdx)
  vmovdqa64 %ymm0, 864(%rdx)
  vmovdqa64 %ymm20, 320(%rdx)
  vpsubd %ymm19, %ymm10, %ymm19
  vmovdqa64 %ymm19, 800(%rdx)
  vpsubd %ymm9, %ymm5, %ymm4
  vmovdqa64 %ymm12, 608(%rdx)
  vmovdqa64 %ymm4, 832(%rdx)
  addq $128, %rdx
  decl %esi
  jne Lfastpq_dsa_row_avx512y_closing
  subq $256, %rdx
  vmovq 32(%rsp), %xmm0
  vmovq %xmm0, %rbx
  vmovq 24(%rsp), %xmm0
  vmovq %xmm0, %rbp
  vmovq 16(%rsp), %xmm0
  vmovq %xmm0, %r12
  vmovq 8(%rsp), %xmm0
  vmovq %xmm0, %r13
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %r14
  leaq 40(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  .cfi_restore %rbp
  .cfi_restore %r12
  .cfi_restore %r13
  .cfi_restore %r14
  retq
FASTP_END fastpq_dsa_row_avx512y

FASTP_TEXT fastpq_dsa_key_row_avx512y
/* (t1, t0, a, s, s2, scratch), with the length of the row in rax. The fields are packed in scratch,
 * where stores may overlap, and then copied out. */
  .p2align 6
FASTP_STATIC fastpq_dsa_key_row_avx512y
  vmovdqa64 Ldsa_avx512y_c20(%rip), %ymm0
  vmovdqu64 192(%r8), %ymm6
  vmovdqu64 96(%r8), %ymm27
  vpshufb %ymm0, %ymm27, %ymm27
  vmovdqu64 128(%r8), %ymm7
  vmovdqu64 (%r8), %ymm30
  vmovdqu64 224(%r8), %ymm20
  vmovdqu64 64(%r8), %ymm31
  vpshufb %ymm0, %ymm31, %ymm22
  vpshufb %ymm0, %ymm6, %ymm25
  vmovdqu64 32(%r8), %ymm11
  vpshufb %ymm0, %ymm11, %ymm5
  vmovdqa64 %ymm27, 96(%r9)
  movq %rsi, 2312(%r9)
  vpshufb %ymm0, %ymm20, %ymm29
  vpshufb %ymm0, %ymm30, %ymm13
  vmovdqa64 %ymm29, 224(%r9)
  vpshufb %ymm0, %ymm7, %ymm4
  vmovdqa64 %ymm25, 192(%r9)
  vmovdqu64 160(%r8), %ymm23
  vmovdqa64 %ymm4, 128(%r9)
  vpshufb %ymm0, %ymm23, %ymm19
  vmovdqa64 %ymm22, 64(%r9)
  vmovdqa64 %ymm13, (%r9)
  vmovdqa64 %ymm5, 32(%r9)
  movq %rdi, 2304(%r9)
  vmovdqa64 %ymm19, 160(%r9)
  movq %r9, %r10
  movq %r9, %r11
  leaq 256(%r9), %rsi
  movq %rdx, %r8
  movq %rcx, %r9
  movq %rsi, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx512y
  vmovdqa64 Ldsa_avx512y_c40(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c42(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c41(%rip), %ymm2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_key_row_avx512y_entries:
  vpmovsxbd 24(%r10), %ymm6
  vpmovsxbd 16(%r10), %ymm18
  vmovdqa64 96(%rdx), %ymm30
  vpaddd %ymm6, %ymm30, %ymm17
  vpaddd %ymm0, %ymm17, %ymm15
  vpmovsxbd (%r10), %ymm4
  vmovdqa64 64(%rdx), %ymm26
  vpminud %ymm15, %ymm17, %ymm17
  vpmovsxbd 8(%r10), %ymm11
  addq $32, %r10
  vmovdqa64 32(%rdx), %ymm16
  vpsubd %ymm0, %ymm17, %ymm23
  vmovdqa64 (%rdx), %ymm20
  vpaddd %ymm4, %ymm20, %ymm22
  vpminud %ymm23, %ymm17, %ymm15
  vpaddd %ymm18, %ymm26, %ymm28
  vpaddd %ymm0, %ymm28, %ymm10
  vpminud %ymm10, %ymm28, %ymm19
  vpsubd %ymm0, %ymm19, %ymm8
  vpminud %ymm8, %ymm19, %ymm30
  vpaddd %ymm11, %ymm16, %ymm10
  vpaddd %ymm0, %ymm10, %ymm29
  vpminud %ymm29, %ymm10, %ymm5
  vpaddd %ymm0, %ymm22, %ymm31
  vpaddd %ymm1, %ymm30, %ymm6
  vpsrld $13, %ymm6, %ymm28
  vpsubd %ymm30, %ymm2, %ymm7
  vpaddd %ymm1, %ymm15, %ymm9
  vpsubd %ymm0, %ymm5, %ymm21
  vpminud %ymm21, %ymm5, %ymm19
  vpsubd %ymm19, %ymm2, %ymm20
  vpandd %ymm3, %ymm20, %ymm14
  vpsrld $13, %ymm9, %ymm12
  vpsubd %ymm15, %ymm2, %ymm18
  vpackusdw %ymm12, %ymm28, %ymm9
  vpminud %ymm31, %ymm22, %ymm8
  vpsubd %ymm0, %ymm8, %ymm5
  vpminud %ymm5, %ymm8, %ymm17
  vpandd %ymm3, %ymm7, %ymm26
  vpandd %ymm3, %ymm18, %ymm30
  vpackusdw %ymm30, %ymm26, %ymm7
  vmovdqa64 %ymm7, 1824(%r11)
  vmovdqa64 %ymm9, 1312(%r11)
  addq $128, %rdx
  vpsubd %ymm17, %ymm2, %ymm23
  vpandd %ymm3, %ymm23, %ymm8
  vpackusdw %ymm14, %ymm8, %ymm14
  vpaddd %ymm1, %ymm17, %ymm25
  vpsrld $13, %ymm25, %ymm22
  vpaddd %ymm1, %ymm19, %ymm26
  vpsrld $13, %ymm26, %ymm15
  vpackusdw %ymm15, %ymm22, %ymm28
  vmovdqa64 %ymm14, 1792(%r11)
  vmovdqa64 %ymm28, 1280(%r11)
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_key_row_avx512y_entries
  subq $256, %r10
  subq $512, %r11
  vmovdqa64 Ldsa_avx512y_c49(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c48(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c47(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c43(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c45(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c50(%rip), %ymm7
  vmovdqa64 Ldsa_avx512y_c46(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c51(%rip), %ymm8
  vmovdqa64 Ldsa_avx512y_c44(%rip), %ymm1
  movq %r10, %rax
  leaq 512(%r10), %rcx
  movl $16, %edx
  .p2align 4
Lfastpq_dsa_key_row_avx512y_pack:
  vmovdqa64 1280(%r11), %ymm13
  vmovdqa64 1792(%r11), %ymm12
  addq $32, %r11
  vpermd %ymm12, %ymm0, %ymm15
  vpermd %ymm13, %ymm0, %ymm27
  vpmaddwd %ymm1, %ymm27, %ymm28
  vpsllvd %ymm2, %ymm28, %ymm11
  vpmaddwd %ymm4, %ymm15, %ymm25
  vpsllvd %ymm5, %ymm25, %ymm31
  vpsrlvq %ymm6, %ymm31, %ymm29
  vpshufb %ymm7, %ymm29, %ymm15
  vpsrlq $4, %ymm11, %ymm13
  vpshufb %ymm3, %ymm13, %ymm28
  vmovdqu64 %xmm28, (%rax)
  vpord %ymm15, %ymm29, %ymm21
  vpshufb %ymm8, %ymm21, %ymm20
  vextracti32x4 $1, %ymm28, 10(%rax)
  addq $20, %rax
  vmovdqu64 %xmm20, (%rcx)
  vextracti32x4 $1, %ymm20, 13(%rcx)
  addq $26, %rcx
  decl %edx
  jne Lfastpq_dsa_key_row_avx512y_pack
  vmovq 2304(%r10), %xmm0
  vmovq 2312(%r10), %xmm1
  vmovdqu64 (%r10), %ymm2
  vmovdqu64 32(%r10), %ymm3
  vmovdqu64 64(%r10), %ymm4
  vmovdqu64 96(%r10), %ymm5
  vmovdqu64 128(%r10), %ymm6
  vmovdqu64 160(%r10), %ymm7
  vmovdqu64 192(%r10), %ymm8
  vmovdqu64 224(%r10), %ymm9
  vmovdqu64 256(%r10), %ymm10
  vmovdqu64 288(%r10), %ymm11
  vmovdqu64 512(%r10), %ymm12
  vmovq %xmm0, %rax
  vmovdqu64 544(%r10), %ymm0
  vmovq %xmm1, %rcx
  vmovdqu64 %ymm2, (%rax)
  vmovdqu64 576(%r10), %ymm1
  vmovdqu64 %ymm3, 32(%rax)
  vmovdqu64 608(%r10), %ymm2
  vmovdqu64 %ymm4, 64(%rax)
  vmovdqu64 640(%r10), %ymm3
  vmovdqu64 %ymm5, 96(%rax)
  vmovdqu64 672(%r10), %ymm4
  vmovdqu64 %ymm6, 128(%rax)
  vmovdqu64 704(%r10), %ymm5
  vmovdqu64 %ymm7, 160(%rax)
  vmovdqu64 736(%r10), %ymm6
  vmovdqu64 %ymm8, 192(%rax)
  vmovdqu64 768(%r10), %ymm7
  vmovdqu64 %ymm9, 224(%rax)
  vmovdqu64 800(%r10), %ymm8
  vmovdqu64 %ymm10, 256(%rax)
  vmovdqu64 832(%r10), %ymm9
  vmovdqu64 %ymm11, 288(%rax)
  vmovdqu64 864(%r10), %ymm10
  vmovdqu64 896(%r10), %ymm11
  vmovdqu64 %ymm12, (%rcx)
  vmovdqu64 %ymm0, 32(%rcx)
  vmovdqu64 %ymm1, 64(%rcx)
  vmovdqu64 %ymm2, 96(%rcx)
  vmovdqu64 %ymm3, 128(%rcx)
  vmovdqu64 %ymm4, 160(%rcx)
  vmovdqu64 %ymm5, 192(%rcx)
  vmovdqu64 %ymm6, 224(%rcx)
  vmovdqu64 %ymm7, 256(%rcx)
  vmovdqu64 %ymm8, 288(%rcx)
  vmovdqu64 %ymm9, 320(%rcx)
  vmovdqu64 %ymm10, 352(%rcx)
  vmovdqu64 %ymm11, 384(%rcx)
  retq
FASTP_END fastpq_dsa_key_row_avx512y

FASTP_TEXT fastpq_dsa_commit_by32_avx512y
/* (w1, low, a, y, scratch), with the length of the row in rax; gamma2 = 261888. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_by32_avx512y
  movq %rsi, %r10
  movq %r8, %r11
  movq %rdi, 2048(%r8)
  movq %rdx, %r8
  movq %rcx, %r9
  movq %r11, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx512y
  vmovdqa64 Ldsa_avx512y_c54(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c52(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c56(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c53(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c58(%rip), %ymm7
  vmovdqa64 Ldsa_avx512y_c57(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c55(%rip), %ymm4
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_commit_by32_avx512y_entries:
  vmovdqa64 32(%rdx), %ymm13
  vmovdqa64 (%rdx), %ymm27
  vpsubd %ymm13, %ymm0, %ymm12
  vpsubd %ymm27, %ymm0, %ymm10
  vpaddd %ymm1, %ymm12, %ymm9
  vpaddd %ymm1, %ymm10, %ymm11
  vmovdqa64 64(%rdx), %ymm18
  vmovdqa64 96(%rdx), %ymm30
  addq $128, %rdx
  vpminud %ymm11, %ymm10, %ymm27
  vpsrld $9, %ymm27, %ymm28
  vpminud %ymm9, %ymm12, %ymm29
  vpslld $7, %ymm29, %ymm12
  vpternlogd $228, %ymm2, %ymm12, %ymm28
  vpmulhuw %ymm3, %ymm28, %ymm22
  vpsubd %ymm30, %ymm0, %ymm31
  vpandd %ymm4, %ymm22, %ymm11
  vpaddd %ymm1, %ymm31, %ymm17
  vpminuw %ymm5, %ymm11, %ymm16
  vpsrlw $9, %ymm16, %ymm19
  vmovdqa64 %ymm19, 1024(%r11)
  vpsubd %ymm18, %ymm0, %ymm24
  vpaddd %ymm1, %ymm24, %ymm12
  vpminud %ymm17, %ymm31, %ymm28
  vpslld $7, %ymm28, %ymm21
  vpminud %ymm12, %ymm24, %ymm11
  vpsrld $9, %ymm11, %ymm25
  vpternlogd $228, %ymm2, %ymm21, %ymm25
  vpmulhuw %ymm3, %ymm25, %ymm15
  vpandd %ymm4, %ymm15, %ymm15
  vpminuw %ymm5, %ymm15, %ymm26
  vpmaddwd %ymm6, %ymm16, %ymm31
  vpsubd %ymm31, %ymm27, %ymm22
  vpsrlw $9, %ymm26, %ymm30
  vmovdqa64 %ymm22, (%r10)
  vpmaddwd %ymm7, %ymm16, %ymm10
  vpsubd %ymm10, %ymm29, %ymm10
  vmovdqa64 %ymm30, 1056(%r11)
  vpmaddwd %ymm7, %ymm26, %ymm19
  addq $64, %r11
  vmovdqa64 %ymm10, 32(%r10)
  vpmaddwd %ymm6, %ymm26, %ymm20
  vpsubd %ymm20, %ymm11, %ymm16
  vmovdqa64 %ymm16, 64(%r10)
  vpsubd %ymm19, %ymm28, %ymm15
  vmovdqa64 %ymm15, 96(%r10)
  addq $128, %r10
  decl %eax
  jne Lfastpq_dsa_commit_by32_avx512y_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512y_c60(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c59(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c61(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c63(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c62(%rip), %ymm3
  vmovq 2048(%r11), %xmm5
  movl $4, %eax
  vmovq %xmm5, %rcx
  .p2align 4
Lfastpq_dsa_commit_by32_avx512y_pack:
  vmovdqa64 1056(%r11), %ymm9
  vmovdqa64 1024(%r11), %ymm24
  vpackuswb %ymm9, %ymm24, %ymm21
  vmovdqa64 1120(%r11), %ymm15
  vpsubb %ymm21, %ymm0, %ymm7
  vpshufb %ymm1, %ymm7, %ymm9
  vmovdqa64 1088(%r11), %ymm26
  vpackuswb %ymm15, %ymm26, %ymm21
  vpsubb %ymm21, %ymm0, %ymm6
  addq $128, %r11
  vpmaddubsw %ymm2, %ymm9, %ymm23
  vpshufb %ymm1, %ymm6, %ymm15
  vpmaddubsw %ymm2, %ymm15, %ymm8
  vpackuswb %ymm8, %ymm23, %ymm10
  vpermd %ymm10, %ymm3, %ymm8
  vpshufb %ymm4, %ymm8, %ymm29
  vmovdqu64 %ymm29, (%rcx)
  addq $32, %rcx
  decl %eax
  jne Lfastpq_dsa_commit_by32_avx512y_pack
  retq
FASTP_END fastpq_dsa_commit_by32_avx512y

FASTP_TEXT fastpq_dsa_verify_by32_avx512y
/* (w1, a, z, further, c, scratch), with the length of the row in rax; gamma2 = 261888.
 * 2 m - 1 less the quotient by gamma2 is twice the high part, plus 1 if the low part is positive. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_by32_avx512y
  vmovdqu64 (%rdi), %ymm0
  addq 1024(%r8), %rcx
  vmovdqa64 %ymm0, 2048(%r9)
  movq %rdi, %r10
  movq %r9, %r11
  movq %rsi, %rdi
  movq %rdx, %rsi
  movq %r9, %rdx
  movq %rcx, %r9
  movq %rax, %rcx
  callq fastpq_dsa_row_avx512y
  vmovdqa64 Ldsa_avx512y_c52(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c54(%rip), %ymm2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_verify_by32_avx512y_entries:
  vmovdqa64 (%rdx), %ymm3
  vmovdqa64 32(%rdx), %ymm4
  vmovdqa64 64(%rdx), %ymm5
  vmovdqa64 96(%rdx), %ymm6
  vpsubd %ymm3, %ymm0, %ymm3
  vpsubd %ymm4, %ymm0, %ymm4
  vpsubd %ymm5, %ymm0, %ymm5
  vpsubd %ymm6, %ymm0, %ymm6
  vpaddd %ymm1, %ymm3, %ymm7
  vpaddd %ymm1, %ymm4, %ymm8
  vpaddd %ymm1, %ymm5, %ymm9
  vpaddd %ymm1, %ymm6, %ymm10
  vpminud %ymm7, %ymm3, %ymm3
  vpminud %ymm8, %ymm4, %ymm4
  addq $128, %rdx
  vpminud %ymm9, %ymm5, %ymm5
  vpminud %ymm10, %ymm6, %ymm6
  vpsrld $8, %ymm3, %ymm3
  vpsrld $8, %ymm4, %ymm4
  vpsrld $8, %ymm5, %ymm5
  vpsrld $8, %ymm6, %ymm6
  vpackusdw %ymm4, %ymm3, %ymm3
  vpackusdw %ymm6, %ymm5, %ymm4
  vpmulhuw %ymm2, %ymm3, %ymm3
  vpmulhuw %ymm2, %ymm4, %ymm4
  vpsrlw $9, %ymm3, %ymm3
  vpsrlw $9, %ymm4, %ymm4
  vmovdqa64 %ymm3, 1024(%r11)
  vmovdqa64 %ymm4, 1056(%r11)
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_verify_by32_avx512y_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512y_c64(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c65(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c66(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c18(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c59(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c61(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c62(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c63(%rip), %ymm7
  leaq 2048(%r11), %rax
  movl $4, %ecx
  .p2align 4
Lfastpq_dsa_verify_by32_avx512y_pack:
  vmovdqa64 1024(%r11), %ymm8
  vmovdqa64 1056(%r11), %ymm9
  vmovdqa64 1088(%r11), %ymm10
  vmovdqa64 1120(%r11), %ymm11
  vpbroadcastd (%rax), %ymm12
  vpbroadcastd 4(%rax), %ymm13
  vpackuswb %ymm9, %ymm8, %ymm8
  vpackuswb %ymm11, %ymm10, %ymm9
  vpsubusb %ymm8, %ymm0, %ymm8
  vpsubusb %ymm9, %ymm0, %ymm9
  vpandd %ymm3, %ymm8, %ymm10
  vpshufb %ymm1, %ymm12, %ymm11
  vpandd %ymm3, %ymm9, %ymm12
  vpsubb %ymm10, %ymm8, %ymm8
  vpaddb %ymm10, %ymm10, %ymm10
  vpshufb %ymm1, %ymm13, %ymm13
  vpsubb %ymm12, %ymm9, %ymm9
  vpaddb %ymm12, %ymm12, %ymm12
  vpsrlw $1, %ymm8, %ymm8
  vpsubb %ymm3, %ymm10, %ymm10
  vptestmb %ymm2, %ymm11, %k1
  addq $128, %r11
  vpsrlw $1, %ymm9, %ymm9
  vpsubb %ymm3, %ymm12, %ymm11
  vptestmb %ymm2, %ymm13, %k2
  vpaddb %ymm10, %ymm8, %ymm8{%k1}
  vpaddb %ymm11, %ymm9, %ymm9{%k2}
  addq $8, %rax
  vpandd %ymm4, %ymm8, %ymm8
  vpandd %ymm4, %ymm9, %ymm9
  vpmaddubsw %ymm5, %ymm8, %ymm8
  vpmaddubsw %ymm5, %ymm9, %ymm9
  vpackuswb %ymm9, %ymm8, %ymm8
  vpermd %ymm8, %ymm6, %ymm8
  vpshufb %ymm7, %ymm8, %ymm8
  vmovdqu64 %ymm8, (%r10)
  addq $32, %r10
  decl %ecx
  jne Lfastpq_dsa_verify_by32_avx512y_pack
  retq
FASTP_END fastpq_dsa_verify_by32_avx512y

FASTP_TEXT fastpq_dsa_commit_by88_avx512y
/* (w1, low, a, y, scratch), with the length of the row in rax; gamma2 = 95232. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_by88_avx512y
  movq %rsi, %r10
  movq %r8, %r11
  movq %rdi, 2048(%r8)
  movq %rdx, %r8
  movq %rcx, %r9
  movq %r11, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx512y
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c68(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c72(%rip), %ymm7
  vmovdqa64 Ldsa_avx512y_c69(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c71(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c70(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c53(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c67(%rip), %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_commit_by88_avx512y_entries:
  vmovdqa64 96(%rdx), %ymm26
  vmovdqa64 32(%rdx), %ymm24
  vpsubd %ymm24, %ymm0, %ymm19
  vmovdqa64 (%rdx), %ymm12
  vpaddd %ymm1, %ymm19, %ymm8
  vpminud %ymm8, %ymm19, %ymm30
  vmovdqa64 64(%rdx), %ymm16
  vpsubd %ymm12, %ymm0, %ymm23
  vpsubd %ymm26, %ymm0, %ymm11
  vpsubd %ymm16, %ymm0, %ymm27
  vpaddd %ymm1, %ymm11, %ymm13
  vpaddd %ymm1, %ymm23, %ymm16
  vpminud %ymm16, %ymm23, %ymm10
  vpaddd %ymm1, %ymm27, %ymm14
  vpslld $5, %ymm30, %ymm16
  vpsrld $11, %ymm10, %ymm25
  addq $128, %rdx
  vpternlogd $228, %ymm2, %ymm16, %ymm25
  vpmulhuw %ymm3, %ymm25, %ymm9
  vpminud %ymm14, %ymm27, %ymm21
  vpandd %ymm4, %ymm9, %ymm20
  vpminuw %ymm5, %ymm20, %ymm17
  vpmaddwd %ymm6, %ymm17, %ymm31
  vpmaddwd %ymm7, %ymm17, %ymm9
  vpminud %ymm13, %ymm11, %ymm15
  vpslld $5, %ymm15, %ymm13
  vpsrld $11, %ymm21, %ymm23
  vpternlogd $228, %ymm2, %ymm13, %ymm23
  vpmulhuw %ymm3, %ymm23, %ymm20
  vpandd %ymm4, %ymm20, %ymm12
  vpminuw %ymm5, %ymm12, %ymm14
  vpsrlw $6, %ymm14, %ymm22
  vmovdqa64 %ymm22, 1056(%r11)
  vpmaddwd %ymm7, %ymm14, %ymm12
  vpsrlw $6, %ymm17, %ymm25
  vmovdqa64 %ymm25, 1024(%r11)
  vpsubd %ymm12, %ymm15, %ymm28
  addq $64, %r11
  vpsubd %ymm9, %ymm30, %ymm11
  vmovdqa64 %ymm11, 32(%r10)
  vmovdqa64 %ymm28, 96(%r10)
  vpsubd %ymm31, %ymm10, %ymm10
  vmovdqa64 %ymm10, (%r10)
  vpmaddwd %ymm6, %ymm14, %ymm15
  vpsubd %ymm15, %ymm21, %ymm15
  vmovdqa64 %ymm15, 64(%r10)
  addq $128, %r10
  decl %eax
  jne Lfastpq_dsa_commit_by88_avx512y_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512y_c75(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c76(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c74(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c73(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c77(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c62(%rip), %ymm1
  vmovq 2048(%r11), %xmm6
  movl $4, %ecx
  vmovq %xmm6, %rax
  .p2align 4
Lfastpq_dsa_commit_by88_avx512y_pack:
  vmovdqa64 1056(%r11), %ymm21
  vmovdqa64 1120(%r11), %ymm11
  vmovdqa64 1024(%r11), %ymm7
  vpackuswb %ymm21, %ymm7, %ymm25
  vmovdqa64 1088(%r11), %ymm20
  addq $128, %r11
  vpsubb %ymm25, %ymm0, %ymm17
  vpermd %ymm17, %ymm1, %ymm23
  vpshufb %ymm2, %ymm23, %ymm15
  vpackuswb %ymm11, %ymm20, %ymm19
  vpmaddubsw %ymm3, %ymm15, %ymm15
  vpmaddwd %ymm4, %ymm15, %ymm25
  vpshufb %ymm5, %ymm25, %ymm20
  vpsubb %ymm19, %ymm0, %ymm30
  vpermd %ymm30, %ymm1, %ymm11
  vpshufb %ymm2, %ymm11, %ymm26
  vmovdqu64 %xmm20, (%rax)
  vextracti32x4 $1, %ymm20, 12(%rax)
  vpmaddubsw %ymm3, %ymm26, %ymm21
  vpmaddwd %ymm4, %ymm21, %ymm23
  vpshufb %ymm5, %ymm23, %ymm24
  vmovdqu64 %xmm24, 24(%rax)
  vextracti32x4 $1, %ymm24, 36(%rax)
  addq $48, %rax
  decl %ecx
  jne Lfastpq_dsa_commit_by88_avx512y_pack
  retq
FASTP_END fastpq_dsa_commit_by88_avx512y

FASTP_TEXT fastpq_dsa_verify_by88_avx512y
/* (w1, a, z, further, c, scratch), with the length of the row in rax; gamma2 = 95232.
 * 2 m - 1 less the quotient by gamma2 is twice the high part, plus 1 if the low part is positive. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_by88_avx512y
  vmovdqu64 (%rdi), %ymm0
  addq 1024(%r8), %rcx
  vmovdqa64 %ymm0, 2048(%r9)
  movq %rdi, %r10
  movq %r9, %r11
  movq %rsi, %rdi
  movq %rdx, %rsi
  movq %r9, %rdx
  movq %rcx, %r9
  movq %rax, %rcx
  callq fastpq_dsa_row_avx512y
  vmovdqa64 Ldsa_avx512y_c67(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c2(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c68(%rip), %ymm2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_verify_by88_avx512y_entries:
  vmovdqa64 (%rdx), %ymm3
  vmovdqa64 32(%rdx), %ymm4
  vmovdqa64 64(%rdx), %ymm5
  vmovdqa64 96(%rdx), %ymm6
  vpsubd %ymm3, %ymm0, %ymm3
  vpsubd %ymm4, %ymm0, %ymm4
  vpsubd %ymm5, %ymm0, %ymm5
  vpsubd %ymm6, %ymm0, %ymm6
  vpaddd %ymm1, %ymm3, %ymm7
  vpaddd %ymm1, %ymm4, %ymm8
  vpaddd %ymm1, %ymm5, %ymm9
  vpaddd %ymm1, %ymm6, %ymm10
  vpminud %ymm7, %ymm3, %ymm3
  vpminud %ymm8, %ymm4, %ymm4
  addq $128, %rdx
  vpminud %ymm9, %ymm5, %ymm5
  vpminud %ymm10, %ymm6, %ymm6
  vpsrld $10, %ymm3, %ymm3
  vpsrld $10, %ymm4, %ymm4
  vpsrld $10, %ymm5, %ymm5
  vpsrld $10, %ymm6, %ymm6
  vpackusdw %ymm4, %ymm3, %ymm3
  vpackusdw %ymm6, %ymm5, %ymm4
  vpmulhuw %ymm2, %ymm3, %ymm3
  vpmulhuw %ymm2, %ymm4, %ymm4
  vpsrlw $6, %ymm3, %ymm3
  vpsrlw $6, %ymm4, %ymm4
  vmovdqa64 %ymm3, 1024(%r11)
  vmovdqa64 %ymm4, 1056(%r11)
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_verify_by88_avx512y_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512y_c78(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c65(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c66(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c18(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c79(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c62(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c80(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c75(%rip), %ymm7
  vmovdqa64 Ldsa_avx512y_c76(%rip), %ymm8
  vmovdqa64 Ldsa_avx512y_c77(%rip), %ymm9
  leaq 2048(%r11), %rax
  movl $4, %ecx
  .p2align 4
Lfastpq_dsa_verify_by88_avx512y_pack:
  vmovdqa64 1024(%r11), %ymm10
  vmovdqa64 1056(%r11), %ymm11
  vmovdqa64 1088(%r11), %ymm12
  vmovdqa64 1120(%r11), %ymm13
  vpbroadcastd (%rax), %ymm14
  vpbroadcastd 4(%rax), %ymm15
  vpackuswb %ymm11, %ymm10, %ymm10
  vpackuswb %ymm13, %ymm12, %ymm11
  vpsubusb %ymm10, %ymm0, %ymm10
  vpsubusb %ymm11, %ymm0, %ymm11
  vpandd %ymm3, %ymm10, %ymm12
  vpshufb %ymm1, %ymm14, %ymm13
  vpandd %ymm3, %ymm11, %ymm14
  vpsubb %ymm12, %ymm10, %ymm10
  vpaddb %ymm12, %ymm12, %ymm12
  vpshufb %ymm1, %ymm15, %ymm15
  vpsubb %ymm14, %ymm11, %ymm11
  vpaddb %ymm14, %ymm14, %ymm14
  vpsrlw $1, %ymm10, %ymm10
  vpsubb %ymm3, %ymm12, %ymm12
  vptestmb %ymm2, %ymm13, %k1
  vpsrlw $1, %ymm11, %ymm11
  vpsubb %ymm3, %ymm14, %ymm13
  vptestmb %ymm2, %ymm15, %k2
  vpaddb %ymm12, %ymm10, %ymm10{%k1}
  vpaddb %ymm13, %ymm11, %ymm11{%k2}
  vpaddb %ymm4, %ymm10, %ymm12
  vpaddb %ymm4, %ymm11, %ymm13
  vpminub %ymm12, %ymm10, %ymm10
  vpminub %ymm13, %ymm11, %ymm11
  vpsubb %ymm4, %ymm10, %ymm12
  vpsubb %ymm4, %ymm11, %ymm13
  vpminub %ymm12, %ymm10, %ymm10
  vpminub %ymm13, %ymm11, %ymm11
  addq $128, %r11
  addq $8, %rax
  vpermd %ymm10, %ymm5, %ymm10
  vpermd %ymm11, %ymm5, %ymm11
  vpshufb %ymm6, %ymm10, %ymm10
  vpshufb %ymm6, %ymm11, %ymm11
  vpmaddubsw %ymm7, %ymm10, %ymm10
  vpmaddubsw %ymm7, %ymm11, %ymm11
  vpmaddwd %ymm8, %ymm10, %ymm10
  vpmaddwd %ymm8, %ymm11, %ymm11
  vpshufb %ymm9, %ymm10, %ymm10
  vpshufb %ymm9, %ymm11, %ymm11
  vmovdqu64 %xmm10, (%r10)
  vextracti32x4 $1, %ymm10, 12(%r10)
  vmovdqu64 %xmm11, 24(%r10)
  vextracti32x4 $1, %ymm11, 36(%r10)
  addq $48, %r10
  decl %ecx
  jne Lfastpq_dsa_verify_by88_avx512y_pack
  retq
FASTP_END fastpq_dsa_verify_by88_avx512y

FASTP_TEXT fastpq_dsa_verify_c44_avx512y
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c44_avx512y
  jmp fastpq_dsa_verify_c_avx512y
FASTP_END fastpq_dsa_verify_c44_avx512y

FASTP_TEXT fastpq_dsa_aim44_avx512y
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim44_avx512y
  jmp fastpq_dsa_aim_avx512y
FASTP_END fastpq_dsa_aim44_avx512y

FASTP_TEXT fastpq_dsa_hint_c44_avx512y
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c44_avx512y
  jmp fastpq_dsa_hint_c_avx512y
FASTP_END fastpq_dsa_hint_c44_avx512y

FASTP_TEXT fastpq_dsa_key_row44_avx512y
/* Continues in key_row, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row44_avx512y
  movl $4, %eax
  jmp fastpq_dsa_key_row_avx512y
FASTP_END fastpq_dsa_key_row44_avx512y

FASTP_TEXT fastpq_dsa_commit_row44_avx512y
/* Continues in commit_by88, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row44_avx512y
  movl $4, %eax
  jmp fastpq_dsa_commit_by88_avx512y
FASTP_END fastpq_dsa_commit_row44_avx512y

FASTP_TEXT fastpq_dsa_verify_row44_avx512y
/* Continues in verify_by88, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row44_avx512y
  movl $4, %eax
  jmp fastpq_dsa_verify_by88_avx512y
FASTP_END fastpq_dsa_verify_row44_avx512y

FASTP_TEXT fastpq_dsa_z_ntt44_avx512y
/* Continues in z_by17, with 130993 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt44_avx512y
  movl $130993, %eax
  jmp fastpq_dsa_z_by17_avx512y
FASTP_END fastpq_dsa_z_ntt44_avx512y

FASTP_TEXT fastpq_dsa_r0_44_avx512y
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_44_avx512y
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $12, %eax
  leaq Ldsa_avx512y_c81(%rip), %r8
  callq fastpq_dsa_product2_avx512y
  vmovdqa64 Ldsa_avx512y_c82(%rip), %ymm0
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_r0_44_avx512y_entries:
  vmovdqa64 (%rdi), %ymm2
  vpmovzxbd (%r11), %ymm28
  vpmovzxbd 24(%r11), %ymm17
  vpsubd %ymm28, %ymm2, %ymm6
  vmovdqa64 %ymm6, (%rdi)
  vmovdqa64 96(%rdi), %ymm14
  vpsubd %ymm17, %ymm14, %ymm18
  vmovdqa64 %ymm18, 96(%rdi)
  vpcmpud $1, %ymm0, %ymm6, %k2{%k2}
  vpmovzxbd 8(%r11), %ymm5
  vmovdqa64 32(%rdi), %ymm10
  vpmovzxbd 16(%r11), %ymm21
  vpsubd %ymm5, %ymm10, %ymm2
  addq $32, %r11
  vmovdqa64 %ymm2, 32(%rdi)
  vmovdqa64 64(%rdi), %ymm15
  vpsubd %ymm21, %ymm15, %ymm14
  vpcmpud $1, %ymm0, %ymm14, %k2{%k2}
  vmovdqa64 %ymm14, 64(%rdi)
  vpcmpud $1, %ymm0, %ymm2, %k3{%k1}
  vpcmpud $1, %ymm0, %ymm18, %k1{%k3}
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_r0_44_avx512y_entries
  kandw %k2, %k1, %k7
  knotb %k7, %k6
  kmovw %k6, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_44_avx512y

FASTP_TEXT fastpq_dsa_z_44_avx512y
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_44_avx512y
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $12, %eax
  leaq Ldsa_avx512y_c83(%rip), %r8
  callq fastpq_dsa_product2_avx512y
  vmovdqa64 Ldsa_avx512y_c92(%rip), %ymm9
  vmovdqa64 Ldsa_avx512y_c49(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c86(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c89(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c84(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c88(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c85(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c91(%rip), %ymm8
  vmovdqa64 Ldsa_avx512y_c87(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c90(%rip), %ymm7
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_z_44_avx512y_entries:
  vmovdqu64 11(%rsi), %ymm13
  vpmovzxbd 8(%r11), %ymm14
  vpshufb %ymm9, %ymm13, %ymm10
  vpsllvq %ymm1, %ymm10, %ymm11
  vmovdqu64 (%rsi), %xmm16
  vmovdqu64 29(%rsi), %ymm12
  vpandd %ymm2, %ymm11, %ymm15
  vinserti32x4 $1, 9(%rsi), %ymm16, %ymm23
  vpshufb %ymm0, %ymm23, %ymm24
  vmovdqu64 47(%rsi), %ymm23
  vpmovzxbd (%r11), %ymm26
  vpshufb %ymm9, %ymm23, %ymm27
  vpsllvq %ymm1, %ymm27, %ymm27
  vpmovzxbd 24(%r11), %ymm11
  vpsllvd %ymm3, %ymm14, %ymm19
  vpsubd %ymm19, %ymm15, %ymm15
  vpcmpud $1, %ymm4, %ymm15, %k6{%k1}
  vpmovzxbd 16(%r11), %ymm20
  addq $32, %r11
  vpaddd %ymm5, %ymm15, %ymm16
  vpsllvd %ymm3, %ymm26, %ymm14
  vpsrlvq %ymm6, %ymm16, %ymm29
  vpsllvq %ymm1, %ymm24, %ymm30
  vpandd %ymm2, %ymm30, %ymm17
  vpsubd %ymm14, %ymm17, %ymm14
  addq $72, %rsi
  vpaddd %ymm5, %ymm14, %ymm30
  vpsrlvq %ymm6, %ymm30, %ymm10
  vpshufb %ymm9, %ymm12, %ymm28
  vpsllvd %ymm3, %ymm11, %ymm15
  vpshufb %ymm7, %ymm10, %ymm23
  vpord %ymm23, %ymm10, %ymm23
  vpsllvq %ymm1, %ymm28, %ymm17
  vpcmpud $1, %ymm4, %ymm14, %k5{%k2}
  vpandd %ymm2, %ymm27, %ymm27
  vpsubd %ymm15, %ymm27, %ymm19
  vpshufb %ymm8, %ymm23, %ymm24
  vmovdqu64 %xmm24, (%rdi)
  vextracti32x4 $1, %ymm24, 9(%rdi)
  vpcmpud $1, %ymm4, %ymm19, %k1{%k6}
  vpshufb %ymm7, %ymm29, %ymm22
  vpord %ymm22, %ymm29, %ymm14
  vpshufb %ymm8, %ymm14, %ymm15
  vmovdqu64 %xmm15, 18(%rdi)
  vextracti32x4 $1, %ymm15, 27(%rdi)
  vpsllvd %ymm3, %ymm20, %ymm28
  vpandd %ymm2, %ymm17, %ymm26
  vpsubd %ymm28, %ymm26, %ymm27
  vpaddd %ymm5, %ymm27, %ymm17
  vpsrlvq %ymm6, %ymm17, %ymm26
  vpcmpud $1, %ymm4, %ymm27, %k2{%k5}
  vpaddd %ymm5, %ymm19, %ymm31
  vpsrlvq %ymm6, %ymm31, %ymm30
  vpshufb %ymm7, %ymm26, %ymm20
  vpord %ymm20, %ymm26, %ymm25
  vpshufb %ymm7, %ymm30, %ymm21
  vpshufb %ymm8, %ymm25, %ymm14
  vmovdqu64 %xmm14, 36(%rdi)
  vextracti32x4 $1, %ymm14, 45(%rdi)
  vpord %ymm21, %ymm30, %ymm23
  vpshufb %ymm8, %ymm23, %ymm12
  vmovdqu64 %xmm12, 54(%rdi)
  vextracti32x4 $1, %ymm12, 63(%rdi)
  addq $72, %rdi
  decl %eax
  jne Lfastpq_dsa_z_44_avx512y_entries
  kandw %k2, %k1, %k7
  knotb %k7, %k6
  kmovw %k6, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_44_avx512y

FASTP_TEXT fastpq_dsa_hint44_avx512y
/* (bits, low, w1, further, c, scratch): returns the number of hints, plus 1024 if c t0 reaches gamma2.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint44_avx512y
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $4, %r8d
  movl $5, %eax
  callq fastpq_dsa_tail_product_avx512y
  vmovdqa64 Ldsa_avx512y_c93(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c94(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c95(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c96(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c97(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c98(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c99(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c100(%rip), %ymm7
  leaq -1024(%r11), %rax
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  xorl %ecx, %ecx
  movl $8, %r8d
  .p2align 4
Lfastpq_dsa_hint44_avx512y_entries:
  vpermq $216, (%rsi), %ymm8
  vbroadcasti32x4 (%rdx), %ymm9
  vbroadcasti32x4 (%rdx), %ymm10
  vpermq $216, 32(%rsi), %ymm11
  vmovdqa64 (%rax), %ymm12
  vmovdqa64 32(%rax), %ymm13
  vpshufb %ymm1, %ymm9, %ymm9
  vpshufb %ymm6, %ymm10, %ymm10
  vptestmd %ymm2, %ymm9, %k3
  vpabsd %ymm12, %ymm9
  vmovdqa64 64(%rax), %ymm14
  vptestmd %ymm2, %ymm10, %k4
  vpabsd %ymm13, %ymm10
  vpcmpd $1, %ymm0, %ymm9, %k2{%k2}
  vpaddd %ymm8, %ymm12, %ymm8
  vpermq $216, 64(%rsi), %ymm9
  vbroadcasti32x4 2(%rdx), %ymm12
  vpaddd %ymm11, %ymm13, %ymm11
  vpcmpd $1, %ymm3, %ymm8, %k5
  vpaddd %ymm4, %ymm8, %ymm8{%k3}
  vpcmpd $1, %ymm3, %ymm11, %k3
  vpaddd %ymm4, %ymm11, %ymm11{%k4}
  vpcmpd $6, %ymm5, %ymm8, %k4
  vpcmpd $6, %ymm5, %ymm11, %k6
  vpabsd %ymm14, %ymm8
  vpcmpd $1, %ymm0, %ymm10, %k1{%k1}
  vpshufb %ymm7, %ymm12, %ymm10
  korw %k4, %k5, %k5
  vbroadcasti32x4 8(%rdx), %ymm11
  vmovdqa64 96(%rax), %ymm12
  vpermq $216, 96(%rsi), %ymm13
  vptestmd %ymm2, %ymm10, %k4
  korw %k6, %k3, %k3
  kunpckbw %k5, %k3, %k5
  vpcmpd $1, %ymm0, %ymm8, %k2{%k2}
  vpaddd %ymm9, %ymm14, %ymm8
  vpcmpd $1, %ymm3, %ymm8, %k3
  vpaddd %ymm4, %ymm8, %ymm8{%k4}
  addq $128, %rsi
  addq $128, %rax
  vpcmpd $6, %ymm5, %ymm8, %k4
  addq $24, %rdx
  vpshufb %ymm7, %ymm11, %ymm8
  vpabsd %ymm12, %ymm9
  vptestmd %ymm2, %ymm8, %k6
  vpcmpd $1, %ymm0, %ymm9, %k1{%k1}
  korw %k4, %k3, %k3
  vpaddd %ymm13, %ymm12, %ymm8
  vpcmpd $1, %ymm3, %ymm8, %k4
  vpaddd %ymm4, %ymm8, %ymm8{%k6}
  vpcmpd $6, %ymm5, %ymm8, %k6
  korw %k6, %k4, %k4
  kunpckbw %k3, %k4, %k3
  kunpckwd %k5, %k3, %k5
  kmovq %k5, %r9
  popcntq %r9, %r10
  movl %r9d, (%rdi)
  addq $4, %rdi
  addq %r10, %rcx
  decl %r8d
  jne Lfastpq_dsa_hint44_avx512y_entries
  kandw %k2, %k1, %k1
  knotb %k1, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  shll $10, %eax
  addq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint44_avx512y

FASTP_TEXT fastpq_dsa_verify_c65_avx512y
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c65_avx512y
  jmp fastpq_dsa_verify_c_avx512y
FASTP_END fastpq_dsa_verify_c65_avx512y

FASTP_TEXT fastpq_dsa_aim65_avx512y
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim65_avx512y
  jmp fastpq_dsa_aim_avx512y
FASTP_END fastpq_dsa_aim65_avx512y

FASTP_TEXT fastpq_dsa_hint_c65_avx512y
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c65_avx512y
  jmp fastpq_dsa_hint_c_avx512y
FASTP_END fastpq_dsa_hint_c65_avx512y

FASTP_TEXT fastpq_dsa_key_row65_avx512y
/* Continues in key_row, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row65_avx512y
  movl $5, %eax
  jmp fastpq_dsa_key_row_avx512y
FASTP_END fastpq_dsa_key_row65_avx512y

FASTP_TEXT fastpq_dsa_commit_row65_avx512y
/* Continues in commit_by32, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row65_avx512y
  movl $5, %eax
  jmp fastpq_dsa_commit_by32_avx512y
FASTP_END fastpq_dsa_commit_row65_avx512y

FASTP_TEXT fastpq_dsa_verify_row65_avx512y
/* Continues in verify_by32, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row65_avx512y
  movl $5, %eax
  jmp fastpq_dsa_verify_by32_avx512y
FASTP_END fastpq_dsa_verify_row65_avx512y

FASTP_TEXT fastpq_dsa_z_ntt65_avx512y
/* Continues in z_by19, with 524091 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt65_avx512y
  movl $524091, %eax
  jmp fastpq_dsa_z_by19_avx512y
FASTP_END fastpq_dsa_z_ntt65_avx512y

FASTP_TEXT fastpq_dsa_r0_65_avx512y
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_65_avx512y
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $15, %eax
  leaq Ldsa_avx512y_c81(%rip), %r8
  callq fastpq_dsa_product4_avx512y
  vmovdqa64 Ldsa_avx512y_c101(%rip), %ymm0
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_r0_65_avx512y_entries:
  vpmovzxwd (%r11), %ymm1
  vmovdqa64 (%rdi), %ymm2
  vmovdqa64 32(%rdi), %ymm3
  vpmovzxwd 16(%r11), %ymm4
  vmovdqa64 64(%rdi), %ymm5
  vmovdqa64 96(%rdi), %ymm6
  vpmovzxwd 32(%r11), %ymm7
  vpmovzxwd 48(%r11), %ymm8
  addq $64, %r11
  vpsubd %ymm1, %ymm2, %ymm1
  vpsubd %ymm4, %ymm3, %ymm2
  vpcmpud $1, %ymm0, %ymm1, %k2{%k2}
  vmovdqa64 %ymm1, (%rdi)
  vpcmpud $1, %ymm0, %ymm2, %k1{%k1}
  vpsubd %ymm7, %ymm5, %ymm1
  vmovdqa64 %ymm2, 32(%rdi)
  vpsubd %ymm8, %ymm6, %ymm2
  vmovdqa64 %ymm1, 64(%rdi)
  vpcmpud $1, %ymm0, %ymm1, %k2{%k2}
  vmovdqa64 %ymm2, 96(%rdi)
  addq $128, %rdi
  vpcmpud $1, %ymm0, %ymm2, %k1{%k1}
  decl %eax
  jne Lfastpq_dsa_r0_65_avx512y_entries
  kandw %k2, %k1, %k7
  knotb %k7, %k6
  kmovw %k6, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_65_avx512y

FASTP_TEXT fastpq_dsa_z_65_avx512y
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_65_avx512y
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $15, %eax
  leaq Ldsa_avx512y_c102(%rip), %r8
  callq fastpq_dsa_product4_avx512y
  vmovdqa64 Ldsa_avx512y_c106(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c46(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c105(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c45(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c104(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c103(%rip), %ymm0
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_z_65_avx512y_entries:
  vpmovzxwd (%r11), %ymm29
  vmovdqu64 54(%rsi), %ymm25
  vmovdqu64 (%rsi), %xmm8
  vinserti32x4 $1, 10(%rsi), %ymm8, %ymm15
  vpshufb %ymm0, %ymm15, %ymm11
  vpmovzxwd 16(%r11), %ymm27
  vpsllvd %ymm1, %ymm27, %ymm23
  vmovdqu64 14(%rsi), %ymm18
  vpshufb %ymm5, %ymm18, %ymm6
  vpsllq $4, %ymm6, %ymm8
  vpmovzxwd 32(%r11), %ymm16
  vpsllvd %ymm1, %ymm16, %ymm18
  vpsllvd %ymm1, %ymm29, %ymm12
  vpshufb %ymm5, %ymm25, %ymm22
  vmovdqu64 34(%rsi), %ymm31
  addq $80, %rsi
  vpshufb %ymm5, %ymm31, %ymm26
  vpsllq $4, %ymm11, %ymm13
  vpsubd %ymm23, %ymm8, %ymm15
  vpsubd %ymm12, %ymm13, %ymm12
  vpaddd %ymm3, %ymm12, %ymm13
  vpsrlq $4, %ymm13, %ymm23
  vpshufb %ymm4, %ymm23, %ymm14
  vpaddd %ymm3, %ymm15, %ymm11
  vpsrlq $4, %ymm11, %ymm11
  vpsllq $4, %ymm26, %ymm16
  vpmovzxwd 48(%r11), %ymm19
  vmovdqu64 %xmm14, (%rdi)
  vextracti32x4 $1, %ymm14, 10(%rdi)
  vpcmpud $1, %ymm2, %ymm12, %k3{%k2}
  vpshufb %ymm4, %ymm11, %ymm30
  vpsubd %ymm18, %ymm16, %ymm26
  vmovdqu64 %xmm30, 20(%rdi)
  vextracti32x4 $1, %ymm30, 30(%rdi)
  vpcmpud $1, %ymm2, %ymm26, %k2{%k3}
  vpsllq $4, %ymm22, %ymm21
  vpsllvd %ymm1, %ymm19, %ymm18
  vpsubd %ymm18, %ymm21, %ymm29
  vpaddd %ymm3, %ymm26, %ymm6
  vpsrlq $4, %ymm6, %ymm10
  vpshufb %ymm4, %ymm10, %ymm31
  vpaddd %ymm3, %ymm29, %ymm19
  vpsrlq $4, %ymm19, %ymm12
  vmovdqu64 %xmm31, 40(%rdi)
  addq $64, %r11
  vpshufb %ymm4, %ymm12, %ymm18
  vextracti32x4 $1, %ymm31, 50(%rdi)
  vmovdqu64 %xmm18, 60(%rdi)
  vpcmpud $1, %ymm2, %ymm15, %k1{%k1}
  vextracti32x4 $1, %ymm18, 70(%rdi)
  addq $80, %rdi
  vpcmpud $1, %ymm2, %ymm29, %k1{%k1}
  decl %eax
  jne Lfastpq_dsa_z_65_avx512y_entries
  kandw %k2, %k1, %k7
  knotb %k7, %k6
  kmovw %k6, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_65_avx512y

FASTP_TEXT fastpq_dsa_hint65_avx512y
/* (bits, low, w1, further, c, scratch): returns the number of hints.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint65_avx512y
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $7, %r8d
  movl $6, %eax
  callq fastpq_dsa_tail_product_avx512y
  vmovdqa64 Ldsa_avx512y_c111(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c110(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c112(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c109(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c107(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c108(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c113(%rip), %ymm7
  vmovdqa64 Ldsa_avx512y_c97(%rip), %ymm3
  leaq -1024(%r11), %rax
  xorl %ecx, %ecx
  movl $8, %r8d
  .p2align 4
Lfastpq_dsa_hint65_avx512y_entries:
  vbroadcasti32x4 (%rdx), %ymm23
  vpermq $216, 32(%rsi), %ymm18
  vpermq $216, 96(%rsi), %ymm30
  vbroadcasti32x4 (%rdx), %ymm21
  vpermq $216, (%rsi), %ymm17
  vpermq $216, 64(%rsi), %ymm25
  vmovdqa64 32(%rax), %ymm12
  vpaddd %ymm18, %ymm12, %ymm29
  vbroadcasti32x4 (%rdx), %ymm13
  vpshufb %ymm7, %ymm23, %ymm14
  vmovdqa64 64(%rax), %ymm10
  vpaddd %ymm25, %ymm10, %ymm23
  vmovdqa64 96(%rax), %ymm9
  vbroadcasti32x4 (%rdx), %ymm31
  vpaddd %ymm30, %ymm9, %ymm16
  vpcmpd $1, %ymm2, %ymm16, %k5
  addq $128, %rsi
  vpshufb %ymm6, %ymm21, %ymm24
  vptestmd %ymm1, %ymm14, %k3
  vmovdqa64 (%rax), %ymm20
  addq $128, %rax
  vpaddd %ymm17, %ymm20, %ymm22
  vpshufb %ymm5, %ymm31, %ymm9
  vptestmd %ymm1, %ymm9, %k2
  vpcmpd $1, %ymm2, %ymm29, %k6
  addq $16, %rdx
  vpaddd %ymm3, %ymm29, %ymm29{%k2}
  vpaddd %ymm3, %ymm16, %ymm16{%k3}
  vpcmpd $6, %ymm4, %ymm16, %k4
  korw %k4, %k5, %k2
  vptestmd %ymm1, %ymm24, %k7
  vpshufb %ymm0, %ymm13, %ymm20
  vptestmd %ymm1, %ymm20, %k3
  vpcmpd $1, %ymm2, %ymm23, %k1
  vpaddd %ymm3, %ymm23, %ymm23{%k7}
  vpcmpd $6, %ymm4, %ymm23, %k4
  vpcmpd $1, %ymm2, %ymm22, %k7
  vpaddd %ymm3, %ymm22, %ymm22{%k3}
  korw %k4, %k1, %k1
  vpcmpd $6, %ymm4, %ymm29, %k5
  korw %k5, %k6, %k6
  vpcmpd $6, %ymm4, %ymm22, %k4
  korw %k4, %k7, %k4
  kunpckbw %k4, %k6, %k7
  kunpckbw %k1, %k2, %k1
  kunpckwd %k7, %k1, %k1
  kmovq %k1, %r10
  movl %r10d, (%rdi)
  popcntq %r10, %r11
  addq $4, %rdi
  addq %r11, %rcx
  decl %r8d
  jne Lfastpq_dsa_hint65_avx512y_entries
  movq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint65_avx512y

FASTP_TEXT fastpq_dsa_verify_c87_avx512y
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c87_avx512y
  jmp fastpq_dsa_verify_c_avx512y
FASTP_END fastpq_dsa_verify_c87_avx512y

FASTP_TEXT fastpq_dsa_aim87_avx512y
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim87_avx512y
  jmp fastpq_dsa_aim_avx512y
FASTP_END fastpq_dsa_aim87_avx512y

FASTP_TEXT fastpq_dsa_hint_c87_avx512y
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c87_avx512y
  jmp fastpq_dsa_hint_c_avx512y
FASTP_END fastpq_dsa_hint_c87_avx512y

FASTP_TEXT fastpq_dsa_key_row87_avx512y
/* Continues in key_row, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row87_avx512y
  movl $7, %eax
  jmp fastpq_dsa_key_row_avx512y
FASTP_END fastpq_dsa_key_row87_avx512y

FASTP_TEXT fastpq_dsa_commit_row87_avx512y
/* Continues in commit_by32, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row87_avx512y
  movl $7, %eax
  jmp fastpq_dsa_commit_by32_avx512y
FASTP_END fastpq_dsa_commit_row87_avx512y

FASTP_TEXT fastpq_dsa_verify_row87_avx512y
/* Continues in verify_by32, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row87_avx512y
  movl $7, %eax
  jmp fastpq_dsa_verify_by32_avx512y
FASTP_END fastpq_dsa_verify_row87_avx512y

FASTP_TEXT fastpq_dsa_z_ntt87_avx512y
/* Continues in z_by19, with 524167 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt87_avx512y
  movl $524167, %eax
  jmp fastpq_dsa_z_by19_avx512y
FASTP_END fastpq_dsa_z_ntt87_avx512y

FASTP_TEXT fastpq_dsa_r0_87_avx512y
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_87_avx512y
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $19, %eax
  leaq Ldsa_avx512y_c81(%rip), %r8
  callq fastpq_dsa_product2_avx512y
  vmovdqa64 Ldsa_avx512y_c114(%rip), %ymm0
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_r0_87_avx512y_entries:
  vmovdqa64 (%rdi), %ymm2
  vpmovzxbd (%r11), %ymm28
  vpmovzxbd 24(%r11), %ymm17
  vpsubd %ymm28, %ymm2, %ymm6
  vmovdqa64 %ymm6, (%rdi)
  vmovdqa64 96(%rdi), %ymm14
  vpsubd %ymm17, %ymm14, %ymm18
  vmovdqa64 %ymm18, 96(%rdi)
  vpcmpud $1, %ymm0, %ymm6, %k2{%k2}
  vpmovzxbd 8(%r11), %ymm5
  vmovdqa64 32(%rdi), %ymm10
  vpmovzxbd 16(%r11), %ymm21
  vpsubd %ymm5, %ymm10, %ymm2
  addq $32, %r11
  vmovdqa64 %ymm2, 32(%rdi)
  vmovdqa64 64(%rdi), %ymm15
  vpsubd %ymm21, %ymm15, %ymm14
  vpcmpud $1, %ymm0, %ymm14, %k2{%k2}
  vmovdqa64 %ymm14, 64(%rdi)
  vpcmpud $1, %ymm0, %ymm2, %k3{%k1}
  vpcmpud $1, %ymm0, %ymm18, %k1{%k3}
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_r0_87_avx512y_entries
  kandw %k2, %k1, %k7
  knotb %k7, %k6
  kmovw %k6, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_87_avx512y

FASTP_TEXT fastpq_dsa_z_87_avx512y
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_87_avx512y
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $19, %eax
  leaq Ldsa_avx512y_c115(%rip), %r8
  callq fastpq_dsa_product2_avx512y
  vmovdqa64 Ldsa_avx512y_c103(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c46(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c45(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c117(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c106(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c116(%rip), %ymm2
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_z_87_avx512y_entries:
  vpmovzxbd 8(%r11), %ymm25
  vmovdqu64 (%rsi), %xmm20
  vmovdqu64 14(%rsi), %ymm29
  vpsllvd %ymm1, %ymm25, %ymm19
  vmovdqu64 34(%rsi), %ymm15
  vpmovzxbd (%r11), %ymm13
  vpshufb %ymm5, %ymm29, %ymm31
  vmovdqu64 54(%rsi), %ymm30
  vpsllq $4, %ymm31, %ymm21
  vinserti32x4 $1, 10(%rsi), %ymm20, %ymm14
  vpshufb %ymm5, %ymm30, %ymm9
  addq $80, %rsi
  vpsubd %ymm19, %ymm21, %ymm12
  vpaddd %ymm3, %ymm12, %ymm16
  vpshufb %ymm0, %ymm14, %ymm22
  vpsrlq $4, %ymm16, %ymm10
  vpsllq $4, %ymm22, %ymm22
  vpsllvd %ymm1, %ymm13, %ymm11
  vpsubd %ymm11, %ymm22, %ymm28
  vpsllq $4, %ymm9, %ymm14
  vpcmpud $1, %ymm2, %ymm28, %k4{%k2}
  vpaddd %ymm3, %ymm28, %ymm19
  vpcmpud $1, %ymm2, %ymm12, %k1{%k1}
  vpsrlq $4, %ymm19, %ymm30
  vpshufb %ymm4, %ymm30, %ymm19
  vmovdqu64 %xmm19, (%rdi)
  vpmovzxbd 24(%r11), %ymm13
  vpsllvd %ymm1, %ymm13, %ymm17
  vpmovzxbd 16(%r11), %ymm6
  vextracti32x4 $1, %ymm19, 10(%rdi)
  addq $32, %r11
  vpsubd %ymm17, %ymm14, %ymm8
  vpcmpud $1, %ymm2, %ymm8, %k1{%k1}
  vpshufb %ymm5, %ymm15, %ymm26
  vpaddd %ymm3, %ymm8, %ymm13
  vpsllvd %ymm1, %ymm6, %ymm27
  vpsllq $4, %ymm26, %ymm26
  vpsubd %ymm27, %ymm26, %ymm23
  vpaddd %ymm3, %ymm23, %ymm14
  vpshufb %ymm4, %ymm10, %ymm6
  vmovdqu64 %xmm6, 20(%rdi)
  vpsrlq $4, %ymm14, %ymm7
  vextracti32x4 $1, %ymm6, 30(%rdi)
  vpshufb %ymm4, %ymm7, %ymm22
  vmovdqu64 %xmm22, 40(%rdi)
  vextracti32x4 $1, %ymm22, 50(%rdi)
  vpcmpud $1, %ymm2, %ymm23, %k2{%k4}
  vpsrlq $4, %ymm13, %ymm21
  vpshufb %ymm4, %ymm21, %ymm27
  vmovdqu64 %xmm27, 60(%rdi)
  vextracti32x4 $1, %ymm27, 70(%rdi)
  addq $80, %rdi
  decl %eax
  jne Lfastpq_dsa_z_87_avx512y_entries
  kandw %k2, %k1, %k7
  knotb %k7, %k6
  kmovw %k6, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_87_avx512y

FASTP_TEXT fastpq_dsa_hint87_avx512y
/* (bits, low, w1, further, c, scratch): returns the number of hints.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint87_avx512y
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $4, %r8d
  movl $8, %eax
  callq fastpq_dsa_tail_product_avx512y
  vmovdqa64 Ldsa_avx512y_c107(%rip), %ymm0
  vmovdqa64 Ldsa_avx512y_c108(%rip), %ymm1
  vmovdqa64 Ldsa_avx512y_c118(%rip), %ymm2
  vmovdqa64 Ldsa_avx512y_c97(%rip), %ymm3
  vmovdqa64 Ldsa_avx512y_c119(%rip), %ymm4
  vmovdqa64 Ldsa_avx512y_c111(%rip), %ymm5
  vmovdqa64 Ldsa_avx512y_c112(%rip), %ymm6
  vmovdqa64 Ldsa_avx512y_c113(%rip), %ymm7
  leaq -1024(%r11), %rax
  xorl %ecx, %ecx
  movl $8, %r8d
  .p2align 4
Lfastpq_dsa_hint87_avx512y_entries:
  vbroadcasti32x4 (%rdx), %ymm23
  vpermq $216, 32(%rsi), %ymm18
  vpermq $216, 96(%rsi), %ymm30
  vbroadcasti32x4 (%rdx), %ymm21
  vpermq $216, (%rsi), %ymm17
  vpermq $216, 64(%rsi), %ymm25
  vmovdqa64 32(%rax), %ymm12
  vpaddd %ymm18, %ymm12, %ymm29
  vbroadcasti32x4 (%rdx), %ymm13
  vpshufb %ymm7, %ymm23, %ymm14
  vmovdqa64 64(%rax), %ymm10
  vpaddd %ymm25, %ymm10, %ymm23
  vmovdqa64 96(%rax), %ymm9
  vbroadcasti32x4 (%rdx), %ymm31
  vpaddd %ymm30, %ymm9, %ymm16
  vpcmpd $1, %ymm2, %ymm16, %k5
  addq $128, %rsi
  vpshufb %ymm6, %ymm21, %ymm24
  vptestmd %ymm1, %ymm14, %k3
  vmovdqa64 (%rax), %ymm20
  addq $128, %rax
  vpaddd %ymm17, %ymm20, %ymm22
  vpshufb %ymm5, %ymm31, %ymm9
  vptestmd %ymm1, %ymm9, %k2
  vpcmpd $1, %ymm2, %ymm29, %k6
  addq $16, %rdx
  vpaddd %ymm3, %ymm29, %ymm29{%k2}
  vpaddd %ymm3, %ymm16, %ymm16{%k3}
  vpcmpd $6, %ymm4, %ymm16, %k4
  korw %k4, %k5, %k2
  vptestmd %ymm1, %ymm24, %k7
  vpshufb %ymm0, %ymm13, %ymm20
  vptestmd %ymm1, %ymm20, %k3
  vpcmpd $1, %ymm2, %ymm23, %k1
  vpaddd %ymm3, %ymm23, %ymm23{%k7}
  vpcmpd $6, %ymm4, %ymm23, %k4
  vpcmpd $1, %ymm2, %ymm22, %k7
  vpaddd %ymm3, %ymm22, %ymm22{%k3}
  korw %k4, %k1, %k1
  vpcmpd $6, %ymm4, %ymm29, %k5
  korw %k5, %k6, %k6
  vpcmpd $6, %ymm4, %ymm22, %k4
  korw %k4, %k7, %k4
  kunpckbw %k4, %k6, %k7
  kunpckbw %k1, %k2, %k1
  kunpckwd %k7, %k1, %k1
  kmovq %k1, %r10
  movl %r10d, (%rdi)
  popcntq %r10, %r11
  addq $4, %rdi
  addq %r11, %rcx
  decl %r8d
  jne Lfastpq_dsa_hint87_avx512y_entries
  movq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint87_avx512y

FASTP_RODATA dsa_avx512y
  .p2align 6, 0
Ldsa_avx512y_c0:
  .byte 0x0, 0x1, 0x2, 0x80, 0x3, 0x4, 0x5, 0x80, 0x6, 0x7, 0x8, 0x80, 0x9, 0xa, 0xb, 0x80, 0x0, 0x1, 0x2, 0x80, 0x3, 0x4, 0x5, 0x80, 0x6, 0x7, 0x8, 0x80, 0x9, 0xa, 0xb, 0x80
  .p2align 6, 0
Ldsa_avx512y_c1:
  .long 0x7fffff, 0x7fffff, 0x7fffff, 0x7fffff, 0x7fffff, 0x7fffff, 0x7fffff, 0x7fffff
  .p2align 6, 0
Ldsa_avx512y_c2:
  .long 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001
  .p2align 6, 0
Ldsa_avx512y_c3:
  .byte 0x4, 0x5, 0x6, 0x80, 0x7, 0x8, 0x9, 0x80, 0xa, 0xb, 0xc, 0x80, 0xd, 0xe, 0xf, 0x80, 0x0, 0x1, 0x2, 0x80, 0x3, 0x4, 0x5, 0x80, 0x6, 0x7, 0x8, 0x80, 0x9, 0xa, 0xb, 0x80
  .p2align 6, 0
Ldsa_avx512y_c4:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx512y_c5:
  .byte 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512y_c6:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .p2align 6, 0
Ldsa_avx512y_c7:
  .short 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000
  .p2align 6, 0
Ldsa_avx512y_c8:
  .short 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100
  .p2align 6, 0
Ldsa_avx512y_c9:
  .byte 0x80, 0x0, 0x80, 0x0, 0x0, 0x1, 0x80, 0x1, 0x80, 0x1, 0x1, 0x2, 0x80, 0x2, 0x80, 0x2, 0x80, 0x3, 0x80, 0x3, 0x3, 0x4, 0x80, 0x4, 0x80, 0x4, 0x4, 0x5, 0x80, 0x5, 0x80, 0x5
  .p2align 6, 0
Ldsa_avx512y_c10:
  .short 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1, 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1
  .p2align 6, 0
Ldsa_avx512y_c11:
  .byte 0x80, 0x6, 0x80, 0x6, 0x6, 0x7, 0x80, 0x7, 0x80, 0x7, 0x7, 0x8, 0x80, 0x8, 0x80, 0x8, 0x80, 0x9, 0x80, 0x9, 0x9, 0xa, 0x80, 0xa, 0x80, 0xa, 0xa, 0xb, 0x80, 0xb, 0x80, 0xb
  .p2align 6, 0
Ldsa_avx512y_c12:
  .byte 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4
  .p2align 6, 0
Ldsa_avx512y_c13:
  .byte 0x80, 0xa, 0x80, 0xa, 0xa, 0xb, 0x80, 0xb, 0x80, 0xb, 0xb, 0xc, 0x80, 0xc, 0x80, 0xc, 0x80, 0xd, 0x80, 0xd, 0xd, 0xe, 0x80, 0xe, 0x80, 0xe, 0xe, 0xf, 0x80, 0xf, 0x80, 0xf
  .p2align 6, 0
Ldsa_avx512y_c14:
  .short 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0
  .p2align 6, 0
Ldsa_avx512y_c15:
  .byte 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0
  .p2align 6, 0
Ldsa_avx512y_c16:
  .byte 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf
  .p2align 6, 0
Ldsa_avx512y_c17:
  .byte 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8
  .p2align 6, 0
Ldsa_avx512y_c18:
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx512y_c19:
  .quad 0x5555
  .p2align 6, 0
Ldsa_avx512y_forward:
  .long 0x9e33e1bc, 0xffcf262a, 0xa7e8dee8, 0xffd3ff72, 0xed9ec1d5, 0xfff6d1ad, 0x6c36b6d5, 0x360dd5, 0x51efdb53, 0x28edb0, 0x41100b81, 0x207fe4, 0x990b69a8, 0xffcc9293, 0x83e25f90, 0xffc200b3
  .long 0x515bfa5c, 0x28a3d2, 0xccd84878, 0xffe67289, 0x94566270, 0xffca38a6, 0xf2bd1560, 0xfff96033, 0x14ab0698, 0xa52ee, 0xd730cc85, 0xffeb9d80, 0x0, 0x0, 0x0, 0x0
  .long 0x6e09d599, 0x36f72a, 0x613a89e0, 0x30911e, 0x6e09d599, 0x36f72a, 0x613a89e0, 0x30911e, 0x53b76b33, 0x29d13f, 0x9271813b, 0xffc94672, 0x53b76b33, 0x29d13f, 0x9271813b, 0xffc94672
  .long 0xa0f8fafd, 0xffd0885e, 0x40314fd4, 0x2010a2, 0xa0f8fafd, 0xffd0885e, 0x40314fd4, 0x2010a2, 0x712c382c, 0x3887f7, 0x236e6151, 0x11b2c3, 0x712c382c, 0x3887f7, 0x236e6151, 0x11b2c3
  .long 0xc0a4a7b, 0x603a4, 0x1c5ef184, 0xe2bed, 0xc0a4a7b, 0x603a4, 0x1c5ef184, 0xe2bed, 0x2176b56a, 0x10b72c, 0x94e3a1bf, 0xffca7f34, 0x2176b56a, 0x10b72c, 0x94e3a1bf, 0xffca7f34
  .long 0x3f49fc00, 0x1f9d15, 0x853af5b3, 0xffc2acd3, 0x3f49fc00, 0x1f9d15, 0x853af5b3, 0xffc2acd3, 0x6308a964, 0x3177f4, 0x41dc9aa3, 0x20e612, 0x6308a964, 0x3177f4, 0x41dc9aa3, 0x20e612
  .long 0x5ddf591b, 0x2ee3f1, 0xaf7e3e31, 0xffd7c92f, 0x2707337f, 0x137eb9, 0x75ab47e7, 0x3ac6ef, 0x7fca89a3, 0x3fd54c, 0xa0a5ea39, 0xffd05ee0, 0x9d8d3612, 0xffced2e9, 0xf7a0d045, 0xfffbd174
  .long 0x4ca4908b, 0x2648b4, 0x3b300f8e, 0x1d90a2, 0x3df4288e, 0x1ef256, 0x8b70830a, 0xffc5c6d3, 0x55e0ad80, 0x2ae59b, 0xde1b6f20, 0xffef11f4, 0xa4da6d52, 0xffd2789b, 0x7f04d036, 0x3f7288
  .long 0x2eadaf0e, 0x175102, 0x231839c8, 0x1187ba, 0xebe617b, 0x75d59, 0xa582b161, 0xffd2cca8, 0xeeb8e85d, 0xfff75e9d, 0x4b38a593, 0x2592ec, 0x52efbb5, 0x296d8, 0x9a24abf7, 0xffcd1f11
  .long 0x80b9fd7e, 0xffc06ce7, 0x3cb8f9c5, 0x1e54e6, 0x95705eed, 0xffcac581, 0x9e551609, 0xffcf36c0, 0x350a3423, 0x1a7e79, 0x9cb75a9d, 0xffce6816, 0x730ea2c, 0x3978f, 0x6389939e, 0x31b859
  .long 0xdb56d, 0x5144c08e, 0xc4e0c0a6, 0xc99e6205, 0xaec2272c, 0xfe317461, 0xd386be08, 0x54b21bde, 0x6d9, 0x289838, 0xffe277c4, 0xffe4d5fd, 0xffd76b3b, 0xffff18f4, 0xffe9c8ee, 0x2a4e78
  .long 0x241d4d0b, 0x8721b760, 0x2a9fa79, 0xb9d9dd04, 0x1374db10, 0x9ba784aa, 0x86dec4a3, 0x8e74fa22, 0x120a23, 0xffc39ff7, 0x154a8, 0xffdcf5b3, 0x9b7ff, 0xffcde04d, 0xffc37e86, 0xffc748ae
  .long 0xff2681a2, 0xc388107d, 0x192061e6, 0x30c75d76, 0x1ed55f1a, 0x872028fc, 0xb50840a6, 0x8d287904, 0xffff935c, 0xffe1cb97, 0xc8d0d, 0x185d96, 0xf66d5, 0xffc39f30, 0xffda8d7f, 0xffc6a297
  .long 0xcc85dfdf, 0x9386a683, 0x97d0e50a, 0x136d432a, 0x51d07f7c, 0xf8597a6e, 0x8cde507a, 0xb4fe9e3e, 0xffe6495f, 0xffc9d0e2, 0xffcbf578, 0x9b434, 0x28de06, 0xfffc2db2, 0xffc67d8c, 0xffda88af
  .long 0x8157a6e7, 0x48eead19, 0xc9da1ef4, 0x91ab9fc5, 0x42fd12bf, 0xf7cca339, 0xcb3defe5, 0x9ed866dc, 0xffc0bba8, 0x246e39, 0xffe4f3d4, 0xffc8e39a, 0x21762a, 0xfffbe758, 0xffe5a590, 0xffcf7858
  .long 0x7278011b, 0x619e9ee4, 0x4623ce67, 0x50bc767c, 0x25e045c6, 0x264fefaf, 0x8abe928f, 0xff9ee5ba, 0x392db2, 0x30c31c, 0x230923, 0x285424, 0x12eb67, 0x13232e, 0xffc56df1, 0xffffcf7f
  .long 0x5b967ae8, 0xd69c8f77, 0x4552b42, 0x12bb9ac1, 0xfd45a76f, 0xd7f994b5, 0x4cc42470, 0xbc3b495a, 0x2dbfcb, 0xffeb5374, 0x22a0b, 0x95b76, 0xfffea32b, 0xffec01cb, 0x26587a, 0xffde261d
  .long 0xf1fc9742, 0x3e4a621c, 0xc549bee5, 0xc6931939, 0x7b6ae1c2, 0xe6fd2d7d, 0x95eff2d1, 0xbd703292, 0xfff9000c, 0x1f1d68, 0xffe2ac36, 0xffe350ba, 0x3da604, 0xfff381b7, 0xffcb053b, 0xffdec06b
  .long 0x9fe85ed8, 0xffd00032, 0x9e3461dc, 0xffcf266a, 0x7301c58b, 0x397283, 0xe14ae4f7, 0xfff0a949, 0x110765b7, 0x88192, 0xdab23ad9, 0xffed5dc7, 0x9d65922a, 0xffcebf1c, 0x345e0519, 0x1a2877
  .long 0x4af67b09, 0x2571df, 0x2c9f0368, 0x1649ee, 0xec5e8fcb, 0xfff631bc, 0x927c0bde, 0xffc94bb6, 0x5602adff, 0x2af697, 0x45c31a3b, 0x22d8d5, 0x0, 0x0, 0x0, 0x0
  .long 0x68524dc3, 0x341c1d, 0x35be552a, 0x1ad873, 0x68524dc3, 0x341c1d, 0x35be552a, 0x1ad873, 0xe706c1e2, 0xfff38680, 0x92cf30a7, 0xffc9753e, 0xe706c1e2, 0xfff38680, 0x92cf30a7, 0xffc9753e
  .long 0x72c29bc1, 0x3952f6, 0xc4ddc9e9, 0xffe27649, 0x72c29bc1, 0x3952f6, 0xc4ddc9e9, 0xffe27649, 0xcb8ceba4, 0xffe5cd04, 0x87560c74, 0xffc3ba1b, 0xcb8ceba4, 0xffe5cd04, 0x87560c74, 0xffc3ba1b
  .long 0xa77e9c58, 0xffd3ca5e, 0x6184a466, 0x30b622, 0xa77e9c58, 0xffd3ca5e, 0x6184a466, 0x30b622, 0x1102b08a, 0x87f38, 0x763a67ad, 0x3b0e6d, 0x1102b08a, 0x87f38, 0x763a67ad, 0x3b0e6d
  .long 0x591dfacc, 0x2c83da, 0x38a103d0, 0x1c496e, 0x591dfacc, 0x2c83da, 0x38a103d0, 0x1c496e, 0x6635e2ac, 0x330e2b, 0x38c510d3, 0x1c5b70, 0x6635e2ac, 0x330e2b, 0x38c510d3, 0x1c5b70
  .long 0xb135e417, 0xffd8a4cb, 0xb6f55be9, 0xffdb83cf, 0x369df510, 0x1b4827, 0xbb1fba78, 0xffdd9879, 0x6a5f5300, 0x35225e, 0xd849b2bc, 0xffec29d0, 0x80390942, 0xffc02c7d, 0xb7d858a6, 0xffdbf531
  .long 0xd7bf9436, 0xffebe4d2, 0x5cbdc6b8, 0x2e534c, 0x4b306182, 0x258ecb, 0x12f99640, 0x97a6c, 0x772e0a94, 0x3b8820, 0x5960475f, 0x2ca4f8, 0xda875821, 0xffed485b, 0x671317f8, 0x337caa
  .long 0x296f9b94, 0x14b2a0, 0x51f7893e, 0x28f186, 0xab3537f8, 0xffd5a535, 0xab1d800a, 0xffd5995c, 0x9612636d, 0xffcb166f, 0xec0b4cfb, 0xfff60825, 0x46a6b520, 0x234a86, 0xf1f9486e, 0xfff8fe65
  .long 0xaa7c1db, 0x5528c, 0x1ee3e6bc, 0xf6e17, 0xf5fc2f20, 0xfffaff58, 0xb815b7fe, 0xffdc13d9, 0x8b59d15e, 0xffc5bb7d, 0xbbac7fa9, 0xffdddeca, 0xc547b864, 0xffe2ab33, 0x354a4827, 0x1a9e7b
  .long 0xce6926ad, 0x11e87bfb, 0x404f9f67, 0xdbf74419, 0xb777da88, 0x1020e218, 0xc1df5a53, 0xac322731, 0xffe73ac6, 0x8f201, 0x201fc6, 0xffee0023, 0xffdbc4fe, 0x80e6d, 0xffe0f771, 0xffd6238d
  .long 0xd2e1c6cc, 0xf840ee5, 0x3ce9b5f4, 0xdbb693ee, 0x4c1a8008, 0xe9dbef28, 0xd5714ea9, 0xc7f5c1e1, 0xffe97687, 0x7c017, 0x1e6d3e, 0xffeddfd3, 0x2603bd, 0xfff4f0bc, 0xffeabdf9, 0xffe401e2
  .long 0xa353b9a8, 0xb02f2268, 0xf5a98275, 0x7eb99768, 0x50e3ac49, 0x16e5cb45, 0x5bf0a371, 0x851d8c59, 0xffd1b572, 0xffd8218b, 0xfffad60c, 0x3f4cf5, 0x2867ba, 0xb7009, 0x2decd4, 0xffc29e22
  .long 0x7998d342, 0x32df035b, 0x4e7a03e4, 0x3df38866, 0xcea655f8, 0x238b7e99, 0x34a3e28f, 0x9913d3c3, 0x3cbd37, 0x196926, 0x273333, 0x1ef206, 0xffe75956, 0x11c14e, 0x1a4b5d, 0xffcc96c7
  .long 0x7a06dec4, 0x66bf5b09, 0xffa31ac7, 0x690640c, 0xd6225eeb, 0x10a8ea19, 0x5c43e240, 0xe8770bf2, 0x3cf42f, 0x3352d6, 0xffffd199, 0x34760, 0xffeb166b, 0x85260, 0x2e1669, 0xfff43e77
  .long 0x5edde2bb, 0x1a467168, 0xde4bb330, 0x68ca79cd, 0xf85c352, 0x448ba26, 0xef15d998, 0xd1bf2025, 0x2f6316, 0xd1ff0, 0xffef2a10, 0x345824, 0x7c0f1, 0x223d4, 0xfff78d0a, 0xffe8e558
  .long 0xbd40589c, 0xa3ead36d, 0x5f6c3e51, 0xcb8e47fb, 0x480acc23, 0x596223d6, 0xbd01c2f7, 0xf400fa57, 0xffdea884, 0xffd200ec, 0x2faa32, 0xffe5cdb2, 0x23fc65, 0x2ca5e6, 0xffde8941, 0xfffa01fd
  .long 0xf6be75b0, 0x3a0aaa36, 0x6bdeb0d4, 0xe81da198, 0x8696fcb2, 0x2036294a, 0x8cb8e921, 0xe9a81632, 0xfffb6063, 0x1cfe14, 0x35e1dd, 0xfff411cd, 0xffc35aab, 0x10170e, 0xffc66add, 0xfff4d6d6
  .p2align 6, 0
Ldsa_avx512y_opening:
  .long 0x92e0bb09, 0xffc97e01, 0x73078efe, 0x397567, 0x72e78afd, 0x396569, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512y_c20:
  .byte 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xa, 0xb, 0xe, 0xf, 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xa, 0xb, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512y_c21:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0x9, 0xa, 0xb, 0x80, 0xb, 0xc, 0xd, 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0x9, 0xa, 0xb, 0x80, 0xb, 0xc, 0xd
  .p2align 6, 0
Ldsa_avx512y_c22:
  .long 0x6, 0x4, 0x6, 0x4, 0x2, 0x0, 0x2, 0x0
  .p2align 6, 0
Ldsa_avx512y_c23:
  .long 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000
  .p2align 6, 0
Ldsa_avx512y_c24:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0x9, 0xa, 0xb, 0x80, 0xb, 0xc, 0xd, 0x80, 0x2, 0x3, 0x4, 0x80, 0x4, 0x5, 0x6, 0x80, 0xb, 0xc, 0xd, 0x80, 0xd, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512y_c25:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0xa, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe, 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0xa, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe
  .p2align 6, 0
Ldsa_avx512y_c26:
  .long 0x4, 0x0, 0x4, 0x0, 0x4, 0x0, 0x4, 0x0
  .p2align 6, 0
Ldsa_avx512y_c27:
  .long 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000
  .p2align 6, 0
Ldsa_avx512y_c28:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0xa, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe, 0x80, 0x1, 0x2, 0x3, 0x80, 0x3, 0x4, 0x5, 0x80, 0xb, 0xc, 0xd, 0x80, 0xd, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512y_c29:
  .byte 0x80, 0x80, 0x0, 0x1, 0x80, 0x80, 0x1, 0x2, 0x80, 0x80, 0x5, 0x6, 0x80, 0x80, 0x6, 0x7, 0x80, 0x80, 0x2, 0x3, 0x80, 0x80, 0x3, 0x4, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0x8, 0x9
  .p2align 6, 0
Ldsa_avx512y_c30:
  .byte 0x80, 0x80, 0x6, 0x7, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0xb, 0xc, 0x80, 0x80, 0xc, 0xd, 0x80, 0x80, 0x8, 0x9, 0x80, 0x80, 0x9, 0xa, 0x80, 0x80, 0xd, 0xe, 0x80, 0x80, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512y_c31:
  .byte 0x80, 0x80, 0x0, 0x1, 0x80, 0x1, 0x2, 0x3, 0x80, 0x80, 0x3, 0x4, 0x80, 0x4, 0x5, 0x6, 0x80, 0x6, 0x7, 0x8, 0x80, 0x80, 0x8, 0x9, 0x80, 0x9, 0xa, 0xb, 0x80, 0x80, 0xb, 0xc
  .p2align 6, 0
Ldsa_avx512y_c32:
  .long 0x3, 0x6, 0x1, 0x4, 0x7, 0x2, 0x5, 0x0
  .p2align 6, 0
Ldsa_avx512y_c33:
  .byte 0x80, 0x80, 0x3, 0x4, 0x80, 0x4, 0x5, 0x6, 0x80, 0x80, 0x6, 0x7, 0x80, 0x7, 0x8, 0x9, 0x80, 0x9, 0xa, 0xb, 0x80, 0x80, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe, 0x80, 0x80, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512y_c34:
  .short 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000
  .p2align 6, 0
Ldsa_avx512y_c35:
  .short 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10
  .p2align 6, 0
Ldsa_avx512y_c36:
  .long 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000
  .p2align 6, 0
Ldsa_avx512y_c37:
  .quad 0xaaaa
  .p2align 6, 0
Ldsa_avx512y_c38:
  .long 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001
  .p2align 6, 0
Ldsa_avx512y_products:
  .long 0xcdc39d4c, 0xb619d90a, 0xdf299ca9, 0x4e0179c2, 0x67d5387e, 0xc987b65b, 0x2b8843ba, 0x5010ef9c, 0xffe6e816, 0xffdb1629, 0xffef98e9, 0x26f6fd, 0x33dda2, 0xffe4caaa, 0x15beb1, 0x27fe76
  .long 0xa96c4fc1, 0x29cebb5b, 0x945d763, 0xdd0cdb7d, 0x51dd76c, 0x92fa6573, 0xaf444db5, 0x6459c7a9, 0xffd4c0fa, 0x14e224, 0x4a1c3, 0xffee8acc, 0x28e48, 0xffc98ad3, 0xffd7ac3e, 0x322059
  .long 0xdb751d90, 0xda07f64a, 0x67c5a49a, 0xae371469, 0x3321bc09, 0x9832ef8b, 0xcfcb5937, 0x450d08b8, 0xffedbf20, 0xffed08ba, 0x33d5da, 0xffd725c3, 0x198a7a, 0xffcc2671, 0xffe7ebb3, 0x227de3
  .long 0xdf19449, 0xe6cb8714, 0xbff7c271, 0x1489e04f, 0xf41dcf8c, 0xf6bc652c, 0x38945aa6, 0x3c5cd4bc, 0x6f70c, 0xfff368ea, 0xffe003e2, 0xa425f, 0xfffa1064, 0xfffb5f5b, 0x1c431b, 0x1e26df
  .long 0x3d36f543, 0x6770d967, 0x70a3ee1a, 0x7ce9f98, 0x99cd842d, 0xa4e74086, 0x1bfb068a, 0xbe613ed3, 0x1e93d4, 0x33ab7f, 0x3843e3, 0x3e656, 0xffccf388, 0xffd27f03, 0xdfa04, 0xffdf38d3
  .long 0xa724e1ea, 0xbafa551f, 0x8f050824, 0xb6b505d4, 0x97991516, 0x97c435de, 0x8ab5b257, 0x583d82b0, 0xffd39d8c, 0xffdd85cb, 0xffc790a3, 0xffdb63ac, 0xffcbd997, 0xffcbef22, 0xffc56982, 0x2c13ba
  .long 0x1f736099, 0xd7edd9c7, 0x57386b6c, 0xf8330cd3, 0x1271c44c, 0x1b4ef186, 0xc568188, 0x341091bc, 0xfb5c2, 0xffebfbef, 0x2b914f, 0xfffc1a80, 0x93694, 0xda40f, 0x629b6, 0x1a01c7
  .long 0xce97f460, 0xe7bbb31d, 0xad29ff25, 0x784dc882, 0xe6e84243, 0x4d22c81, 0x98c5702a, 0x5327171f, 0xffe75227, 0xfff3e0e2, 0xffd69f5a, 0x3c17db, 0xfff37744, 0x2687c, 0xffcc6f9f, 0x298927
  .long 0x6e3bf421, 0x829b01bb, 0x2f2bb08e, 0x3e655cda, 0xc6d7e86c, 0xe40dc7aa, 0x1ada3457, 0xbe28b8b2, 0x371033, 0xffc15d2d, 0x178ff3, 0x1f2ae2, 0xffe37319, 0xfff20a62, 0xd69bf, 0xffdf1c97
  .long 0xa6201aba, 0x4ac5dae1, 0x906c63f8, 0x90af7abd, 0x3ec6e73c, 0x895b75cb, 0xbdd9ccf8, 0x18731294, 0xffd31b49, 0x255995, 0xffc84424, 0xffc865a7, 0x1f5b9b, 0xffc4bc8f, 0xffdef52b, 0xc367b
  .long 0x45cf3f44, 0x50b40c62, 0x70d95b75, 0x3a4f1f53, 0x83d9e371, 0x1b841ed1, 0x98adc841, 0xe4a92c82, 0x22dee6, 0x284ff0, 0x385e93, 0x1d2046, 0xffc1fc76, 0xdbe9f, 0xffcc63ce, 0xfff25801
  .long 0x23f9cc2b, 0xc6caf931, 0x1a82806b, 0x414a781b, 0x3b66190f, 0xe696fff3, 0xbf73bb7, 0x18f58b31, 0x11f867, 0xffe36ca3, 0xd3df0, 0x209d13, 0x1daba0, 0xfff34ead, 0x5fa1f, 0xc77a7
  .long 0xc26dd7f1, 0x92177aba, 0x859e0877, 0x83c1ef74, 0xd6100a56, 0x7d6ca82f, 0xf65f61ec, 0x211404bf, 0xffe13e9e, 0xffc9197a, 0xffc2de50, 0xffc1f07f, 0xffeb0d43, 0x3ea6a7, 0xfffb30e5, 0x1085e0
  .long 0xfc0ff605, 0x401524d, 0x59e6fb0b, 0xe5e43742, 0x8a31473d, 0x82f0dd31, 0x19c7359a, 0x5de47c63, 0xfffe0879, 0x20029, 0x2ce841, 0xfff2f55f, 0xffc5275d, 0xffc18810, 0xce062, 0x2ee682
  .long 0xde618ca6, 0x56249278, 0x5c94ae72, 0xf025bf90, 0xfc72d6bd, 0xa06b89a2, 0x86b5a25b, 0xf4f7d80c, 0xffef34fa, 0x2b0785, 0x2e3ec5, 0xfff814db, 0xfffe39dd, 0xffd041b7, 0xffc369fa, 0xfffa7d4d
  .long 0x226cd2f0, 0x9f4abb70, 0xf78b5ee9, 0xd3b93ca8, 0xfabb72e7, 0x72661aa2, 0x5997e747, 0x92c01ae1, 0x11321c, 0xffcfb174, 0xfffbc6be, 0xffe9e227, 0xfffd5e62, 0x3924c1, 0x2cc0c1, 0xffc96db5
  .p2align 6, 0
Ldsa_avx512y_backward:
  .long 0x254dc527, 0x12a239, 0xeef89a49, 0xfff77e6e, 0x1eb51b09, 0xf56b7, 0x8cfe3a75, 0xffc68d7d, 0x61cb9e24, 0x30d996, 0x6017a128, 0x2fffce, 0x0, 0x0, 0x0, 0x0
  .long 0xd88ab2fc, 0x9c768e6b, 0xcab5b7d9, 0x3ab8479c, 0x576edb08, 0xa25c39ca, 0x44538057, 0x74a62ea2, 0xffec4a48, 0xffce47b8, 0xffe56185, 0x1d54cd, 0x2bac80, 0xffd139d1, 0x222136, 0x3a4483
  .long 0x22bfafa, 0xe0306a5a, 0x47ea4802, 0xa03d0e0, 0x4418d3ad, 0x24d8b9e5, 0xe11c1944, 0xf5583e25, 0x115b8, 0xfff01c2f, 0x23ec27, 0x500a8, 0x2203e7, 0x1267c2, 0xfff091e9, 0xfffaad74
  .long 0x91d7069e, 0xe0056b9b, 0xe06b792, 0xb9594ae0, 0x4d7cfea, 0x93499940, 0x13f4b305, 0x69ed9c93, 0xffc8f948, 0xfff006b5, 0x7019b, 0xffdcb57a, 0x26b4d, 0xffc9b263, 0x9f7db, 0x34e991
  .long 0xf6388e37, 0x86c8b12, 0x54e27ff6, 0x54cac808, 0xc19f7a5b, 0x6bfa35b5, 0xae0876c2, 0xd690646c, 0xfffb1d80, 0x43538, 0x2a66a4, 0x2a5acb, 0xffe0d789, 0x35ef9c, 0xffd70e7a, 0xffeb4d60
  .long 0x82839fe, 0xdf0671de, 0x98ece808, 0x2578a7df, 0xa0e8c8f0, 0x6bb702e9, 0xa69fb8a1, 0x88d1f56c, 0x41318, 0xffef8758, 0xffcc8356, 0x12b7a5, 0xffd08047, 0x35ce0b, 0xffd35b08, 0xffc477e0
  .long 0xc0634551, 0x7e004315, 0xed0669c0, 0xb4cf9e7e, 0x47cd80d1, 0xca71c4dc, 0xa3423948, 0x28406bca, 0xffe03996, 0x3ef062, 0xfff68594, 0xffda7135, 0x23ddc7, 0xffe53f94, 0xffd1acb4, 0x141b2e
  .long 0x59871312, 0xbe219aea, 0x4827a75a, 0x7fc6f6be, 0x43e45e90, 0xfffea5a9, 0x27b64d44, 0x95a0ad00, 0x2cb859, 0xffdf1909, 0x240acf, 0x3fd383, 0x21e9b3, 0xffffff53, 0x13d630, 0xffcadda2
  .long 0x87a15d48, 0xeff7e81a, 0x44e04588, 0xc9620af0, 0x16f073ef, 0xe96621b6, 0x490aa417, 0x4eca1be9, 0xffc3dfba, 0xfff7fdf5, 0x226787, 0xffe4b7d9, 0xb755c, 0xfff4b5e4, 0x247c31, 0x275b35
  .long 0x2d557703, 0x53c0b586, 0xc73aef2d, 0x99ca1d54, 0xc73aef2d, 0x99ca1d54, 0xc73aef2d, 0x99ca1d54, 0x16a511, 0x29d5e3, 0xffe3a490, 0xffccf1d5, 0xffe3a490, 0xffccf1d5, 0xffe3a490, 0xffccf1d5
  .long 0x304e1b26, 0x3388d7cf, 0xc75efc30, 0xa6e20534, 0xc75efc30, 0xa6e20534, 0xc75efc30, 0xa6e20534, 0x182104, 0x19bdfb, 0xffe3b692, 0xffd37c26, 0xffe3b692, 0xffd37c26, 0xffe3b692, 0xffd37c26
  .long 0x528971b7, 0x75e2d9cb, 0x89c59853, 0xeefd4f76, 0x89c59853, 0xeefd4f76, 0x89c59853, 0xeefd4f76, 0x293a68, 0x3ae2b1, 0xffc4f193, 0xfff780c8, 0xffc4f193, 0xfff780c8, 0xffc4f193, 0xfff780c8
  .long 0x99efc4bd, 0xa7e7327d, 0x9e7b5b9a, 0x588163a8, 0x9e7b5b9a, 0x588163a8, 0x9e7b5b9a, 0x588163a8, 0xffcd04a4, 0xffd3fe9c, 0xffcf49de, 0x2c35a2, 0xffcf49de, 0x2c35a2, 0xffcf49de, 0x2c35a2
  .long 0x8b8efca8, 0x5c30e380, 0x78a9f38c, 0x3473145c, 0x78a9f38c, 0x3473145c, 0x78a9f38c, 0x3473145c, 0xffc5d60c, 0x2e0cec, 0x3c45e5, 0x1a32fc, 0x3c45e5, 0x1a32fc, 0x3c45e5, 0x1a32fc
  .long 0x1741642b, 0x3e94dcba, 0x3b223617, 0x8d3d643f, 0x3b223617, 0x8d3d643f, 0x3b223617, 0x8d3d643f, 0xb9dca, 0x1f429c, 0x1d89b7, 0xffc6ad0a, 0x1d89b7, 0xffc6ad0a, 0x1d89b7, 0xffc6ad0a
  .long 0x5974be7d, 0x1d94e8ff, 0x6d30cf59, 0x18f93e1e, 0x6d30cf59, 0x18f93e1e, 0x6d30cf59, 0x18f93e1e, 0x2caf31, 0xec6c2, 0x368ac2, 0xc7980, 0x368ac2, 0xc7980, 0x368ac2, 0xc7980
  .long 0xd63236e1, 0x3d33e880, 0xca41aad6, 0x97adb23d, 0xca41aad6, 0x97adb23d, 0xca41aad6, 0x97adb23d, 0xffeb1e55, 0x1e924e, 0xffe5278d, 0xffcbe3e3, 0xffe5278d, 0xffcbe3e3, 0xffe5278d, 0xffcbe3e3
  .long 0xc4f77253, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xffe2831a, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b
  .long 0x857d5e, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0x42ae, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969
  .long 0x220097e2, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x10fc0c, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a
  .long 0x34ca522b, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x1a5e90, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44
  .long 0x98641fd7, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xffcc3f03, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612
  .long 0xf72ac0c2, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xfffb967b, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21
  .long 0xe775e7ab, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xfff3be05, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789
  .long 0xd640b481, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0xffeb2592, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4
  .long 0x26ae213b, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x13523b, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239
  .long 0x48a0f3ac, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0x244766, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e
  .long 0x9581ff5, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x4aae5, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7
  .long 0x74a0b344, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x3a41c6, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d
  .long 0x23f1c028, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x11f462, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996
  .long 0x281ac461, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x14085f, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce
  .long 0xbeeff47f, 0xffdf801c, 0xae1024ad, 0xffd71250, 0x93c9492b, 0xffc9f22b, 0x12613e2b, 0x92e53, 0x58172118, 0x2c008e, 0x61cc1e44, 0x30d9d6, 0x0, 0x0, 0x0, 0x0
  .long 0x622bb228, 0xd3d6ca0b, 0x9c766c62, 0xf8cf15d4, 0x62c76714, 0xdd0bab31, 0x6348a563, 0xcaf5cbdd, 0x310994, 0xffe9f0ea, 0xffce47a7, 0xfffc6871, 0x31575b, 0xffee8a34, 0x3197ea, 0xffe58187
  .long 0xf727f60f, 0x1325873c, 0x61aae9f7, 0x6a8fa113, 0x3b00b3b7, 0x8214801c, 0xc347063b, 0x7f460282, 0xfffb9516, 0x9905f, 0x30c940, 0x353a7f, 0x1d78fa, 0xffc119fd, 0xffe1ab1a, 0x3f9319
  .long 0x94baad8, 0x4b70d39e, 0x65db5409, 0xfad1044b, 0x6d0c8e49, 0xa35aa763, 0xb4c75a6d, 0x114717a3, 0x4a4ac, 0x25aefc, 0x32e0ef, 0xfffd6928, 0x3678a6, 0xffd1b8e8, 0xffda6d14, 0x8a163
  .long 0x9ead0e06, 0x851e0a78, 0x5a7d4e9f, 0xf1419e85, 0x37be6329, 0xf197c40e, 0xdce7c638, 0xd15250f2, 0xffcf62b1, 0xffc29e61, 0x2d3358, 0xfff8a2a7, 0x1bd83a, 0xfff8cdaf, 0xffee7846, 0xffe8aefe
  .long 0xc9fc1f74, 0xae6072c0, 0x80fb2fca, 0x5b2592ae, 0xe06ef9fe, 0x8061735c, 0x21e490e0, 0xaa1f5280, 0xffe504d0, 0xffd73a6d, 0xffc08d78, 0x2d8765, 0xfff03b6f, 0xffc040ad, 0x10ee0c, 0xffd51a65
  .long 0xf61e8db7, 0x71c4c24d, 0x748f7cf6, 0xc20bd772, 0x727cbe4b, 0x75266ab0, 0xc4cff072, 0xb35b6f75, 0xfffb1083, 0x38d429, 0x3a392d, 0xffe10daa, 0x393010, 0x3a8491, 0xffe26f5e, 0xffd9b74c
  .long 0xbb306ca5, 0xed95d199, 0x85f2fbb, 0x6272c9ee, 0xc6bd83d3, 0x5d2c5e5d, 0x5f5a15c7, 0x8035765d, 0xffdda0d0, 0xfff6cd36, 0x42e8c, 0x312d17, 0xffe365ea, 0x2e8a8a, 0x2fa120, 0xffc02ab4
  .long 0x195ce707, 0x812eb2aa, 0x8a54b819, 0xd8f8cc81, 0xcf705877, 0xe5781039, 0x5081c1cf, 0xa220a6e5, 0xcab48, 0xffc0a733, 0xffc53911, 0xffec8147, 0xffe7be3e, 0xfff2bf59, 0x2836d1, 0xffd11c0f
  .long 0x5d107964, 0x9bb840d9, 0xbe23655d, 0x9cf7569c, 0xbe23655d, 0x9cf7569c, 0xbe23655d, 0x9cf7569c, 0x2e7c9b, 0xffcde8a9, 0xffdf19ee, 0xffce880c, 0xffdf19ee, 0xffce880c, 0xffdf19ee, 0xffce880c
  .long 0x4d092db1, 0xff93dcf8, 0x7ac50a4d, 0xc0b60400, 0x7ac50a4d, 0xc0b60400, 0x7ac50a4d, 0xc0b60400, 0x267af6, 0xffffc9fc, 0x3d532d, 0xffe062eb, 0x3d532d, 0xffe062eb, 0x3d532d, 0xffe062eb
  .long 0x41579964, 0x9592cf89, 0x6b1c5e41, 0xde894a96, 0x6b1c5e41, 0xde894a96, 0x6b1c5e41, 0xde894a96, 0x20a3a2, 0xffcad6b5, 0x3580cc, 0xffef48d4, 0x3580cc, 0xffef48d4, 0x3580cc, 0xffef48d4
  .long 0x7c5cfa46, 0x8575f272, 0xe3a10e7c, 0xf3f5b585, 0xe3a10e7c, 0xf3f5b585, 0xe3a10e7c, 0xf3f5b585, 0x3e1ef2, 0xffc2ca4a, 0xfff1d413, 0xfff9fc5c, 0xfff1d413, 0xfff9fc5c, 0xfff1d413, 0xfff9fc5c
  .long 0xae8864bc, 0xd44d83b8, 0xdc919eaf, 0x8ed3c7d4, 0xdc919eaf, 0x8ed3c7d4, 0xdc919eaf, 0x8ed3c7d4, 0xffd74e61, 0xffea2c38, 0xffee4d3d, 0xffc77809, 0xffee4d3d, 0xffc77809, 0xffee4d3d, 0xffc77809
  .long 0x2c6dbb16, 0x332c2aa, 0xbfceb02c, 0x5f070503, 0xbfceb02c, 0x5f070503, 0xbfceb02c, 0x5f070503, 0x163150, 0x198fb, 0xffdfef5e, 0x2f77a2, 0xffdfef5e, 0x2f77a2, 0xffdfef5e, 0x2f77a2
  .long 0xc4942781, 0xcca1fee6, 0x6d8e7ec5, 0xac4894cd, 0x6d8e7ec5, 0xac4894cd, 0x6d8e7ec5, 0xac4894cd, 0xffe25181, 0xffe6576b, 0x36b98e, 0xffd62ec1, 0x36b98e, 0xffd62ec1, 0x36b98e, 0xffd62ec1
  .long 0x1ffd1305, 0x66ad5688, 0x9ec57620, 0x91f62a67, 0x9ec57620, 0x91f62a67, 0x9ec57620, 0x91f62a67, 0xffa8a, 0x3349d6, 0xffcf6ee2, 0xffc908d6, 0xffcf6ee2, 0xffc908d6, 0xffcf6ee2, 0xffc908d6
  .long 0x7b406924, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x3d90cd, 0x146280, 0x146280, 0x146280, 0x146280, 0x146280, 0x146280, 0x146280
  .long 0x67aff92f, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0x33cb07, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12
  .long 0xa022334d, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xffd01d15, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd
  .long 0x9010c912, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0xffc81662, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a
  .long 0x8792758e, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0xffc3d848, 0x198d77, 0x198d77, 0x198d77, 0x198d77, 0x198d77, 0x198d77, 0x198d77
  .long 0xa420fcf7, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xffd21bfa, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e
  .long 0x6fe0b74e, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x37e260, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d
  .long 0x57acbe80, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x2bcb6a, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d
  .long 0x7f3fe6fb, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0x3f900c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c
  .long 0xad0af964, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xffd68fdb, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250
  .long 0x2ab81bb1, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x1556b7, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b
  .long 0x2ac835b8, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x155ec2, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53
  .long 0x1817c3c1, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0xc08df, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e
  .long 0x43f8c1a8, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x21f3e2, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6
  .p2align 6, 0
Ldsa_avx512y_c39:
  .long 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090
  .p2align 6, 0
Ldsa_avx512y_closing:
  .long 0x8d187503, 0xffc69a97, 0x8cf87102, 0xffc68a99, 0x6d1f44f6, 0x3681ff, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .long 0x30fd9f0, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x1878b, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x24fb1e8, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x1278f, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0xf6ff35df, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x7b60bc, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x801c06, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x3ffe, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .long 0x8d187503, 0xffc69a97, 0x8cf87102, 0xffc68a99, 0x6d1f44f6, 0x3681ff, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx512y_c40:
  .long 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff
  .p2align 6, 0
Ldsa_avx512y_c41:
  .long 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000
  .p2align 6, 0
Ldsa_avx512y_c42:
  .long 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff
  .p2align 6, 0
Ldsa_avx512y_c43:
  .long 0x0, 0x4, 0x1, 0x5, 0x2, 0x6, 0x3, 0x7
  .p2align 6, 0
Ldsa_avx512y_c44:
  .short 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400
  .p2align 6, 0
Ldsa_avx512y_c45:
  .long 0xc, 0x0, 0xc, 0x0, 0xc, 0x0, 0xc, 0x0
  .p2align 6, 0
Ldsa_avx512y_c46:
  .byte 0x1, 0x2, 0x3, 0x4, 0x5, 0x9, 0xa, 0xb, 0xc, 0xd, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x1, 0x2, 0x3, 0x4, 0x5, 0x9, 0xa, 0xb, 0xc, 0xd, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c47:
  .short 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000
  .p2align 6, 0
Ldsa_avx512y_c48:
  .long 0x6, 0x0, 0x6, 0x0, 0x6, 0x0, 0x6, 0x0
  .p2align 6, 0
Ldsa_avx512y_c49:
  .quad 0x6, 0x2, 0x6, 0x2
  .p2align 6, 0
Ldsa_avx512y_c50:
  .byte 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c51:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c52:
  .long 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100
  .p2align 6, 0
Ldsa_avx512y_c53:
  .long 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff
  .p2align 6, 0
Ldsa_avx512y_c54:
  .short 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021
  .p2align 6, 0
Ldsa_avx512y_c55:
  .short 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00
  .p2align 6, 0
Ldsa_avx512y_c56:
  .short 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00
  .p2align 6, 0
Ldsa_avx512y_c57:
  .long 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff
  .p2align 6, 0
Ldsa_avx512y_c58:
  .long 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000
  .p2align 6, 0
Ldsa_avx512y_c59:
  .byte 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf
  .p2align 6, 0
Ldsa_avx512y_c60:
  .byte 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf, 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf
  .p2align 6, 0
Ldsa_avx512y_c61:
  .byte 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10
  .p2align 6, 0
Ldsa_avx512y_c62:
  .long 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7
  .p2align 6, 0
Ldsa_avx512y_c63:
  .byte 0x0, 0x8, 0x1, 0x9, 0x2, 0xa, 0x3, 0xb, 0x4, 0xc, 0x5, 0xd, 0x6, 0xe, 0x7, 0xf, 0x0, 0x8, 0x1, 0x9, 0x2, 0xa, 0x3, 0xb, 0x4, 0xc, 0x5, 0xd, 0x6, 0xe, 0x7, 0xf
  .p2align 6, 0
Ldsa_avx512y_c64:
  .byte 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f
  .p2align 6, 0
Ldsa_avx512y_c65:
  .byte 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x2, 0x2, 0x2, 0x2, 0x3, 0x3, 0x3, 0x3, 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x2, 0x2, 0x2, 0x2, 0x3, 0x3, 0x3, 0x3
  .p2align 6, 0
Ldsa_avx512y_c66:
  .byte 0x1, 0x2, 0x10, 0x20, 0x1, 0x2, 0x10, 0x20, 0x1, 0x2, 0x10, 0x20, 0x1, 0x2, 0x10, 0x20, 0x4, 0x8, 0x40, 0x80, 0x4, 0x8, 0x40, 0x80, 0x4, 0x8, 0x40, 0x80, 0x4, 0x8, 0x40, 0x80
  .p2align 6, 0
Ldsa_avx512y_c67:
  .long 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00
  .p2align 6, 0
Ldsa_avx512y_c68:
  .short 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d
  .p2align 6, 0
Ldsa_avx512y_c69:
  .short 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0
  .p2align 6, 0
Ldsa_avx512y_c70:
  .short 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0
  .p2align 6, 0
Ldsa_avx512y_c71:
  .long 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0
  .p2align 6, 0
Ldsa_avx512y_c72:
  .long 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000
  .p2align 6, 0
Ldsa_avx512y_c73:
  .byte 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b
  .p2align 6, 0
Ldsa_avx512y_c74:
  .byte 0x0, 0x2, 0x8, 0xa, 0x4, 0x6, 0xc, 0xe, 0x1, 0x3, 0x9, 0xb, 0x5, 0x7, 0xd, 0xf, 0x0, 0x2, 0x8, 0xa, 0x4, 0x6, 0xc, 0xe, 0x1, 0x3, 0x9, 0xb, 0x5, 0x7, 0xd, 0xf
  .p2align 6, 0
Ldsa_avx512y_c75:
  .byte 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40
  .p2align 6, 0
Ldsa_avx512y_c76:
  .short 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000
  .p2align 6, 0
Ldsa_avx512y_c77:
  .byte 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x8, 0x9, 0xa, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x8, 0x9, 0xa, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c78:
  .byte 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57
  .p2align 6, 0
Ldsa_avx512y_c79:
  .byte 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c
  .p2align 6, 0
Ldsa_avx512y_c80:
  .byte 0x0, 0x1, 0x8, 0x9, 0x2, 0x3, 0xa, 0xb, 0x4, 0x5, 0xc, 0xd, 0x6, 0x7, 0xe, 0xf, 0x0, 0x1, 0x8, 0x9, 0x2, 0x3, 0xa, 0xb, 0x4, 0x5, 0xc, 0xd, 0x6, 0x7, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512y_c81:
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xa, 0xb, 0xe, 0xf, 0x10, 0x11, 0x14, 0x15, 0x12, 0x13, 0x16, 0x17, 0x18, 0x19, 0x1c, 0x1d, 0x1a, 0x1b, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx512y_c82:
  .long 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763
  .p2align 6, 0
Ldsa_avx512y_c83:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx512y_c84:
  .byte 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x4, 0x5, 0x6, 0x7, 0x8, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x4, 0x5, 0x6, 0x7, 0x8, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c85:
  .quad 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000
  .p2align 6, 0
Ldsa_avx512y_c86:
  .long 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0
  .p2align 6, 0
Ldsa_avx512y_c87:
  .long 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63
  .p2align 6, 0
Ldsa_avx512y_c88:
  .long 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f
  .p2align 6, 0
Ldsa_avx512y_c89:
  .quad 0xe, 0xa, 0xe, 0xa
  .p2align 6, 0
Ldsa_avx512y_c90:
  .byte 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c91:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c92:
  .byte 0x80, 0x7, 0x8, 0x9, 0xa, 0xb, 0x80, 0x80, 0x80, 0xb, 0xc, 0xd, 0xe, 0xf, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x4, 0x5, 0x6, 0x7, 0x8, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c93:
  .long 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400
  .p2align 6, 0
Ldsa_avx512y_c94:
  .byte 0x0, 0x80, 0x80, 0x80, 0x0, 0x1, 0x80, 0x80, 0x1, 0x2, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80, 0x3, 0x4, 0x80, 0x80, 0x4, 0x5, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c95:
  .long 0x3f, 0xfc0, 0x3f0, 0xfc, 0x3f, 0xfc0, 0x3f0, 0xfc
  .p2align 6, 0
Ldsa_avx512y_c96:
  .long 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1
  .p2align 6, 0
Ldsa_avx512y_c97:
  .long 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx512y_c98:
  .long 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1
  .p2align 6, 0
Ldsa_avx512y_c99:
  .byte 0x6, 0x80, 0x80, 0x80, 0x6, 0x7, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0x9, 0xa, 0x80, 0x80, 0xa, 0xb, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c100:
  .byte 0xa, 0x80, 0x80, 0x80, 0xa, 0xb, 0x80, 0x80, 0xb, 0xc, 0x80, 0x80, 0xc, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xd, 0xe, 0x80, 0x80, 0xe, 0xf, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c101:
  .long 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77
  .p2align 6, 0
Ldsa_avx512y_c102:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca
  .byte 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx512y_c103:
  .byte 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x5, 0x6, 0x7, 0x8, 0x9, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x5, 0x6, 0x7, 0x8, 0x9, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c104:
  .long 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77
  .p2align 6, 0
Ldsa_avx512y_c105:
  .long 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5
  .p2align 6, 0
Ldsa_avx512y_c106:
  .byte 0x80, 0x6, 0x7, 0x8, 0x9, 0xa, 0x80, 0x80, 0x80, 0xb, 0xc, 0xd, 0xe, 0xf, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x5, 0x6, 0x7, 0x8, 0x9, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c107:
  .byte 0x0, 0x80, 0x80, 0x80, 0x0, 0x80, 0x80, 0x80, 0x1, 0x80, 0x80, 0x80, 0x1, 0x80, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c108:
  .long 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0
  .p2align 6, 0
Ldsa_avx512y_c109:
  .long 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b
  .p2align 6, 0
Ldsa_avx512y_c110:
  .long 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b
  .p2align 6, 0
Ldsa_avx512y_c111:
  .byte 0x4, 0x80, 0x80, 0x80, 0x4, 0x80, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x7, 0x80, 0x80, 0x80, 0x7, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c112:
  .byte 0x8, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0xa, 0x80, 0x80, 0x80, 0xa, 0x80, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c113:
  .byte 0xc, 0x80, 0x80, 0x80, 0xc, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xe, 0x80, 0x80, 0x80, 0xe, 0x80, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512y_c114:
  .long 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f
  .p2align 6, 0
Ldsa_avx512y_c115:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx512y_c116:
  .long 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f
  .p2align 6, 0
Ldsa_avx512y_c117:
  .long 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79
  .p2align 6, 0
Ldsa_avx512y_c118:
  .long 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87
  .p2align 6, 0
Ldsa_avx512y_c119:
  .long 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87
FASTP_TEXT
