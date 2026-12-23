#include "fastp_asm.h"
/* Written by gen/main.py.
 * ML-DSA: the routines of c/machine_dsa.h. */

FASTP_TEXT fastpq_dsa_sample_avx512
/* (a, in, blocks, count): RejNTTPoly. Four registers at a time while all candidates are accepted, else eight candidates at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_sample_avx512
  movabsq $3036585137485383168, %r9
  vpxord %xmm15, %xmm15, %xmm15
  movabsq $36028792732385279, %rax
  movabsq $-9220264776191965434, %r11
  vmovq %r9, %xmm4
  vpmovzxbq %xmm4, %zmm26
  kmovq Ldsa_avx512_c0(%rip), %k1
  movabsq $433757350092996864, %r10
  vmovq %r10, %xmm0
  movabsq $35993616950222849, %r9
  vmovq %r9, %xmm14
  movabsq $-9221960248892194560, %r8
  vpmultishiftqb %zmm26, %zmm15, %zmm27
  vmovq %r8, %xmm4
  vpbroadcastq %xmm0, %zmm11
  vpinsrq $1, %r11, %xmm4, %xmm7
  vpbroadcastq %xmm14, %zmm2
  vpaddb %zmm11, %zmm27, %zmm0
  vinserti32x4 $1, %xmm7, %ymm7, %ymm3
  vmovq %rax, %xmm10
  vpbroadcastq %xmm10, %zmm1
  imulq $168, %rdx, %rax
  addq %rsi, %rax
  .p2align 4
Lfastpq_dsa_sample_avx512_group:
  movl $8, %edx
  cmpq $192, %rcx
  ja Lfastpq_dsa_sample_avx512_eight
  leaq 192(%rsi), %r8
  cmpq %rax, %r8
  ja Lfastpq_dsa_sample_avx512_eight
  vpermb 48(%rsi), %zmm0, %zmm23{%k1}{z}
  vpandd %zmm1, %zmm23, %zmm8
  vpermb (%rsi), %zmm0, %zmm26{%k1}{z}
  vpermb 144(%rsi), %zmm0, %zmm22{%k1}{z}
  kxnorw %k4, %k4, %k4
  kxnorw %k7, %k7, %k7
  vpandd %zmm1, %zmm26, %zmm4
  vmovdqu64 %zmm4, (%rdi,%rcx,4)
  vpcmpd $1, %zmm2, %zmm4, %k5{%k4}
  vmovdqu64 %zmm8, 64(%rdi,%rcx,4)
  vpermb 96(%rsi), %zmm0, %zmm28{%k1}{z}
  vpandd %zmm1, %zmm22, %zmm22
  vpandd %zmm1, %zmm28, %zmm29
  vmovdqu64 %zmm29, 128(%rdi,%rcx,4)
  vmovdqu64 %zmm22, 192(%rdi,%rcx,4)
  vpcmpd $1, %zmm2, %zmm29, %k3{%k5}
  vpcmpd $1, %zmm2, %zmm8, %k2{%k7}
  vpcmpd $1, %zmm2, %zmm22, %k6{%k2}
  kandw %k3, %k6, %k2
  kortestw %k2, %k2
  jnc Lfastpq_dsa_sample_avx512_eight
  movq %r8, %rsi
  addq $64, %rcx
  jmp Lfastpq_dsa_sample_avx512_group
Lfastpq_dsa_sample_avx512_eight:
  cmpq $256, %rcx
  jae Lfastpq_dsa_sample_avx512_done
  cmpq %rax, %rsi
  jae Lfastpq_dsa_sample_avx512_done
  vmovdqu64 (%rsi), %xmm21
  vinserti32x4 $1, 12(%rsi), %ymm21, %ymm14
  vpshufb %ymm3, %ymm14, %ymm22
  vpandd %ymm1, %ymm22, %ymm6
  vpcmpd $1, %ymm2, %ymm6, %k5
  vpcompressd %ymm6, %ymm22{%k5}{z}
  kmovw %k5, %r8d
  addq $24, %rsi
  popcntq %r8, %r9
  vmovdqu64 %ymm22, (%rdi,%rcx,4)
  addq %r9, %rcx
  decl %edx
  jne Lfastpq_dsa_sample_avx512_eight
  jmp Lfastpq_dsa_sample_avx512_group
Lfastpq_dsa_sample_avx512_done:
  movl $256, %eax
  cmpq %rax, %rcx
  cmovbq %rcx, %rax
  retq
FASTP_END fastpq_dsa_sample_avx512

FASTP_TEXT fastpq_dsa_eta2_avx512
/* (s, in, count): RejBoundedPoly on 136 bytes. Stores start at index count; returns the new count, clamped to 256. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_eta2_avx512
  movabsq $1085102592571150095, %r11
  vmovq %r11, %xmm10
  vmovdqa64 Ldsa_avx512_c1(%rip), %zmm0
  vpbroadcastq %xmm10, %zmm1
  kmovq Ldsa_avx512_c2(%rip), %k1
  movl $256, %r11d
  movl $256, %r9d
  vpmovzxbw (%rsi), %zmm15
  vpsllw $4, %zmm15, %zmm6
  movl $256, %eax
  vpternlogd $168, %zmm1, %zmm6, %zmm15
  vpmovzxbw 32(%rsi), %zmm23
  vpsllw $4, %zmm23, %zmm25
  vpcmpb $1, %zmm1, %zmm15, %k3
  kmovq %k3, %rcx
  movl $256, %r8d
  popcntq %rcx, %r10
  vpmovzxbw 64(%rsi), %zmm6
  vpmovzxbw 96(%rsi), %zmm7
  vpsllw $4, %zmm7, %zmm2
  vpsllw $4, %zmm6, %zmm13
  vpternlogd $168, %zmm1, %zmm2, %zmm7
  vpternlogd $168, %zmm1, %zmm25, %zmm23
  vpmovzxbw 128(%rsi), %zmm2
  vpcmpb $1, %zmm1, %zmm23, %k2
  vpshufb %zmm15, %zmm0, %zmm18
  vpshufb %zmm23, %zmm0, %zmm16
  vpcompressb %zmm18, %zmm18{%k3}{z}
  vpcompressb %zmm16, %zmm5{%k2}{z}
  vmovdqu64 %zmm18, (%rdi,%rdx,1)
  addq %r10, %rdx
  vpternlogd $168, %zmm1, %zmm13, %zmm6
  vpcmpb $1, %zmm1, %zmm6, %k6
  kmovq %k2, %rsi
  popcntq %rsi, %rsi
  movl $256, %ecx
  cmpq %r11, %rdx
  cmovaq %r11, %rdx
  vmovdqu64 %zmm5, (%rdi,%rdx,1)
  vpshufb %zmm6, %zmm0, %zmm15
  vpcompressb %zmm15, %zmm17{%k6}{z}
  kmovq %k6, %r11
  vpcmpb $1, %zmm1, %zmm7, %k5
  addq %rsi, %rdx
  cmpq %r8, %rdx
  cmovaq %r8, %rdx
  popcntq %r11, %r10
  vmovdqu64 %zmm17, (%rdi,%rdx,1)
  kmovq %k5, %r11
  vpsllw $4, %zmm2, %zmm11
  vpternlogd $168, %zmm1, %zmm11, %zmm2
  popcntq %r11, %rsi
  addq %r10, %rdx
  cmpq %rcx, %rdx
  cmovaq %rcx, %rdx
  vpshufb %zmm2, %zmm0, %zmm22
  vpcmpb $1, %zmm1, %zmm2, %k2{%k1}
  vpcompressb %zmm22, %zmm27{%k2}{z}
  vpshufb %zmm7, %zmm0, %zmm30
  vpcompressb %zmm30, %zmm13{%k5}{z}
  vmovdqu64 %zmm13, (%rdi,%rdx,1)
  addq %rsi, %rdx
  kmovq %k2, %r11
  popcntq %r11, %r11
  cmpq %r9, %rdx
  cmovaq %r9, %rdx
  vmovdqu64 %zmm27, (%rdi,%rdx,1)
  addq %r11, %rdx
  cmpq %rax, %rdx
  cmovaq %rax, %rdx
  movq %rdx, %rax
  retq
FASTP_END fastpq_dsa_eta2_avx512

FASTP_TEXT fastpq_dsa_pack_eta2_avx512
/* (out, s): BitPack(s, 2, 2). */
  .p2align 6
FASTP_LOCAL fastpq_dsa_pack_eta2_avx512
  vmovdqa64 Ldsa_avx512_c3(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c4(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c5(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c6(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c7(%rip), %zmm4
  kmovq Ldsa_avx512_c8(%rip), %k1
  vpsubb (%rsi), %zmm0, %zmm5
  vpsubb 64(%rsi), %zmm0, %zmm6
  vpsubb 128(%rsi), %zmm0, %zmm7
  vpsubb 192(%rsi), %zmm0, %zmm0
  vpmaddubsw %zmm1, %zmm5, %zmm5
  vpmaddubsw %zmm1, %zmm6, %zmm6
  vpmaddubsw %zmm1, %zmm7, %zmm7
  vpmaddubsw %zmm1, %zmm0, %zmm0
  vpmaddwd %zmm2, %zmm5, %zmm1
  vpmaddwd %zmm2, %zmm6, %zmm5
  vpmaddwd %zmm2, %zmm7, %zmm6
  vpmaddwd %zmm2, %zmm0, %zmm0
  vpackusdw %zmm5, %zmm1, %zmm1
  vpmaddwd %zmm3, %zmm1, %zmm1
  vpackusdw %zmm0, %zmm6, %zmm0
  vpmaddwd %zmm3, %zmm0, %zmm0
  vpermb %zmm1, %zmm4, %zmm1{%k1}{z}
  vpermb %zmm0, %zmm4, %zmm0{%k1}{z}
  vmovdqu64 %zmm1, (%rdi)
  vmovdqu64 %xmm0, 48(%rdi)
  vextracti32x4 $1, %zmm0, 64(%rdi)
  vextracti32x4 $2, %zmm0, 80(%rdi)
  retq
FASTP_END fastpq_dsa_pack_eta2_avx512

FASTP_TEXT fastpq_dsa_windows2_avx512
/* (out, packed): the window, 640 bytes, from BitPack(s, 2, 2); returns 1 if a field is above 4. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows2_avx512
  vmovdqa64 Ldsa_avx512_c16(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c12(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c14(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c9(%rip), %zmm0
  kmovq Ldsa_avx512_c10(%rip), %k1
  vmovdqa64 Ldsa_avx512_c13(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c11(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c15(%rip), %zmm5
  vpxord %zmm7, %zmm7, %zmm7
  movl $2, %eax
  .p2align 4
Lfastpq_dsa_windows2_avx512_entries:
  vpermb (%rsi), %zmm0, %zmm8{%k1}{z}
  vpermb (%rsi), %zmm2, %zmm9{%k1}{z}
  vpermb 8(%rsi), %zmm5, %zmm10{%k1}{z}
  vpermb 8(%rsi), %zmm6, %zmm11{%k1}{z}
  vpmullw %zmm1, %zmm8, %zmm8
  vpmullw %zmm1, %zmm9, %zmm9
  vpmullw %zmm1, %zmm10, %zmm10
  vpmullw %zmm1, %zmm11, %zmm11
  vpsrlw $13, %zmm8, %zmm8
  vpsrlw $13, %zmm9, %zmm9
  vpsrlw $13, %zmm10, %zmm10
  vpackuswb %zmm9, %zmm8, %zmm8
  vpsrlw $13, %zmm11, %zmm9
  vpermd %zmm8, %zmm3, %zmm8
  vpackuswb %zmm9, %zmm10, %zmm9
  vpermd %zmm9, %zmm3, %zmm9
  vpsubb %zmm8, %zmm4, %zmm10
  vpsllw $4, %zmm8, %zmm11
  vpsubb %zmm9, %zmm4, %zmm12
  vpsllw $4, %zmm12, %zmm13
  vpord %zmm11, %zmm12, %zmm11
  vpsllw $4, %zmm9, %zmm12
  vpord %zmm13, %zmm10, %zmm13
  vmovdqa64 %zmm11, 128(%rdi)
  vpsllw $4, %zmm10, %zmm10
  vpord %zmm12, %zmm8, %zmm11
  vmovdqa64 %zmm13, (%rdi)
  vmovdqa64 %zmm13, 512(%rdi)
  vpmaxub %zmm8, %zmm7, %zmm7
  vpord %zmm10, %zmm9, %zmm8
  vmovdqa64 %zmm11, 256(%rdi)
  addq $24, %rsi
  vpmaxub %zmm9, %zmm7, %zmm7
  vmovdqa64 %zmm8, 384(%rdi)
  addq $64, %rdi
  decl %eax
  jne Lfastpq_dsa_windows2_avx512_entries
  vpcmpub $6, %zmm4, %zmm7, %k1
  kmovq %k1, %rax
  negq %rax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_windows2_avx512

FASTP_TEXT fastpq_dsa_product2_avx512
/* Stores beta + 1 + c s or beta + 1 - c s at r11, from the addresses at r9, each plus r10. The vectors at r8 select the sign
 * and the order. Bytes hold the sums of the 3 rax + 3 terms. rdi, rsi and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_product2_avx512
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  vmovdqa64 Ldsa_avx512_c17(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c18(%rip), %zmm1
  vmovq 16(%r9), %xmm3
  vmovq (%r9), %xmm7
  vmovq %xmm7, %rbx
  addq %r10, %rbx
  vmovdqu64 64(%rbx), %zmm8
  vmovdqu64 (%rbx), %zmm2
  vmovq 8(%r9), %xmm6
  vmovq %xmm6, %rdx
  addq $24, %r9
  vmovq %xmm3, %rbx
  addq %r10, %rbx
  addq %r10, %rdx
  vpaddb 64(%rdx), %zmm8, %zmm7
  vpaddb (%rdx), %zmm2, %zmm6
  vpaddb (%rbx), %zmm6, %zmm2
  vpsrlw $4, %zmm2, %zmm4
  vpaddb 64(%rbx), %zmm7, %zmm3
  vpsrlw $4, %zmm3, %zmm5
  .p2align 4
Lfastpq_dsa_product2_avx512_terms:
  vmovq 16(%r9), %xmm7
  vmovq %xmm7, %rbx
  vmovq (%r9), %xmm6
  vmovq %xmm6, %rdx
  addq %r10, %rdx
  vmovdqu64 (%rdx), %zmm7
  addq %r10, %rbx
  vmovdqu64 64(%rdx), %zmm8
  vmovq 8(%r9), %xmm6
  vmovq %xmm6, %rcx
  addq %r10, %rcx
  vpaddb (%rcx), %zmm7, %zmm7
  vpaddb 64(%rcx), %zmm8, %zmm6
  vpaddb 64(%rbx), %zmm6, %zmm8
  vpaddb (%rbx), %zmm7, %zmm7
  vpaddb %zmm8, %zmm3, %zmm3
  addq $24, %r9
  vpsrlw $4, %zmm8, %zmm6
  vpaddb %zmm6, %zmm5, %zmm5
  vpsrlw $4, %zmm7, %zmm8
  vpaddb %zmm7, %zmm2, %zmm2
  vpaddb %zmm8, %zmm4, %zmm4
  decl %eax
  jne Lfastpq_dsa_product2_avx512_terms
  vpsrlw $4, %zmm2, %zmm6
  vpandd %zmm0, %zmm6, %zmm7
  vpsubb %zmm7, %zmm4, %zmm8
  vpsllw $4, %zmm8, %zmm7
  vpxord (%r8), %zmm8, %zmm6
  vpsrlw $4, %zmm3, %zmm4
  vpandd %zmm0, %zmm4, %zmm4
  vpsubb %zmm4, %zmm5, %zmm8
  vpsllw $4, %zmm8, %zmm0
  vpaddb 64(%r8), %zmm6, %zmm4
  vpandd %zmm1, %zmm0, %zmm5
  vpsubb %zmm5, %zmm3, %zmm3
  vmovdqa64 %zmm4, 128(%r11)
  vpandd %zmm1, %zmm7, %zmm1
  vpsubb %zmm1, %zmm2, %zmm0
  vpxord (%r8), %zmm0, %zmm7
  vpaddb 64(%r8), %zmm7, %zmm4
  vpxord (%r8), %zmm8, %zmm2
  vpxord (%r8), %zmm3, %zmm8
  vpaddb 64(%r8), %zmm8, %zmm0
  vpaddb 64(%r8), %zmm2, %zmm2
  vmovdqa64 %zmm0, 64(%r11)
  vmovdqa64 %zmm2, 192(%r11)
  vmovdqa64 %zmm4, (%r11)
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %rbx
  leaq 8(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  retq
FASTP_END fastpq_dsa_product2_avx512

FASTP_TEXT fastpq_dsa_eta4_avx512
/* (s, in, count): RejBoundedPoly on 136 bytes. Stores start at index count; returns the new count, clamped to 256. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_eta4_avx512
  movabsq $1085102592571150095, %r9
  vmovq %r9, %xmm3
  kmovq Ldsa_avx512_c2(%rip), %k1
  vpbroadcastq %xmm3, %zmm1
  movabsq $651061555542690057, %r10
  vmovq %r10, %xmm7
  vpbroadcastq %xmm7, %zmm2
  vmovdqa64 Ldsa_avx512_c19(%rip), %zmm0
  movl $256, %r11d
  vpmovzxbw (%rsi), %zmm3
  vpsllw $4, %zmm3, %zmm25
  vpmovzxbw 96(%rsi), %zmm14
  vpsllw $4, %zmm14, %zmm20
  vpternlogd $168, %zmm1, %zmm25, %zmm3
  vpcmpb $1, %zmm2, %zmm3, %k7
  kmovq %k7, %r8
  popcntq %r8, %rax
  vpmovzxbw 32(%rsi), %zmm10
  vpsllw $4, %zmm10, %zmm22
  vpternlogd $168, %zmm1, %zmm22, %zmm10
  vpcmpb $1, %zmm2, %zmm10, %k4
  vpmovzxbw 64(%rsi), %zmm28
  vpsllw $4, %zmm28, %zmm29
  vpternlogd $168, %zmm1, %zmm29, %zmm28
  kmovq %k4, %r10
  vpternlogd $168, %zmm1, %zmm20, %zmm14
  vpshufb %zmm3, %zmm0, %zmm6
  movl $256, %r9d
  vpshufb %zmm28, %zmm0, %zmm5
  vpshufb %zmm10, %zmm0, %zmm25
  vpcompressb %zmm25, %zmm12{%k4}{z}
  vpcompressb %zmm6, %zmm4{%k7}{z}
  vmovdqu64 %zmm4, (%rdi,%rdx,1)
  vpshufb %zmm14, %zmm0, %zmm23
  vpmovzxbw 128(%rsi), %zmm8
  addq %rax, %rdx
  cmpq %r11, %rdx
  cmovaq %r11, %rdx
  vmovdqu64 %zmm12, (%rdi,%rdx,1)
  popcntq %r10, %r10
  vpcmpb $1, %zmm2, %zmm14, %k4
  addq %r10, %rdx
  movl $256, %ecx
  cmpq %rcx, %rdx
  cmovaq %rcx, %rdx
  kmovq %k4, %r8
  vpsllw $4, %zmm8, %zmm25
  vpternlogd $168, %zmm1, %zmm25, %zmm8
  vpcmpb $1, %zmm2, %zmm28, %k3
  vpcompressb %zmm5, %zmm3{%k3}{z}
  vpshufb %zmm8, %zmm0, %zmm22
  movl $256, %eax
  vmovdqu64 %zmm3, (%rdi,%rdx,1)
  kmovq %k3, %r11
  popcntq %r11, %r11
  vpcmpb $1, %zmm2, %zmm8, %k5{%k1}
  vpcompressb %zmm23, %zmm6{%k4}{z}
  addq %r11, %rdx
  vpcompressb %zmm22, %zmm29{%k5}{z}
  cmpq %rax, %rdx
  cmovaq %rax, %rdx
  vmovdqu64 %zmm6, (%rdi,%rdx,1)
  popcntq %r8, %r10
  kmovq %k5, %rsi
  addq %r10, %rdx
  cmpq %r9, %rdx
  cmovaq %r9, %rdx
  vmovdqu64 %zmm29, (%rdi,%rdx,1)
  popcntq %rsi, %r10
  addq %r10, %rdx
  movl $256, %ecx
  cmpq %rcx, %rdx
  cmovaq %rcx, %rdx
  movq %rdx, %rax
  retq
FASTP_END fastpq_dsa_eta4_avx512

FASTP_TEXT fastpq_dsa_pack_eta4_avx512
/* (out, s): BitPack(s, 4, 4). */
  .p2align 6
FASTP_LOCAL fastpq_dsa_pack_eta4_avx512
  vmovdqa64 Ldsa_avx512_c14(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c20(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c13(%rip), %zmm2
  vpsubb (%rsi), %zmm0, %zmm3
  vpsubb 64(%rsi), %zmm0, %zmm4
  vpsubb 128(%rsi), %zmm0, %zmm5
  vpsubb 192(%rsi), %zmm0, %zmm0
  vpmaddubsw %zmm1, %zmm3, %zmm3
  vpmaddubsw %zmm1, %zmm4, %zmm4
  vpmaddubsw %zmm1, %zmm5, %zmm5
  vpmaddubsw %zmm1, %zmm0, %zmm0
  vpackuswb %zmm4, %zmm3, %zmm1
  vpermd %zmm1, %zmm2, %zmm1
  vpackuswb %zmm0, %zmm5, %zmm0
  vpermd %zmm0, %zmm2, %zmm0
  vmovdqu64 %zmm1, (%rdi)
  vmovdqu64 %zmm0, 64(%rdi)
  retq
FASTP_END fastpq_dsa_pack_eta4_avx512

FASTP_TEXT fastpq_dsa_windows4_avx512
/* (out, packed): the window, 640 bytes, from BitPack(s, 4, 4); returns 1 if a field is above 8. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows4_avx512
  vmovdqa64 Ldsa_avx512_c22(%rip), %zmm0
  vpxord %zmm1, %zmm1, %zmm1
  movl $2, %eax
  .p2align 4
Lfastpq_dsa_windows4_avx512_entries:
  vpmovzxbw (%rsi), %zmm29
  vpsllw $4, %zmm29, %zmm2
  vpternlogd $168, Ldsa_avx512_c21(%rip), %zmm2, %zmm29
  vpmaxub %zmm29, %zmm1, %zmm15
  vpmovzxbw 64(%rsi), %zmm13
  vpsllw $4, %zmm13, %zmm25
  vpternlogd $168, Ldsa_avx512_c21(%rip), %zmm25, %zmm13
  vpsubb %zmm29, %zmm0, %zmm4
  vpsllw $4, %zmm4, %zmm23
  vpsllw $4, %zmm29, %zmm8
  vpord %zmm23, %zmm13, %zmm19
  vpsubb %zmm13, %zmm0, %zmm24
  vpord %zmm8, %zmm24, %zmm10
  vpsllw $4, %zmm13, %zmm12
  vmovdqa64 %zmm10, 128(%rdi)
  vpsllw $4, %zmm24, %zmm22
  vpord %zmm22, %zmm4, %zmm11
  vmovdqa64 %zmm11, 512(%rdi)
  vpmaxub %zmm13, %zmm15, %zmm1
  vmovdqa64 %zmm11, (%rdi)
  vpord %zmm12, %zmm29, %zmm9
  vmovdqa64 %zmm9, 256(%rdi)
  vmovdqa64 %zmm19, 384(%rdi)
  addq $64, %rdi
  addq $32, %rsi
  decl %eax
  jne Lfastpq_dsa_windows4_avx512_entries
  vpcmpub $6, %zmm0, %zmm1, %k5
  kmovq %k5, %rax
  negq %rax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_windows4_avx512

FASTP_TEXT fastpq_dsa_product4_avx512
/* Stores beta + 1 + c s or beta + 1 - c s at r11, from the addresses at r9, each plus r10. The vectors at r8 select the sign
 * and the order. Two bytewise sums are combined in 16 bits. rdi, rsi and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_product4_avx512
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  vmovdqa64 Ldsa_avx512_c23(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c17(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c18(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c24(%rip), %zmm3
  leaq 200(%r9), %rax
  vmovq (%r9), %xmm7
  vmovq %xmm7, %rdx
  addq $8, %r9
  addq %r10, %rdx
  vmovq (%r9), %xmm13
  addq $8, %r9
  vmovq (%rax), %xmm6
  vmovq %xmm6, %rcx
  addq %r10, %rcx
  vmovdqu64 (%rcx), %zmm8
  vmovq %xmm13, %rbx
  addq %r10, %rbx
  vmovdqu64 64(%rbx), %zmm13
  vpsrlw $4, %zmm8, %zmm6
  vpsrlw $4, %zmm13, %zmm12
  vmovdqu64 64(%rdx), %zmm16
  vpaddb %zmm13, %zmm16, %zmm5
  vmovdqu64 (%rbx), %zmm15
  vmovdqu64 (%rdx), %zmm9
  vpaddb %zmm15, %zmm9, %zmm4
  vpsrlw $4, %zmm9, %zmm7
  vpsrlw $4, %zmm15, %zmm10
  vpsrlw $4, %zmm16, %zmm11
  vpaddb %zmm10, %zmm7, %zmm10
  vmovdqu64 64(%rcx), %zmm9
  vpsrlw $4, %zmm9, %zmm7
  vpaddb %zmm12, %zmm11, %zmm11
  movl $23, %ecx
  addq $8, %rax
  .p2align 4
Lfastpq_dsa_product4_avx512_terms:
  vmovq (%rax), %xmm13
  vmovq (%r9), %xmm12
  addq $8, %rax
  addq $8, %r9
  vmovq %xmm13, %rdx
  addq %r10, %rdx
  vmovdqu64 (%rdx), %zmm16
  vmovdqu64 64(%rdx), %zmm15
  vpsrlw $4, %zmm15, %zmm13
  vmovq %xmm12, %rbx
  vpaddb %zmm15, %zmm9, %zmm9
  vpsrlw $4, %zmm16, %zmm14
  addq %r10, %rbx
  vmovdqu64 64(%rbx), %zmm15
  vpaddb %zmm15, %zmm5, %zmm5
  vmovdqu64 (%rbx), %zmm12
  vpaddb %zmm12, %zmm4, %zmm4
  vpaddb %zmm14, %zmm6, %zmm6
  vpsrlw $4, %zmm12, %zmm14
  vpsrlw $4, %zmm15, %zmm12
  vpaddb %zmm12, %zmm11, %zmm11
  vpaddb %zmm13, %zmm7, %zmm7
  vpaddb %zmm14, %zmm10, %zmm10
  vpaddb %zmm16, %zmm8, %zmm8
  decl %ecx
  jne Lfastpq_dsa_product4_avx512_terms
  vpsrlw $4, %zmm4, %zmm12
  vpandd %zmm0, %zmm12, %zmm16
  vpsubb %zmm16, %zmm10, %zmm12
  vpxord (%r8), %zmm12, %zmm10
  vpsrlw $4, %zmm8, %zmm15
  vpandd %zmm0, %zmm15, %zmm14
  vpsubb %zmm14, %zmm6, %zmm6
  vpsllw $4, %zmm6, %zmm15
  vpsrlw $4, %zmm9, %zmm14
  vpandd %zmm1, %zmm15, %zmm13
  vpsubb %zmm13, %zmm8, %zmm8
  vpsllw $4, %zmm12, %zmm12
  vpsrlw $4, %zmm5, %zmm15
  vpandd %zmm0, %zmm15, %zmm16
  vpsubb %zmm16, %zmm11, %zmm11
  vpandd %zmm1, %zmm12, %zmm12
  vpandd %zmm0, %zmm14, %zmm14
  vpsubb %zmm12, %zmm4, %zmm15
  vpsubb %zmm14, %zmm7, %zmm14
  vpxord (%r8), %zmm15, %zmm13
  vpaddb 64(%r8), %zmm10, %zmm10
  vpxord (%r8), %zmm8, %zmm8
  vpaddb 128(%r8), %zmm8, %zmm4
  vpsllw $4, %zmm14, %zmm12
  vpxord (%r8), %zmm6, %zmm16
  vpaddb 64(%r8), %zmm13, %zmm13
  vpermd %zmm13, %zmm2, %zmm13
  vpandd %zmm1, %zmm12, %zmm6
  vpermd %zmm4, %zmm2, %zmm12
  vpsllw $4, %zmm11, %zmm0
  vpsubb %zmm6, %zmm9, %zmm7
  vpunpcklbw %zmm12, %zmm13, %zmm4
  vpermd %zmm10, %zmm2, %zmm9
  vpandd %zmm1, %zmm0, %zmm15
  vpxord (%r8), %zmm11, %zmm8
  vpmaddubsw %zmm3, %zmm4, %zmm11
  vpaddb 128(%r8), %zmm16, %zmm6
  vpermd %zmm6, %zmm2, %zmm6
  vpunpckhbw %zmm6, %zmm9, %zmm10
  vpxord (%r8), %zmm14, %zmm4
  vpaddb 128(%r8), %zmm4, %zmm4
  vpermd %zmm4, %zmm2, %zmm0
  vpaddb 64(%r8), %zmm8, %zmm4
  vpxord (%r8), %zmm7, %zmm1
  vpaddb 128(%r8), %zmm1, %zmm16
  vpermd %zmm4, %zmm2, %zmm14
  vpunpckhbw %zmm0, %zmm14, %zmm8
  vpunpcklbw %zmm0, %zmm14, %zmm4
  vpunpcklbw %zmm6, %zmm9, %zmm6
  vpunpckhbw %zmm12, %zmm13, %zmm13
  vpmaddubsw %zmm3, %zmm13, %zmm9
  vpmaddubsw %zmm3, %zmm6, %zmm12
  vpmaddubsw %zmm3, %zmm4, %zmm4
  vpmaddubsw %zmm3, %zmm10, %zmm14
  vmovdqa64 %zmm11, (%r11)
  vpsubb %zmm15, %zmm5, %zmm11
  vpxord (%r8), %zmm11, %zmm5
  vpmaddubsw %zmm3, %zmm8, %zmm6
  vmovdqa64 %zmm14, 320(%r11)
  vpermd %zmm16, %zmm2, %zmm10
  vpaddb 64(%r8), %zmm5, %zmm1
  vpermd %zmm1, %zmm2, %zmm7
  vpunpcklbw %zmm10, %zmm7, %zmm15
  vpmaddubsw %zmm3, %zmm15, %zmm11
  vmovdqa64 %zmm9, 64(%r11)
  vpunpckhbw %zmm10, %zmm7, %zmm15
  vpmaddubsw %zmm3, %zmm15, %zmm14
  vmovdqa64 %zmm4, 384(%r11)
  vmovdqa64 %zmm11, 128(%r11)
  vmovdqa64 %zmm6, 448(%r11)
  vmovdqa64 %zmm12, 256(%r11)
  vmovdqa64 %zmm14, 192(%r11)
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %rbx
  leaq 8(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  retq
FASTP_END fastpq_dsa_product4_avx512

FASTP_TEXT fastpq_dsa_transform_avx512
/* Stores hat at rdi, |x| <= 8.2 q; rax and r10 are preserved. The polynomial is in zmm0 to zmm15, |x| <= 2^19. */
  .p2align 6
FASTP_STATIC fastpq_dsa_transform_avx512
  vmovdqa64 Ldsa_avx512_c27(%rip), %zmm17
  kmovq Ldsa_avx512_c25(%rip), %k1
  vmovdqa64 Ldsa_avx512_c26(%rip), %zmm16
  vmovdqa64 Ldsa_avx512_c28(%rip), %zmm18
  leaq Ldsa_avx512_forward(%rip), %rcx
  vpmuldq (%rcx){1to8}, %zmm13, %zmm26
  vmovshdup %zmm9, %zmm23
  vmovshdup %zmm13, %zmm25
  vpmulld 4(%rcx){1to16}, %zmm11, %zmm27
  vpmuldq (%rcx){1to8}, %zmm23, %zmm23
  vmovshdup %zmm11, %zmm20
  vpmuldq (%rcx){1to8}, %zmm20, %zmm19
  vpmuldq (%rcx){1to8}, %zmm9, %zmm24
  vmovshdup %zmm24, %zmm23{%k1}
  vmovshdup %zmm8, %zmm20
  vpmuldq (%rcx){1to8}, %zmm8, %zmm24
  vpmulld 4(%rcx){1to16}, %zmm8, %zmm8
  vpmuldq (%rcx){1to8}, %zmm20, %zmm22
  vpmulld %zmm16, %zmm23, %zmm23
  vpmuldq (%rcx){1to8}, %zmm25, %zmm25
  vmovshdup %zmm24, %zmm22{%k1}
  vpmuldq (%rcx){1to8}, %zmm11, %zmm24
  vpmulld %zmm16, %zmm22, %zmm11
  vpmuldq (%rcx){1to8}, %zmm10, %zmm21
  vmovshdup %zmm10, %zmm20
  vmovshdup %zmm26, %zmm25{%k1}
  vpmulld %zmm16, %zmm25, %zmm26
  vpmulld 4(%rcx){1to16}, %zmm9, %zmm9
  vpsubd %zmm23, %zmm9, %zmm22
  vmovshdup %zmm24, %zmm19{%k1}
  vpsubd %zmm11, %zmm8, %zmm25
  vpmulld 4(%rcx){1to16}, %zmm13, %zmm23
  vpmuldq (%rcx){1to8}, %zmm12, %zmm8
  vpmulld %zmm16, %zmm19, %zmm11
  vpmuldq (%rcx){1to8}, %zmm14, %zmm19
  vmovshdup %zmm12, %zmm24
  vpmulld 4(%rcx){1to16}, %zmm12, %zmm12
  vpmuldq (%rcx){1to8}, %zmm20, %zmm9
  vmovshdup %zmm14, %zmm20
  vmovshdup %zmm21, %zmm9{%k1}
  vpsubd %zmm11, %zmm27, %zmm27
  vpsubd %zmm26, %zmm23, %zmm13
  vpmuldq (%rcx){1to8}, %zmm20, %zmm20
  vmovshdup %zmm19, %zmm20{%k1}
  vpmulld %zmm16, %zmm9, %zmm11
  vpmulld %zmm16, %zmm20, %zmm23
  vpaddd %zmm13, %zmm5, %zmm19
  vpmuldq (%rcx){1to8}, %zmm24, %zmm21
  vmovshdup %zmm8, %zmm21{%k1}
  vpmulld 4(%rcx){1to16}, %zmm14, %zmm14
  vpmulld 12(%rcx){1to16}, %zmm19, %zmm26
  vpmulld 4(%rcx){1to16}, %zmm10, %zmm8
  vpaddd %zmm25, %zmm0, %zmm9
  vpmuldq 8(%rcx){1to8}, %zmm19, %zmm24
  vpsubd %zmm25, %zmm0, %zmm0
  vmovshdup %zmm19, %zmm25
  vpaddd %zmm27, %zmm3, %zmm20
  vpsubd %zmm23, %zmm14, %zmm23
  vpsubd %zmm27, %zmm3, %zmm3
  vpmulld %zmm16, %zmm21, %zmm21
  vpsubd %zmm11, %zmm8, %zmm14
  vpaddd %zmm23, %zmm6, %zmm8
  vmovshdup %zmm8, %zmm10
  vpmuldq 8(%rcx){1to8}, %zmm25, %zmm11
  vpsubd %zmm13, %zmm5, %zmm27
  vmovshdup %zmm15, %zmm5
  vpmuldq (%rcx){1to8}, %zmm5, %zmm13
  vpmuldq (%rcx){1to8}, %zmm15, %zmm19
  vmovshdup %zmm19, %zmm13{%k1}
  vpsubd %zmm23, %zmm6, %zmm23
  vpmulld 12(%rcx){1to16}, %zmm8, %zmm25
  vmovshdup %zmm24, %zmm11{%k1}
  vpmulld %zmm16, %zmm13, %zmm13
  vpmulld 4(%rcx){1to16}, %zmm15, %zmm15
  vpmuldq 8(%rcx){1to8}, %zmm10, %zmm5
  vpaddd %zmm14, %zmm2, %zmm10
  vpsubd %zmm14, %zmm2, %zmm2
  vpmulld %zmm16, %zmm11, %zmm11
  vpaddd %zmm22, %zmm1, %zmm19
  vpsubd %zmm11, %zmm26, %zmm11
  vpsubd %zmm13, %zmm15, %zmm26
  vpaddd %zmm11, %zmm19, %zmm13
  vpmuldq 8(%rcx){1to8}, %zmm8, %zmm8
  vpaddd %zmm26, %zmm7, %zmm14
  vmovshdup %zmm14, %zmm15
  vpsubd %zmm21, %zmm12, %zmm24
  vpsubd %zmm11, %zmm19, %zmm11
  vpaddd %zmm24, %zmm4, %zmm19
  vpsubd %zmm22, %zmm1, %zmm1
  vpsubd %zmm24, %zmm4, %zmm4
  vpmuldq 8(%rcx){1to8}, %zmm15, %zmm22
  vpmuldq 8(%rcx){1to8}, %zmm14, %zmm15
  vpmulld 12(%rcx){1to16}, %zmm14, %zmm14
  vmovshdup %zmm23, %zmm21
  vpmuldq 16(%rcx){1to8}, %zmm23, %zmm12
  vmovshdup %zmm8, %zmm5{%k1}
  vpmulld 20(%rcx){1to16}, %zmm23, %zmm6
  vpmuldq 16(%rcx){1to8}, %zmm21, %zmm23
  vmovshdup %zmm12, %zmm23{%k1}
  vpmulld %zmm16, %zmm5, %zmm24
  vmovshdup %zmm15, %zmm22{%k1}
  vpmulld 20(%rcx){1to16}, %zmm27, %zmm15
  vpmuldq 16(%rcx){1to8}, %zmm27, %zmm12
  vpsubd %zmm26, %zmm7, %zmm7
  vpsubd %zmm24, %zmm25, %zmm24
  vpaddd %zmm24, %zmm10, %zmm21
  vpmuldq 8(%rcx){1to8}, %zmm19, %zmm26
  vpmulld %zmm16, %zmm22, %zmm5
  vpmulld %zmm16, %zmm23, %zmm22
  vpsubd %zmm22, %zmm6, %zmm22
  vmovshdup %zmm27, %zmm23
  vmovshdup %zmm19, %zmm6
  vpmuldq 16(%rcx){1to8}, %zmm23, %zmm25
  vpmuldq 8(%rcx){1to8}, %zmm6, %zmm23
  vmovshdup %zmm12, %zmm25{%k1}
  vpmulld 12(%rcx){1to16}, %zmm19, %zmm8
  vpmuldq 16(%rcx){1to8}, %zmm7, %zmm27
  vmovshdup %zmm26, %zmm23{%k1}
  vpmulld 20(%rcx){1to16}, %zmm4, %zmm6
  vpsubd %zmm24, %zmm10, %zmm10
  vpmuldq 16(%rcx){1to8}, %zmm4, %zmm26
  vpmulld %zmm16, %zmm25, %zmm25
  vmovshdup %zmm4, %zmm12
  vpmuldq 16(%rcx){1to8}, %zmm12, %zmm12
  vpmulld 36(%rcx){1to16}, %zmm10, %zmm4
  vmovshdup %zmm26, %zmm12{%k1}
  vpmulld %zmm16, %zmm12, %zmm24
  vpsubd %zmm24, %zmm6, %zmm12
  vpmulld %zmm16, %zmm23, %zmm19
  vpsubd %zmm5, %zmm14, %zmm14
  vpsubd %zmm19, %zmm8, %zmm24
  vpaddd %zmm14, %zmm20, %zmm6
  vpsubd %zmm14, %zmm20, %zmm20
  vmovshdup %zmm7, %zmm5
  vpmuldq 16(%rcx){1to8}, %zmm5, %zmm8
  vmovshdup %zmm27, %zmm8{%k1}
  vpmuldq 24(%rcx){1to8}, %zmm6, %zmm5
  vpaddd %zmm24, %zmm9, %zmm19
  vpsubd %zmm25, %zmm15, %zmm26
  vpaddd %zmm26, %zmm1, %zmm15
  vmovshdup %zmm6, %zmm23
  vpmuldq 24(%rcx){1to8}, %zmm23, %zmm23
  vpmulld %zmm16, %zmm8, %zmm8
  vmovshdup %zmm5, %zmm23{%k1}
  vpmuldq 32(%rcx){1to8}, %zmm10, %zmm5
  vpmulld 20(%rcx){1to16}, %zmm7, %zmm7
  vmovshdup %zmm10, %zmm14
  vmovshdup %zmm21, %zmm27
  vmovshdup %zmm20, %zmm25
  vpsubd %zmm8, %zmm7, %zmm8
  vpmuldq 24(%rcx){1to8}, %zmm21, %zmm7
  vpmuldq 24(%rcx){1to8}, %zmm27, %zmm27
  vpmulld %zmm16, %zmm23, %zmm23
  vpmuldq 32(%rcx){1to8}, %zmm25, %zmm25
  vpmuldq 32(%rcx){1to8}, %zmm14, %zmm10
  vpsubd %zmm26, %zmm1, %zmm1
  vpaddd %zmm8, %zmm3, %zmm26
  vpsubd %zmm8, %zmm3, %zmm3
  vpmuldq 40(%rcx){1to8}, %zmm26, %zmm8
  vmovshdup %zmm7, %zmm27{%k1}
  vpmulld 28(%rcx){1to16}, %zmm6, %zmm14
  vmovshdup %zmm5, %zmm10{%k1}
  vpaddd %zmm22, %zmm2, %zmm6
  vpsubd %zmm22, %zmm2, %zmm2
  vpmuldq 32(%rcx){1to8}, %zmm20, %zmm5
  vmovshdup %zmm5, %zmm25{%k1}
  vmovshdup %zmm26, %zmm7
  vpsubd %zmm24, %zmm9, %zmm9
  vpaddd %zmm12, %zmm0, %zmm5
  vpsubd %zmm12, %zmm0, %zmm0
  vpmulld %zmm16, %zmm27, %zmm24
  vpmuldq 40(%rcx){1to8}, %zmm7, %zmm27
  vpmulld 28(%rcx){1to16}, %zmm21, %zmm22
  vpsubd %zmm24, %zmm22, %zmm21
  vpsubd %zmm23, %zmm14, %zmm23
  vpmulld 36(%rcx){1to16}, %zmm20, %zmm22
  vmovshdup %zmm8, %zmm27{%k1}
  vpmulld %zmm16, %zmm27, %zmm20
  vpmulld %zmm16, %zmm25, %zmm24
  vpmulld 44(%rcx){1to16}, %zmm6, %zmm25
  vpmulld 44(%rcx){1to16}, %zmm26, %zmm7
  vpsubd %zmm20, %zmm7, %zmm7
  vmovshdup %zmm3, %zmm12
  vpmulld %zmm16, %zmm10, %zmm27
  vpsubd %zmm24, %zmm22, %zmm26
  vpsubd %zmm23, %zmm13, %zmm10
  vpsubd %zmm27, %zmm4, %zmm24
  vpmuldq 48(%rcx){1to8}, %zmm2, %zmm22
  vmovshdup %zmm2, %zmm27
  vpsubd %zmm26, %zmm11, %zmm8
  vpaddd %zmm26, %zmm11, %zmm20
  vmovshdup %zmm6, %zmm4
  vpmuldq 40(%rcx){1to8}, %zmm4, %zmm26
  vpmuldq 48(%rcx){1to8}, %zmm27, %zmm27
  vmovshdup %zmm22, %zmm27{%k1}
  vpmulld %zmm16, %zmm27, %zmm27
  vpaddd %zmm23, %zmm13, %zmm22
  vmovshdup %zmm22, %zmm23
  vpmulld 52(%rcx){1to16}, %zmm2, %zmm14
  vpmuldq 40(%rcx){1to8}, %zmm6, %zmm6
  vmovshdup %zmm6, %zmm26{%k1}
  vpmuldq 56(%rcx){1to8}, %zmm23, %zmm23
  vpmulld 60(%rcx){1to16}, %zmm22, %zmm6
  vmovshdup %zmm20, %zmm11
  vpmuldq 48(%rcx){1to8}, %zmm3, %zmm4
  vpmulld 52(%rcx){1to16}, %zmm3, %zmm3
  vpaddd %zmm21, %zmm19, %zmm13
  vpmuldq 56(%rcx){1to8}, %zmm22, %zmm2
  vpmuldq 48(%rcx){1to8}, %zmm12, %zmm12
  vmovshdup %zmm4, %zmm12{%k1}
  vmovshdup %zmm2, %zmm23{%k1}
  vpmulld %zmm16, %zmm23, %zmm4
  vpsubd %zmm4, %zmm6, %zmm2
  vpsubd %zmm21, %zmm19, %zmm6
  vpsubd %zmm27, %zmm14, %zmm23
  vmovshdup %zmm8, %zmm21
  vpmulld %zmm16, %zmm12, %zmm14
  vpsubd %zmm24, %zmm9, %zmm4
  vpaddd %zmm24, %zmm9, %zmm24
  vpmuldq 72(%rcx){1to8}, %zmm20, %zmm9
  vpaddd %zmm7, %zmm15, %zmm19
  vpsubd %zmm7, %zmm15, %zmm7
  vmovshdup %zmm10, %zmm27
  vmovshdup %zmm19, %zmm12
  vpmulld 76(%rcx){1to16}, %zmm20, %zmm22
  vpsubd %zmm14, %zmm3, %zmm14
  vmovshdup %zmm7, %zmm3
  vpmuldq 96(%rcx){1to8}, %zmm7, %zmm15
  vpmulld %zmm16, %zmm26, %zmm20
  vpmuldq 72(%rcx){1to8}, %zmm11, %zmm11
  vmovshdup %zmm9, %zmm11{%k1}
  vpmuldq 96(%rcx){1to8}, %zmm3, %zmm9
  vpaddd %zmm14, %zmm1, %zmm3
  vpmuldq 64(%rcx){1to8}, %zmm27, %zmm26
  vpmuldq 80(%rcx){1to8}, %zmm8, %zmm27
  vpmulld 84(%rcx){1to16}, %zmm8, %zmm8
  vpmulld %zmm16, %zmm11, %zmm11
  vpsubd %zmm11, %zmm22, %zmm11
  vpmuldq 88(%rcx){1to8}, %zmm19, %zmm22
  vmovshdup %zmm15, %zmm9{%k1}
  vpmulld %zmm16, %zmm9, %zmm15
  vpmuldq 64(%rcx){1to8}, %zmm10, %zmm9
  vpmuldq 80(%rcx){1to8}, %zmm21, %zmm21
  vmovshdup %zmm27, %zmm21{%k1}
  vpsubd %zmm23, %zmm0, %zmm27
  vpmulld %zmm16, %zmm21, %zmm21
  vpsubd %zmm20, %zmm25, %zmm20
  vpsubd %zmm20, %zmm5, %zmm25
  vmovshdup %zmm9, %zmm26{%k1}
  vpaddd %zmm20, %zmm5, %zmm20
  vpaddd %zmm2, %zmm13, %zmm9
  vpmulld 100(%rcx){1to16}, %zmm7, %zmm7
  vpsubd %zmm2, %zmm13, %zmm13
  vpmulld %zmm16, %zmm26, %zmm2
  vpaddd %zmm23, %zmm0, %zmm23
  vpmuldq 104(%rcx){1to8}, %zmm3, %zmm0
  vpsubd %zmm15, %zmm7, %zmm7
  vpsubd %zmm21, %zmm8, %zmm21
  vpaddd %zmm11, %zmm24, %zmm8
  vpmulld 68(%rcx){1to16}, %zmm10, %zmm10
  vpsubd %zmm14, %zmm1, %zmm1
  vpmuldq 88(%rcx){1to8}, %zmm12, %zmm12
  vmovshdup %zmm22, %zmm12{%k1}
  vpmulld %zmm16, %zmm12, %zmm15
  vpsubd %zmm11, %zmm24, %zmm24
  vpaddd %zmm7, %zmm25, %zmm5
  vpaddd %zmm21, %zmm4, %zmm11
  vpmulld 92(%rcx){1to16}, %zmm19, %zmm14
  vpsubd %zmm15, %zmm14, %zmm15
  vshufi64x2 $238, %zmm13, %zmm9, %zmm19
  vpmuldq 112(%rcx){1to8}, %zmm1, %zmm12
  vpsubd %zmm7, %zmm25, %zmm22
  vmovshdup %zmm1, %zmm26
  vmovshdup %zmm3, %zmm7
  vmovshdup 256(%rcx), %zmm25
  vpmulld 108(%rcx){1to16}, %zmm3, %zmm3
  vpsubd %zmm2, %zmm10, %zmm10
  vpaddd %zmm10, %zmm6, %zmm14
  vpsubd %zmm10, %zmm6, %zmm10
  vpmuldq 104(%rcx){1to8}, %zmm7, %zmm6
  vmovshdup %zmm0, %zmm6{%k1}
  vpmuldq 112(%rcx){1to8}, %zmm26, %zmm26
  vmovshdup %zmm12, %zmm26{%k1}
  vshufi64x2 $68, %zmm24, %zmm8, %zmm2
  vpsubd %zmm21, %zmm4, %zmm21
  vshufi64x2 $238, %zmm24, %zmm8, %zmm8
  vmovshdup %zmm8, %zmm7
  vpmuldq 256(%rcx), %zmm7, %zmm4
  vpsubd %zmm15, %zmm20, %zmm7
  vshufi64x2 $68, %zmm13, %zmm9, %zmm13
  vpmulld 116(%rcx){1to16}, %zmm1, %zmm12
  vpaddd %zmm15, %zmm20, %zmm20
  vpmulld %zmm16, %zmm6, %zmm15
  vpsubd %zmm15, %zmm3, %zmm9
  vshufi64x2 $238, %zmm22, %zmm5, %zmm24
  vpmulld %zmm16, %zmm26, %zmm26
  vpsubd %zmm26, %zmm12, %zmm12
  vpaddd %zmm12, %zmm27, %zmm0
  vshufi64x2 $68, %zmm21, %zmm11, %zmm3
  vpsubd %zmm12, %zmm27, %zmm26
  vpmulld %zmm25, %zmm8, %zmm1
  vshufi64x2 $238, %zmm21, %zmm11, %zmm11
  vshufi64x2 $68, %zmm10, %zmm14, %zmm15
  vshufi64x2 $238, %zmm26, %zmm0, %zmm12
  vshufi64x2 $238, %zmm10, %zmm14, %zmm6
  vmovshdup %zmm6, %zmm25
  vmovshdup 128(%rcx), %zmm27
  vshufi64x2 $68, %zmm7, %zmm20, %zmm10
  vpmuldq 256(%rcx), %zmm8, %zmm21
  vmovshdup %zmm21, %zmm4{%k1}
  vpmulld %zmm16, %zmm4, %zmm4
  vpsubd %zmm4, %zmm1, %zmm4
  vshufi64x2 $68, %zmm26, %zmm0, %zmm0
  vmovshdup 384(%rcx), %zmm26
  vshufi64x2 $238, %zmm7, %zmm20, %zmm21
  vpmuldq 192(%rcx), %zmm25, %zmm8
  vshufi64x2 $68, %zmm22, %zmm5, %zmm5
  vmovshdup %zmm11, %zmm14
  vmovshdup %zmm12, %zmm7
  vpmuldq 320(%rcx), %zmm14, %zmm14
  vpmulld %zmm27, %zmm19, %zmm20
  vpmuldq 576(%rcx), %zmm7, %zmm22
  vpmulld %zmm26, %zmm21, %zmm7
  vmovshdup 192(%rcx), %zmm26
  vpaddd %zmm9, %zmm23, %zmm25
  vmovshdup %zmm19, %zmm27
  vpsubd %zmm9, %zmm23, %zmm23
  vpmuldq 384(%rcx), %zmm21, %zmm9
  vpmuldq 128(%rcx), %zmm19, %zmm19
  vpmulld %zmm26, %zmm6, %zmm26
  vpmuldq 128(%rcx), %zmm27, %zmm27
  vmovshdup %zmm19, %zmm27{%k1}
  vpmulld %zmm16, %zmm27, %zmm19
  vpsubd %zmm19, %zmm20, %zmm27
  vmovshdup %zmm21, %zmm21
  vmovshdup 512(%rcx), %zmm20
  vmovshdup 576(%rcx), %zmm19
  vpmuldq 192(%rcx), %zmm6, %zmm6
  vmovshdup %zmm6, %zmm8{%k1}
  vpmuldq 576(%rcx), %zmm12, %zmm6
  vpmuldq 384(%rcx), %zmm21, %zmm1
  vmovshdup %zmm9, %zmm1{%k1}
  vmovshdup %zmm6, %zmm22{%k1}
  vpmuldq 320(%rcx), %zmm11, %zmm6
  vpmulld %zmm16, %zmm1, %zmm9
  vpmulld %zmm16, %zmm8, %zmm8
  vpsubd %zmm8, %zmm26, %zmm8
  vpsubd %zmm9, %zmm7, %zmm9
  vpmulld %zmm19, %zmm12, %zmm7
  vshufi64x2 $238, %zmm23, %zmm25, %zmm1
  vpaddd %zmm27, %zmm13, %zmm19
  vpsubd %zmm27, %zmm13, %zmm13
  vmovshdup %zmm6, %zmm14{%k1}
  vpsubd %zmm8, %zmm15, %zmm26
  vpaddd %zmm8, %zmm15, %zmm8
  vpmulld %zmm20, %zmm1, %zmm20
  vmovshdup 320(%rcx), %zmm6
  vpsubd %zmm4, %zmm2, %zmm27
  vpmulld %zmm16, %zmm14, %zmm12
  vmovshdup %zmm1, %zmm14
  vpmuldq 448(%rcx), %zmm24, %zmm21
  vpmuldq 512(%rcx), %zmm1, %zmm1
  vpmulld %zmm6, %zmm11, %zmm11
  vshufi64x2 $221, %zmm26, %zmm8, %zmm6
  vpsubd %zmm12, %zmm11, %zmm11
  vpmuldq 512(%rcx), %zmm14, %zmm12
  vmovshdup %zmm1, %zmm12{%k1}
  vshufi64x2 $136, %zmm26, %zmm8, %zmm1
  vshufi64x2 $68, %zmm23, %zmm25, %zmm8
  vmovshdup %zmm24, %zmm14
  vpmuldq 448(%rcx), %zmm14, %zmm14
  vmovshdup %zmm21, %zmm14{%k1}
  vpaddd %zmm4, %zmm2, %zmm21
  vpmulld %zmm16, %zmm12, %zmm12
  vpaddd %zmm11, %zmm3, %zmm25
  vshufi64x2 $136, %zmm27, %zmm21, %zmm2
  vmovshdup %zmm6, %zmm4
  vpmulld %zmm16, %zmm22, %zmm26
  vpsubd %zmm12, %zmm20, %zmm22
  vpsubd %zmm26, %zmm7, %zmm26
  vmovshdup 448(%rcx), %zmm15
  vpmuldq 704(%rcx), %zmm4, %zmm12
  vpsubd %zmm11, %zmm3, %zmm23
  vpaddd %zmm26, %zmm0, %zmm11
  vpmulld %zmm15, %zmm24, %zmm7
  vmovshdup 704(%rcx), %zmm24
  vshufi64x2 $221, %zmm13, %zmm19, %zmm20
  vmovshdup %zmm20, %zmm4
  vshufi64x2 $221, %zmm27, %zmm21, %zmm27
  vpmuldq 704(%rcx), %zmm6, %zmm21
  vpsubd %zmm26, %zmm0, %zmm15
  vpaddd %zmm9, %zmm10, %zmm0
  vpsubd %zmm9, %zmm10, %zmm9
  vmovshdup 768(%rcx), %zmm10
  vpmulld %zmm16, %zmm14, %zmm3
  vpmulld %zmm24, %zmm6, %zmm24
  vpsubd %zmm3, %zmm7, %zmm14
  vmovshdup %zmm27, %zmm7
  vshufi64x2 $136, %zmm23, %zmm25, %zmm3
  vshufi64x2 $221, %zmm9, %zmm0, %zmm26
  vshufi64x2 $136, %zmm9, %zmm0, %zmm9
  vmovshdup %zmm21, %zmm12{%k1}
  vpmulld %zmm16, %zmm12, %zmm0
  vshufi64x2 $136, %zmm13, %zmm19, %zmm6
  vpaddd %zmm14, %zmm5, %zmm12
  vshufi64x2 $221, %zmm23, %zmm25, %zmm25
  vpsubd %zmm14, %zmm5, %zmm14
  vpmuldq 768(%rcx), %zmm7, %zmm5
  vpmuldq 640(%rcx), %zmm20, %zmm21
  vpmuldq 640(%rcx), %zmm4, %zmm19
  vpmuldq 768(%rcx), %zmm27, %zmm23
  vmovshdup %zmm23, %zmm5{%k1}
  vshufi64x2 $136, %zmm14, %zmm12, %zmm4
  vshufi64x2 $221, %zmm14, %zmm12, %zmm13
  vmovshdup %zmm13, %zmm12
  vpmulld %zmm10, %zmm27, %zmm10
  vpsubd %zmm0, %zmm24, %zmm27
  vshufi64x2 $136, %zmm15, %zmm11, %zmm0
  vmovshdup %zmm21, %zmm19{%k1}
  vmovshdup 640(%rcx), %zmm21
  vmovshdup 896(%rcx), %zmm7
  vpmulld %zmm21, %zmm20, %zmm23
  vmovshdup 960(%rcx), %zmm21
  vpsubd %zmm22, %zmm8, %zmm24
  vpmulld %zmm16, %zmm19, %zmm14
  vpsubd %zmm14, %zmm23, %zmm23
  vpmulld %zmm16, %zmm5, %zmm5
  vpaddd %zmm22, %zmm8, %zmm8
  vmovshdup 832(%rcx), %zmm20
  vpmuldq 960(%rcx), %zmm13, %zmm22
  vmovshdup %zmm26, %zmm14
  vpmuldq 896(%rcx), %zmm14, %zmm14
  vshufi64x2 $221, %zmm15, %zmm11, %zmm15
  vshufi64x2 $221, %zmm24, %zmm8, %zmm19
  vpmulld %zmm21, %zmm13, %zmm13
  vshufi64x2 $136, %zmm24, %zmm8, %zmm8
  vpsubd %zmm5, %zmm10, %zmm10
  vpmuldq 896(%rcx), %zmm26, %zmm11
  vpmuldq 960(%rcx), %zmm12, %zmm12
  vmovshdup %zmm25, %zmm5
  vmovshdup %zmm22, %zmm12{%k1}
  vpmulld %zmm20, %zmm25, %zmm20
  vpmuldq 832(%rcx), %zmm25, %zmm25
  vpmulld %zmm16, %zmm12, %zmm12
  vpmuldq 832(%rcx), %zmm5, %zmm22
  vpsubd %zmm23, %zmm6, %zmm5
  vpmulld %zmm7, %zmm26, %zmm26
  vpaddd %zmm23, %zmm6, %zmm21
  vmovshdup %zmm11, %zmm14{%k1}
  vpmulld %zmm16, %zmm14, %zmm7
  vpaddd %zmm27, %zmm1, %zmm23
  vpsubd %zmm27, %zmm1, %zmm27
  vmovshdup %zmm15, %zmm1
  vmovshdup %zmm25, %zmm22{%k1}
  vpmulld %zmm16, %zmm22, %zmm6
  vpaddd %zmm10, %zmm2, %zmm11
  vmovdqa64 %zmm23, %zmm14
  vpsubd %zmm12, %zmm13, %zmm12
  vpsubd %zmm6, %zmm20, %zmm22
  vmovshdup 1088(%rcx), %zmm24
  vpmulld %zmm24, %zmm15, %zmm6
  vpsubd %zmm10, %zmm2, %zmm2
  vpsubd %zmm7, %zmm26, %zmm10
  vpsubd %zmm22, %zmm3, %zmm24
  vmovshdup %zmm19, %zmm26
  vpaddd %zmm22, %zmm3, %zmm20
  vmovdqa64 %zmm20, %zmm25
  vpmuldq 1088(%rcx), %zmm15, %zmm22
  vpermt2d %zmm24, %zmm17, %zmm25
  vpmuldq 1088(%rcx), %zmm1, %zmm15
  vpermt2d %zmm27, %zmm18, %zmm23
  vmovshdup 1024(%rcx), %zmm7
  vpmulld %zmm7, %zmm19, %zmm1
  vmovshdup %zmm23, %zmm13
  vpermt2d %zmm24, %zmm18, %zmm20
  vmovshdup 1280(%rcx), %zmm3
  vmovdqa64 %zmm21, %zmm7
  vpermt2d %zmm27, %zmm17, %zmm14
  vpsubd %zmm10, %zmm9, %zmm27
  vmovshdup %zmm22, %zmm15{%k1}
  vpmuldq 1024(%rcx), %zmm19, %zmm22
  vpmuldq 1024(%rcx), %zmm26, %zmm26
  vmovshdup %zmm22, %zmm26{%k1}
  vpsubd %zmm12, %zmm4, %zmm19
  vpmulld %zmm16, %zmm15, %zmm15
  vmovdqa64 %zmm11, %zmm24
  vpermt2d %zmm2, %zmm17, %zmm24
  vpaddd %zmm10, %zmm9, %zmm22
  vpsubd %zmm15, %zmm6, %zmm9
  vpermt2d %zmm2, %zmm18, %zmm11
  vpaddd %zmm12, %zmm4, %zmm12
  vmovshdup 1152(%rcx), %zmm4
  vpaddd %zmm9, %zmm0, %zmm2
  vmovdqa64 %zmm2, %zmm6
  vmovshdup %zmm20, %zmm15
  vpsubd %zmm9, %zmm0, %zmm0
  vpmuldq 1216(%rcx), %zmm23, %zmm9
  vpmulld %zmm16, %zmm26, %zmm26
  vpsubd %zmm26, %zmm1, %zmm10
  vpmuldq 1344(%rcx), %zmm15, %zmm1
  vpaddd %zmm10, %zmm8, %zmm26
  vpermt2d %zmm0, %zmm17, %zmm6
  vpsubd %zmm10, %zmm8, %zmm10
  vpmuldq 1216(%rcx), %zmm13, %zmm8
  vpermt2d %zmm5, %zmm18, %zmm21
  vmovshdup %zmm21, %zmm13
  vmovshdup %zmm9, %zmm8{%k1}
  vpmulld %zmm4, %zmm21, %zmm4
  vpmuldq 1152(%rcx), %zmm21, %zmm15
  vpermt2d %zmm5, %zmm17, %zmm7
  vmovdqa64 %zmm22, %zmm5
  vpermt2d %zmm27, %zmm18, %zmm22
  vmovdqa64 %zmm26, %zmm9
  vpermt2d %zmm10, %zmm18, %zmm26
  vpermt2d %zmm10, %zmm17, %zmm9
  vpermt2d %zmm27, %zmm17, %zmm5
  vpmuldq 1152(%rcx), %zmm13, %zmm27
  vmovshdup %zmm15, %zmm27{%k1}
  vmovshdup 1216(%rcx), %zmm15
  vpmulld %zmm16, %zmm27, %zmm27
  vpmulld %zmm15, %zmm23, %zmm23
  vpmulld %zmm16, %zmm8, %zmm21
  vpermt2d %zmm0, %zmm18, %zmm2
  vpmulld %zmm3, %zmm11, %zmm3
  vpmuldq 1344(%rcx), %zmm20, %zmm0
  vmovdqa64 %zmm12, %zmm8
  vmovshdup %zmm11, %zmm10
  vpsubd %zmm27, %zmm4, %zmm13
  vpsubd %zmm21, %zmm23, %zmm23
  vpaddd %zmm23, %zmm14, %zmm15
  vpermt2d %zmm19, %zmm18, %zmm12
  vmovshdup %zmm22, %zmm21
  vpmuldq 1408(%rcx), %zmm21, %zmm21
  vpmuldq 1408(%rcx), %zmm22, %zmm4
  vpsubd %zmm13, %zmm7, %zmm27
  vpaddd %zmm13, %zmm7, %zmm13
  vpermt2d %zmm19, %zmm17, %zmm8
  vmovshdup %zmm12, %zmm19
  vpmuldq 1472(%rcx), %zmm19, %zmm7
  vpmuldq 1280(%rcx), %zmm10, %zmm10
  vmovshdup %zmm0, %zmm1{%k1}
  vpsubd %zmm23, %zmm14, %zmm18
  vmovshdup %zmm2, %zmm0
  vpmuldq 1280(%rcx), %zmm11, %zmm23
  vmovshdup %zmm23, %zmm10{%k1}
  vmovshdup 1408(%rcx), %zmm23
  vpmulld %zmm23, %zmm22, %zmm22
  vmovshdup 1536(%rcx), %zmm14
  vmovshdup %zmm26, %zmm11
  vpmulld %zmm14, %zmm26, %zmm14
  vpmuldq 1536(%rcx), %zmm11, %zmm19
  vpmuldq 1472(%rcx), %zmm12, %zmm17
  vmovshdup 1344(%rcx), %zmm11
  vmovshdup %zmm17, %zmm7{%k1}
  vpmulld %zmm16, %zmm10, %zmm17
  vmovshdup %zmm4, %zmm21{%k1}
  vpmuldq 1600(%rcx), %zmm2, %zmm4
  vpmulld %zmm16, %zmm1, %zmm1
  vpmulld %zmm11, %zmm20, %zmm20
  vpmulld %zmm16, %zmm21, %zmm11
  vpmuldq 1600(%rcx), %zmm0, %zmm0
  vmovshdup %zmm4, %zmm0{%k1}
  vshufps $221, %zmm18, %zmm15, %zmm21
  vmovshdup 1664(%rcx), %zmm10
  vpsubd %zmm11, %zmm22, %zmm11
  vmovshdup 1472(%rcx), %zmm4
  vpsubd %zmm1, %zmm20, %zmm23
  vshufps $136, %zmm27, %zmm13, %zmm22
  vmovshdup 1792(%rcx), %zmm20
  vpsubd %zmm17, %zmm3, %zmm17
  vshufps $221, %zmm27, %zmm13, %zmm1
  vpmulld %zmm4, %zmm12, %zmm13
  vpaddd %zmm23, %zmm25, %zmm12
  vshufps $136, %zmm18, %zmm15, %zmm4
  vpmuldq 1536(%rcx), %zmm26, %zmm15
  vmovshdup %zmm1, %zmm27
  vpmuldq %zmm10, %zmm27, %zmm27
  vpaddd %zmm17, %zmm24, %zmm10
  vpsubd %zmm23, %zmm25, %zmm3
  vpmuldq 1664(%rcx), %zmm1, %zmm23
  vmovshdup 1600(%rcx), %zmm18
  vpmulld %zmm18, %zmm2, %zmm18
  vmovshdup %zmm15, %zmm19{%k1}
  vpmulld %zmm16, %zmm0, %zmm0
  vpsubd %zmm0, %zmm18, %zmm26
  vmovshdup %zmm23, %zmm27{%k1}
  vpsubd %zmm17, %zmm24, %zmm2
  vpmulld 1856(%rcx), %zmm21, %zmm17
  vshufps $136, %zmm2, %zmm10, %zmm0
  vpmulld %zmm16, %zmm19, %zmm19
  vshufps $221, %zmm2, %zmm10, %zmm2
  vmovshdup %zmm2, %zmm24
  vpmulld %zmm16, %zmm7, %zmm15
  vpsubd %zmm19, %zmm14, %zmm25
  vpsubd %zmm11, %zmm5, %zmm19
  vpmulld 1728(%rcx), %zmm1, %zmm18
  vmovshdup 1920(%rcx), %zmm23
  vpsubd %zmm15, %zmm13, %zmm14
  vpmuldq 1920(%rcx), %zmm2, %zmm15
  vpaddd %zmm25, %zmm9, %zmm1
  vpmuldq 1792(%rcx), %zmm21, %zmm10
  vpmuldq %zmm23, %zmm24, %zmm23
  vshufps $221, %zmm3, %zmm12, %zmm24
  vpaddd %zmm11, %zmm5, %zmm11
  vmovshdup %zmm21, %zmm5
  vpsubd %zmm25, %zmm9, %zmm9
  vpmuldq %zmm20, %zmm5, %zmm5
  vpaddd %zmm14, %zmm8, %zmm21
  vmovshdup %zmm10, %zmm5{%k1}
  vshufps $136, %zmm3, %zmm12, %zmm10
  vpmulld %zmm16, %zmm27, %zmm25
  vpsubd %zmm14, %zmm8, %zmm14
  vshufps $221, %zmm14, %zmm21, %zmm7
  vpsubd %zmm26, %zmm6, %zmm8
  vshufps $221, %zmm19, %zmm11, %zmm27
  vshufps $136, %zmm9, %zmm1, %zmm3
  vpmulld %zmm16, %zmm5, %zmm13
  vpsubd %zmm13, %zmm17, %zmm12
  vpsubd %zmm25, %zmm18, %zmm13
  vpaddd %zmm26, %zmm6, %zmm17
  vshufps $136, %zmm19, %zmm11, %zmm5
  vshufps $136, %zmm14, %zmm21, %zmm14
  vshufps $221, %zmm9, %zmm1, %zmm25
  vpmulld 1984(%rcx), %zmm2, %zmm21
  vpaddd %zmm12, %zmm4, %zmm26
  vpaddd %zmm13, %zmm22, %zmm11
  vmovshdup 2176(%rcx), %zmm18
  vpsubd %zmm13, %zmm22, %zmm1
  vpsubd %zmm12, %zmm4, %zmm6
  vmovdqa64 %zmm11, (%rdi)
  vpmuldq 2048(%rcx), %zmm24, %zmm4
  vmovshdup %zmm27, %zmm19
  vshufps $221, %zmm8, %zmm17, %zmm20
  vpmulld 2112(%rcx), %zmm24, %zmm22
  vmovshdup %zmm24, %zmm24
  vmovdqa64 %zmm26, 128(%rdi)
  vmovshdup %zmm25, %zmm13
  vpmuldq 2176(%rcx), %zmm27, %zmm2
  vmovshdup 2432(%rcx), %zmm11
  vmovshdup %zmm15, %zmm23{%k1}
  vmovshdup %zmm7, %zmm15
  vpmulld 2496(%rcx), %zmm25, %zmm9
  vpmuldq %zmm18, %zmm19, %zmm26
  vmovshdup %zmm2, %zmm26{%k1}
  vpmuldq 2432(%rcx), %zmm25, %zmm19
  vmovshdup 2304(%rcx), %zmm25
  vpmuldq %zmm25, %zmm15, %zmm12
  vmovshdup 2048(%rcx), %zmm15
  vpmuldq 2304(%rcx), %zmm7, %zmm18
  vmovshdup %zmm18, %zmm12{%k1}
  vpmuldq %zmm11, %zmm13, %zmm13
  vpmulld 2240(%rcx), %zmm27, %zmm25
  vpmulld %zmm16, %zmm12, %zmm18
  vshufps $136, %zmm8, %zmm17, %zmm2
  vpmuldq %zmm15, %zmm24, %zmm11
  vmovshdup %zmm4, %zmm11{%k1}
  vpmulld %zmm16, %zmm23, %zmm23
  vmovshdup %zmm19, %zmm13{%k1}
  vpmulld %zmm16, %zmm26, %zmm26
  vpmulld %zmm16, %zmm11, %zmm27
  vpmulld %zmm16, %zmm13, %zmm17
  vpsubd %zmm27, %zmm22, %zmm24
  vpsubd %zmm23, %zmm21, %zmm21
  vpsubd %zmm17, %zmm9, %zmm4
  vpsubd %zmm24, %zmm10, %zmm13
  vmovdqa64 %zmm13, 448(%rdi)
  vmovshdup %zmm20, %zmm22
  vmovshdup 2560(%rcx), %zmm15
  vpmuldq 2560(%rcx), %zmm20, %zmm12
  vpaddd %zmm4, %zmm3, %zmm17
  vpsubd %zmm26, %zmm25, %zmm8
  vpmuldq %zmm15, %zmm22, %zmm13
  vmovshdup %zmm12, %zmm13{%k1}
  vmovdqa64 %zmm6, 192(%rdi)
  vpsubd %zmm8, %zmm5, %zmm11
  vpmulld 2368(%rcx), %zmm7, %zmm23
  vpaddd %zmm21, %zmm0, %zmm26
  vpsubd %zmm18, %zmm23, %zmm9
  vpaddd %zmm9, %zmm14, %zmm23
  vpaddd %zmm24, %zmm10, %zmm6
  vpmulld %zmm16, %zmm13, %zmm15
  vmovdqa64 %zmm6, 384(%rdi)
  vmovdqa64 %zmm23, 640(%rdi)
  vpaddd %zmm8, %zmm5, %zmm12
  vmovdqa64 %zmm12, 512(%rdi)
  vmovdqa64 %zmm1, 64(%rdi)
  vpmulld 2624(%rcx), %zmm20, %zmm20
  vmovdqa64 %zmm26, 256(%rdi)
  vpsubd %zmm15, %zmm20, %zmm23
  vpaddd %zmm23, %zmm2, %zmm16
  vpsubd %zmm23, %zmm2, %zmm22
  vpsubd %zmm4, %zmm3, %zmm15
  vmovdqa64 %zmm11, 576(%rdi)
  vpsubd %zmm9, %zmm14, %zmm10
  vmovdqa64 %zmm10, 704(%rdi)
  vpsubd %zmm21, %zmm0, %zmm25
  vmovdqa64 %zmm25, 320(%rdi)
  vmovdqa64 %zmm16, 896(%rdi)
  vmovdqa64 %zmm22, 960(%rdi)
  vmovdqa64 %zmm17, 768(%rdi)
  vmovdqa64 %zmm15, 832(%rdi)
  retq
FASTP_END fastpq_dsa_transform_avx512

FASTP_TEXT fastpq_dsa_ntt_small_avx512
/* (out, s, scratch): the hat of 256 signed bytes. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_ntt_small_avx512
  vpmovsxbd (%rsi), %zmm0
  vpmovsxbd 16(%rsi), %zmm1
  vpmovsxbd 32(%rsi), %zmm2
  vpmovsxbd 48(%rsi), %zmm3
  vpmovsxbd 64(%rsi), %zmm4
  vpmovsxbd 80(%rsi), %zmm5
  vpmovsxbd 96(%rsi), %zmm6
  vpmovsxbd 112(%rsi), %zmm7
  vpmovsxbd 128(%rsi), %zmm8
  vpmovsxbd 144(%rsi), %zmm9
  vpmovsxbd 160(%rsi), %zmm10
  vpmovsxbd 176(%rsi), %zmm11
  vpmovsxbd 192(%rsi), %zmm12
  vpmovsxbd 208(%rsi), %zmm13
  vpmovsxbd 224(%rsi), %zmm14
  vpmovsxbd 240(%rsi), %zmm15
  jmp fastpq_dsa_transform_avx512
FASTP_END fastpq_dsa_ntt_small_avx512

FASTP_TEXT fastpq_dsa_mask_ntt17_avx512
/* (out, packed, scratch): the hat of 2^17 less fields of 18 bits. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt17_avx512
  vmovdqa64 Ldsa_avx512_c31(%rip), %zmm12
  vmovdqa64 Ldsa_avx512_c33(%rip), %zmm9
  vmovdqa64 Ldsa_avx512_c29(%rip), %zmm8
  vmovdqa64 Ldsa_avx512_c32(%rip), %zmm15
  kmovq Ldsa_avx512_c30(%rip), %k1
  vpermb 504(%rsi), %zmm8, %zmm28{%k1}{z}
  vpermb 360(%rsi), %zmm8, %zmm7{%k1}{z}
  vpermb 36(%rsi), %zmm8, %zmm20{%k1}{z}
  vpermb 288(%rsi), %zmm8, %zmm16{%k1}{z}
  vpsllvd %zmm12, %zmm16, %zmm5
  vpermb 468(%rsi), %zmm8, %zmm4{%k1}{z}
  vpermb 324(%rsi), %zmm8, %zmm26{%k1}{z}
  vpermb 180(%rsi), %zmm8, %zmm17{%k1}{z}
  vpsllvd %zmm12, %zmm4, %zmm31
  vpsrld $14, %zmm31, %zmm22
  vpsllvd %zmm12, %zmm17, %zmm18
  vpsllvd %zmm12, %zmm26, %zmm30
  vpsrld $14, %zmm5, %zmm3
  vpsrld $14, %zmm18, %zmm17
  vpsrld $14, %zmm30, %zmm0
  vpermb 396(%rsi), %zmm8, %zmm31{%k1}{z}
  vpermb 512(%rsi), %zmm9, %zmm24{%k1}{z}
  vpermb 72(%rsi), %zmm8, %zmm4{%k1}{z}
  vpsllvd %zmm12, %zmm31, %zmm19
  vpsllvd %zmm12, %zmm4, %zmm26
  vpsubd %zmm22, %zmm15, %zmm13
  vpermb 108(%rsi), %zmm8, %zmm14{%k1}{z}
  vpermb 216(%rsi), %zmm8, %zmm23{%k1}{z}
  vpermb 144(%rsi), %zmm8, %zmm29{%k1}{z}
  vpsllvd %zmm12, %zmm29, %zmm29
  vpermb (%rsi), %zmm8, %zmm21{%k1}{z}
  vpsllvd %zmm12, %zmm24, %zmm24
  vpsrld $14, %zmm29, %zmm18
  vpsllvd %zmm12, %zmm28, %zmm28
  vpermb 432(%rsi), %zmm8, %zmm25{%k1}{z}
  vpermb 252(%rsi), %zmm8, %zmm2{%k1}{z}
  vpsllvd %zmm12, %zmm2, %zmm1
  vpsrld $14, %zmm19, %zmm11
  vpsllvd %zmm12, %zmm25, %zmm22
  vpsubd %zmm0, %zmm15, %zmm9
  vpsllvd %zmm12, %zmm20, %zmm27
  vpsrld $14, %zmm27, %zmm19
  vpsllvd %zmm12, %zmm7, %zmm31
  vpsrld $14, %zmm31, %zmm29
  vpsubd %zmm29, %zmm15, %zmm10
  vpsubd %zmm17, %zmm15, %zmm5
  vpsubd %zmm3, %zmm15, %zmm8
  vpsubd %zmm11, %zmm15, %zmm11
  vpsrld $14, %zmm1, %zmm30
  vpsubd %zmm30, %zmm15, %zmm7
  vpsllvd %zmm12, %zmm14, %zmm29
  vpsrld $14, %zmm29, %zmm31
  vpsrld $14, %zmm28, %zmm14
  vpsrld $14, %zmm26, %zmm28
  vpsllvd %zmm12, %zmm21, %zmm1
  vpsrld $14, %zmm1, %zmm0
  vpsubd %zmm28, %zmm15, %zmm2
  vpsrld $14, %zmm22, %zmm27
  vpsubd %zmm0, %zmm15, %zmm0
  vpsubd %zmm18, %zmm15, %zmm4
  vpsllvd %zmm12, %zmm23, %zmm16
  vpsrld $14, %zmm16, %zmm22
  vpsubd %zmm22, %zmm15, %zmm6
  vpsubd %zmm19, %zmm15, %zmm1
  vpsubd %zmm14, %zmm15, %zmm14
  vpsubd %zmm27, %zmm15, %zmm12
  vpsubd %zmm31, %zmm15, %zmm3
  vpsrld $14, %zmm24, %zmm20
  vpsubd %zmm20, %zmm15, %zmm15
  jmp fastpq_dsa_transform_avx512
FASTP_END fastpq_dsa_mask_ntt17_avx512

FASTP_TEXT fastpq_dsa_z_by17_avx512
/* (out, packed, scratch): the hat of 2^17 less fields of 18 bits. Returns 1 if an entry is larger than rax. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_z_by17_avx512
  kmovq Ldsa_avx512_c30(%rip), %k1
  vmovdqa64 Ldsa_avx512_c31(%rip), %zmm14
  vmovdqa64 Ldsa_avx512_c32(%rip), %zmm15
  vmovdqa64 Ldsa_avx512_c29(%rip), %zmm10
  vmovdqa64 Ldsa_avx512_c33(%rip), %zmm12
  kxnorw %k2, %k2, %k2
  vpermb 36(%rsi), %zmm10, %zmm8{%k1}{z}
  vpermb (%rsi), %zmm10, %zmm0{%k1}{z}
  vpsllvd %zmm14, %zmm8, %zmm13
  vpsrld $14, %zmm13, %zmm3
  vpermb 216(%rsi), %zmm10, %zmm6{%k1}{z}
  vpermb 72(%rsi), %zmm10, %zmm16{%k1}{z}
  vpsllvd %zmm14, %zmm16, %zmm7
  vpermb 144(%rsi), %zmm10, %zmm9{%k1}{z}
  vpsllvd %zmm14, %zmm6, %zmm11
  vpsrld $14, %zmm11, %zmm5
  vpsubd %zmm5, %zmm15, %zmm6
  vpsllvd %zmm14, %zmm9, %zmm4
  vpermb 108(%rsi), %zmm10, %zmm8{%k1}{z}
  vpbroadcastd %eax, %zmm16
  vpsubd %zmm3, %zmm15, %zmm1
  vpabsd %zmm1, %zmm17
  kxnorw %k3, %k3, %k3
  vpermb 504(%rsi), %zmm10, %zmm19{%k1}{z}
  vpermb 252(%rsi), %zmm10, %zmm9{%k1}{z}
  vpabsd %zmm6, %zmm20
  vpermb 180(%rsi), %zmm10, %zmm5{%k1}{z}
  vpermb 512(%rsi), %zmm12, %zmm12{%k1}{z}
  vpermb 396(%rsi), %zmm10, %zmm3{%k1}{z}
  vpsllvd %zmm14, %zmm3, %zmm11
  vpsllvd %zmm14, %zmm0, %zmm0
  vpsrld $14, %zmm0, %zmm2
  vpsllvd %zmm14, %zmm9, %zmm9
  vpsrld $14, %zmm7, %zmm18
  vpermb 324(%rsi), %zmm10, %zmm21{%k1}{z}
  vpsllvd %zmm14, %zmm8, %zmm8
  vpsrld $14, %zmm8, %zmm8
  vpsubd %zmm2, %zmm15, %zmm0
  vpsrld $14, %zmm11, %zmm13
  vpermb 288(%rsi), %zmm10, %zmm11{%k1}{z}
  vpsrld $14, %zmm9, %zmm7
  vpsllvd %zmm14, %zmm11, %zmm11
  vpsubd %zmm8, %zmm15, %zmm3
  vpabsd %zmm3, %zmm9
  vpsrld $14, %zmm11, %zmm8
  vpsubd %zmm8, %zmm15, %zmm8
  vpcmpd $2, %zmm16, %zmm17, %k2{%k2}
  vpcmpd $2, %zmm16, %zmm9, %k2{%k2}
  vpabsd %zmm0, %zmm9
  vpsubd %zmm18, %zmm15, %zmm2
  vpsllvd %zmm14, %zmm21, %zmm18
  vpermb 432(%rsi), %zmm10, %zmm21{%k1}{z}
  vpsubd %zmm13, %zmm15, %zmm11
  vpabsd %zmm2, %zmm17
  vpcmpd $2, %zmm16, %zmm9, %k3{%k3}
  vpsllvd %zmm14, %zmm5, %zmm5
  vpermb 360(%rsi), %zmm10, %zmm13{%k1}{z}
  vpsrld $14, %zmm5, %zmm5
  vpcmpd $2, %zmm16, %zmm17, %k3{%k3}
  vpermb 468(%rsi), %zmm10, %zmm17{%k1}{z}
  vpsllvd %zmm14, %zmm13, %zmm9
  vpsrld $14, %zmm18, %zmm18
  vpsrld $14, %zmm4, %zmm13
  vpsrld $14, %zmm9, %zmm10
  vpsubd %zmm13, %zmm15, %zmm4
  vpsubd %zmm5, %zmm15, %zmm5
  vpsubd %zmm18, %zmm15, %zmm9
  vpsllvd %zmm14, %zmm17, %zmm18
  vpabsd %zmm4, %zmm13
  vpcmpd $2, %zmm16, %zmm13, %k3{%k3}
  vpsllvd %zmm14, %zmm12, %zmm12
  vpsllvd %zmm14, %zmm21, %zmm17
  vpsrld $14, %zmm17, %zmm17
  vpabsd %zmm5, %zmm13
  vpcmpd $2, %zmm16, %zmm13, %k2{%k2}
  vpsrld $14, %zmm18, %zmm13
  vpcmpd $2, %zmm16, %zmm20, %k3{%k3}
  vpabsd %zmm8, %zmm20
  vpsllvd %zmm14, %zmm19, %zmm21
  vpsrld $14, %zmm21, %zmm14
  vpabsd %zmm9, %zmm19
  vpsrld $14, %zmm12, %zmm21
  vpsubd %zmm17, %zmm15, %zmm12
  vpcmpd $2, %zmm16, %zmm20, %k3{%k3}
  vpsubd %zmm13, %zmm15, %zmm13
  vpabsd %zmm12, %zmm20
  vpabsd %zmm13, %zmm17
  vpsubd %zmm7, %zmm15, %zmm7
  vpsubd %zmm14, %zmm15, %zmm14
  vpsubd %zmm10, %zmm15, %zmm10
  vpabsd %zmm7, %zmm18
  vpcmpd $2, %zmm16, %zmm18, %k2{%k2}
  vpabsd %zmm10, %zmm18
  vpcmpd $2, %zmm16, %zmm18, %k1{%k3}
  vpcmpd $2, %zmm16, %zmm19, %k2{%k2}
  vpsubd %zmm21, %zmm15, %zmm15
  vpabsd %zmm15, %zmm21
  vpabsd %zmm11, %zmm18
  vpabsd %zmm14, %zmm19
  vpcmpd $2, %zmm16, %zmm18, %k2{%k2}
  vpcmpd $2, %zmm16, %zmm20, %k1{%k1}
  vpcmpd $2, %zmm16, %zmm17, %k2{%k2}
  vpcmpd $2, %zmm16, %zmm21, %k3{%k2}
  vpcmpd $2, %zmm16, %zmm19, %k1{%k1}
  kandw %k1, %k3, %k2
  knotw %k2, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  jmp fastpq_dsa_transform_avx512
FASTP_END fastpq_dsa_z_by17_avx512

FASTP_TEXT fastpq_dsa_mask_ntt19_avx512
/* (out, packed, scratch): the hat of 2^19 less fields of 20 bits. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt19_avx512
  vmovdqa64 Ldsa_avx512_c37(%rip), %zmm9
  vmovdqa64 Ldsa_avx512_c36(%rip), %zmm15
  kmovq Ldsa_avx512_c30(%rip), %k1
  vmovdqa64 Ldsa_avx512_c34(%rip), %zmm8
  vmovdqa64 Ldsa_avx512_c35(%rip), %zmm12
  vpermb 40(%rsi), %zmm8, %zmm28{%k1}{z}
  vpermb 576(%rsi), %zmm9, %zmm26{%k1}{z}
  vpermb 560(%rsi), %zmm8, %zmm27{%k1}{z}
  vpermb 440(%rsi), %zmm8, %zmm19{%k1}{z}
  vpsllvd %zmm12, %zmm19, %zmm3
  vpermb 280(%rsi), %zmm8, %zmm16{%k1}{z}
  vpermb 320(%rsi), %zmm8, %zmm29{%k1}{z}
  vpermb 240(%rsi), %zmm8, %zmm14{%k1}{z}
  vpermb 480(%rsi), %zmm8, %zmm0{%k1}{z}
  vpermb 200(%rsi), %zmm8, %zmm9{%k1}{z}
  vpermb 400(%rsi), %zmm8, %zmm31{%k1}{z}
  vpermb 160(%rsi), %zmm8, %zmm2{%k1}{z}
  vpsllvd %zmm12, %zmm29, %zmm6
  vpsrld $12, %zmm6, %zmm19
  vpsrld $12, %zmm3, %zmm11
  vpermb 520(%rsi), %zmm8, %zmm25{%k1}{z}
  vpsllvd %zmm12, %zmm16, %zmm6
  vpsllvd %zmm12, %zmm9, %zmm17
  vpsrld $12, %zmm17, %zmm7
  vpermb (%rsi), %zmm8, %zmm13{%k1}{z}
  vpsllvd %zmm12, %zmm28, %zmm20
  vpsubd %zmm7, %zmm15, %zmm5
  vpsllvd %zmm12, %zmm27, %zmm3
  vpermb 120(%rsi), %zmm8, %zmm16{%k1}{z}
  vpsllvd %zmm12, %zmm16, %zmm24
  vpsrld $12, %zmm24, %zmm24
  vpsrld $12, %zmm3, %zmm27
  vpsrld $12, %zmm6, %zmm22
  vpsllvd %zmm12, %zmm13, %zmm7
  vpsllvd %zmm12, %zmm0, %zmm29
  vpermb 80(%rsi), %zmm8, %zmm17{%k1}{z}
  vpsrld $12, %zmm29, %zmm23
  vpsllvd %zmm12, %zmm25, %zmm10
  vpsllvd %zmm12, %zmm2, %zmm4
  vpsllvd %zmm12, %zmm26, %zmm21
  vpermb 360(%rsi), %zmm8, %zmm9{%k1}{z}
  vpsubd %zmm24, %zmm15, %zmm3
  vpsrld $12, %zmm4, %zmm16
  vpsubd %zmm16, %zmm15, %zmm4
  vpsrld $12, %zmm10, %zmm13
  vpsrld $12, %zmm20, %zmm1
  vpsubd %zmm1, %zmm15, %zmm1
  vpsllvd %zmm12, %zmm31, %zmm20
  vpsrld $12, %zmm21, %zmm18
  vpsrld $12, %zmm7, %zmm29
  vpsubd %zmm29, %zmm15, %zmm0
  vpsllvd %zmm12, %zmm14, %zmm28
  vpsrld $12, %zmm28, %zmm30
  vpsrld $12, %zmm20, %zmm25
  vpsllvd %zmm12, %zmm17, %zmm28
  vpsllvd %zmm12, %zmm9, %zmm31
  vpsrld $12, %zmm31, %zmm26
  vpsubd %zmm26, %zmm15, %zmm9
  vpsrld $12, %zmm28, %zmm2
  vpsubd %zmm11, %zmm15, %zmm11
  vpsubd %zmm23, %zmm15, %zmm12
  vpsubd %zmm22, %zmm15, %zmm7
  vpsubd %zmm27, %zmm15, %zmm14
  vpsubd %zmm30, %zmm15, %zmm6
  vpsubd %zmm13, %zmm15, %zmm13
  vpsubd %zmm2, %zmm15, %zmm2
  vpsubd %zmm25, %zmm15, %zmm10
  vpsubd %zmm19, %zmm15, %zmm8
  vpsubd %zmm18, %zmm15, %zmm15
  jmp fastpq_dsa_transform_avx512
FASTP_END fastpq_dsa_mask_ntt19_avx512

FASTP_TEXT fastpq_dsa_z_by19_avx512
/* (out, packed, scratch): the hat of 2^19 less fields of 20 bits. Returns 1 if an entry is larger than rax. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_z_by19_avx512
  vmovdqa64 Ldsa_avx512_c36(%rip), %zmm15
  kmovq Ldsa_avx512_c30(%rip), %k1
  vmovdqa64 Ldsa_avx512_c34(%rip), %zmm10
  vmovdqa64 Ldsa_avx512_c37(%rip), %zmm12
  vmovdqa64 Ldsa_avx512_c35(%rip), %zmm14
  vpermb 80(%rsi), %zmm10, %zmm2{%k1}{z}
  vpermb 160(%rsi), %zmm10, %zmm9{%k1}{z}
  vpermb (%rsi), %zmm10, %zmm0{%k1}{z}
  vpermb 400(%rsi), %zmm10, %zmm19{%k1}{z}
  vpsllvd %zmm14, %zmm0, %zmm0
  vpsrld $12, %zmm0, %zmm13
  vpsubd %zmm13, %zmm15, %zmm0
  vpermb 40(%rsi), %zmm10, %zmm8{%k1}{z}
  vpsllvd %zmm14, %zmm2, %zmm7
  vpsllvd %zmm14, %zmm8, %zmm1
  vpsrld $12, %zmm1, %zmm21
  vpsubd %zmm21, %zmm15, %zmm1
  vpbroadcastd %eax, %zmm16
  vpsrld $12, %zmm7, %zmm17
  vpsubd %zmm17, %zmm15, %zmm2
  vpsllvd %zmm14, %zmm9, %zmm4
  vpabsd %zmm1, %zmm8
  vpsrld $12, %zmm4, %zmm4
  vpermb 120(%rsi), %zmm10, %zmm6{%k1}{z}
  vpsllvd %zmm14, %zmm6, %zmm21
  vpermb 200(%rsi), %zmm10, %zmm11{%k1}{z}
  kxnorw %k3, %k3, %k3
  vpermb 280(%rsi), %zmm10, %zmm5{%k1}{z}
  vpabsd %zmm0, %zmm20
  vpabsd %zmm2, %zmm18
  vpsllvd %zmm14, %zmm5, %zmm7
  vpsrld $12, %zmm21, %zmm9
  vpermb 320(%rsi), %zmm10, %zmm13{%k1}{z}
  vpsubd %zmm4, %zmm15, %zmm4
  vpsubd %zmm9, %zmm15, %zmm3
  vpermb 576(%rsi), %zmm12, %zmm21{%k1}{z}
  vpsrld $12, %zmm7, %zmm7
  kxnorw %k2, %k2, %k2
  vpermb 240(%rsi), %zmm10, %zmm17{%k1}{z}
  vpabsd %zmm3, %zmm12
  vpsllvd %zmm14, %zmm13, %zmm13
  vpsllvd %zmm14, %zmm17, %zmm6
  vpsrld $12, %zmm13, %zmm9
  vpcmpd $2, %zmm16, %zmm20, %k3{%k3}
  vpcmpd $2, %zmm16, %zmm18, %k3{%k3}
  vpermb 520(%rsi), %zmm10, %zmm18{%k1}{z}
  vpcmpd $2, %zmm16, %zmm8, %k2{%k2}
  vpabsd %zmm4, %zmm8
  vpsrld $12, %zmm6, %zmm6
  vpsllvd %zmm14, %zmm11, %zmm5
  vpsrld $12, %zmm5, %zmm11
  vpsubd %zmm6, %zmm15, %zmm6
  vpsllvd %zmm14, %zmm19, %zmm20
  vpermb 360(%rsi), %zmm10, %zmm13{%k1}{z}
  vpsrld $12, %zmm20, %zmm20
  vpcmpd $2, %zmm16, %zmm12, %k2{%k2}
  vpsubd %zmm11, %zmm15, %zmm5
  vpabsd %zmm5, %zmm11
  vpsllvd %zmm14, %zmm18, %zmm18
  vpcmpd $2, %zmm16, %zmm11, %k2{%k2}
  vpcmpd $2, %zmm16, %zmm8, %k3{%k3}
  vpsubd %zmm7, %zmm15, %zmm7
  vpabsd %zmm6, %zmm12
  vpabsd %zmm7, %zmm17
  vpcmpd $2, %zmm16, %zmm17, %k2{%k2}
  vpsubd %zmm9, %zmm15, %zmm8
  vpsllvd %zmm14, %zmm13, %zmm13
  vpsrld $12, %zmm13, %zmm9
  vpabsd %zmm8, %zmm13
  vpermb 480(%rsi), %zmm10, %zmm17{%k1}{z}
  vpsubd %zmm9, %zmm15, %zmm9
  vpermb 440(%rsi), %zmm10, %zmm11{%k1}{z}
  vpsllvd %zmm14, %zmm11, %zmm11
  vpermb 560(%rsi), %zmm10, %zmm19{%k1}{z}
  vpsrld $12, %zmm11, %zmm11
  vpcmpd $2, %zmm16, %zmm12, %k3{%k3}
  vpcmpd $2, %zmm16, %zmm13, %k1{%k3}
  vpsubd %zmm20, %zmm15, %zmm10
  vpabsd %zmm10, %zmm20
  vpabsd %zmm9, %zmm12
  vpsrld $12, %zmm18, %zmm13
  vpsubd %zmm13, %zmm15, %zmm13
  vpcmpd $2, %zmm16, %zmm12, %k2{%k2}
  vpsllvd %zmm14, %zmm17, %zmm17
  vpsrld $12, %zmm17, %zmm18
  vpsubd %zmm18, %zmm15, %zmm12
  vpsllvd %zmm14, %zmm19, %zmm19
  vpcmpd $2, %zmm16, %zmm20, %k3{%k1}
  vpabsd %zmm12, %zmm18
  vpcmpd $2, %zmm16, %zmm18, %k1{%k3}
  vpsrld $12, %zmm19, %zmm19
  vpsllvd %zmm14, %zmm21, %zmm21
  vpsubd %zmm19, %zmm15, %zmm14
  vpabsd %zmm14, %zmm19
  vpsrld $12, %zmm21, %zmm21
  vpsubd %zmm11, %zmm15, %zmm11
  vpabsd %zmm11, %zmm18
  vpabsd %zmm13, %zmm17
  vpcmpd $2, %zmm16, %zmm18, %k2{%k2}
  vpsubd %zmm21, %zmm15, %zmm15
  vpabsd %zmm15, %zmm18
  vpcmpd $2, %zmm16, %zmm19, %k3{%k1}
  vpcmpd $2, %zmm16, %zmm17, %k2{%k2}
  vpcmpd $2, %zmm16, %zmm18, %k2{%k2}
  kandw %k3, %k2, %k1
  knotw %k1, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  jmp fastpq_dsa_transform_avx512
FASTP_END fastpq_dsa_z_by19_avx512

FASTP_TEXT fastpq_dsa_prepare_t1_avx512
/* (out, packed, scratch): the hat of fields of 10 bits. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t1_avx512
  vmovdqa64 Ldsa_avx512_c38(%rip), %zmm4
  kmovq Ldsa_avx512_c39(%rip), %k1
  vmovdqa64 Ldsa_avx512_c31(%rip), %zmm9
  vmovdqa64 Ldsa_avx512_c41(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c42(%rip), %zmm7
  vmovdqa64 Ldsa_avx512_c40(%rip), %zmm5
  vpermb 200(%rsi), %zmm4, %zmm26{%k1}{z}
  vpermb 256(%rsi), %zmm6, %zmm29{%k1}{z}
  vpermb 220(%rsi), %zmm4, %zmm10{%k1}{z}
  vpsllvd %zmm9, %zmm10, %zmm8
  vpermb 256(%rsi), %zmm5, %zmm20{%k1}{z}
  vpsllvd %zmm9, %zmm20, %zmm30
  vpermb (%rsi), %zmm4, %zmm17{%k1}{z}
  vpsllvd %zmm9, %zmm29, %zmm29
  vpsrld $22, %zmm29, %zmm14
  vpermb 40(%rsi), %zmm4, %zmm1{%k1}{z}
  vpsllvd %zmm9, %zmm26, %zmm27
  vpermb 240(%rsi), %zmm4, %zmm28{%k1}{z}
  vpsrld $22, %zmm8, %zmm11
  vpermb 140(%rsi), %zmm4, %zmm24{%k1}{z}
  vpsllvd %zmm9, %zmm28, %zmm0
  vpsrld $22, %zmm0, %zmm12
  vpermb 80(%rsi), %zmm4, %zmm23{%k1}{z}
  vpsrld $22, %zmm27, %zmm10
  vpsllvd %zmm9, %zmm23, %zmm18
  vpsllvd %zmm9, %zmm1, %zmm21
  vpermb 256(%rsi), %zmm7, %zmm25{%k1}{z}
  vpsrld $22, %zmm30, %zmm13
  vpermb 120(%rsi), %zmm4, %zmm22{%k1}{z}
  vpsllvd %zmm9, %zmm17, %zmm17
  vpermb 180(%rsi), %zmm4, %zmm20{%k1}{z}
  vpsllvd %zmm9, %zmm24, %zmm7
  vpermb 60(%rsi), %zmm4, %zmm19{%k1}{z}
  vpsrld $22, %zmm17, %zmm0
  vpsllvd %zmm9, %zmm19, %zmm28
  vpsllvd %zmm9, %zmm20, %zmm17
  vpsrld $22, %zmm28, %zmm3
  vpsllvd %zmm9, %zmm25, %zmm15
  vpsrld $22, %zmm15, %zmm15
  vpermb 160(%rsi), %zmm4, %zmm27{%k1}{z}
  vpsllvd %zmm9, %zmm27, %zmm19
  vpermb 20(%rsi), %zmm4, %zmm25{%k1}{z}
  vpsllvd %zmm9, %zmm25, %zmm1
  vpermb 100(%rsi), %zmm4, %zmm28{%k1}{z}
  vpsrld $22, %zmm18, %zmm4
  vpsllvd %zmm9, %zmm28, %zmm5
  vpsrld $22, %zmm5, %zmm5
  vpsrld $22, %zmm1, %zmm1
  vpsrld $22, %zmm7, %zmm7
  vpsllvd %zmm9, %zmm22, %zmm29
  vpsrld $22, %zmm21, %zmm2
  vpsrld $22, %zmm17, %zmm9
  vpsrld $22, %zmm29, %zmm6
  vpsrld $22, %zmm19, %zmm8
  jmp fastpq_dsa_transform_avx512
FASTP_END fastpq_dsa_prepare_t1_avx512

FASTP_TEXT fastpq_dsa_prepare_t0_avx512
/* (out, packed): the tail t0, -t0, t0, 1536 bytes. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t0_avx512
  vmovdqa64 Ldsa_avx512_c48(%rip), %zmm5
  vmovdqa64 Ldsa_avx512_c43(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c45(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c13(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c47(%rip), %zmm4
  kmovq Ldsa_avx512_c44(%rip), %k1
  vmovdqa64 Ldsa_avx512_c46(%rip), %zmm3
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_prepare_t0_avx512_entries:
  vpermb (%rsi), %zmm0, %zmm10{%k1}{z}
  vpermb 26(%rsi), %zmm0, %zmm22{%k1}{z}
  vpsllvd %zmm1, %zmm10, %zmm16
  vpsrld $19, %zmm16, %zmm17
  vpsllvd %zmm1, %zmm22, %zmm30
  vpsrld $19, %zmm30, %zmm9
  vpermb 40(%rsi), %zmm4, %zmm22{%k1}{z}
  vpsllvd %zmm1, %zmm22, %zmm29
  vpsrld $19, %zmm29, %zmm6
  vpermb 40(%rsi), %zmm5, %zmm14{%k1}{z}
  vpackusdw %zmm9, %zmm17, %zmm18
  vpermd %zmm18, %zmm2, %zmm28
  vpsubw %zmm28, %zmm3, %zmm12
  vmovdqa64 %zmm12, 1024(%rdi)
  vpsllvd %zmm1, %zmm14, %zmm27
  vpsrld $19, %zmm27, %zmm14
  vpackusdw %zmm14, %zmm6, %zmm23
  vpsubw %zmm3, %zmm28, %zmm25
  vmovdqa64 %zmm12, (%rdi)
  vpermd %zmm23, %zmm2, %zmm6
  vpsubw %zmm6, %zmm3, %zmm16
  vmovdqa64 %zmm16, 1088(%rdi)
  vmovdqa64 %zmm25, 512(%rdi)
  vmovdqa64 %zmm16, 64(%rdi)
  vpsubw %zmm3, %zmm6, %zmm22
  vmovdqa64 %zmm22, 576(%rdi)
  addq $128, %rdi
  addq $104, %rsi
  decl %eax
  jne Lfastpq_dsa_prepare_t0_avx512_entries
  retq
FASTP_END fastpq_dsa_prepare_t0_avx512

FASTP_TEXT fastpq_dsa_tail_product_avx512
/* Stores -c t0 in 32 bits at r11, from the r8 + 7 rax addresses at r9, each plus r10; r8 <= 7. rdi, rsi and rdx are preserved, r11 is advanced.
 * Seven terms fit in 16 bits. Over such groups g, the sum of g modulo 2^16 and the sum of g >> 4 determine the full sum. */
  .p2align 6
FASTP_STATIC fastpq_dsa_tail_product_avx512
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
  vmovdqa64 Ldsa_avx512_c23(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c49(%rip), %zmm1
  movl $2, %ecx
  .p2align 4
Lfastpq_dsa_tail_product_avx512_part:
  movq %r9, %rbx
  vpxord %zmm4, %zmm4, %zmm4
  vpxord %zmm5, %zmm5, %zmm5
  movq %r8, %rbp
  vpxord %zmm3, %zmm3, %zmm3
  vpxord %zmm2, %zmm2, %zmm2
  .p2align 4
Lfastpq_dsa_tail_product_avx512_first:
  vmovq (%rbx), %xmm11
  vmovq %xmm11, %r13
  addq $8, %rbx
  addq %r10, %r13
  vpaddw 128(%r13), %zmm4, %zmm4
  vpaddw 64(%r13), %zmm3, %zmm3
  vpaddw 192(%r13), %zmm5, %zmm5
  vpaddw (%r13), %zmm2, %zmm2
  decl %ebp
  jne Lfastpq_dsa_tail_product_avx512_first
  vpsraw $4, %zmm2, %zmm6
  vpsraw $4, %zmm4, %zmm8
  vpsraw $4, %zmm5, %zmm9
  vpsraw $4, %zmm3, %zmm7
  movq %rax, %rbp
  .p2align 4
Lfastpq_dsa_tail_product_avx512_group:
  vmovq 16(%rbx), %xmm13
  vmovq (%rbx), %xmm11
  vmovq 24(%rbx), %xmm14
  vmovq 32(%rbx), %xmm15
  vmovq %xmm15, %r12
  vmovq 8(%rbx), %xmm12
  vmovq %xmm12, %r13
  vmovq %xmm13, %r14
  vmovq %xmm11, %r15
  addq %r10, %r13
  addq %r10, %r15
  vmovdqu64 64(%r15), %zmm11
  addq %r10, %r14
  vmovdqu64 128(%r15), %zmm12
  vpaddw 128(%r13), %zmm12, %zmm12
  addq %r10, %r12
  vmovq 48(%rbx), %xmm15
  vmovdqu64 (%r15), %zmm10
  vpaddw (%r13), %zmm10, %zmm10
  vmovdqu64 192(%r15), %zmm13
  vmovq %xmm14, %r15
  addq %r10, %r15
  vpaddw 192(%r13), %zmm13, %zmm14
  vpaddw (%r14), %zmm10, %zmm10
  vmovq 40(%rbx), %xmm13
  vpaddw (%r15), %zmm10, %zmm10
  vpaddw 64(%r13), %zmm11, %zmm11
  vpaddw 64(%r14), %zmm11, %zmm11
  vpaddw 64(%r15), %zmm11, %zmm11
  vpaddw 64(%r12), %zmm11, %zmm11
  addq $56, %rbx
  vmovq %xmm13, %r13
  vpaddw 192(%r14), %zmm14, %zmm14
  vpaddw 128(%r14), %zmm12, %zmm12
  vmovq %xmm15, %r14
  addq %r10, %r14
  vpaddw 128(%r15), %zmm12, %zmm12
  addq %r10, %r13
  vpaddw (%r12), %zmm10, %zmm10
  vpaddw 128(%r12), %zmm12, %zmm12
  vpaddw 128(%r13), %zmm12, %zmm12
  vpaddw 192(%r15), %zmm14, %zmm14
  vpaddw 128(%r14), %zmm12, %zmm12
  vpaddw 64(%r13), %zmm11, %zmm15
  vpaddw 64(%r14), %zmm15, %zmm13
  vpaddw %zmm13, %zmm3, %zmm3
  vpaddw (%r13), %zmm10, %zmm11
  vpaddw %zmm12, %zmm4, %zmm4
  vpsraw $4, %zmm13, %zmm15
  vpsraw $4, %zmm12, %zmm12
  vpaddw 192(%r12), %zmm14, %zmm10
  vpaddw (%r14), %zmm11, %zmm13
  vpaddw %zmm13, %zmm2, %zmm2
  vpaddw %zmm12, %zmm8, %zmm8
  vpsraw $4, %zmm13, %zmm14
  vpaddw 192(%r13), %zmm10, %zmm11
  vpaddw 192(%r14), %zmm11, %zmm11
  vpsraw $4, %zmm11, %zmm12
  vpaddw %zmm12, %zmm9, %zmm9
  vpaddw %zmm15, %zmm7, %zmm7
  vpaddw %zmm14, %zmm6, %zmm6
  vpaddw %zmm11, %zmm5, %zmm5
  decl %ebp
  jne Lfastpq_dsa_tail_product_avx512_group
  vpermd %zmm9, %zmm0, %zmm14
  vpsllw $4, %zmm8, %zmm10
  vpsllw $4, %zmm6, %zmm13
  vpsllw $4, %zmm9, %zmm11
  vpsllw $4, %zmm7, %zmm12
  vpsubw %zmm12, %zmm3, %zmm12
  vpsubw %zmm13, %zmm2, %zmm2
  vpermd %zmm6, %zmm0, %zmm15
  vpsubw %zmm11, %zmm5, %zmm6
  vpermd %zmm8, %zmm0, %zmm9
  vpermd %zmm7, %zmm0, %zmm8
  vpermd %zmm12, %zmm0, %zmm12
  vpunpckhwd %zmm8, %zmm12, %zmm7
  vpsubw %zmm10, %zmm4, %zmm13
  vpermd %zmm13, %zmm0, %zmm11
  vpermd %zmm2, %zmm0, %zmm3
  vpunpckhwd %zmm9, %zmm11, %zmm5
  vpermd %zmm6, %zmm0, %zmm6
  vpunpcklwd %zmm14, %zmm6, %zmm13
  vpunpcklwd %zmm15, %zmm3, %zmm2
  vpmaddwd %zmm1, %zmm2, %zmm4
  vpmaddwd %zmm1, %zmm7, %zmm7
  vmovdqa64 %zmm7, 192(%r11)
  vpunpcklwd %zmm8, %zmm12, %zmm12
  vpmaddwd %zmm1, %zmm12, %zmm10
  vpmaddwd %zmm1, %zmm13, %zmm13
  vmovdqa64 %zmm13, 384(%r11)
  vpunpckhwd %zmm14, %zmm6, %zmm6
  vpunpcklwd %zmm9, %zmm11, %zmm7
  vpmaddwd %zmm1, %zmm7, %zmm12
  vmovdqa64 %zmm12, 256(%r11)
  vpmaddwd %zmm1, %zmm6, %zmm7
  vmovdqa64 %zmm7, 448(%r11)
  vpmaddwd %zmm1, %zmm5, %zmm8
  vmovdqa64 %zmm4, (%r11)
  vpunpckhwd %zmm15, %zmm3, %zmm14
  vmovdqa64 %zmm10, 128(%r11)
  vmovdqa64 %zmm8, 320(%r11)
  vpmaddwd %zmm1, %zmm14, %zmm14
  vmovdqa64 %zmm14, 64(%r11)
  addq $256, %r10
  addq $512, %r11
  decl %ecx
  jne Lfastpq_dsa_tail_product_avx512_part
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
FASTP_END fastpq_dsa_tail_product_avx512

FASTP_TEXT fastpq_dsa_verify_c_avx512
/* (out, unused, tails, scratch, terms): the transform of -2^13 c as poly, followed by the address tails. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_c_avx512
  vmovdqa64 Ldsa_avx512_c50(%rip), %zmm15
  vpmovsxbd (%r8), %zmm0
  movq %rdx, 1024(%rdi)
  movq %rdi, %r10
  vpmovsxbd 16(%r8), %zmm1
  vpmovsxbd 32(%r8), %zmm2
  vpmovsxbd 48(%r8), %zmm3
  vpmovsxbd 64(%r8), %zmm4
  vpmovsxbd 80(%r8), %zmm5
  vpmovsxbd 96(%r8), %zmm6
  vpmovsxbd 112(%r8), %zmm7
  vpmovsxbd 128(%r8), %zmm8
  vpmovsxbd 144(%r8), %zmm9
  vpmulld %zmm15, %zmm0, %zmm0
  vpmovsxbd 160(%r8), %zmm10
  vpmulld %zmm15, %zmm1, %zmm1
  vpmovsxbd 176(%r8), %zmm11
  vpmulld %zmm15, %zmm2, %zmm2
  vpmovsxbd 192(%r8), %zmm12
  vpmulld %zmm15, %zmm3, %zmm3
  vpmovsxbd 208(%r8), %zmm13
  vpmulld %zmm15, %zmm4, %zmm4
  vpmovsxbd 224(%r8), %zmm14
  vpmulld %zmm15, %zmm5, %zmm5
  vpmovsxbd 240(%r8), %zmm16
  vpmulld %zmm15, %zmm6, %zmm6
  vpmulld %zmm15, %zmm7, %zmm7
  vpmulld %zmm15, %zmm8, %zmm8
  vpmulld %zmm15, %zmm9, %zmm9
  vpmulld %zmm15, %zmm10, %zmm10
  vpmulld %zmm15, %zmm11, %zmm11
  vpmulld %zmm15, %zmm12, %zmm12
  vpmulld %zmm15, %zmm13, %zmm13
  vpmulld %zmm15, %zmm14, %zmm14
  vpmulld %zmm15, %zmm16, %zmm15
  callq fastpq_dsa_transform_avx512
  kmovq Ldsa_avx512_c51(%rip), %k1
  kmovq Ldsa_avx512_c25(%rip), %k2
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_verify_c_avx512_pairs:
  vmovdqa64 (%r10), %zmm0
  vmovdqa64 64(%r10), %zmm1
  vmovdqa64 %zmm0, %zmm2
  vmovsldup %zmm1, %zmm2{%k1}
  vmovshdup %zmm0, %zmm1{%k2}
  vmovdqa64 %zmm2, (%r10)
  vmovdqa64 %zmm1, 64(%r10)
  addq $128, %r10
  decl %eax
  jne Lfastpq_dsa_verify_c_avx512_pairs
  retq
FASTP_END fastpq_dsa_verify_c_avx512

FASTP_TEXT fastpq_dsa_aim_avx512
/* (out, offsets, first): 64 addresses, first plus the offset. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_aim_avx512
  vpbroadcastq %rdx, %zmm0
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_aim_avx512_terms:
  vpmovzxwq (%rsi), %zmm1
  vpmovzxwq 16(%rsi), %zmm2
  addq $32, %rsi
  vpaddq %zmm0, %zmm1, %zmm1
  vpaddq %zmm0, %zmm2, %zmm2
  vmovdqa64 %zmm1, (%rdi)
  vmovdqa64 %zmm2, 64(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_aim_avx512_terms
  lfence
  retq
FASTP_END fastpq_dsa_aim_avx512

FASTP_TEXT fastpq_dsa_hint_c_avx512
/* (out, offsets, first): 64 addresses, first plus twice the offset. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_hint_c_avx512
  vpbroadcastq %rdx, %zmm0
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_hint_c_avx512_terms:
  vpmovzxwq (%rsi), %zmm1
  vpmovzxwq 16(%rsi), %zmm2
  addq $32, %rsi
  vpaddq %zmm1, %zmm1, %zmm1
  vpaddq %zmm2, %zmm2, %zmm2
  vpaddq %zmm0, %zmm1, %zmm1
  vpaddq %zmm0, %zmm2, %zmm2
  vmovdqa64 %zmm1, (%rdi)
  vmovdqa64 %zmm2, 64(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_hint_c_avx512_terms
  lfence
  retq
FASTP_END fastpq_dsa_hint_c_avx512

FASTP_TEXT fastpq_dsa_row_avx512
/* The inverse transform of the product of poly at r8 by hat at r9, plus rcx more from rdi and rsi onward, to rdx.
 * Results lie in [0, 1.6 q]. rax, rdx, r10 and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_row_avx512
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
  vmovdqa64 Ldsa_avx512_c53(%rip), %zmm2
  kmovq Ldsa_avx512_c25(%rip), %k1
  vmovdqa64 Ldsa_avx512_c26(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c55(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c54(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c52(%rip), %zmm0
  leaq Ldsa_avx512_products(%rip), %rbx
  movl $4, %ebp
  .p2align 4
Lfastpq_dsa_row_avx512_products:
  vmovdqu64 (%r9), %zmm6
  vmovdqu64 128(%r9), %zmm29
  vmovshdup %zmm6, %zmm14
  vpmuldq (%r8), %zmm6, %zmm5
  vmovshdup %zmm29, %zmm27
  vmovshdup (%r8), %zmm15
  vmovdqu64 192(%r9), %zmm11
  vmovshdup %zmm11, %zmm24
  vmovshdup 128(%r8), %zmm19
  vpmuldq 128(%r8), %zmm29, %zmm7
  vmovdqu64 64(%r9), %zmm20
  vmovshdup %zmm20, %zmm12
  vpmuldq %zmm15, %zmm20, %zmm6
  vmovshdup 64(%r8), %zmm25
  vpmuldq 64(%r8), %zmm14, %zmm13
  vpmuldq %zmm19, %zmm11, %zmm8
  movq %rcx, %r12
  vpmuldq 192(%r8), %zmm27, %zmm11
  vpmuldq %zmm25, %zmm12, %zmm10
  movq %rdi, %r13
  movq %rsi, %r14
  vmovshdup 192(%r8), %zmm9
  vpmuldq %zmm9, %zmm24, %zmm9
  .p2align 4
Lfastpq_dsa_row_avx512_terms:
  vmovshdup (%r13), %zmm20
  vmovdqu64 (%r14), %zmm12
  vpmuldq (%r13), %zmm12, %zmm15
  vpaddq %zmm15, %zmm5, %zmm5
  vmovshdup 128(%r13), %zmm28
  vmovdqu64 192(%r14), %zmm26
  vpmuldq %zmm28, %zmm26, %zmm22
  vmovshdup %zmm12, %zmm21
  vmovdqu64 64(%r14), %zmm25
  vpmuldq %zmm20, %zmm25, %zmm16
  vmovdqu64 128(%r14), %zmm18
  addq $1024, %r14
  vmovshdup %zmm25, %zmm27
  vmovshdup 64(%r13), %zmm25
  vpmuldq %zmm25, %zmm27, %zmm24
  vpmuldq 64(%r13), %zmm21, %zmm14
  vpmuldq 128(%r13), %zmm18, %zmm17
  vmovshdup 192(%r13), %zmm20
  vmovshdup %zmm18, %zmm19
  vpmuldq 192(%r13), %zmm19, %zmm19
  vpaddq %zmm14, %zmm13, %zmm13
  vpaddq %zmm17, %zmm7, %zmm7
  vmovshdup %zmm26, %zmm21
  vpaddq %zmm16, %zmm6, %zmm6
  vpaddq %zmm22, %zmm8, %zmm8
  vpmuldq %zmm20, %zmm21, %zmm26
  vpaddq %zmm24, %zmm10, %zmm10
  vpaddq %zmm26, %zmm9, %zmm9
  vpaddq %zmm19, %zmm11, %zmm11
  addq $1024, %r13
  decq %r12
  jne Lfastpq_dsa_row_avx512_terms
  vmovshdup 128(%rbx), %zmm15
  vpsubq %zmm10, %zmm13, %zmm18
  vpsubq %zmm6, %zmm5, %zmm19
  vpmuldq %zmm0, %zmm19, %zmm22
  vpsubq %zmm9, %zmm11, %zmm20
  vpmuldq %zmm1, %zmm22, %zmm16
  vpsubq %zmm16, %zmm19, %zmm16
  vpsubq %zmm8, %zmm7, %zmm14
  vpmuldq %zmm0, %zmm20, %zmm27
  vpmuldq %zmm0, %zmm18, %zmm19
  vpmuldq %zmm1, %zmm27, %zmm24
  vpaddq %zmm6, %zmm5, %zmm12
  vpmuldq %zmm0, %zmm12, %zmm26
  vpmuldq %zmm1, %zmm19, %zmm23
  vpsubq %zmm23, %zmm18, %zmm23
  addq $256, %rsi
  vpaddq %zmm8, %zmm7, %zmm21
  vmovshdup (%rbx), %zmm25
  vpmuldq %zmm1, %zmm26, %zmm22
  vshufps $221, %zmm23, %zmm16, %zmm17
  vpaddq %zmm9, %zmm11, %zmm9
  vpmuldq %zmm0, %zmm9, %zmm6
  vpmuldq %zmm1, %zmm6, %zmm5
  vpmuldq (%rbx), %zmm17, %zmm6
  vpaddq %zmm10, %zmm13, %zmm28
  addq $256, %rdi
  vpsubq %zmm22, %zmm12, %zmm18
  vpmuldq %zmm0, %zmm14, %zmm12
  vpmuldq %zmm1, %zmm12, %zmm7
  vpsubq %zmm7, %zmm14, %zmm10
  vpsubq %zmm24, %zmm20, %zmm19
  vpmuldq %zmm0, %zmm28, %zmm29
  vshufps $221, %zmm19, %zmm10, %zmm23
  vpmuldq %zmm0, %zmm21, %zmm16
  vpmuldq %zmm1, %zmm16, %zmm27
  vmovshdup %zmm17, %zmm8
  vpmuldq %zmm1, %zmm29, %zmm29
  vpsubq %zmm29, %zmm28, %zmm29
  vshufps $221, %zmm29, %zmm18, %zmm14
  vpmulld 64(%rbx), %zmm17, %zmm19
  vmovshdup %zmm23, %zmm18
  vpmuldq %zmm15, %zmm18, %zmm20
  vpmuldq %zmm25, %zmm8, %zmm7
  vmovshdup %zmm6, %zmm7{%k1}
  vpmuldq 128(%rbx), %zmm23, %zmm11
  vmovdqa64 %zmm14, (%rdx)
  vpmulld %zmm1, %zmm7, %zmm26
  vpsubd %zmm26, %zmm19, %zmm22
  vpsubq %zmm27, %zmm21, %zmm24
  vpsubq %zmm5, %zmm9, %zmm5
  vshufps $221, %zmm5, %zmm24, %zmm13
  vmovshdup %zmm11, %zmm20{%k1}
  vpmulld %zmm1, %zmm20, %zmm6
  vmovdqa64 %zmm22, 64(%rdx)
  vpmulld 192(%rbx), %zmm23, %zmm12
  vmovdqa64 %zmm13, 128(%rdx)
  vpsubd %zmm6, %zmm12, %zmm8
  vmovdqa64 %zmm8, 192(%rdx)
  addq $256, %rbx
  addq $256, %r9
  addq $256, %rdx
  addq $256, %r8
  decl %ebp
  jne Lfastpq_dsa_row_avx512_products
  subq $1024, %rdx
  vmovdqa64 64(%rdx), %zmm28
  vmovdqa64 896(%rdx), %zmm19
  vmovdqa64 192(%rdx), %zmm23
  vmovdqa64 128(%rdx), %zmm12
  vshufps $221, %zmm23, %zmm12, %zmm17
  vmovdqa64 320(%rdx), %zmm9
  vmovdqa64 448(%rdx), %zmm7
  vmovdqa64 (%rdx), %zmm10
  vshufps $136, %zmm28, %zmm10, %zmm25
  vshufps $221, %zmm28, %zmm10, %zmm14
  vpaddd %zmm14, %zmm25, %zmm0
  vshufps $136, %zmm23, %zmm12, %zmm5
  leaq Ldsa_avx512_backward(%rip), %rbx
  vmovshdup 64(%rbx), %zmm20
  vpsubd %zmm17, %zmm5, %zmm21
  vmovshdup 576(%rbx), %zmm23
  vmovdqa64 704(%rdx), %zmm22
  vpsubd %zmm14, %zmm25, %zmm29
  vmovdqa64 256(%rdx), %zmm6
  vshufps $136, %zmm9, %zmm6, %zmm26
  vmovdqa64 384(%rdx), %zmm8
  vshufps $221, %zmm7, %zmm8, %zmm10
  vmovdqa64 512(%rdx), %zmm18
  vmovdqa64 576(%rdx), %zmm15
  vpmuldq 64(%rbx), %zmm29, %zmm24
  vshufps $221, %zmm9, %zmm6, %zmm27
  vpmulld 256(%rbx), %zmm21, %zmm12
  vmovdqa64 640(%rdx), %zmm16
  vshufps $136, %zmm22, %zmm16, %zmm13
  vmovshdup 192(%rbx), %zmm28
  vpsubd %zmm27, %zmm26, %zmm9
  vmovshdup %zmm21, %zmm14
  vshufps $136, %zmm15, %zmm18, %zmm11
  vmovshdup %zmm29, %zmm25
  vpmuldq 192(%rbx), %zmm21, %zmm21
  vpmuldq %zmm20, %zmm25, %zmm25
  vmovshdup %zmm24, %zmm25{%k1}
  vpmuldq %zmm28, %zmm14, %zmm20
  vmovshdup %zmm21, %zmm20{%k1}
  vshufps $221, %zmm15, %zmm18, %zmm6
  vmovdqa64 832(%rdx), %zmm15
  vmovdqa64 768(%rdx), %zmm24
  vpaddd %zmm17, %zmm5, %zmm5
  vpmulld %zmm1, %zmm20, %zmm20
  vshufps $136, %zmm7, %zmm8, %zmm8
  vshufps $136, %zmm15, %zmm24, %zmm7
  vshufps $221, %zmm22, %zmm16, %zmm14
  vshufps $221, %zmm15, %zmm24, %zmm16
  vpsubd %zmm10, %zmm8, %zmm21
  vpaddd %zmm27, %zmm26, %zmm18
  vpmulld %zmm1, %zmm25, %zmm25
  vpsubd %zmm20, %zmm12, %zmm12
  vmovshdup 320(%rbx), %zmm28
  vpsubd %zmm6, %zmm11, %zmm20
  vmovshdup %zmm20, %zmm26
  vpmuldq %zmm23, %zmm26, %zmm23
  vmovdqa64 960(%rdx), %zmm24
  vshufps $221, %zmm24, %zmm19, %zmm26
  vshufps $136, %zmm24, %zmm19, %zmm17
  vpaddd %zmm10, %zmm8, %zmm10
  vmovshdup %zmm21, %zmm22
  vpmulld 128(%rbx), %zmm29, %zmm29
  vpaddd %zmm6, %zmm11, %zmm6
  vpmulld 384(%rbx), %zmm9, %zmm24
  vpmuldq 320(%rbx), %zmm9, %zmm15
  vmovshdup %zmm9, %zmm27
  vpmuldq %zmm28, %zmm27, %zmm28
  vmovshdup %zmm15, %zmm28{%k1}
  vpsubd %zmm16, %zmm7, %zmm8
  vpsubd %zmm25, %zmm29, %zmm9
  vpmulld %zmm1, %zmm28, %zmm11
  vmovshdup 448(%rbx), %zmm15
  vpsubd %zmm11, %zmm24, %zmm11
  vpsubd %zmm26, %zmm17, %zmm27
  vpmuldq 576(%rbx), %zmm20, %zmm28
  vpmuldq %zmm15, %zmm22, %zmm19
  vmovshdup %zmm28, %zmm23{%k1}
  vpmulld %zmm1, %zmm23, %zmm28
  vpmuldq 448(%rbx), %zmm21, %zmm29
  vpsubd %zmm14, %zmm13, %zmm24
  vmovdqa64 %zmm18, %zmm23
  vpermt2d %zmm11, %zmm3, %zmm18
  vpaddd %zmm26, %zmm17, %zmm17
  vpermt2d %zmm11, %zmm2, %zmm23
  vmovshdup 832(%rbx), %zmm11
  vmovshdup %zmm29, %zmm19{%k1}
  vmovshdup %zmm8, %zmm26
  vpmuldq %zmm11, %zmm26, %zmm26
  vmovshdup 704(%rbx), %zmm29
  vpaddd %zmm16, %zmm7, %zmm15
  vpmulld 512(%rbx), %zmm21, %zmm7
  vpmulld 768(%rbx), %zmm24, %zmm21
  vmovdqa64 %zmm5, %zmm25
  vpmulld %zmm1, %zmm19, %zmm19
  vpmulld 1024(%rbx), %zmm27, %zmm22
  vmovshdup %zmm24, %zmm16
  vpmuldq %zmm29, %zmm16, %zmm16
  vpmuldq 704(%rbx), %zmm24, %zmm29
  vpmuldq 832(%rbx), %zmm8, %zmm24
  vpmulld 896(%rbx), %zmm8, %zmm8
  vmovshdup %zmm29, %zmm16{%k1}
  vpmulld 640(%rbx), %zmm20, %zmm29
  vpaddd %zmm14, %zmm13, %zmm13
  vpermt2d %zmm12, %zmm2, %zmm25
  vpmulld %zmm1, %zmm16, %zmm16
  vpsubd %zmm28, %zmm29, %zmm29
  vpsubd %zmm19, %zmm7, %zmm20
  vmovdqa64 %zmm0, %zmm7
  vpermt2d %zmm9, %zmm2, %zmm7
  vmovdqa64 %zmm6, %zmm28
  vpmuldq 960(%rbx), %zmm27, %zmm14
  vmovshdup %zmm27, %zmm27
  vmovshdup %zmm24, %zmm26{%k1}
  vmovshdup 960(%rbx), %zmm11
  vpmuldq %zmm11, %zmm27, %zmm24
  vpermt2d %zmm9, %zmm3, %zmm0
  vmovshdup %zmm14, %zmm24{%k1}
  vpmulld %zmm1, %zmm26, %zmm26
  vpsubd %zmm16, %zmm21, %zmm19
  vmovdqa64 %zmm10, %zmm27
  vpsubd %zmm0, %zmm7, %zmm21
  vpermt2d %zmm20, %zmm3, %zmm10
  vpaddd %zmm0, %zmm7, %zmm0
  vpsubd %zmm18, %zmm23, %zmm7
  vpermt2d %zmm29, %zmm2, %zmm28
  vmovdqa64 %zmm15, %zmm14
  vpermt2d %zmm12, %zmm3, %zmm5
  vmovshdup 1088(%rbx), %zmm12
  vmovdqa64 %zmm13, %zmm9
  vpsubd %zmm26, %zmm8, %zmm8
  vpermt2d %zmm8, %zmm2, %zmm14
  vpermt2d %zmm19, %zmm2, %zmm9
  vpermt2d %zmm20, %zmm2, %zmm27
  vmovshdup 1216(%rbx), %zmm20
  vpermt2d %zmm29, %zmm3, %zmm6
  vpaddd %zmm6, %zmm28, %zmm29
  vpaddd %zmm18, %zmm23, %zmm18
  vpsubd %zmm6, %zmm28, %zmm6
  vpsubd %zmm5, %zmm25, %zmm16
  vpmulld %zmm1, %zmm24, %zmm24
  vpsubd %zmm24, %zmm22, %zmm24
  vmovshdup %zmm21, %zmm22
  vmovshdup %zmm16, %zmm28
  vpmuldq 1216(%rbx), %zmm16, %zmm11
  vpermt2d %zmm19, %zmm3, %zmm13
  vpmuldq %zmm12, %zmm22, %zmm22
  vmovdqa64 %zmm17, %zmm19
  vmovshdup 1344(%rbx), %zmm23
  vpermt2d %zmm24, %zmm2, %zmm19
  vpermt2d %zmm8, %zmm3, %zmm15
  vpermt2d %zmm24, %zmm3, %zmm17
  vpaddd %zmm5, %zmm25, %zmm5
  vpmuldq %zmm20, %zmm28, %zmm12
  vmovshdup 1600(%rbx), %zmm3
  vpmuldq 1088(%rbx), %zmm21, %zmm20
  vpmuldq 1600(%rbx), %zmm6, %zmm2
  vmovshdup %zmm7, %zmm26
  vpaddd %zmm13, %zmm9, %zmm25
  vmovshdup %zmm6, %zmm28
  vpmuldq %zmm3, %zmm28, %zmm8
  vmovshdup %zmm11, %zmm12{%k1}
  vmovshdup %zmm20, %zmm22{%k1}
  vpsubd %zmm13, %zmm9, %zmm24
  vmovshdup 1472(%rbx), %zmm9
  vpmuldq %zmm23, %zmm26, %zmm20
  vpsubd %zmm10, %zmm27, %zmm26
  vpmulld %zmm1, %zmm22, %zmm3
  vpmulld 1408(%rbx), %zmm7, %zmm22
  vpmulld 1792(%rbx), %zmm24, %zmm13
  vpaddd %zmm10, %zmm27, %zmm10
  vpmuldq 1344(%rbx), %zmm7, %zmm23
  vmovshdup %zmm23, %zmm20{%k1}
  vpmulld %zmm1, %zmm20, %zmm7
  vpmulld 1152(%rbx), %zmm21, %zmm20
  vmovshdup %zmm2, %zmm8{%k1}
  vmovshdup %zmm26, %zmm28
  vpmuldq %zmm9, %zmm28, %zmm28
  vmovshdup %zmm24, %zmm27
  vpmuldq 1472(%rbx), %zmm26, %zmm11
  vpsubd %zmm15, %zmm14, %zmm21
  vmovshdup %zmm11, %zmm28{%k1}
  vpaddd %zmm15, %zmm14, %zmm23
  vpmulld %zmm1, %zmm28, %zmm28
  vpmuldq 1728(%rbx), %zmm24, %zmm2
  vpmulld 1536(%rbx), %zmm26, %zmm24
  vpsubd %zmm3, %zmm20, %zmm9
  vpmulld 1664(%rbx), %zmm6, %zmm6
  vmovshdup 1728(%rbx), %zmm15
  vpmuldq %zmm15, %zmm27, %zmm27
  vmovshdup %zmm2, %zmm27{%k1}
  vshufi64x2 $68, %zmm9, %zmm0, %zmm20
  vshufi64x2 $238, %zmm9, %zmm0, %zmm0
  vpmulld %zmm1, %zmm27, %zmm11
  vpsubd %zmm17, %zmm19, %zmm15
  vpsubd %zmm7, %zmm22, %zmm3
  vpmulld 1920(%rbx), %zmm21, %zmm22
  vpmulld %zmm1, %zmm8, %zmm26
  vpsubd %zmm26, %zmm6, %zmm7
  vpsubd %zmm11, %zmm13, %zmm8
  vpmulld 1280(%rbx), %zmm16, %zmm14
  vmovshdup %zmm21, %zmm27
  vpmuldq 1984(%rbx), %zmm15, %zmm9
  vshufi64x2 $238, %zmm3, %zmm18, %zmm26
  vpsubd %zmm28, %zmm24, %zmm24
  vmovshdup %zmm15, %zmm28
  vpmuldq 1856(%rbx), %zmm21, %zmm13
  vmovshdup 1856(%rbx), %zmm2
  vpmuldq %zmm2, %zmm27, %zmm27
  vshufi64x2 $238, %zmm24, %zmm10, %zmm16
  vshufi64x2 $238, %zmm7, %zmm29, %zmm6
  vshufi64x2 $68, %zmm24, %zmm10, %zmm10
  vpmulld %zmm1, %zmm12, %zmm12
  vpsubd %zmm12, %zmm14, %zmm14
  vmovshdup %zmm13, %zmm27{%k1}
  vshufi64x2 $238, %zmm14, %zmm5, %zmm12
  vpmulld 2048(%rbx), %zmm15, %zmm15
  vshufi64x2 $68, %zmm14, %zmm5, %zmm11
  vmovshdup 2368(%rbx), %zmm24
  vpaddd %zmm12, %zmm11, %zmm2
  vmovshdup 1984(%rbx), %zmm5
  vpmulld %zmm1, %zmm27, %zmm14
  vpmuldq %zmm5, %zmm28, %zmm27
  vshufi64x2 $68, %zmm3, %zmm18, %zmm18
  vpaddd %zmm26, %zmm18, %zmm3
  vmovshdup %zmm9, %zmm27{%k1}
  vpmulld %zmm1, %zmm27, %zmm21
  vpsubd %zmm14, %zmm22, %zmm27
  vshufi64x2 $238, %zmm27, %zmm23, %zmm9
  vpsubd %zmm26, %zmm18, %zmm5
  vpaddd %zmm17, %zmm19, %zmm17
  vpsubd %zmm16, %zmm10, %zmm26
  vpsubd %zmm12, %zmm11, %zmm11
  vshufi64x2 $68, %zmm27, %zmm23, %zmm19
  vpsubd %zmm0, %zmm20, %zmm23
  vpmuldq 2112(%rbx), %zmm23, %zmm14
  vpsubd %zmm21, %zmm15, %zmm27
  vshufi64x2 $68, %zmm7, %zmm29, %zmm13
  vshufi64x2 $68, %zmm8, %zmm25, %zmm7
  vmovshdup 2112(%rbx), %zmm18
  vpaddd %zmm16, %zmm10, %zmm10
  vmovshdup %zmm23, %zmm28
  vpmuldq %zmm18, %zmm28, %zmm22
  vmovshdup %zmm11, %zmm12
  vmovshdup %zmm5, %zmm16
  vpaddd %zmm0, %zmm20, %zmm0
  vshufi64x2 $68, %zmm27, %zmm17, %zmm20
  vshufi64x2 $238, %zmm8, %zmm25, %zmm28
  vpsubd %zmm6, %zmm13, %zmm15
  vmovshdup %zmm14, %zmm22{%k1}
  vpmulld %zmm1, %zmm22, %zmm22
  vpsubd %zmm28, %zmm7, %zmm8
  vmovshdup 2240(%rbx), %zmm29
  vpmuldq %zmm29, %zmm12, %zmm18
  vpmulld 2176(%rbx), %zmm23, %zmm25
  vpsubd %zmm22, %zmm25, %zmm29
  vpmuldq 2496(%rbx), %zmm26, %zmm21
  vshufi64x2 $238, %zmm27, %zmm17, %zmm12
  vpmulld 2432(%rbx), %zmm5, %zmm25
  vmovshdup 2496(%rbx), %zmm17
  vpmuldq %zmm24, %zmm16, %zmm24
  vpmulld 2560(%rbx), %zmm26, %zmm16
  vmovshdup %zmm26, %zmm23
  vpmuldq 2368(%rbx), %zmm5, %zmm26
  vmovshdup %zmm26, %zmm24{%k1}
  vpaddd %zmm6, %zmm13, %zmm6
  vmovshdup 2624(%rbx), %zmm22
  vpmuldq 2240(%rbx), %zmm11, %zmm14
  vmovshdup %zmm15, %zmm27
  vmovshdup %zmm14, %zmm18{%k1}
  vmovshdup %zmm8, %zmm5
  vpaddd %zmm28, %zmm7, %zmm7
  vpmuldq 2624(%rbx), %zmm15, %zmm13
  vpmuldq %zmm17, %zmm23, %zmm23
  vpmulld %zmm1, %zmm24, %zmm26
  vpmulld 2688(%rbx), %zmm15, %zmm17
  vpmulld 2816(%rbx), %zmm8, %zmm15
  vpsubd %zmm26, %zmm25, %zmm14
  vmovshdup %zmm21, %zmm23{%k1}
  vpmuldq %zmm22, %zmm27, %zmm28
  vmovshdup 3008(%rbx), %zmm24
  vmovshdup %zmm13, %zmm28{%k1}
  vpmulld %zmm1, %zmm28, %zmm27
  vpmuldq 2752(%rbx), %zmm8, %zmm22
  vpaddd %zmm9, %zmm19, %zmm28
  vmovshdup 2752(%rbx), %zmm25
  vpmuldq %zmm25, %zmm5, %zmm5
  vpmulld %zmm1, %zmm18, %zmm26
  vpmulld %zmm1, %zmm23, %zmm23
  vpmulld 2304(%rbx), %zmm11, %zmm11
  vshufi64x2 $136, %zmm29, %zmm0, %zmm13
  vmovshdup %zmm22, %zmm5{%k1}
  vpmulld %zmm1, %zmm5, %zmm18
  vpsubd %zmm9, %zmm19, %zmm5
  vpsubd %zmm18, %zmm15, %zmm25
  vshufi64x2 $136, %zmm14, %zmm3, %zmm18
  vpsubd %zmm23, %zmm16, %zmm15
  vshufi64x2 $136, %zmm25, %zmm7, %zmm8
  vshufi64x2 $221, %zmm29, %zmm0, %zmm0
  vmovshdup 3136(%rbx), %zmm29
  vmovshdup %zmm5, %zmm16
  vmovshdup 2880(%rbx), %zmm23
  vshufi64x2 $136, %zmm15, %zmm10, %zmm19
  vpsubd %zmm0, %zmm13, %zmm22
  vpsubd %zmm26, %zmm11, %zmm11
  vshufi64x2 $221, %zmm15, %zmm10, %zmm10
  vpmuldq 2880(%rbx), %zmm5, %zmm26
  vpmulld 3200(%rbx), %zmm22, %zmm15
  vshufi64x2 $221, %zmm14, %zmm3, %zmm3
  vpsubd %zmm12, %zmm20, %zmm14
  vpmuldq %zmm23, %zmm16, %zmm16
  vpaddd %zmm0, %zmm13, %zmm0
  vmovshdup %zmm14, %zmm21
  vpmuldq %zmm24, %zmm21, %zmm23
  vmovshdup 3264(%rbx), %zmm9
  vpaddd %zmm12, %zmm20, %zmm20
  vpmuldq 3008(%rbx), %zmm14, %zmm13
  vpsubd %zmm3, %zmm18, %zmm24
  vmovshdup %zmm26, %zmm16{%k1}
  vpmulld %zmm1, %zmm16, %zmm21
  vpaddd %zmm3, %zmm18, %zmm3
  vpmulld 2944(%rbx), %zmm5, %zmm5
  vpsubd %zmm21, %zmm5, %zmm26
  vmovshdup %zmm13, %zmm23{%k1}
  vpmulld 3072(%rbx), %zmm14, %zmm14
  vpmulld %zmm1, %zmm23, %zmm18
  vshufi64x2 $221, %zmm25, %zmm7, %zmm7
  vpsubd %zmm27, %zmm17, %zmm17
  vpsubd %zmm18, %zmm14, %zmm14
  vshufi64x2 $136, %zmm14, %zmm20, %zmm23
  vshufi64x2 $221, %zmm14, %zmm20, %zmm12
  vshufi64x2 $136, %zmm11, %zmm2, %zmm16
  vmovshdup %zmm22, %zmm25
  vpmulld 3456(%rbx), %zmm24, %zmm18
  vshufi64x2 $221, %zmm11, %zmm2, %zmm2
  vpsubd %zmm2, %zmm16, %zmm11
  vmovshdup %zmm11, %zmm20
  vpmuldq 3264(%rbx), %zmm11, %zmm14
  vpmuldq %zmm29, %zmm25, %zmm29
  vshufi64x2 $136, %zmm26, %zmm28, %zmm21
  vshufi64x2 $221, %zmm26, %zmm28, %zmm5
  vshufi64x2 $136, %zmm17, %zmm6, %zmm28
  vpmuldq 3136(%rbx), %zmm22, %zmm25
  vpmuldq 3392(%rbx), %zmm24, %zmm13
  vmovshdup 3392(%rbx), %zmm22
  vpmuldq %zmm9, %zmm20, %zmm27
  vmovshdup %zmm14, %zmm27{%k1}
  vmovshdup 3776(%rbx), %zmm26
  vmovshdup %zmm24, %zmm24
  vpmuldq %zmm22, %zmm24, %zmm20
  vmovshdup %zmm25, %zmm29{%k1}
  vpmulld %zmm1, %zmm29, %zmm22
  vpsubd %zmm22, %zmm15, %zmm9
  vpsubd %zmm10, %zmm19, %zmm25
  vshufi64x2 $221, %zmm17, %zmm6, %zmm6
  vpsubd %zmm7, %zmm8, %zmm29
  vpaddd %zmm10, %zmm19, %zmm19
  vmovshdup %zmm29, %zmm14
  vpaddd %zmm2, %zmm16, %zmm2
  vpaddd %zmm7, %zmm8, %zmm7
  vpmulld %zmm1, %zmm27, %zmm27
  vmovshdup %zmm13, %zmm20{%k1}
  vpmulld %zmm1, %zmm20, %zmm16
  vpmuldq 3520(%rbx), %zmm25, %zmm10
  vmovshdup %zmm25, %zmm24
  vmovshdup 3648(%rbx), %zmm8
  vpmulld 3328(%rbx), %zmm11, %zmm11
  vpmuldq %zmm26, %zmm14, %zmm14
  vpsubd %zmm12, %zmm23, %zmm20
  vpsubd %zmm16, %zmm18, %zmm16
  vpsubd %zmm6, %zmm28, %zmm15
  vpaddd %zmm12, %zmm23, %zmm12
  vmovshdup 3520(%rbx), %zmm22
  vpmuldq %zmm22, %zmm24, %zmm22
  vpsubd %zmm19, %zmm3, %zmm17
  vmovshdup %zmm10, %zmm22{%k1}
  vpmulld 3584(%rbx), %zmm25, %zmm13
  vpaddd %zmm19, %zmm3, %zmm3
  vpsubd %zmm2, %zmm0, %zmm25
  vpmuldq 4032(%rbx), %zmm20, %zmm24
  vpsubd %zmm27, %zmm11, %zmm10
  vmovshdup %zmm15, %zmm26
  vpaddd %zmm6, %zmm28, %zmm28
  vpmuldq 3648(%rbx), %zmm15, %zmm23
  vpsubd %zmm5, %zmm21, %zmm27
  vpmuldq %zmm8, %zmm26, %zmm26
  vmovshdup %zmm23, %zmm26{%k1}
  vpmuldq 3776(%rbx), %zmm29, %zmm11
  vpmulld %zmm1, %zmm26, %zmm26
  vpmulld %zmm1, %zmm22, %zmm6
  vpaddd %zmm5, %zmm21, %zmm5
  vmovshdup 3904(%rbx), %zmm22
  vpmuldq 3904(%rbx), %zmm27, %zmm18
  vmovshdup %zmm27, %zmm21
  vmovshdup %zmm25, %zmm8
  vpsubd %zmm6, %zmm13, %zmm13
  vmovshdup %zmm20, %zmm19
  vpmuldq %zmm22, %zmm21, %zmm21
  vmovshdup %zmm18, %zmm21{%k1}
  vpsubd %zmm10, %zmm9, %zmm18
  vmovshdup 4032(%rbx), %zmm22
  vpaddd %zmm10, %zmm9, %zmm9
  vpmuldq 4160(%rbx), %zmm25, %zmm10
  vpmulld 3712(%rbx), %zmm15, %zmm23
  vmovshdup %zmm11, %zmm14{%k1}
  vpmulld %zmm1, %zmm14, %zmm11
  vpsubd %zmm7, %zmm28, %zmm14
  vpmulld 3968(%rbx), %zmm27, %zmm27
  vpmulld %zmm1, %zmm21, %zmm21
  vpmuldq %zmm22, %zmm19, %zmm15
  vmovshdup %zmm18, %zmm22
  vmovshdup 4160(%rbx), %zmm6
  vpmuldq %zmm6, %zmm8, %zmm19
  vmovshdup %zmm10, %zmm19{%k1}
  vpmulld 4096(%rbx), %zmm20, %zmm6
  vpsubd %zmm26, %zmm23, %zmm26
  vmovshdup %zmm24, %zmm15{%k1}
  vpmulld %zmm1, %zmm15, %zmm15
  vpaddd %zmm2, %zmm0, %zmm0
  vpsubd %zmm13, %zmm16, %zmm8
  vmovshdup %zmm17, %zmm10
  vpmulld 3840(%rbx), %zmm29, %zmm24
  vpsubd %zmm21, %zmm27, %zmm20
  vpmuldq (%rbx){1to8}, %zmm18, %zmm29
  vpaddd %zmm7, %zmm28, %zmm23
  vpmuldq (%rbx){1to8}, %zmm22, %zmm28
  vmovshdup 4416(%rbx), %zmm7
  vpsubd %zmm15, %zmm6, %zmm15
  vmovshdup 4288(%rbx), %zmm21
  vpmuldq %zmm21, %zmm10, %zmm10
  vpmulld %zmm1, %zmm19, %zmm2
  vpmulld 4(%rbx){1to16}, %zmm18, %zmm6
  vpmulld 4352(%rbx), %zmm17, %zmm27
  vmovshdup %zmm29, %zmm28{%k1}
  vpsubd %zmm11, %zmm24, %zmm29
  vmovshdup %zmm8, %zmm22
  vpmulld %zmm1, %zmm28, %zmm28
  vpmulld 12(%rbx){1to16}, %zmm8, %zmm19
  vpmulld 4224(%rbx), %zmm25, %zmm24
  vpmuldq 8(%rbx){1to8}, %zmm22, %zmm11
  vpmuldq 8(%rbx){1to8}, %zmm8, %zmm25
  vpaddd %zmm29, %zmm26, %zmm8
  vmovshdup %zmm25, %zmm11{%k1}
  vpmuldq 4288(%rbx), %zmm17, %zmm21
  vmovshdup %zmm21, %zmm10{%k1}
  vpmulld %zmm1, %zmm11, %zmm11
  vpmulld %zmm1, %zmm10, %zmm25
  vmovshdup %zmm14, %zmm17
  vpmuldq %zmm7, %zmm17, %zmm7
  vpsubd %zmm2, %zmm24, %zmm2
  vpaddd %zmm13, %zmm16, %zmm24
  vpmuldq 4416(%rbx), %zmm14, %zmm10
  vpsubd %zmm12, %zmm5, %zmm18
  vpsubd %zmm11, %zmm19, %zmm17
  vpsubd %zmm29, %zmm26, %zmm21
  vpsubd %zmm24, %zmm9, %zmm11
  vmovshdup %zmm10, %zmm7{%k1}
  vpmulld 4480(%rbx), %zmm14, %zmm29
  vmovshdup %zmm18, %zmm19
  vmovshdup 4544(%rbx), %zmm22
  vpmuldq 4544(%rbx), %zmm18, %zmm26
  vpsubd %zmm28, %zmm6, %zmm10
  vpmuldq %zmm22, %zmm19, %zmm19
  vpaddd %zmm12, %zmm5, %zmm28
  vpsubd %zmm15, %zmm20, %zmm12
  vpaddd %zmm15, %zmm20, %zmm15
  vpmulld 20(%rbx){1to16}, %zmm21, %zmm20
  vpsubd %zmm25, %zmm27, %zmm16
  vmovshdup %zmm26, %zmm19{%k1}
  vpmulld 4608(%rbx), %zmm18, %zmm25
  vpmulld 28(%rbx){1to16}, %zmm12, %zmm26
  vpmuldq 16(%rbx){1to8}, %zmm21, %zmm14
  vmovshdup %zmm21, %zmm6
  vpsubd %zmm3, %zmm0, %zmm21
  vpaddd %zmm3, %zmm0, %zmm0
  vmovshdup %zmm21, %zmm5
  vpmuldq 24(%rbx){1to8}, %zmm12, %zmm3
  vpmuldq 16(%rbx){1to8}, %zmm6, %zmm13
  vmovshdup %zmm14, %zmm13{%k1}
  vpmulld %zmm1, %zmm7, %zmm6
  vmovshdup 4672(%rbx), %zmm14
  vpmulld %zmm1, %zmm19, %zmm27
  vpaddd %zmm16, %zmm2, %zmm18
  vpsubd %zmm17, %zmm10, %zmm22
  vpsubd %zmm16, %zmm2, %zmm2
  vpmuldq 4672(%rbx), %zmm21, %zmm16
  vpmulld %zmm1, %zmm13, %zmm13
  vpmuldq %zmm14, %zmm5, %zmm5
  vmovshdup %zmm16, %zmm5{%k1}
  vpaddd %zmm24, %zmm9, %zmm9
  vmovshdup %zmm11, %zmm24
  vmovshdup %zmm12, %zmm19
  vpsubd %zmm6, %zmm29, %zmm6
  vpmulld %zmm1, %zmm5, %zmm7
  vpmuldq 24(%rbx){1to8}, %zmm19, %zmm16
  vpsubd %zmm28, %zmm23, %zmm14
  vpsubd %zmm27, %zmm25, %zmm27
  vpsubd %zmm27, %zmm6, %zmm19
  vpmulld 4736(%rbx), %zmm21, %zmm12
  vpsubd %zmm7, %zmm12, %zmm7
  vmovshdup %zmm2, %zmm25
  vpaddd %zmm17, %zmm10, %zmm5
  vpaddd %zmm28, %zmm23, %zmm17
  vpsubd %zmm13, %zmm20, %zmm12
  vpmuldq 32(%rbx){1to8}, %zmm25, %zmm20
  vpmulld 36(%rbx){1to16}, %zmm11, %zmm13
  vpmuldq 32(%rbx){1to8}, %zmm24, %zmm24
  vpmuldq 32(%rbx){1to8}, %zmm22, %zmm25
  vpaddd %zmm4, %zmm5, %zmm10
  vmovshdup %zmm3, %zmm16{%k1}
  vmovshdup %zmm14, %zmm5
  vpmuldq 32(%rbx){1to8}, %zmm11, %zmm21
  vmovshdup %zmm21, %zmm24{%k1}
  vpmuldq 40(%rbx){1to8}, %zmm19, %zmm21
  vpmulld %zmm1, %zmm16, %zmm29
  vpsubd %zmm29, %zmm26, %zmm11
  vpmulld 36(%rbx){1to16}, %zmm22, %zmm16
  vmovshdup %zmm22, %zmm29
  vpmuldq 32(%rbx){1to8}, %zmm29, %zmm22
  vpmulld %zmm1, %zmm24, %zmm3
  vmovshdup 4800(%rbx), %zmm26
  vmovshdup %zmm25, %zmm22{%k1}
  vpmuldq 4800(%rbx), %zmm14, %zmm23
  vpmulld %zmm1, %zmm22, %zmm24
  vpmuldq 32(%rbx){1to8}, %zmm2, %zmm29
  vpsubd %zmm3, %zmm13, %zmm13
  vpaddd %zmm15, %zmm8, %zmm22
  vpaddd %zmm27, %zmm6, %zmm6
  vpmuldq %zmm26, %zmm5, %zmm27
  vmovshdup %zmm29, %zmm20{%k1}
  vpsubd %zmm11, %zmm12, %zmm25
  vmovshdup %zmm19, %zmm28
  vpsubd %zmm15, %zmm8, %zmm8
  vmovshdup %zmm25, %zmm29
  vpmulld 4864(%rbx), %zmm14, %zmm5
  vpmuldq 40(%rbx){1to8}, %zmm29, %zmm14
  vpmulld %zmm1, %zmm20, %zmm20
  vpaddd %zmm4, %zmm0, %zmm15
  vpaddd %zmm11, %zmm12, %zmm3
  vpmulld 44(%rbx){1to16}, %zmm19, %zmm12
  vpmulld 44(%rbx){1to16}, %zmm25, %zmm19
  vpmuldq 40(%rbx){1to8}, %zmm25, %zmm11
  vpsubd %zmm17, %zmm15, %zmm29
  vmovshdup %zmm23, %zmm27{%k1}
  vmovshdup %zmm11, %zmm14{%k1}
  vpmulld %zmm1, %zmm27, %zmm27
  vpmuldq 40(%rbx){1to8}, %zmm28, %zmm23
  vmovshdup %zmm21, %zmm23{%k1}
  vpmulld %zmm1, %zmm14, %zmm14
  vpsubd %zmm14, %zmm19, %zmm14
  vpmulld 4992(%rbx), %zmm29, %zmm0
  vpmulld 36(%rbx){1to16}, %zmm2, %zmm2
  vpaddd %zmm17, %zmm15, %zmm25
  vpmuludq 5056(%rbx), %zmm25, %zmm28
  vpsubd %zmm20, %zmm2, %zmm2
  vpaddd %zmm4, %zmm7, %zmm7
  vmovshdup %zmm8, %zmm26
  vpmuldq 40(%rbx){1to8}, %zmm26, %zmm26
  vpmuldq 40(%rbx){1to8}, %zmm8, %zmm15
  vmovshdup %zmm25, %zmm17
  vmovshdup 5056(%rbx), %zmm11
  vmovshdup %zmm15, %zmm26{%k1}
  vpmulld 44(%rbx){1to16}, %zmm8, %zmm8
  vpsubd %zmm24, %zmm16, %zmm16
  vpmuludq %zmm11, %zmm17, %zmm20
  vpsubd %zmm27, %zmm5, %zmm11
  vmovshdup %zmm28, %zmm20{%k1}
  vpmuludq 4928(%rbx), %zmm29, %zmm21
  vpsubd %zmm11, %zmm7, %zmm28
  vmovshdup %zmm29, %zmm19
  vpaddd %zmm4, %zmm9, %zmm15
  vpaddd %zmm22, %zmm15, %zmm29
  vpmulld %zmm1, %zmm26, %zmm17
  vpsubd %zmm17, %zmm8, %zmm8
  vpmulld 5120(%rbx), %zmm25, %zmm24
  vpsubd %zmm22, %zmm15, %zmm26
  vmovshdup 4928(%rbx), %zmm9
  vpmuludq %zmm9, %zmm19, %zmm5
  vpaddd %zmm4, %zmm18, %zmm18
  vpmuludq 48(%rbx){1to8}, %zmm26, %zmm19
  vmovshdup %zmm21, %zmm5{%k1}
  vpaddd %zmm3, %zmm10, %zmm25
  vpsubd %zmm6, %zmm18, %zmm22
  vpmulld %zmm1, %zmm23, %zmm9
  vpsubd %zmm9, %zmm12, %zmm9
  vpmulld %zmm1, %zmm20, %zmm15
  vpaddd %zmm6, %zmm18, %zmm23
  vpsubd %zmm3, %zmm10, %zmm20
  vmovshdup %zmm22, %zmm10
  vpmuludq 48(%rbx){1to8}, %zmm10, %zmm12
  vpaddd %zmm4, %zmm13, %zmm13
  vmovshdup %zmm26, %zmm17
  vpsrld $23, %zmm29, %zmm21
  vpsubd %zmm15, %zmm24, %zmm27
  vpmulld %zmm1, %zmm21, %zmm3
  vpmuludq 48(%rbx){1to8}, %zmm17, %zmm17
  vmovshdup %zmm19, %zmm17{%k1}
  vpmulld %zmm1, %zmm17, %zmm19
  vpmulld 52(%rbx){1to16}, %zmm26, %zmm21
  vpsubd %zmm19, %zmm21, %zmm17
  vpaddd %zmm11, %zmm7, %zmm7
  vpaddd %zmm4, %zmm2, %zmm24
  vpaddd %zmm9, %zmm24, %zmm2
  vpsubd %zmm9, %zmm24, %zmm18
  vpmulld 52(%rbx){1to16}, %zmm28, %zmm6
  vpmuludq 48(%rbx){1to8}, %zmm20, %zmm10
  vpmuludq 48(%rbx){1to8}, %zmm22, %zmm24
  vpsrld $23, %zmm23, %zmm21
  vmovshdup %zmm20, %zmm15
  vpmuludq 48(%rbx){1to8}, %zmm15, %zmm9
  vpmulld %zmm1, %zmm21, %zmm26
  vpsrld $23, %zmm7, %zmm11
  vpsubd %zmm3, %zmm29, %zmm3
  vmovshdup %zmm28, %zmm19
  vmovshdup %zmm24, %zmm12{%k1}
  vmovshdup %zmm10, %zmm9{%k1}
  vpmulld %zmm1, %zmm5, %zmm24
  vpmuludq 48(%rbx){1to8}, %zmm18, %zmm5
  vpmulld 52(%rbx){1to16}, %zmm22, %zmm22
  vpmulld %zmm1, %zmm9, %zmm15
  vpsrld $23, %zmm25, %zmm9
  vpsubd %zmm24, %zmm0, %zmm0
  vpsubd %zmm26, %zmm23, %zmm24
  vpmulld %zmm1, %zmm12, %zmm21
  vpaddd %zmm8, %zmm13, %zmm26
  vpsubd %zmm8, %zmm13, %zmm29
  vpsrld $23, %zmm26, %zmm13
  vpmulld %zmm1, %zmm9, %zmm12
  vpmuludq 48(%rbx){1to8}, %zmm19, %zmm23
  vmovshdup %zmm18, %zmm8
  vpsubd %zmm12, %zmm25, %zmm12
  vpmulld 52(%rbx){1to16}, %zmm20, %zmm25
  vmovdqa64 %zmm27, (%rdx)
  vpmuludq 48(%rbx){1to8}, %zmm28, %zmm10
  vpmulld %zmm1, %zmm11, %zmm9
  vpsubd %zmm9, %zmm7, %zmm11
  vpmuludq 48(%rbx){1to8}, %zmm8, %zmm27
  vpmulld %zmm1, %zmm13, %zmm13
  vmovdqa64 %zmm11, 256(%rdx)
  vmovshdup %zmm29, %zmm8
  vmovshdup %zmm10, %zmm23{%k1}
  vpmuludq 48(%rbx){1to8}, %zmm8, %zmm8
  vpmuludq 48(%rbx){1to8}, %zmm29, %zmm19
  vpmulld %zmm1, %zmm23, %zmm9
  vpsrld $23, %zmm2, %zmm7
  vmovdqa64 %zmm0, 512(%rdx)
  vmovshdup %zmm19, %zmm8{%k1}
  vpmulld %zmm1, %zmm7, %zmm7
  vmovdqa64 %zmm12, 192(%rdx)
  vmovdqa64 %zmm3, 64(%rdx)
  vpaddd %zmm4, %zmm16, %zmm4
  vpsubd %zmm21, %zmm22, %zmm22
  vmovdqa64 %zmm22, 640(%rdx)
  vpsubd %zmm9, %zmm6, %zmm0
  vpaddd %zmm14, %zmm4, %zmm12
  vpsubd %zmm14, %zmm4, %zmm14
  vpsubd %zmm7, %zmm2, %zmm7
  vpsrld $23, %zmm12, %zmm16
  vmovdqa64 %zmm24, 128(%rdx)
  vmovshdup %zmm14, %zmm4
  vpsubd %zmm15, %zmm25, %zmm25
  vmovdqa64 %zmm25, 704(%rdx)
  vpmulld %zmm1, %zmm8, %zmm10
  vpmulld %zmm1, %zmm16, %zmm15
  vmovshdup %zmm5, %zmm27{%k1}
  vpmuludq 48(%rbx){1to8}, %zmm4, %zmm5
  vpmulld 52(%rbx){1to16}, %zmm29, %zmm8
  vpsubd %zmm15, %zmm12, %zmm3
  vpmuludq 48(%rbx){1to8}, %zmm14, %zmm11
  vpsubd %zmm10, %zmm8, %zmm6
  vmovshdup %zmm11, %zmm5{%k1}
  vpmulld 52(%rbx){1to16}, %zmm14, %zmm12
  vpmulld %zmm1, %zmm5, %zmm25
  vpsubd %zmm13, %zmm26, %zmm26
  vmovdqa64 %zmm26, 320(%rdx)
  vpmulld 52(%rbx){1to16}, %zmm18, %zmm21
  vpmulld %zmm1, %zmm27, %zmm8
  vpsubd %zmm8, %zmm21, %zmm8
  vpsubd %zmm25, %zmm12, %zmm1
  vmovdqa64 %zmm1, 960(%rdx)
  vmovdqa64 %zmm8, 896(%rdx)
  vmovdqa64 %zmm6, 832(%rdx)
  vmovdqa64 %zmm17, 576(%rdx)
  vmovdqa64 %zmm7, 384(%rdx)
  vmovdqa64 %zmm0, 768(%rdx)
  vmovdqa64 %zmm3, 448(%rdx)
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
FASTP_END fastpq_dsa_row_avx512

FASTP_TEXT fastpq_dsa_key_row_avx512
/* (t1, t0, a, s, s2, scratch), with the length of the row in rax. The fields are packed in scratch,
 * where stores may overlap, and then copied out. */
  .p2align 6
FASTP_STATIC fastpq_dsa_key_row_avx512
  movq %rdi, 2304(%r9)
  vmovdqu64 128(%r8), %zmm11
  movq %rsi, 2312(%r9)
  vmovdqu64 64(%r8), %zmm20
  vmovdqu64 (%r8), %zmm21
  vmovdqa64 %zmm21, (%r9)
  vmovdqa64 %zmm20, 64(%r9)
  vmovdqu64 192(%r8), %zmm22
  vmovdqa64 %zmm11, 128(%r9)
  vmovdqa64 %zmm22, 192(%r9)
  movq %r9, %r10
  movq %r9, %r11
  leaq 256(%r9), %rsi
  movq %rdx, %r8
  movq %rcx, %r9
  movq %rsi, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx512
  vmovdqa64 Ldsa_avx512_c56(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c26(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c57(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c58(%rip), %zmm3
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_key_row_avx512_entries:
  vmovdqa64 128(%rdx), %zmm26
  vpmovsxbd 16(%r10), %zmm19
  vpmovsxbd 32(%r10), %zmm7
  vpmovsxbd (%r10), %zmm23
  vpmovsxbd 48(%r10), %zmm10
  vmovdqa64 192(%rdx), %zmm5
  vmovdqa64 (%rdx), %zmm4
  vpaddd %zmm23, %zmm4, %zmm9
  vpaddd %zmm0, %zmm9, %zmm23
  vpaddd %zmm7, %zmm26, %zmm25
  vpaddd %zmm10, %zmm5, %zmm4
  vpaddd %zmm0, %zmm4, %zmm11
  vpminud %zmm11, %zmm4, %zmm15
  vpsubd %zmm0, %zmm15, %zmm31
  vmovdqa64 64(%rdx), %zmm16
  vpminud %zmm31, %zmm15, %zmm27
  vpaddd %zmm19, %zmm16, %zmm12
  vpsubd %zmm27, %zmm2, %zmm15
  vpaddd %zmm0, %zmm12, %zmm28
  vpminud %zmm28, %zmm12, %zmm7
  vpsubd %zmm0, %zmm7, %zmm10
  vpaddd %zmm0, %zmm25, %zmm11
  vpaddd %zmm1, %zmm27, %zmm12
  vpminud %zmm11, %zmm25, %zmm14
  vpsubd %zmm0, %zmm14, %zmm13
  vpminud %zmm13, %zmm14, %zmm19
  vpsubd %zmm19, %zmm2, %zmm22
  addq $256, %rdx
  vpminud %zmm10, %zmm7, %zmm8
  vpaddd %zmm1, %zmm19, %zmm31
  vpsrld $13, %zmm31, %zmm6
  vpsrld $13, %zmm12, %zmm16
  vpaddd %zmm1, %zmm8, %zmm18
  vpandd %zmm3, %zmm15, %zmm10
  vpackusdw %zmm16, %zmm6, %zmm16
  vpminud %zmm23, %zmm9, %zmm30
  vpsubd %zmm0, %zmm30, %zmm26
  vpandd %zmm3, %zmm22, %zmm27
  vpackusdw %zmm10, %zmm27, %zmm29
  vpsubd %zmm8, %zmm2, %zmm25
  vpandd %zmm3, %zmm25, %zmm17
  vpsrld $13, %zmm18, %zmm11
  vpminud %zmm26, %zmm30, %zmm26
  vpaddd %zmm1, %zmm26, %zmm23
  vpsubd %zmm26, %zmm2, %zmm6
  vpandd %zmm3, %zmm6, %zmm9
  vpsrld $13, %zmm23, %zmm21
  vpackusdw %zmm17, %zmm9, %zmm7
  vpackusdw %zmm11, %zmm21, %zmm15
  vmovdqa64 %zmm29, 1856(%r11)
  vmovdqa64 %zmm15, 1280(%r11)
  vmovdqa64 %zmm16, 1344(%r11)
  vmovdqa64 %zmm7, 1792(%r11)
  addq $64, %r10
  addq $128, %r11
  decl %eax
  jne Lfastpq_dsa_key_row_avx512_entries
  subq $256, %r10
  subq $512, %r11
  vmovdqa64 Ldsa_avx512_c66(%rip), %zmm7
  vmovdqa64 Ldsa_avx512_c60(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c64(%rip), %zmm5
  vmovdqa64 Ldsa_avx512_c13(%rip), %zmm0
  kmovq Ldsa_avx512_c68(%rip), %k2
  vmovdqa64 Ldsa_avx512_c59(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c61(%rip), %zmm3
  kmovq Ldsa_avx512_c62(%rip), %k1
  vmovdqa64 Ldsa_avx512_c65(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c67(%rip), %zmm8
  vmovdqa64 Ldsa_avx512_c63(%rip), %zmm4
  movq %r10, %rax
  leaq 512(%r10), %rcx
  movl $8, %edx
  .p2align 4
Lfastpq_dsa_key_row_avx512_pack:
  vmovdqa64 1280(%r11), %zmm26
  vmovdqa64 1792(%r11), %zmm10
  vpermd %zmm26, %zmm0, %zmm28
  vpermd %zmm10, %zmm0, %zmm11
  vpmaddwd %zmm4, %zmm11, %zmm27
  vpsllvd %zmm5, %zmm27, %zmm10
  vpsrlvq %zmm6, %zmm10, %zmm10
  addq $64, %r11
  vpshufb %zmm7, %zmm10, %zmm16
  vpord %zmm16, %zmm10, %zmm14
  vpermb %zmm14, %zmm8, %zmm16{%k2}{z}
  vmovdqu64 %zmm16, (%rcx)
  vpmaddwd %zmm1, %zmm28, %zmm24
  vpsllvd %zmm2, %zmm24, %zmm23
  vpsrlq $4, %zmm23, %zmm31
  vpermb %zmm31, %zmm3, %zmm9{%k1}{z}
  vmovdqu64 %zmm9, (%rax)
  addq $52, %rcx
  addq $40, %rax
  decl %edx
  jne Lfastpq_dsa_key_row_avx512_pack
  vmovdqu64 576(%r10), %zmm9
  vmovq 2304(%r10), %xmm0
  vmovdqu64 864(%r10), %zmm15
  vmovq 2312(%r10), %xmm18
  vmovq %xmm18, %rdx
  vmovdqu64 704(%r10), %zmm30
  vmovdqu64 %zmm30, 192(%rdx)
  vmovdqu64 640(%r10), %zmm27
  vmovdqu64 512(%r10), %zmm28
  vmovdqu64 %zmm28, (%rdx)
  vmovdqu64 %zmm27, 128(%rdx)
  vmovdqu64 %zmm9, 64(%rdx)
  vmovq %xmm0, %rdi
  vmovdqu64 64(%r10), %zmm3
  vmovdqu64 %zmm3, 64(%rdi)
  vmovdqu64 768(%r10), %zmm14
  vmovdqu64 %zmm14, 256(%rdx)
  vmovdqu64 192(%r10), %zmm28
  vmovdqu64 %zmm28, 192(%rdi)
  vmovdqu64 (%r10), %zmm2
  vmovdqu64 832(%r10), %zmm12
  vmovdqu64 %zmm12, 320(%rdx)
  vmovdqu64 %zmm2, (%rdi)
  vmovdqu64 128(%r10), %zmm4
  vmovdqu64 %zmm4, 128(%rdi)
  vmovdqu64 256(%r10), %zmm6
  vmovdqu64 %zmm15, 352(%rdx)
  vmovdqu64 %zmm6, 256(%rdi)
  retq
FASTP_END fastpq_dsa_key_row_avx512

FASTP_TEXT fastpq_dsa_commit_by32_avx512
/* (w1, low, a, y, scratch), with the length of the row in rax; gamma2 = 261888. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_by32_avx512
  movq %rsi, %r10
  movq %r8, %r11
  movq %rdi, 2048(%r8)
  movq %rdx, %r8
  movq %rcx, %r9
  movq %r11, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx512
  vmovdqa64 Ldsa_avx512_c70(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c72(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c73(%rip), %zmm5
  vmovdqa64 Ldsa_avx512_c69(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c75(%rip), %zmm7
  vmovdqa64 Ldsa_avx512_c26(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c71(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c74(%rip), %zmm6
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_commit_by32_avx512_entries:
  vmovdqa64 192(%rdx), %zmm30
  vpsubd %zmm30, %zmm0, %zmm16
  vpaddd %zmm1, %zmm16, %zmm21
  vpminud %zmm21, %zmm16, %zmm26
  vmovdqa64 (%rdx), %zmm23
  vmovdqa64 128(%rdx), %zmm14
  vmovdqa64 64(%rdx), %zmm16
  vpsubd %zmm16, %zmm0, %zmm13
  vpslld $7, %zmm26, %zmm10
  vpaddd %zmm1, %zmm13, %zmm8
  vpsubd %zmm14, %zmm0, %zmm30
  vpaddd %zmm1, %zmm30, %zmm9
  vpsubd %zmm23, %zmm0, %zmm17
  vpaddd %zmm1, %zmm17, %zmm22
  vpminud %zmm22, %zmm17, %zmm28
  addq $256, %rdx
  vpminud %zmm9, %zmm30, %zmm31
  vpsrld $9, %zmm31, %zmm16
  vpminud %zmm8, %zmm13, %zmm9
  vpslld $7, %zmm9, %zmm21
  vpsrld $9, %zmm28, %zmm27
  vpternlogd $228, %zmm2, %zmm10, %zmm16
  vpmulhuw %zmm3, %zmm16, %zmm8
  vpandd %zmm4, %zmm8, %zmm30
  vpternlogd $228, %zmm2, %zmm21, %zmm27
  vpmulhuw %zmm3, %zmm27, %zmm17
  vpandd %zmm4, %zmm17, %zmm13
  vpminuw %zmm5, %zmm30, %zmm11
  vpminuw %zmm5, %zmm13, %zmm19
  vpmaddwd %zmm6, %zmm11, %zmm21
  vpmaddwd %zmm7, %zmm11, %zmm8
  vpsubd %zmm21, %zmm31, %zmm25
  vmovdqa64 %zmm25, 128(%r10)
  vpsrlw $9, %zmm19, %zmm12
  vpsubd %zmm8, %zmm26, %zmm26
  vmovdqa64 %zmm12, 1024(%r11)
  vpmaddwd %zmm6, %zmm19, %zmm29
  vpmaddwd %zmm7, %zmm19, %zmm16
  vpsubd %zmm16, %zmm9, %zmm23
  vmovdqa64 %zmm26, 192(%r10)
  vpsubd %zmm29, %zmm28, %zmm29
  vpsrlw $9, %zmm11, %zmm20
  vmovdqa64 %zmm20, 1088(%r11)
  vmovdqa64 %zmm23, 64(%r10)
  vmovdqa64 %zmm29, (%r10)
  addq $256, %r10
  addq $128, %r11
  decl %eax
  jne Lfastpq_dsa_commit_by32_avx512_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512_c77(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c21(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c76(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c20(%rip), %zmm2
  vmovq 2048(%r11), %xmm4
  movl $2, %ecx
  vmovq %xmm4, %rax
  .p2align 4
Lfastpq_dsa_commit_by32_avx512_pack:
  vmovdqa64 1088(%r11), %zmm13
  vmovdqa64 1024(%r11), %zmm15
  vpackuswb %zmm13, %zmm15, %zmm23
  vpsubb %zmm23, %zmm0, %zmm11
  vmovdqa64 1152(%r11), %zmm19
  vpshufb %zmm1, %zmm11, %zmm29
  vpmaddubsw %zmm2, %zmm29, %zmm14
  vmovdqa64 1216(%r11), %zmm22
  vpackuswb %zmm22, %zmm19, %zmm4
  vpsubb %zmm4, %zmm0, %zmm7
  vpshufb %zmm1, %zmm7, %zmm6
  vpmaddubsw %zmm2, %zmm6, %zmm6
  vpackuswb %zmm6, %zmm14, %zmm6
  vpermb %zmm6, %zmm3, %zmm18
  vmovdqu64 %zmm18, (%rax)
  addq $256, %r11
  addq $64, %rax
  decl %ecx
  jne Lfastpq_dsa_commit_by32_avx512_pack
  retq
FASTP_END fastpq_dsa_commit_by32_avx512

FASTP_TEXT fastpq_dsa_verify_by32_avx512
/* (w1, a, z, further, c, scratch), with the length of the row in rax; gamma2 = 261888.
 * 2 m - 1 less the quotient by gamma2 is twice the high part, plus 1 if the low part is positive. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_by32_avx512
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
  callq fastpq_dsa_row_avx512
  vmovdqa64 Ldsa_avx512_c69(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c26(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c71(%rip), %zmm2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_verify_by32_avx512_entries:
  vmovdqa64 (%rdx), %zmm23
  vmovdqa64 192(%rdx), %zmm17
  vpsubd %zmm17, %zmm0, %zmm31
  vmovdqa64 64(%rdx), %zmm27
  vmovdqa64 128(%rdx), %zmm25
  vpsubd %zmm27, %zmm0, %zmm20
  vpaddd %zmm1, %zmm20, %zmm8
  vpsubd %zmm23, %zmm0, %zmm16
  vpsubd %zmm25, %zmm0, %zmm10
  vpaddd %zmm1, %zmm10, %zmm21
  vpminud %zmm21, %zmm10, %zmm7
  vpaddd %zmm1, %zmm31, %zmm9
  vpaddd %zmm1, %zmm16, %zmm14
  vpminud %zmm8, %zmm20, %zmm22
  vpsrld $8, %zmm22, %zmm27
  vpminud %zmm9, %zmm31, %zmm19
  vpsrld $8, %zmm19, %zmm12
  vpsrld $8, %zmm7, %zmm23
  vpminud %zmm14, %zmm16, %zmm6
  vpsrld $8, %zmm6, %zmm15
  vpackusdw %zmm27, %zmm15, %zmm19
  vpackusdw %zmm12, %zmm23, %zmm18
  vpmulhuw %zmm2, %zmm19, %zmm8
  addq $256, %rdx
  vpsrlw $9, %zmm8, %zmm6
  vmovdqa64 %zmm6, 1024(%r11)
  vpmulhuw %zmm2, %zmm18, %zmm9
  vpsrlw $9, %zmm9, %zmm22
  vmovdqa64 %zmm22, 1088(%r11)
  addq $128, %r11
  decl %eax
  jne Lfastpq_dsa_verify_by32_avx512_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512_c77(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c78(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c24(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c80(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c79(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c21(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c20(%rip), %zmm5
  leaq 2048(%r11), %rax
  movl $2, %ecx
  .p2align 4
Lfastpq_dsa_verify_by32_avx512_pack:
  vmovdqa64 1024(%r11), %zmm30
  vmovdqa64 1088(%r11), %zmm12
  vmovdqa64 1152(%r11), %zmm24
  vpackuswb %zmm12, %zmm30, %zmm23
  vpsubusb %zmm23, %zmm0, %zmm30
  vpandd %zmm3, %zmm30, %zmm19
  vmovdqa64 1216(%r11), %zmm18
  vpsubb %zmm19, %zmm30, %zmm8
  vpsrlw $1, %zmm8, %zmm22
  vpackuswb %zmm18, %zmm24, %zmm29
  vpsubusb %zmm29, %zmm0, %zmm17
  vpandd %zmm3, %zmm17, %zmm25
  addq $256, %r11
  vpaddb %zmm25, %zmm25, %zmm10
  vpbroadcastq (%rax), %zmm28
  vpbroadcastq 8(%rax), %zmm13
  addq $16, %rax
  vpsubb %zmm25, %zmm17, %zmm9
  vpsrlw $1, %zmm9, %zmm25
  vpshufb %zmm1, %zmm13, %zmm16
  vpshufb %zmm1, %zmm28, %zmm31
  vptestmb %zmm2, %zmm16, %k4
  vpsubb %zmm3, %zmm10, %zmm7
  vpaddb %zmm7, %zmm25, %zmm25{%k4}
  vpaddb %zmm19, %zmm19, %zmm26
  vpsubb %zmm3, %zmm26, %zmm16
  vptestmb %zmm2, %zmm31, %k5
  vpandd %zmm4, %zmm25, %zmm10
  vpaddb %zmm16, %zmm22, %zmm22{%k5}
  vpandd %zmm4, %zmm22, %zmm29
  vpmaddubsw %zmm5, %zmm10, %zmm17
  vpmaddubsw %zmm5, %zmm29, %zmm25
  vpackuswb %zmm17, %zmm25, %zmm16
  vpermb %zmm16, %zmm6, %zmm28
  vmovdqu64 %zmm28, (%r10)
  addq $64, %r10
  decl %ecx
  jne Lfastpq_dsa_verify_by32_avx512_pack
  retq
FASTP_END fastpq_dsa_verify_by32_avx512

FASTP_TEXT fastpq_dsa_commit_by88_avx512
/* (w1, low, a, y, scratch), with the length of the row in rax; gamma2 = 95232. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_by88_avx512
  movq %rsi, %r10
  movq %r8, %r11
  movq %rdi, 2048(%r8)
  movq %rdx, %r8
  movq %rcx, %r9
  movq %r11, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx512
  vmovdqa64 Ldsa_avx512_c70(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c83(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c81(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c86(%rip), %zmm7
  vmovdqa64 Ldsa_avx512_c26(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c82(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c85(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c84(%rip), %zmm5
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_commit_by88_avx512_entries:
  vmovdqa64 192(%rdx), %zmm31
  vmovdqa64 128(%rdx), %zmm17
  vpsubd %zmm31, %zmm0, %zmm29
  vmovdqa64 (%rdx), %zmm13
  vpsubd %zmm17, %zmm0, %zmm28
  vpaddd %zmm1, %zmm28, %zmm19
  vpminud %zmm19, %zmm28, %zmm16
  vpsrld $11, %zmm16, %zmm23
  vmovdqa64 64(%rdx), %zmm8
  vpsubd %zmm8, %zmm0, %zmm11
  vpaddd %zmm1, %zmm11, %zmm17
  vpsubd %zmm13, %zmm0, %zmm27
  vpaddd %zmm1, %zmm29, %zmm31
  vpminud %zmm31, %zmm29, %zmm25
  addq $256, %rdx
  vpslld $5, %zmm25, %zmm22
  vpternlogd $228, %zmm2, %zmm22, %zmm23
  vpmulhuw %zmm3, %zmm23, %zmm26
  vpminud %zmm17, %zmm11, %zmm15
  vpaddd %zmm1, %zmm27, %zmm14
  vpminud %zmm14, %zmm27, %zmm19
  vpslld $5, %zmm15, %zmm20
  vpsrld $11, %zmm19, %zmm28
  vpternlogd $228, %zmm2, %zmm20, %zmm28
  vpmulhuw %zmm3, %zmm28, %zmm17
  vpandd %zmm4, %zmm17, %zmm27
  vpandd %zmm4, %zmm26, %zmm24
  vpminuw %zmm5, %zmm27, %zmm9
  vpminuw %zmm5, %zmm24, %zmm8
  vpmaddwd %zmm6, %zmm8, %zmm20
  vpmaddwd %zmm7, %zmm8, %zmm26
  vpsrlw $6, %zmm9, %zmm13
  vpmaddwd %zmm6, %zmm9, %zmm18
  vmovdqa64 %zmm13, 1024(%r11)
  vpsrlw $6, %zmm8, %zmm11
  vmovdqa64 %zmm11, 1088(%r11)
  addq $128, %r11
  vpsubd %zmm18, %zmm19, %zmm14
  vpsubd %zmm20, %zmm16, %zmm28
  vmovdqa64 %zmm28, 128(%r10)
  vpmaddwd %zmm7, %zmm9, %zmm13
  vpsubd %zmm13, %zmm15, %zmm13
  vpsubd %zmm26, %zmm25, %zmm10
  vmovdqa64 %zmm13, 64(%r10)
  vmovdqa64 %zmm14, (%r10)
  vmovdqa64 %zmm10, 192(%r10)
  addq $256, %r10
  decl %eax
  jne Lfastpq_dsa_commit_by88_avx512_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512_c6(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c87(%rip), %zmm0
  kmovq Ldsa_avx512_c8(%rip), %k1
  vmovdqa64 Ldsa_avx512_c88(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c76(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c89(%rip), %zmm4
  vmovq 2048(%r11), %xmm5
  movl $2, %ecx
  vmovq %xmm5, %rax
  .p2align 4
Lfastpq_dsa_commit_by88_avx512_pack:
  vmovdqa64 1216(%r11), %zmm26
  vmovdqa64 1024(%r11), %zmm6
  vmovdqa64 1152(%r11), %zmm7
  vmovdqa64 1088(%r11), %zmm17
  vpackuswb %zmm17, %zmm6, %zmm21
  vpsubb %zmm21, %zmm0, %zmm22
  vpackuswb %zmm26, %zmm7, %zmm28
  vpsubb %zmm28, %zmm0, %zmm11
  vpshufb %zmm1, %zmm22, %zmm22
  addq $256, %r11
  vpmaddubsw %zmm2, %zmm22, %zmm21
  vpshufb %zmm1, %zmm11, %zmm12
  vpmaddubsw %zmm2, %zmm12, %zmm29
  vpmaddwd %zmm3, %zmm29, %zmm13
  vpmaddwd %zmm3, %zmm21, %zmm14
  vpermb %zmm14, %zmm4, %zmm15{%k1}{z}
  vmovdqu64 %zmm15, (%rax)
  vpermb %zmm13, %zmm4, %zmm18{%k1}{z}
  vmovdqu64 %zmm18, 48(%rax)
  addq $96, %rax
  decl %ecx
  jne Lfastpq_dsa_commit_by88_avx512_pack
  retq
FASTP_END fastpq_dsa_commit_by88_avx512

FASTP_TEXT fastpq_dsa_verify_by88_avx512
/* (w1, a, z, further, c, scratch), with the length of the row in rax; gamma2 = 95232.
 * 2 m - 1 less the quotient by gamma2 is twice the high part, plus 1 if the low part is positive. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_by88_avx512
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
  callq fastpq_dsa_row_avx512
  vmovdqa64 Ldsa_avx512_c81(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c26(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c82(%rip), %zmm2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_verify_by88_avx512_entries:
  vmovdqa64 64(%rdx), %zmm15
  vmovdqa64 128(%rdx), %zmm26
  vpsubd %zmm15, %zmm0, %zmm11
  vpsubd %zmm26, %zmm0, %zmm13
  vmovdqa64 (%rdx), %zmm8
  vpaddd %zmm1, %zmm13, %zmm22
  vpaddd %zmm1, %zmm11, %zmm23
  vmovdqa64 192(%rdx), %zmm24
  addq $256, %rdx
  vpsubd %zmm24, %zmm0, %zmm30
  vpminud %zmm23, %zmm11, %zmm27
  vpminud %zmm22, %zmm13, %zmm21
  vpsrld $10, %zmm27, %zmm11
  vpsubd %zmm8, %zmm0, %zmm20
  vpaddd %zmm1, %zmm30, %zmm15
  vpaddd %zmm1, %zmm20, %zmm9
  vpminud %zmm9, %zmm20, %zmm16
  vpsrld $10, %zmm16, %zmm7
  vpminud %zmm15, %zmm30, %zmm6
  vpsrld $10, %zmm21, %zmm20
  vpsrld $10, %zmm6, %zmm31
  vpackusdw %zmm11, %zmm7, %zmm4
  vpmulhuw %zmm2, %zmm4, %zmm7
  vpackusdw %zmm31, %zmm20, %zmm22
  vpsrlw $6, %zmm7, %zmm28
  vpmulhuw %zmm2, %zmm22, %zmm14
  vmovdqa64 %zmm28, 1024(%r11)
  vpsrlw $6, %zmm14, %zmm14
  vmovdqa64 %zmm14, 1088(%r11)
  addq $128, %r11
  decl %eax
  jne Lfastpq_dsa_verify_by88_avx512_entries
  subq $512, %r11
  vmovdqa64 Ldsa_avx512_c89(%rip), %zmm7
  vmovdqa64 Ldsa_avx512_c6(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c88(%rip), %zmm5
  vmovdqa64 Ldsa_avx512_c24(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c79(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c80(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c90(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c91(%rip), %zmm4
  kmovq Ldsa_avx512_c8(%rip), %k1
  leaq 2048(%r11), %rax
  movl $2, %ecx
  .p2align 4
Lfastpq_dsa_verify_by88_avx512_pack:
  vmovdqa64 1024(%r11), %zmm26
  vmovdqa64 1152(%r11), %zmm22
  vpbroadcastq 8(%rax), %zmm13
  vpbroadcastq (%rax), %zmm25
  vpshufb %zmm1, %zmm25, %zmm10
  addq $16, %rax
  vptestmb %zmm2, %zmm10, %k4
  vmovdqa64 1216(%r11), %zmm9
  vpackuswb %zmm9, %zmm22, %zmm12
  vpsubusb %zmm12, %zmm0, %zmm14
  vpandd %zmm3, %zmm14, %zmm20
  vmovdqa64 1088(%r11), %zmm18
  vpaddb %zmm20, %zmm20, %zmm10
  vpackuswb %zmm18, %zmm26, %zmm27
  vpsubusb %zmm27, %zmm0, %zmm27
  vpandd %zmm3, %zmm27, %zmm26
  vpsubb %zmm20, %zmm14, %zmm30
  vpaddb %zmm26, %zmm26, %zmm18
  vpsubb %zmm26, %zmm27, %zmm31
  vpsrlw $1, %zmm31, %zmm15
  addq $256, %r11
  vpsubb %zmm3, %zmm18, %zmm25
  vpaddb %zmm25, %zmm15, %zmm15{%k4}
  vpshufb %zmm1, %zmm13, %zmm18
  vptestmb %zmm2, %zmm18, %k2
  vpsrlw $1, %zmm30, %zmm29
  vpsubb %zmm3, %zmm10, %zmm11
  vpaddb %zmm11, %zmm29, %zmm29{%k2}
  vpaddb %zmm4, %zmm29, %zmm11
  vpaddb %zmm4, %zmm15, %zmm24
  vpminub %zmm24, %zmm15, %zmm22
  vpminub %zmm11, %zmm29, %zmm31
  vpsubb %zmm4, %zmm22, %zmm13
  vpminub %zmm13, %zmm22, %zmm27
  vpmaddubsw %zmm5, %zmm27, %zmm18
  vpmaddwd %zmm6, %zmm18, %zmm27
  vpermb %zmm27, %zmm7, %zmm27{%k1}{z}
  vmovdqu64 %zmm27, (%r10)
  vpsubb %zmm4, %zmm31, %zmm19
  vpminub %zmm19, %zmm31, %zmm29
  vpmaddubsw %zmm5, %zmm29, %zmm12
  vpmaddwd %zmm6, %zmm12, %zmm8
  vpermb %zmm8, %zmm7, %zmm13{%k1}{z}
  vmovdqu64 %zmm13, 48(%r10)
  addq $96, %r10
  decl %ecx
  jne Lfastpq_dsa_verify_by88_avx512_pack
  retq
FASTP_END fastpq_dsa_verify_by88_avx512

FASTP_TEXT fastpq_dsa_verify_c44_avx512
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c44_avx512
  jmp fastpq_dsa_verify_c_avx512
FASTP_END fastpq_dsa_verify_c44_avx512

FASTP_TEXT fastpq_dsa_aim44_avx512
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim44_avx512
  jmp fastpq_dsa_aim_avx512
FASTP_END fastpq_dsa_aim44_avx512

FASTP_TEXT fastpq_dsa_hint_c44_avx512
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c44_avx512
  jmp fastpq_dsa_hint_c_avx512
FASTP_END fastpq_dsa_hint_c44_avx512

FASTP_TEXT fastpq_dsa_key_row44_avx512
/* Continues in key_row, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row44_avx512
  movl $4, %eax
  jmp fastpq_dsa_key_row_avx512
FASTP_END fastpq_dsa_key_row44_avx512

FASTP_TEXT fastpq_dsa_commit_row44_avx512
/* Continues in commit_by88, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row44_avx512
  movl $4, %eax
  jmp fastpq_dsa_commit_by88_avx512
FASTP_END fastpq_dsa_commit_row44_avx512

FASTP_TEXT fastpq_dsa_verify_row44_avx512
/* Continues in verify_by88, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row44_avx512
  movl $4, %eax
  jmp fastpq_dsa_verify_by88_avx512
FASTP_END fastpq_dsa_verify_row44_avx512

FASTP_TEXT fastpq_dsa_z_ntt44_avx512
/* Continues in z_by17, with 130993 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt44_avx512
  movl $130993, %eax
  jmp fastpq_dsa_z_by17_avx512
FASTP_END fastpq_dsa_z_ntt44_avx512

FASTP_TEXT fastpq_dsa_r0_44_avx512
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_44_avx512
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $12, %eax
  leaq Ldsa_avx512_c92(%rip), %r8
  callq fastpq_dsa_product2_avx512
  vmovdqa64 Ldsa_avx512_c93(%rip), %zmm0
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_r0_44_avx512_entries:
  vmovdqa64 (%rdi), %zmm19
  vpmovzxbd 48(%r11), %zmm17
  vmovdqa64 192(%rdi), %zmm6
  vpsubd %zmm17, %zmm6, %zmm4
  vmovdqa64 128(%rdi), %zmm21
  vmovdqa64 %zmm4, 192(%rdi)
  vpmovzxbd (%r11), %zmm23
  vpmovzxbd 16(%r11), %zmm15
  vmovdqa64 64(%rdi), %zmm9
  vpsubd %zmm15, %zmm9, %zmm3
  vpmovzxbd 32(%r11), %zmm24
  vpsubd %zmm24, %zmm21, %zmm1
  vpsubd %zmm23, %zmm19, %zmm11
  vmovdqa64 %zmm11, (%rdi)
  vmovdqa64 %zmm1, 128(%rdi)
  vmovdqa64 %zmm3, 64(%rdi)
  vpcmpud $1, %zmm0, %zmm11, %k3{%k2}
  vpcmpud $1, %zmm0, %zmm1, %k2{%k3}
  addq $64, %r11
  vpcmpud $1, %zmm0, %zmm3, %k4{%k1}
  addq $256, %rdi
  vpcmpud $1, %zmm0, %zmm4, %k1{%k4}
  decl %eax
  jne Lfastpq_dsa_r0_44_avx512_entries
  kandw %k2, %k1, %k6
  knotw %k6, %k2
  kmovw %k2, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_44_avx512

FASTP_TEXT fastpq_dsa_z_44_avx512
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_44_avx512
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $12, %eax
  leaq Ldsa_avx512_c94(%rip), %r8
  callq fastpq_dsa_product2_avx512
  vmovdqa64 Ldsa_avx512_c95(%rip), %zmm0
  kmovq Ldsa_avx512_c96(%rip), %k3
  vmovdqa64 Ldsa_avx512_c65(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c97(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c98(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c99(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c100(%rip), %zmm5
  vmovdqa64 Ldsa_avx512_c101(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c102(%rip), %zmm7
  vmovdqa64 Ldsa_avx512_c103(%rip), %zmm8
  kmovq Ldsa_avx512_c104(%rip), %k4
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_z_44_avx512_entries:
  vpermb (%rsi), %zmm0, %zmm9{%k3}{z}
  vpermb 36(%rsi), %zmm0, %zmm10{%k3}{z}
  vpmovzxbd (%r11), %zmm11
  vpmovzxbd 16(%r11), %zmm12
  vpsllvq %zmm1, %zmm9, %zmm9
  vpsllvq %zmm1, %zmm10, %zmm10
  vpandd %zmm2, %zmm9, %zmm9
  vpermb 72(%rsi), %zmm0, %zmm13{%k3}{z}
  vpsllvd %zmm3, %zmm11, %zmm11
  vpandd %zmm2, %zmm10, %zmm10
  vpsubd %zmm11, %zmm9, %zmm9
  vpmovzxbd 32(%r11), %zmm11
  vpsllvd %zmm3, %zmm12, %zmm12
  vpsubd %zmm12, %zmm10, %zmm10
  vpaddd %zmm5, %zmm9, %zmm12
  vpaddd %zmm5, %zmm10, %zmm14
  vpcmpud $1, %zmm4, %zmm9, %k2{%k2}
  vpsrlvq %zmm6, %zmm12, %zmm9
  vpcmpud $1, %zmm4, %zmm10, %k1{%k1}
  vpsrlvq %zmm6, %zmm14, %zmm10
  vpshufb %zmm7, %zmm9, %zmm12
  vpshufb %zmm7, %zmm10, %zmm14
  vpord %zmm12, %zmm9, %zmm9
  vpord %zmm14, %zmm10, %zmm10
  vpermb %zmm9, %zmm8, %zmm9{%k4}{z}
  vpsllvq %zmm1, %zmm13, %zmm12
  vpermb %zmm10, %zmm8, %zmm10{%k4}{z}
  vpandd %zmm2, %zmm12, %zmm12
  vpsllvd %zmm3, %zmm11, %zmm11
  vmovdqu64 %zmm9, (%rdi)
  vpermb 108(%rsi), %zmm0, %zmm9{%k3}{z}
  vpmovzxbd 48(%r11), %zmm13
  vpsubd %zmm11, %zmm12, %zmm11
  vmovdqu64 %zmm10, 36(%rdi)
  addq $144, %rsi
  vpaddd %zmm5, %zmm11, %zmm10
  vpcmpud $1, %zmm4, %zmm11, %k2{%k2}
  addq $64, %r11
  vpsrlvq %zmm6, %zmm10, %zmm10
  vpshufb %zmm7, %zmm10, %zmm11
  vpord %zmm11, %zmm10, %zmm10
  vpermb %zmm10, %zmm8, %zmm10{%k4}{z}
  vpsllvq %zmm1, %zmm9, %zmm9
  vmovdqu64 %zmm10, 72(%rdi)
  vpandd %zmm2, %zmm9, %zmm9
  vpsllvd %zmm3, %zmm13, %zmm10
  vpsubd %zmm10, %zmm9, %zmm9
  vpaddd %zmm5, %zmm9, %zmm10
  vpcmpud $1, %zmm4, %zmm9, %k1{%k1}
  vpsrlvq %zmm6, %zmm10, %zmm9
  vpshufb %zmm7, %zmm9, %zmm10
  vpord %zmm10, %zmm9, %zmm9
  vpermb %zmm9, %zmm8, %zmm9{%k4}{z}
  vmovdqu64 %zmm9, 108(%rdi)
  addq $144, %rdi
  decl %eax
  jne Lfastpq_dsa_z_44_avx512_entries
  kandw %k2, %k1, %k5
  knotw %k5, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_44_avx512

FASTP_TEXT fastpq_dsa_hint44_avx512
/* (bits, low, w1, further, c, scratch): returns the number of hints, plus 1024 if c t0 reaches gamma2.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint44_avx512
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $4, %r8d
  movl $5, %eax
  callq fastpq_dsa_tail_product_avx512
  vmovdqa64 Ldsa_avx512_c107(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c109(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c111(%rip), %zmm6
  vmovdqa64 Ldsa_avx512_c105(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c106(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c108(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c110(%rip), %zmm5
  xorl %ecx, %ecx
  leaq -1024(%r11), %rax
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $4, %r8d
  .p2align 4
Lfastpq_dsa_hint44_avx512_entries:
  vbroadcasti32x4 24(%rdx), %zmm31
  vbroadcasti32x4 (%rdx), %zmm12
  vbroadcasti32x4 12(%rdx), %zmm22
  vmovdqa64 128(%rax), %zmm23
  vpabsd %zmm23, %zmm15
  vpaddd 128(%rsi), %zmm23, %zmm17
  vmovdqa64 192(%rax), %zmm27
  vpaddd 192(%rsi), %zmm27, %zmm30
  vmovdqa64 64(%rax), %zmm7
  vmovdqa64 (%rax), %zmm20
  vpabsd %zmm20, %zmm26
  vpabsd %zmm7, %zmm10
  vbroadcasti32x4 32(%rdx), %zmm8
  vpshufb %zmm6, %zmm8, %zmm24
  vpshufb %zmm1, %zmm12, %zmm12
  vpshufb %zmm1, %zmm22, %zmm9
  vptestmd %zmm2, %zmm9, %k3
  vptestmd %zmm2, %zmm12, %k5
  vpaddd 64(%rsi), %zmm7, %zmm21
  vpcmpd $1, %zmm3, %zmm21, %k7
  vpaddd %zmm4, %zmm21, %zmm21{%k3}
  vpcmpd $6, %zmm5, %zmm21, %k3
  vpaddd (%rsi), %zmm20, %zmm22
  addq $256, %rsi
  addq $256, %rax
  vpcmpd $1, %zmm3, %zmm22, %k6
  vpaddd %zmm4, %zmm22, %zmm22{%k5}
  vpshufb %zmm1, %zmm31, %zmm18
  vptestmd %zmm2, %zmm18, %k4
  korw %k3, %k7, %k7
  vpcmpd $1, %zmm3, %zmm17, %k3
  vpcmpd $6, %zmm5, %zmm22, %k5
  vpaddd %zmm4, %zmm17, %zmm17{%k4}
  korw %k5, %k6, %k6
  vptestmd %zmm2, %zmm24, %k4
  vpcmpd $6, %zmm5, %zmm17, %k5
  addq $48, %rdx
  korw %k5, %k3, %k5
  vpcmpd $1, %zmm3, %zmm30, %k3
  kunpckwd %k6, %k7, %k7
  vpaddd %zmm4, %zmm30, %zmm30{%k4}
  vpcmpd $6, %zmm5, %zmm30, %k6
  korw %k6, %k3, %k6
  vpabsd %zmm27, %zmm14
  vpcmpd $1, %zmm0, %zmm26, %k2{%k2}
  vpcmpd $1, %zmm0, %zmm15, %k2{%k2}
  vpcmpd $1, %zmm0, %zmm10, %k1{%k1}
  kunpckwd %k5, %k6, %k4
  kunpckdq %k7, %k4, %k6
  kmovq %k6, %r11
  movq %r11, (%rdi)
  vpcmpd $1, %zmm0, %zmm14, %k1{%k1}
  addq $8, %rdi
  popcntq %r11, %r10
  addq %r10, %rcx
  decl %r8d
  jne Lfastpq_dsa_hint44_avx512_entries
  kandw %k2, %k1, %k5
  knotw %k5, %k5
  kmovw %k5, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  shll $10, %eax
  addq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint44_avx512

FASTP_TEXT fastpq_dsa_verify_c65_avx512
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c65_avx512
  jmp fastpq_dsa_verify_c_avx512
FASTP_END fastpq_dsa_verify_c65_avx512

FASTP_TEXT fastpq_dsa_aim65_avx512
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim65_avx512
  jmp fastpq_dsa_aim_avx512
FASTP_END fastpq_dsa_aim65_avx512

FASTP_TEXT fastpq_dsa_hint_c65_avx512
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c65_avx512
  jmp fastpq_dsa_hint_c_avx512
FASTP_END fastpq_dsa_hint_c65_avx512

FASTP_TEXT fastpq_dsa_key_row65_avx512
/* Continues in key_row, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row65_avx512
  movl $5, %eax
  jmp fastpq_dsa_key_row_avx512
FASTP_END fastpq_dsa_key_row65_avx512

FASTP_TEXT fastpq_dsa_commit_row65_avx512
/* Continues in commit_by32, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row65_avx512
  movl $5, %eax
  jmp fastpq_dsa_commit_by32_avx512
FASTP_END fastpq_dsa_commit_row65_avx512

FASTP_TEXT fastpq_dsa_verify_row65_avx512
/* Continues in verify_by32, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row65_avx512
  movl $5, %eax
  jmp fastpq_dsa_verify_by32_avx512
FASTP_END fastpq_dsa_verify_row65_avx512

FASTP_TEXT fastpq_dsa_z_ntt65_avx512
/* Continues in z_by19, with 524091 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt65_avx512
  movl $524091, %eax
  jmp fastpq_dsa_z_by19_avx512
FASTP_END fastpq_dsa_z_ntt65_avx512

FASTP_TEXT fastpq_dsa_r0_65_avx512
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_65_avx512
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $15, %eax
  leaq Ldsa_avx512_c92(%rip), %r8
  callq fastpq_dsa_product4_avx512
  vmovdqa64 Ldsa_avx512_c112(%rip), %zmm0
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_r0_65_avx512_entries:
  vmovdqa64 192(%rdi), %zmm30
  vpmovzxwd 32(%r11), %zmm17
  vpmovzxwd (%r11), %zmm1
  vmovdqa64 64(%rdi), %zmm14
  vpmovzxwd 96(%r11), %zmm5
  vpsubd %zmm5, %zmm30, %zmm29
  vmovdqa64 %zmm29, 192(%rdi)
  vmovdqa64 (%rdi), %zmm18
  vpsubd %zmm1, %zmm18, %zmm21
  vpsubd %zmm17, %zmm14, %zmm28
  vmovdqa64 %zmm28, 64(%rdi)
  vpmovzxwd 64(%r11), %zmm22
  addq $128, %r11
  vpcmpud $1, %zmm0, %zmm21, %k2{%k2}
  vmovdqa64 128(%rdi), %zmm13
  vpsubd %zmm22, %zmm13, %zmm26
  vmovdqa64 %zmm26, 128(%rdi)
  vpcmpud $1, %zmm0, %zmm26, %k2{%k2}
  vpcmpud $1, %zmm0, %zmm28, %k5{%k1}
  vpcmpud $1, %zmm0, %zmm29, %k1{%k5}
  vmovdqa64 %zmm21, (%rdi)
  addq $256, %rdi
  decl %eax
  jne Lfastpq_dsa_r0_65_avx512_entries
  kandw %k2, %k1, %k5
  knotw %k5, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_65_avx512

FASTP_TEXT fastpq_dsa_z_65_avx512
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_65_avx512
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $15, %eax
  leaq Ldsa_avx512_c113(%rip), %r8
  callq fastpq_dsa_product4_avx512
  vmovdqa64 Ldsa_avx512_c114(%rip), %zmm0
  kmovq Ldsa_avx512_c96(%rip), %k3
  vmovdqa64 Ldsa_avx512_c60(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c115(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c116(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c61(%rip), %zmm4
  kmovq Ldsa_avx512_c62(%rip), %k4
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_z_65_avx512_entries:
  vpermb (%rsi), %zmm0, %zmm5{%k3}{z}
  vpmovzxwd (%r11), %zmm6
  vpermb 40(%rsi), %zmm0, %zmm7{%k3}{z}
  vpmovzxwd 32(%r11), %zmm8
  vpermb 80(%rsi), %zmm0, %zmm9{%k3}{z}
  vpmovzxwd 64(%r11), %zmm10
  vpsllq $4, %zmm5, %zmm5
  vpsllvd %zmm1, %zmm6, %zmm6
  vpsllq $4, %zmm7, %zmm7
  vpsubd %zmm6, %zmm5, %zmm5
  vpsllvd %zmm1, %zmm8, %zmm6
  vpaddd %zmm3, %zmm5, %zmm8
  vpsllq $4, %zmm9, %zmm9
  vpsubd %zmm6, %zmm7, %zmm6
  vpsllvd %zmm1, %zmm10, %zmm7
  vpaddd %zmm3, %zmm6, %zmm10
  vpsubd %zmm7, %zmm9, %zmm7
  vpcmpud $1, %zmm2, %zmm5, %k2{%k2}
  vpermb 120(%rsi), %zmm0, %zmm5{%k3}{z}
  vpaddd %zmm3, %zmm7, %zmm9
  vpsrlq $4, %zmm8, %zmm8
  vpcmpud $1, %zmm2, %zmm6, %k1{%k1}
  vpsrlq $4, %zmm10, %zmm6
  vpermb %zmm8, %zmm4, %zmm8{%k4}{z}
  vpmovzxwd 96(%r11), %zmm10
  vpsrlq $4, %zmm9, %zmm9
  vpermb %zmm6, %zmm4, %zmm6{%k4}{z}
  vpermb %zmm9, %zmm4, %zmm9{%k4}{z}
  vmovdqu64 %zmm8, (%rdi)
  addq $160, %rsi
  addq $128, %r11
  vpcmpud $1, %zmm2, %zmm7, %k2{%k2}
  vmovdqu64 %zmm6, 40(%rdi)
  vmovdqu64 %zmm9, 80(%rdi)
  vpsllq $4, %zmm5, %zmm5
  vpsllvd %zmm1, %zmm10, %zmm6
  vpsubd %zmm6, %zmm5, %zmm5
  vpaddd %zmm3, %zmm5, %zmm6
  vpcmpud $1, %zmm2, %zmm5, %k1{%k1}
  vpsrlq $4, %zmm6, %zmm5
  vpermb %zmm5, %zmm4, %zmm5{%k4}{z}
  vmovdqu64 %zmm5, 120(%rdi)
  addq $160, %rdi
  decl %eax
  jne Lfastpq_dsa_z_65_avx512_entries
  kandw %k2, %k1, %k5
  knotw %k5, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_65_avx512

FASTP_TEXT fastpq_dsa_hint65_avx512
/* (bits, low, w1, further, c, scratch): returns the number of hints.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint65_avx512
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $7, %r8d
  movl $6, %eax
  callq fastpq_dsa_tail_product_avx512
  vmovdqa64 Ldsa_avx512_c117(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c109(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c119(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c118(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c121(%rip), %zmm5
  vmovdqa64 Ldsa_avx512_c120(%rip), %zmm4
  leaq -1024(%r11), %rax
  xorl %ecx, %ecx
  movl $4, %r8d
  .p2align 4
Lfastpq_dsa_hint65_avx512_entries:
  vbroadcasti32x4 16(%rdx), %zmm29
  vbroadcasti32x4 (%rdx), %zmm6
  vmovdqa64 192(%rax), %zmm18
  vbroadcasti32x4 16(%rdx), %zmm13
  vpshufb %zmm5, %zmm13, %zmm30
  vbroadcasti32x4 8(%rdx), %zmm31
  vptestmd %zmm1, %zmm30, %k6
  vmovdqa64 64(%rax), %zmm8
  vpshufb %zmm0, %zmm29, %zmm11
  vmovdqa64 128(%rax), %zmm23
  vpaddd 128(%rsi), %zmm23, %zmm15
  vpshufb %zmm0, %zmm31, %zmm10
  vptestmd %zmm1, %zmm10, %k1
  vpaddd 64(%rsi), %zmm8, %zmm9
  vpshufb %zmm0, %zmm6, %zmm19
  vmovdqa64 (%rax), %zmm27
  vpaddd 192(%rsi), %zmm18, %zmm14
  vptestmd %zmm1, %zmm11, %k5
  vpcmpd $1, %zmm2, %zmm14, %k3
  vpaddd %zmm3, %zmm14, %zmm14{%k6}
  vpcmpd $6, %zmm4, %zmm14, %k6
  vptestmd %zmm1, %zmm19, %k4
  vpcmpd $1, %zmm2, %zmm15, %k7
  korw %k6, %k3, %k6
  vpcmpd $1, %zmm2, %zmm9, %k3
  vpaddd %zmm3, %zmm9, %zmm9{%k1}
  vpaddd %zmm3, %zmm15, %zmm15{%k5}
  vpaddd (%rsi), %zmm27, %zmm19
  vpcmpd $1, %zmm2, %zmm19, %k2
  vpaddd %zmm3, %zmm19, %zmm19{%k4}
  addq $32, %rdx
  addq $256, %rsi
  vpcmpd $6, %zmm4, %zmm19, %k4
  vpcmpd $6, %zmm4, %zmm15, %k5
  korw %k5, %k7, %k7
  vpcmpd $6, %zmm4, %zmm9, %k1
  addq $256, %rax
  korw %k4, %k2, %k4
  korw %k1, %k3, %k1
  kunpckwd %k4, %k1, %k2
  kunpckwd %k7, %k6, %k5
  kunpckdq %k2, %k5, %k5
  kmovq %k5, %r11
  popcntq %r11, %r10
  addq %r10, %rcx
  movq %r11, (%rdi)
  addq $8, %rdi
  decl %r8d
  jne Lfastpq_dsa_hint65_avx512_entries
  movq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint65_avx512

FASTP_TEXT fastpq_dsa_verify_c87_avx512
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c87_avx512
  jmp fastpq_dsa_verify_c_avx512
FASTP_END fastpq_dsa_verify_c87_avx512

FASTP_TEXT fastpq_dsa_aim87_avx512
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim87_avx512
  jmp fastpq_dsa_aim_avx512
FASTP_END fastpq_dsa_aim87_avx512

FASTP_TEXT fastpq_dsa_hint_c87_avx512
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c87_avx512
  jmp fastpq_dsa_hint_c_avx512
FASTP_END fastpq_dsa_hint_c87_avx512

FASTP_TEXT fastpq_dsa_key_row87_avx512
/* Continues in key_row, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row87_avx512
  movl $7, %eax
  jmp fastpq_dsa_key_row_avx512
FASTP_END fastpq_dsa_key_row87_avx512

FASTP_TEXT fastpq_dsa_commit_row87_avx512
/* Continues in commit_by32, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row87_avx512
  movl $7, %eax
  jmp fastpq_dsa_commit_by32_avx512
FASTP_END fastpq_dsa_commit_row87_avx512

FASTP_TEXT fastpq_dsa_verify_row87_avx512
/* Continues in verify_by32, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row87_avx512
  movl $7, %eax
  jmp fastpq_dsa_verify_by32_avx512
FASTP_END fastpq_dsa_verify_row87_avx512

FASTP_TEXT fastpq_dsa_z_ntt87_avx512
/* Continues in z_by19, with 524167 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt87_avx512
  movl $524167, %eax
  jmp fastpq_dsa_z_by19_avx512
FASTP_END fastpq_dsa_z_ntt87_avx512

FASTP_TEXT fastpq_dsa_r0_87_avx512
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_87_avx512
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $19, %eax
  leaq Ldsa_avx512_c92(%rip), %r8
  callq fastpq_dsa_product2_avx512
  vmovdqa64 Ldsa_avx512_c122(%rip), %zmm0
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_r0_87_avx512_entries:
  vmovdqa64 (%rdi), %zmm7
  vmovdqa64 192(%rdi), %zmm26
  vpmovzxbd 48(%r11), %zmm17
  vmovdqa64 128(%rdi), %zmm18
  vpmovzxbd 32(%r11), %zmm25
  vpsubd %zmm25, %zmm18, %zmm3
  vpsubd %zmm17, %zmm26, %zmm17
  vmovdqa64 %zmm3, 128(%rdi)
  vmovdqa64 %zmm17, 192(%rdi)
  vpmovzxbd (%r11), %zmm31
  vpsubd %zmm31, %zmm7, %zmm7
  vmovdqa64 64(%rdi), %zmm12
  vmovdqa64 %zmm7, (%rdi)
  vpcmpud $1, %zmm0, %zmm7, %k6{%k2}
  vpmovzxbd 16(%r11), %zmm30
  vpsubd %zmm30, %zmm12, %zmm5
  vmovdqa64 %zmm5, 64(%rdi)
  vpcmpud $1, %zmm0, %zmm5, %k7{%k1}
  vpcmpud $1, %zmm0, %zmm17, %k1{%k7}
  addq $256, %rdi
  vpcmpud $1, %zmm0, %zmm3, %k2{%k6}
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_r0_87_avx512_entries
  kandw %k2, %k1, %k5
  knotw %k5, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_87_avx512

FASTP_TEXT fastpq_dsa_z_87_avx512
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_87_avx512
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $19, %eax
  leaq Ldsa_avx512_c123(%rip), %r8
  callq fastpq_dsa_product2_avx512
  vmovdqa64 Ldsa_avx512_c60(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c114(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c61(%rip), %zmm4
  kmovq Ldsa_avx512_c62(%rip), %k4
  kmovq Ldsa_avx512_c96(%rip), %k3
  vmovdqa64 Ldsa_avx512_c125(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c124(%rip), %zmm2
  kxnorw %k1, %k1, %k1
  kxnorw %k2, %k2, %k2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_z_87_avx512_entries:
  vpermb 40(%rsi), %zmm0, %zmm10{%k3}{z}
  vpmovzxbd 32(%r11), %zmm7
  vpsllvd %zmm1, %zmm7, %zmm15
  vpsllq $4, %zmm10, %zmm29
  vpmovzxbd 16(%r11), %zmm10
  vpermb (%rsi), %zmm0, %zmm14{%k3}{z}
  vpsllq $4, %zmm14, %zmm7
  vpermb 80(%rsi), %zmm0, %zmm31{%k3}{z}
  vpmovzxbd (%r11), %zmm23
  vpsllvd %zmm1, %zmm23, %zmm18
  vpsubd %zmm18, %zmm7, %zmm12
  vpermb 120(%rsi), %zmm0, %zmm25{%k3}{z}
  vpsllq $4, %zmm25, %zmm16
  vpaddd %zmm3, %zmm12, %zmm21
  vpmovzxbd 48(%r11), %zmm5
  vpcmpud $1, %zmm2, %zmm12, %k6{%k2}
  addq $64, %r11
  vpsllvd %zmm1, %zmm5, %zmm11
  vpsubd %zmm11, %zmm16, %zmm30
  vpsllq $4, %zmm31, %zmm23
  vpaddd %zmm3, %zmm30, %zmm7
  vpsrlq $4, %zmm21, %zmm14
  vpermb %zmm14, %zmm4, %zmm21{%k4}{z}
  vpsllvd %zmm1, %zmm10, %zmm8
  vpsubd %zmm8, %zmm29, %zmm27
  vpsubd %zmm15, %zmm23, %zmm6
  vpaddd %zmm3, %zmm27, %zmm31
  vpsrlq $4, %zmm31, %zmm25
  vpaddd %zmm3, %zmm6, %zmm10
  vpsrlq $4, %zmm10, %zmm28
  vpermb %zmm28, %zmm4, %zmm12{%k4}{z}
  vpermb %zmm25, %zmm4, %zmm5{%k4}{z}
  vmovdqu64 %zmm21, (%rdi)
  vpsrlq $4, %zmm7, %zmm23
  vmovdqu64 %zmm5, 40(%rdi)
  vpermb %zmm23, %zmm4, %zmm19{%k4}{z}
  addq $160, %rsi
  vmovdqu64 %zmm12, 80(%rdi)
  vmovdqu64 %zmm19, 120(%rdi)
  addq $160, %rdi
  vpcmpud $1, %zmm2, %zmm27, %k5{%k1}
  vpcmpud $1, %zmm2, %zmm6, %k2{%k6}
  vpcmpud $1, %zmm2, %zmm30, %k1{%k5}
  decl %eax
  jne Lfastpq_dsa_z_87_avx512_entries
  kandw %k2, %k1, %k5
  knotw %k5, %k1
  kmovw %k1, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_87_avx512

FASTP_TEXT fastpq_dsa_hint87_avx512
/* (bits, low, w1, further, c, scratch): returns the number of hints.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint87_avx512
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $4, %r8d
  movl $8, %eax
  callq fastpq_dsa_tail_product_avx512
  vmovdqa64 Ldsa_avx512_c117(%rip), %zmm0
  vmovdqa64 Ldsa_avx512_c118(%rip), %zmm1
  vmovdqa64 Ldsa_avx512_c126(%rip), %zmm2
  vmovdqa64 Ldsa_avx512_c109(%rip), %zmm3
  vmovdqa64 Ldsa_avx512_c127(%rip), %zmm4
  vmovdqa64 Ldsa_avx512_c121(%rip), %zmm5
  leaq -1024(%r11), %rax
  xorl %ecx, %ecx
  movl $4, %r8d
  .p2align 4
Lfastpq_dsa_hint87_avx512_entries:
  vbroadcasti32x4 16(%rdx), %zmm29
  vbroadcasti32x4 (%rdx), %zmm6
  vmovdqa64 192(%rax), %zmm18
  vbroadcasti32x4 16(%rdx), %zmm13
  vpshufb %zmm5, %zmm13, %zmm30
  vbroadcasti32x4 8(%rdx), %zmm31
  vptestmd %zmm1, %zmm30, %k6
  vmovdqa64 64(%rax), %zmm8
  vpshufb %zmm0, %zmm29, %zmm11
  vmovdqa64 128(%rax), %zmm23
  vpaddd 128(%rsi), %zmm23, %zmm15
  vpshufb %zmm0, %zmm31, %zmm10
  vptestmd %zmm1, %zmm10, %k1
  vpaddd 64(%rsi), %zmm8, %zmm9
  vpshufb %zmm0, %zmm6, %zmm19
  vmovdqa64 (%rax), %zmm27
  vpaddd 192(%rsi), %zmm18, %zmm14
  vptestmd %zmm1, %zmm11, %k5
  vpcmpd $1, %zmm2, %zmm14, %k3
  vpaddd %zmm3, %zmm14, %zmm14{%k6}
  vpcmpd $6, %zmm4, %zmm14, %k6
  vptestmd %zmm1, %zmm19, %k4
  vpcmpd $1, %zmm2, %zmm15, %k7
  korw %k6, %k3, %k6
  vpcmpd $1, %zmm2, %zmm9, %k3
  vpaddd %zmm3, %zmm9, %zmm9{%k1}
  vpaddd %zmm3, %zmm15, %zmm15{%k5}
  vpaddd (%rsi), %zmm27, %zmm19
  vpcmpd $1, %zmm2, %zmm19, %k2
  vpaddd %zmm3, %zmm19, %zmm19{%k4}
  addq $32, %rdx
  addq $256, %rsi
  vpcmpd $6, %zmm4, %zmm19, %k4
  vpcmpd $6, %zmm4, %zmm15, %k5
  korw %k5, %k7, %k7
  vpcmpd $6, %zmm4, %zmm9, %k1
  addq $256, %rax
  korw %k4, %k2, %k4
  korw %k1, %k3, %k1
  kunpckwd %k4, %k1, %k2
  kunpckwd %k7, %k6, %k5
  kunpckdq %k2, %k5, %k5
  kmovq %k5, %r11
  popcntq %r11, %r10
  addq %r10, %rcx
  movq %r11, (%rdi)
  addq $8, %rdi
  decl %r8d
  jne Lfastpq_dsa_hint87_avx512_entries
  movq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint87_avx512

FASTP_RODATA dsa_avx512
  .p2align 6, 0
Ldsa_avx512_c0:
  .quad 0x7777777777777777
  .p2align 6, 0
Ldsa_avx512_c1:
  .byte 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2
  .p2align 6, 0
Ldsa_avx512_c2:
  .quad 0xffff
  .p2align 6, 0
Ldsa_avx512_c3:
  .byte 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2
  .p2align 6, 0
Ldsa_avx512_c4:
  .byte 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8
  .p2align 6, 0
Ldsa_avx512_c5:
  .short 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40
  .p2align 6, 0
Ldsa_avx512_c6:
  .short 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000
  .p2align 6, 0
Ldsa_avx512_c7:
  .byte 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x10, 0x11, 0x12, 0x14, 0x15, 0x16, 0x20, 0x21, 0x22, 0x24, 0x25, 0x26, 0x30, 0x31, 0x32, 0x34, 0x35, 0x36, 0x8, 0x9, 0xa, 0xc, 0xd, 0xe, 0x18, 0x19, 0x1a, 0x1c, 0x1d, 0x1e, 0x28, 0x29, 0x2a, 0x2c, 0x2d, 0x2e, 0x38, 0x39, 0x3a, 0x3c, 0x3d, 0x3e, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512_c8:
  .quad 0xffffffffffff
  .p2align 6, 0
Ldsa_avx512_c9:
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x0, 0x1, 0x0, 0x1, 0x1, 0x2, 0x0, 0x2, 0x0, 0x2, 0x0, 0x3, 0x0, 0x3, 0x3, 0x4, 0x0, 0x4, 0x0, 0x4, 0x4, 0x5, 0x0, 0x5, 0x0, 0x5, 0x0, 0x6, 0x0, 0x6, 0x6, 0x7, 0x0, 0x7, 0x0, 0x7, 0x7, 0x8, 0x0, 0x8, 0x0, 0x8, 0x0, 0x9, 0x0, 0x9, 0x9, 0xa, 0x0, 0xa, 0x0, 0xa, 0xa, 0xb, 0x0, 0xb, 0x0, 0xb
  .p2align 6, 0
Ldsa_avx512_c10:
  .quad 0xaebaaebaaebaaeba
  .p2align 6, 0
Ldsa_avx512_c11:
  .short 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1, 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1, 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1, 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1
  .p2align 6, 0
Ldsa_avx512_c12:
  .byte 0x0, 0xc, 0x0, 0xc, 0xc, 0xd, 0x0, 0xd, 0x0, 0xd, 0xd, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xf, 0x0, 0xf, 0xf, 0x10, 0x0, 0x10, 0x0, 0x10, 0x10, 0x11, 0x0, 0x11, 0x0, 0x11, 0x0, 0x12, 0x0, 0x12, 0x12, 0x13, 0x0, 0x13, 0x0, 0x13, 0x13, 0x14, 0x0, 0x14, 0x0, 0x14, 0x0, 0x15, 0x0, 0x15, 0x15, 0x16, 0x0, 0x16, 0x0, 0x16, 0x16, 0x17, 0x0, 0x17, 0x0, 0x17
  .p2align 6, 0
Ldsa_avx512_c13:
  .long 0x0, 0x1, 0x4, 0x5, 0x8, 0x9, 0xc, 0xd, 0x2, 0x3, 0x6, 0x7, 0xa, 0xb, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512_c14:
  .byte 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4
  .p2align 6, 0
Ldsa_avx512_c15:
  .byte 0x0, 0x28, 0x0, 0x28, 0x28, 0x29, 0x0, 0x29, 0x0, 0x29, 0x29, 0x2a, 0x0, 0x2a, 0x0, 0x2a, 0x0, 0x2b, 0x0, 0x2b, 0x2b, 0x2c, 0x0, 0x2c, 0x0, 0x2c, 0x2c, 0x2d, 0x0, 0x2d, 0x0, 0x2d, 0x0, 0x2e, 0x0, 0x2e, 0x2e, 0x2f, 0x0, 0x2f, 0x0, 0x2f, 0x2f, 0x30, 0x0, 0x30, 0x0, 0x30, 0x0, 0x31, 0x0, 0x31, 0x31, 0x32, 0x0, 0x32, 0x0, 0x32, 0x32, 0x33, 0x0, 0x33, 0x0, 0x33
  .p2align 6, 0
Ldsa_avx512_c16:
  .byte 0x0, 0x34, 0x0, 0x34, 0x34, 0x35, 0x0, 0x35, 0x0, 0x35, 0x35, 0x36, 0x0, 0x36, 0x0, 0x36, 0x0, 0x37, 0x0, 0x37, 0x37, 0x38, 0x0, 0x38, 0x0, 0x38, 0x38, 0x39, 0x0, 0x39, 0x0, 0x39, 0x0, 0x3a, 0x0, 0x3a, 0x3a, 0x3b, 0x0, 0x3b, 0x0, 0x3b, 0x3b, 0x3c, 0x0, 0x3c, 0x0, 0x3c, 0x0, 0x3d, 0x0, 0x3d, 0x3d, 0x3e, 0x0, 0x3e, 0x0, 0x3e, 0x3e, 0x3f, 0x0, 0x3f, 0x0, 0x3f
  .p2align 6, 0
Ldsa_avx512_c17:
  .short 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0
  .p2align 6, 0
Ldsa_avx512_c18:
  .byte 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0
  .p2align 6, 0
Ldsa_avx512_c19:
  .byte 0x4, 0x3, 0x2, 0x1, 0x0, 0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0xfa, 0xf9, 0xf8, 0xf7, 0xf6, 0xf5, 0x4, 0x3, 0x2, 0x1, 0x0, 0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0xfa, 0xf9, 0xf8, 0xf7, 0xf6, 0xf5, 0x4, 0x3, 0x2, 0x1, 0x0, 0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0xfa, 0xf9, 0xf8, 0xf7, 0xf6, 0xf5, 0x4, 0x3, 0x2, 0x1, 0x0, 0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0xfa, 0xf9, 0xf8, 0xf7, 0xf6, 0xf5
  .p2align 6, 0
Ldsa_avx512_c20:
  .byte 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10
  .p2align 6, 0
Ldsa_avx512_c21:
  .byte 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf
  .p2align 6, 0
Ldsa_avx512_c22:
  .byte 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8
  .p2align 6, 0
Ldsa_avx512_c23:
  .long 0x0, 0x1, 0x8, 0x9, 0x2, 0x3, 0xa, 0xb, 0x4, 0x5, 0xc, 0xd, 0x6, 0x7, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx512_c24:
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx512_c25:
  .quad 0x5555
  .p2align 6, 0
Ldsa_avx512_c26:
  .long 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001
  .p2align 6, 0
Ldsa_avx512_c27:
  .long 0x0, 0x1, 0x4, 0x5, 0x10, 0x11, 0x14, 0x15, 0x8, 0x9, 0xc, 0xd, 0x18, 0x19, 0x1c, 0x1d
  .p2align 6, 0
Ldsa_avx512_c28:
  .long 0x2, 0x3, 0x6, 0x7, 0x12, 0x13, 0x16, 0x17, 0xa, 0xb, 0xe, 0xf, 0x1a, 0x1b, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx512_forward:
  .long 0x92e0bb09, 0xffc97e01, 0x73078efe, 0x397567, 0x72e78afd, 0x396569, 0x9e33e1bc, 0xffcf262a, 0xa7e8dee8, 0xffd3ff72, 0x9fe85ed8, 0xffd00032, 0x9e3461dc, 0xffcf266a, 0xed9ec1d5, 0xfff6d1ad
  .long 0x6c36b6d5, 0x360dd5, 0x51efdb53, 0x28edb0, 0x41100b81, 0x207fe4, 0x7301c58b, 0x397283, 0xe14ae4f7, 0xfff0a949, 0x110765b7, 0x88192, 0xdab23ad9, 0xffed5dc7, 0x0, 0x0
  .long 0x990b69a8, 0xffcc9293, 0x990b69a8, 0xffcc9293, 0x990b69a8, 0xffcc9293, 0x990b69a8, 0xffcc9293, 0x83e25f90, 0xffc200b3, 0x83e25f90, 0xffc200b3, 0x83e25f90, 0xffc200b3, 0x83e25f90, 0xffc200b3
  .long 0x515bfa5c, 0x28a3d2, 0x515bfa5c, 0x28a3d2, 0x515bfa5c, 0x28a3d2, 0x515bfa5c, 0x28a3d2, 0xccd84878, 0xffe67289, 0xccd84878, 0xffe67289, 0xccd84878, 0xffe67289, 0xccd84878, 0xffe67289
  .long 0x94566270, 0xffca38a6, 0x94566270, 0xffca38a6, 0x94566270, 0xffca38a6, 0x94566270, 0xffca38a6, 0xf2bd1560, 0xfff96033, 0xf2bd1560, 0xfff96033, 0xf2bd1560, 0xfff96033, 0xf2bd1560, 0xfff96033
  .long 0x14ab0698, 0xa52ee, 0x14ab0698, 0xa52ee, 0x14ab0698, 0xa52ee, 0x14ab0698, 0xa52ee, 0xd730cc85, 0xffeb9d80, 0xd730cc85, 0xffeb9d80, 0xd730cc85, 0xffeb9d80, 0xd730cc85, 0xffeb9d80
  .long 0x9d65922a, 0xffcebf1c, 0x9d65922a, 0xffcebf1c, 0x9d65922a, 0xffcebf1c, 0x9d65922a, 0xffcebf1c, 0x345e0519, 0x1a2877, 0x345e0519, 0x1a2877, 0x345e0519, 0x1a2877, 0x345e0519, 0x1a2877
  .long 0x4af67b09, 0x2571df, 0x4af67b09, 0x2571df, 0x4af67b09, 0x2571df, 0x4af67b09, 0x2571df, 0x2c9f0368, 0x1649ee, 0x2c9f0368, 0x1649ee, 0x2c9f0368, 0x1649ee, 0x2c9f0368, 0x1649ee
  .long 0xec5e8fcb, 0xfff631bc, 0xec5e8fcb, 0xfff631bc, 0xec5e8fcb, 0xfff631bc, 0xec5e8fcb, 0xfff631bc, 0x927c0bde, 0xffc94bb6, 0x927c0bde, 0xffc94bb6, 0x927c0bde, 0xffc94bb6, 0x927c0bde, 0xffc94bb6
  .long 0x5602adff, 0x2af697, 0x5602adff, 0x2af697, 0x5602adff, 0x2af697, 0x5602adff, 0x2af697, 0x45c31a3b, 0x22d8d5, 0x45c31a3b, 0x22d8d5, 0x45c31a3b, 0x22d8d5, 0x45c31a3b, 0x22d8d5
  .long 0x6e09d599, 0x36f72a, 0x6e09d599, 0x36f72a, 0x53b76b33, 0x29d13f, 0x53b76b33, 0x29d13f, 0x613a89e0, 0x30911e, 0x613a89e0, 0x30911e, 0x9271813b, 0xffc94672, 0x9271813b, 0xffc94672
  .long 0xa0f8fafd, 0xffd0885e, 0xa0f8fafd, 0xffd0885e, 0x712c382c, 0x3887f7, 0x712c382c, 0x3887f7, 0x40314fd4, 0x2010a2, 0x40314fd4, 0x2010a2, 0x236e6151, 0x11b2c3, 0x236e6151, 0x11b2c3
  .long 0xc0a4a7b, 0x603a4, 0xc0a4a7b, 0x603a4, 0x2176b56a, 0x10b72c, 0x2176b56a, 0x10b72c, 0x1c5ef184, 0xe2bed, 0x1c5ef184, 0xe2bed, 0x94e3a1bf, 0xffca7f34, 0x94e3a1bf, 0xffca7f34
  .long 0x3f49fc00, 0x1f9d15, 0x3f49fc00, 0x1f9d15, 0x6308a964, 0x3177f4, 0x6308a964, 0x3177f4, 0x853af5b3, 0xffc2acd3, 0x853af5b3, 0xffc2acd3, 0x41dc9aa3, 0x20e612, 0x41dc9aa3, 0x20e612
  .long 0x68524dc3, 0x341c1d, 0x68524dc3, 0x341c1d, 0xe706c1e2, 0xfff38680, 0xe706c1e2, 0xfff38680, 0x35be552a, 0x1ad873, 0x35be552a, 0x1ad873, 0x92cf30a7, 0xffc9753e, 0x92cf30a7, 0xffc9753e
  .long 0x72c29bc1, 0x3952f6, 0x72c29bc1, 0x3952f6, 0xcb8ceba4, 0xffe5cd04, 0xcb8ceba4, 0xffe5cd04, 0xc4ddc9e9, 0xffe27649, 0xc4ddc9e9, 0xffe27649, 0x87560c74, 0xffc3ba1b, 0x87560c74, 0xffc3ba1b
  .long 0xa77e9c58, 0xffd3ca5e, 0xa77e9c58, 0xffd3ca5e, 0x1102b08a, 0x87f38, 0x1102b08a, 0x87f38, 0x6184a466, 0x30b622, 0x6184a466, 0x30b622, 0x763a67ad, 0x3b0e6d, 0x763a67ad, 0x3b0e6d
  .long 0x591dfacc, 0x2c83da, 0x591dfacc, 0x2c83da, 0x6635e2ac, 0x330e2b, 0x6635e2ac, 0x330e2b, 0x38a103d0, 0x1c496e, 0x38a103d0, 0x1c496e, 0x38c510d3, 0x1c5b70, 0x38c510d3, 0x1c5b70
  .long 0x5ddf591b, 0x2ee3f1, 0x7fca89a3, 0x3fd54c, 0x2707337f, 0x137eb9, 0x9d8d3612, 0xffced2e9, 0xaf7e3e31, 0xffd7c92f, 0xa0a5ea39, 0xffd05ee0, 0x75ab47e7, 0x3ac6ef, 0xf7a0d045, 0xfffbd174
  .long 0x4ca4908b, 0x2648b4, 0x55e0ad80, 0x2ae59b, 0x3df4288e, 0x1ef256, 0xa4da6d52, 0xffd2789b, 0x3b300f8e, 0x1d90a2, 0xde1b6f20, 0xffef11f4, 0x8b70830a, 0xffc5c6d3, 0x7f04d036, 0x3f7288
  .long 0x2eadaf0e, 0x175102, 0xeeb8e85d, 0xfff75e9d, 0xebe617b, 0x75d59, 0x52efbb5, 0x296d8, 0x231839c8, 0x1187ba, 0x4b38a593, 0x2592ec, 0xa582b161, 0xffd2cca8, 0x9a24abf7, 0xffcd1f11
  .long 0x80b9fd7e, 0xffc06ce7, 0x350a3423, 0x1a7e79, 0x95705eed, 0xffcac581, 0x730ea2c, 0x3978f, 0x3cb8f9c5, 0x1e54e6, 0x9cb75a9d, 0xffce6816, 0x9e551609, 0xffcf36c0, 0x6389939e, 0x31b859
  .long 0xb135e417, 0xffd8a4cb, 0x6a5f5300, 0x35225e, 0x369df510, 0x1b4827, 0x80390942, 0xffc02c7d, 0xb6f55be9, 0xffdb83cf, 0xd849b2bc, 0xffec29d0, 0xbb1fba78, 0xffdd9879, 0xb7d858a6, 0xffdbf531
  .long 0xd7bf9436, 0xffebe4d2, 0x772e0a94, 0x3b8820, 0x4b306182, 0x258ecb, 0xda875821, 0xffed485b, 0x5cbdc6b8, 0x2e534c, 0x5960475f, 0x2ca4f8, 0x12f99640, 0x97a6c, 0x671317f8, 0x337caa
  .long 0x296f9b94, 0x14b2a0, 0x9612636d, 0xffcb166f, 0xab3537f8, 0xffd5a535, 0x46a6b520, 0x234a86, 0x51f7893e, 0x28f186, 0xec0b4cfb, 0xfff60825, 0xab1d800a, 0xffd5995c, 0xf1f9486e, 0xfff8fe65
  .long 0xaa7c1db, 0x5528c, 0x8b59d15e, 0xffc5bb7d, 0xf5fc2f20, 0xfffaff58, 0xc547b864, 0xffe2ab33, 0x1ee3e6bc, 0xf6e17, 0xbbac7fa9, 0xffdddeca, 0xb815b7fe, 0xffdc13d9, 0x354a4827, 0x1a9e7b
  .long 0xdb56d, 0x241d4d0b, 0xc4e0c0a6, 0x2a9fa79, 0xaec2272c, 0x1374db10, 0xd386be08, 0x86dec4a3, 0x5144c08e, 0x8721b760, 0xc99e6205, 0xb9d9dd04, 0xfe317461, 0x9ba784aa, 0x54b21bde, 0x8e74fa22
  .long 0x6d9, 0x120a23, 0xffe277c4, 0x154a8, 0xffd76b3b, 0x9b7ff, 0xffe9c8ee, 0xffc37e86, 0x289838, 0xffc39ff7, 0xffe4d5fd, 0xffdcf5b3, 0xffff18f4, 0xffcde04d, 0x2a4e78, 0xffc748ae
  .long 0xff2681a2, 0xcc85dfdf, 0x192061e6, 0x97d0e50a, 0x1ed55f1a, 0x51d07f7c, 0xb50840a6, 0x8cde507a, 0xc388107d, 0x9386a683, 0x30c75d76, 0x136d432a, 0x872028fc, 0xf8597a6e, 0x8d287904, 0xb4fe9e3e
  .long 0xffff935c, 0xffe6495f, 0xc8d0d, 0xffcbf578, 0xf66d5, 0x28de06, 0xffda8d7f, 0xffc67d8c, 0xffe1cb97, 0xffc9d0e2, 0x185d96, 0x9b434, 0xffc39f30, 0xfffc2db2, 0xffc6a297, 0xffda88af
  .long 0x8157a6e7, 0x7278011b, 0xc9da1ef4, 0x4623ce67, 0x42fd12bf, 0x25e045c6, 0xcb3defe5, 0x8abe928f, 0x48eead19, 0x619e9ee4, 0x91ab9fc5, 0x50bc767c, 0xf7cca339, 0x264fefaf, 0x9ed866dc, 0xff9ee5ba
  .long 0xffc0bba8, 0x392db2, 0xffe4f3d4, 0x230923, 0x21762a, 0x12eb67, 0xffe5a590, 0xffc56df1, 0x246e39, 0x30c31c, 0xffc8e39a, 0x285424, 0xfffbe758, 0x13232e, 0xffcf7858, 0xffffcf7f
  .long 0x5b967ae8, 0xf1fc9742, 0x4552b42, 0xc549bee5, 0xfd45a76f, 0x7b6ae1c2, 0x4cc42470, 0x95eff2d1, 0xd69c8f77, 0x3e4a621c, 0x12bb9ac1, 0xc6931939, 0xd7f994b5, 0xe6fd2d7d, 0xbc3b495a, 0xbd703292
  .long 0x2dbfcb, 0xfff9000c, 0x22a0b, 0xffe2ac36, 0xfffea32b, 0x3da604, 0x26587a, 0xffcb053b, 0xffeb5374, 0x1f1d68, 0x95b76, 0xffe350ba, 0xffec01cb, 0xfff381b7, 0xffde261d, 0xffdec06b
  .long 0xce6926ad, 0xd2e1c6cc, 0x404f9f67, 0x3ce9b5f4, 0xb777da88, 0x4c1a8008, 0xc1df5a53, 0xd5714ea9, 0x11e87bfb, 0xf840ee5, 0xdbf74419, 0xdbb693ee, 0x1020e218, 0xe9dbef28, 0xac322731, 0xc7f5c1e1
  .long 0xffe73ac6, 0xffe97687, 0x201fc6, 0x1e6d3e, 0xffdbc4fe, 0x2603bd, 0xffe0f771, 0xffeabdf9, 0x8f201, 0x7c017, 0xffee0023, 0xffeddfd3, 0x80e6d, 0xfff4f0bc, 0xffd6238d, 0xffe401e2
  .long 0xa353b9a8, 0x7998d342, 0xf5a98275, 0x4e7a03e4, 0x50e3ac49, 0xcea655f8, 0x5bf0a371, 0x34a3e28f, 0xb02f2268, 0x32df035b, 0x7eb99768, 0x3df38866, 0x16e5cb45, 0x238b7e99, 0x851d8c59, 0x9913d3c3
  .long 0xffd1b572, 0x3cbd37, 0xfffad60c, 0x273333, 0x2867ba, 0xffe75956, 0x2decd4, 0x1a4b5d, 0xffd8218b, 0x196926, 0x3f4cf5, 0x1ef206, 0xb7009, 0x11c14e, 0xffc29e22, 0xffcc96c7
  .long 0x7a06dec4, 0x5edde2bb, 0xffa31ac7, 0xde4bb330, 0xd6225eeb, 0xf85c352, 0x5c43e240, 0xef15d998, 0x66bf5b09, 0x1a467168, 0x690640c, 0x68ca79cd, 0x10a8ea19, 0x448ba26, 0xe8770bf2, 0xd1bf2025
  .long 0x3cf42f, 0x2f6316, 0xffffd199, 0xffef2a10, 0xffeb166b, 0x7c0f1, 0x2e1669, 0xfff78d0a, 0x3352d6, 0xd1ff0, 0x34760, 0x345824, 0x85260, 0x223d4, 0xfff43e77, 0xffe8e558
  .long 0xbd40589c, 0xf6be75b0, 0x5f6c3e51, 0x6bdeb0d4, 0x480acc23, 0x8696fcb2, 0xbd01c2f7, 0x8cb8e921, 0xa3ead36d, 0x3a0aaa36, 0xcb8e47fb, 0xe81da198, 0x596223d6, 0x2036294a, 0xf400fa57, 0xe9a81632
  .long 0xffdea884, 0xfffb6063, 0x2faa32, 0x35e1dd, 0x23fc65, 0xffc35aab, 0xffde8941, 0xffc66add, 0xffd200ec, 0x1cfe14, 0xffe5cdb2, 0xfff411cd, 0x2ca5e6, 0x10170e, 0xfffa01fd, 0xfff4d6d6
  .p2align 6, 0
Ldsa_avx512_c29:
  .byte 0x0, 0x0, 0x1, 0x2, 0x0, 0x2, 0x3, 0x4, 0x0, 0x4, 0x5, 0x6, 0x0, 0x6, 0x7, 0x8, 0x0, 0x9, 0xa, 0xb, 0x0, 0xb, 0xc, 0xd, 0x0, 0xd, 0xe, 0xf, 0x0, 0xf, 0x10, 0x11, 0x0, 0x12, 0x13, 0x14, 0x0, 0x14, 0x15, 0x16, 0x0, 0x16, 0x17, 0x18, 0x0, 0x18, 0x19, 0x1a, 0x0, 0x1b, 0x1c, 0x1d, 0x0, 0x1d, 0x1e, 0x1f, 0x0, 0x1f, 0x20, 0x21, 0x0, 0x21, 0x22, 0x23
  .p2align 6, 0
Ldsa_avx512_c30:
  .quad 0xeeeeeeeeeeeeeeee
  .p2align 6, 0
Ldsa_avx512_c31:
  .long 0x6, 0x4, 0x2, 0x0, 0x6, 0x4, 0x2, 0x0, 0x6, 0x4, 0x2, 0x0, 0x6, 0x4, 0x2, 0x0
  .p2align 6, 0
Ldsa_avx512_c32:
  .long 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000
  .p2align 6, 0
Ldsa_avx512_c33:
  .byte 0x0, 0x1c, 0x1d, 0x1e, 0x0, 0x1e, 0x1f, 0x20, 0x0, 0x20, 0x21, 0x22, 0x0, 0x22, 0x23, 0x24, 0x0, 0x25, 0x26, 0x27, 0x0, 0x27, 0x28, 0x29, 0x0, 0x29, 0x2a, 0x2b, 0x0, 0x2b, 0x2c, 0x2d, 0x0, 0x2e, 0x2f, 0x30, 0x0, 0x30, 0x31, 0x32, 0x0, 0x32, 0x33, 0x34, 0x0, 0x34, 0x35, 0x36, 0x0, 0x37, 0x38, 0x39, 0x0, 0x39, 0x3a, 0x3b, 0x0, 0x3b, 0x3c, 0x3d, 0x0, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c34:
  .byte 0x0, 0x0, 0x1, 0x2, 0x0, 0x2, 0x3, 0x4, 0x0, 0x5, 0x6, 0x7, 0x0, 0x7, 0x8, 0x9, 0x0, 0xa, 0xb, 0xc, 0x0, 0xc, 0xd, 0xe, 0x0, 0xf, 0x10, 0x11, 0x0, 0x11, 0x12, 0x13, 0x0, 0x14, 0x15, 0x16, 0x0, 0x16, 0x17, 0x18, 0x0, 0x19, 0x1a, 0x1b, 0x0, 0x1b, 0x1c, 0x1d, 0x0, 0x1e, 0x1f, 0x20, 0x0, 0x20, 0x21, 0x22, 0x0, 0x23, 0x24, 0x25, 0x0, 0x25, 0x26, 0x27
  .p2align 6, 0
Ldsa_avx512_c35:
  .long 0x4, 0x0, 0x4, 0x0, 0x4, 0x0, 0x4, 0x0, 0x4, 0x0, 0x4, 0x0, 0x4, 0x0, 0x4, 0x0
  .p2align 6, 0
Ldsa_avx512_c36:
  .long 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000
  .p2align 6, 0
Ldsa_avx512_c37:
  .byte 0x0, 0x18, 0x19, 0x1a, 0x0, 0x1a, 0x1b, 0x1c, 0x0, 0x1d, 0x1e, 0x1f, 0x0, 0x1f, 0x20, 0x21, 0x0, 0x22, 0x23, 0x24, 0x0, 0x24, 0x25, 0x26, 0x0, 0x27, 0x28, 0x29, 0x0, 0x29, 0x2a, 0x2b, 0x0, 0x2c, 0x2d, 0x2e, 0x0, 0x2e, 0x2f, 0x30, 0x0, 0x31, 0x32, 0x33, 0x0, 0x33, 0x34, 0x35, 0x0, 0x36, 0x37, 0x38, 0x0, 0x38, 0x39, 0x3a, 0x0, 0x3b, 0x3c, 0x3d, 0x0, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c38:
  .byte 0x0, 0x0, 0x0, 0x1, 0x0, 0x0, 0x1, 0x2, 0x0, 0x0, 0x2, 0x3, 0x0, 0x0, 0x3, 0x4, 0x0, 0x0, 0x5, 0x6, 0x0, 0x0, 0x6, 0x7, 0x0, 0x0, 0x7, 0x8, 0x0, 0x0, 0x8, 0x9, 0x0, 0x0, 0xa, 0xb, 0x0, 0x0, 0xb, 0xc, 0x0, 0x0, 0xc, 0xd, 0x0, 0x0, 0xd, 0xe, 0x0, 0x0, 0xf, 0x10, 0x0, 0x0, 0x10, 0x11, 0x0, 0x0, 0x11, 0x12, 0x0, 0x0, 0x12, 0x13
  .p2align 6, 0
Ldsa_avx512_c39:
  .quad 0xcccccccccccccccc
  .p2align 6, 0
Ldsa_avx512_c40:
  .byte 0x0, 0x0, 0x4, 0x5, 0x0, 0x0, 0x5, 0x6, 0x0, 0x0, 0x6, 0x7, 0x0, 0x0, 0x7, 0x8, 0x0, 0x0, 0x9, 0xa, 0x0, 0x0, 0xa, 0xb, 0x0, 0x0, 0xb, 0xc, 0x0, 0x0, 0xc, 0xd, 0x0, 0x0, 0xe, 0xf, 0x0, 0x0, 0xf, 0x10, 0x0, 0x0, 0x10, 0x11, 0x0, 0x0, 0x11, 0x12, 0x0, 0x0, 0x13, 0x14, 0x0, 0x0, 0x14, 0x15, 0x0, 0x0, 0x15, 0x16, 0x0, 0x0, 0x16, 0x17
  .p2align 6, 0
Ldsa_avx512_c41:
  .byte 0x0, 0x0, 0x18, 0x19, 0x0, 0x0, 0x19, 0x1a, 0x0, 0x0, 0x1a, 0x1b, 0x0, 0x0, 0x1b, 0x1c, 0x0, 0x0, 0x1d, 0x1e, 0x0, 0x0, 0x1e, 0x1f, 0x0, 0x0, 0x1f, 0x20, 0x0, 0x0, 0x20, 0x21, 0x0, 0x0, 0x22, 0x23, 0x0, 0x0, 0x23, 0x24, 0x0, 0x0, 0x24, 0x25, 0x0, 0x0, 0x25, 0x26, 0x0, 0x0, 0x27, 0x28, 0x0, 0x0, 0x28, 0x29, 0x0, 0x0, 0x29, 0x2a, 0x0, 0x0, 0x2a, 0x2b
  .p2align 6, 0
Ldsa_avx512_c42:
  .byte 0x0, 0x0, 0x2c, 0x2d, 0x0, 0x0, 0x2d, 0x2e, 0x0, 0x0, 0x2e, 0x2f, 0x0, 0x0, 0x2f, 0x30, 0x0, 0x0, 0x31, 0x32, 0x0, 0x0, 0x32, 0x33, 0x0, 0x0, 0x33, 0x34, 0x0, 0x0, 0x34, 0x35, 0x0, 0x0, 0x36, 0x37, 0x0, 0x0, 0x37, 0x38, 0x0, 0x0, 0x38, 0x39, 0x0, 0x0, 0x39, 0x3a, 0x0, 0x0, 0x3b, 0x3c, 0x0, 0x0, 0x3c, 0x3d, 0x0, 0x0, 0x3d, 0x3e, 0x0, 0x0, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c43:
  .byte 0x0, 0x0, 0x0, 0x1, 0x0, 0x1, 0x2, 0x3, 0x0, 0x0, 0x3, 0x4, 0x0, 0x4, 0x5, 0x6, 0x0, 0x6, 0x7, 0x8, 0x0, 0x0, 0x8, 0x9, 0x0, 0x9, 0xa, 0xb, 0x0, 0x0, 0xb, 0xc, 0x0, 0x0, 0xd, 0xe, 0x0, 0xe, 0xf, 0x10, 0x0, 0x0, 0x10, 0x11, 0x0, 0x11, 0x12, 0x13, 0x0, 0x13, 0x14, 0x15, 0x0, 0x0, 0x15, 0x16, 0x0, 0x16, 0x17, 0x18, 0x0, 0x0, 0x18, 0x19
  .p2align 6, 0
Ldsa_avx512_c44:
  .quad 0xceceececceceecec
  .p2align 6, 0
Ldsa_avx512_c45:
  .long 0x3, 0x6, 0x1, 0x4, 0x7, 0x2, 0x5, 0x0, 0x3, 0x6, 0x1, 0x4, 0x7, 0x2, 0x5, 0x0
  .p2align 6, 0
Ldsa_avx512_c46:
  .short 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000
  .p2align 6, 0
Ldsa_avx512_c47:
  .byte 0x0, 0x0, 0xc, 0xd, 0x0, 0xd, 0xe, 0xf, 0x0, 0x0, 0xf, 0x10, 0x0, 0x10, 0x11, 0x12, 0x0, 0x12, 0x13, 0x14, 0x0, 0x0, 0x14, 0x15, 0x0, 0x15, 0x16, 0x17, 0x0, 0x0, 0x17, 0x18, 0x0, 0x0, 0x19, 0x1a, 0x0, 0x1a, 0x1b, 0x1c, 0x0, 0x0, 0x1c, 0x1d, 0x0, 0x1d, 0x1e, 0x1f, 0x0, 0x1f, 0x20, 0x21, 0x0, 0x0, 0x21, 0x22, 0x0, 0x22, 0x23, 0x24, 0x0, 0x0, 0x24, 0x25
  .p2align 6, 0
Ldsa_avx512_c48:
  .byte 0x0, 0x0, 0x26, 0x27, 0x0, 0x27, 0x28, 0x29, 0x0, 0x0, 0x29, 0x2a, 0x0, 0x2a, 0x2b, 0x2c, 0x0, 0x2c, 0x2d, 0x2e, 0x0, 0x0, 0x2e, 0x2f, 0x0, 0x2f, 0x30, 0x31, 0x0, 0x0, 0x31, 0x32, 0x0, 0x0, 0x33, 0x34, 0x0, 0x34, 0x35, 0x36, 0x0, 0x0, 0x36, 0x37, 0x0, 0x37, 0x38, 0x39, 0x0, 0x39, 0x3a, 0x3b, 0x0, 0x0, 0x3b, 0x3c, 0x0, 0x3c, 0x3d, 0x3e, 0x0, 0x0, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c49:
  .short 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10
  .p2align 6, 0
Ldsa_avx512_c50:
  .long 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000
  .p2align 6, 0
Ldsa_avx512_c51:
  .quad 0xaaaa
  .p2align 6, 0
Ldsa_avx512_c52:
  .long 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001
  .p2align 6, 0
Ldsa_avx512_products:
  .long 0xcdc39d4c, 0xb619d90a, 0xa96c4fc1, 0x29cebb5b, 0x67d5387e, 0xc987b65b, 0x51dd76c, 0x92fa6573, 0xdf299ca9, 0x4e0179c2, 0x945d763, 0xdd0cdb7d, 0x2b8843ba, 0x5010ef9c, 0xaf444db5, 0x6459c7a9
  .long 0xffe6e816, 0xffdb1629, 0xffd4c0fa, 0x14e224, 0x33dda2, 0xffe4caaa, 0x28e48, 0xffc98ad3, 0xffef98e9, 0x26f6fd, 0x4a1c3, 0xffee8acc, 0x15beb1, 0x27fe76, 0xffd7ac3e, 0x322059
  .long 0xdb751d90, 0xda07f64a, 0xdf19449, 0xe6cb8714, 0x3321bc09, 0x9832ef8b, 0xf41dcf8c, 0xf6bc652c, 0x67c5a49a, 0xae371469, 0xbff7c271, 0x1489e04f, 0xcfcb5937, 0x450d08b8, 0x38945aa6, 0x3c5cd4bc
  .long 0xffedbf20, 0xffed08ba, 0x6f70c, 0xfff368ea, 0x198a7a, 0xffcc2671, 0xfffa1064, 0xfffb5f5b, 0x33d5da, 0xffd725c3, 0xffe003e2, 0xa425f, 0xffe7ebb3, 0x227de3, 0x1c431b, 0x1e26df
  .long 0x3d36f543, 0x6770d967, 0xa724e1ea, 0xbafa551f, 0x99cd842d, 0xa4e74086, 0x97991516, 0x97c435de, 0x70a3ee1a, 0x7ce9f98, 0x8f050824, 0xb6b505d4, 0x1bfb068a, 0xbe613ed3, 0x8ab5b257, 0x583d82b0
  .long 0x1e93d4, 0x33ab7f, 0xffd39d8c, 0xffdd85cb, 0xffccf388, 0xffd27f03, 0xffcbd997, 0xffcbef22, 0x3843e3, 0x3e656, 0xffc790a3, 0xffdb63ac, 0xdfa04, 0xffdf38d3, 0xffc56982, 0x2c13ba
  .long 0x1f736099, 0xd7edd9c7, 0xce97f460, 0xe7bbb31d, 0x1271c44c, 0x1b4ef186, 0xe6e84243, 0x4d22c81, 0x57386b6c, 0xf8330cd3, 0xad29ff25, 0x784dc882, 0xc568188, 0x341091bc, 0x98c5702a, 0x5327171f
  .long 0xfb5c2, 0xffebfbef, 0xffe75227, 0xfff3e0e2, 0x93694, 0xda40f, 0xfff37744, 0x2687c, 0x2b914f, 0xfffc1a80, 0xffd69f5a, 0x3c17db, 0x629b6, 0x1a01c7, 0xffcc6f9f, 0x298927
  .long 0x6e3bf421, 0x829b01bb, 0xa6201aba, 0x4ac5dae1, 0xc6d7e86c, 0xe40dc7aa, 0x3ec6e73c, 0x895b75cb, 0x2f2bb08e, 0x3e655cda, 0x906c63f8, 0x90af7abd, 0x1ada3457, 0xbe28b8b2, 0xbdd9ccf8, 0x18731294
  .long 0x371033, 0xffc15d2d, 0xffd31b49, 0x255995, 0xffe37319, 0xfff20a62, 0x1f5b9b, 0xffc4bc8f, 0x178ff3, 0x1f2ae2, 0xffc84424, 0xffc865a7, 0xd69bf, 0xffdf1c97, 0xffdef52b, 0xc367b
  .long 0x45cf3f44, 0x50b40c62, 0x23f9cc2b, 0xc6caf931, 0x83d9e371, 0x1b841ed1, 0x3b66190f, 0xe696fff3, 0x70d95b75, 0x3a4f1f53, 0x1a82806b, 0x414a781b, 0x98adc841, 0xe4a92c82, 0xbf73bb7, 0x18f58b31
  .long 0x22dee6, 0x284ff0, 0x11f867, 0xffe36ca3, 0xffc1fc76, 0xdbe9f, 0x1daba0, 0xfff34ead, 0x385e93, 0x1d2046, 0xd3df0, 0x209d13, 0xffcc63ce, 0xfff25801, 0x5fa1f, 0xc77a7
  .long 0xc26dd7f1, 0x92177aba, 0xfc0ff605, 0x401524d, 0xd6100a56, 0x7d6ca82f, 0x8a31473d, 0x82f0dd31, 0x859e0877, 0x83c1ef74, 0x59e6fb0b, 0xe5e43742, 0xf65f61ec, 0x211404bf, 0x19c7359a, 0x5de47c63
  .long 0xffe13e9e, 0xffc9197a, 0xfffe0879, 0x20029, 0xffeb0d43, 0x3ea6a7, 0xffc5275d, 0xffc18810, 0xffc2de50, 0xffc1f07f, 0x2ce841, 0xfff2f55f, 0xfffb30e5, 0x1085e0, 0xce062, 0x2ee682
  .long 0xde618ca6, 0x56249278, 0x226cd2f0, 0x9f4abb70, 0xfc72d6bd, 0xa06b89a2, 0xfabb72e7, 0x72661aa2, 0x5c94ae72, 0xf025bf90, 0xf78b5ee9, 0xd3b93ca8, 0x86b5a25b, 0xf4f7d80c, 0x5997e747, 0x92c01ae1
  .long 0xffef34fa, 0x2b0785, 0x11321c, 0xffcfb174, 0xfffe39dd, 0xffd041b7, 0xfffd5e62, 0x3924c1, 0x2e3ec5, 0xfff814db, 0xfffbc6be, 0xffe9e227, 0xffc369fa, 0xfffa7d4d, 0x2cc0c1, 0xffc96db5
  .p2align 6, 0
Ldsa_avx512_c53:
  .long 0x0, 0x2, 0x10, 0x12, 0x1, 0x3, 0x11, 0x13, 0x8, 0xa, 0x18, 0x1a, 0x9, 0xb, 0x19, 0x1b
  .p2align 6, 0
Ldsa_avx512_c54:
  .long 0x4, 0x6, 0x14, 0x16, 0x5, 0x7, 0x15, 0x17, 0xc, 0xe, 0x1c, 0x1e, 0xd, 0xf, 0x1d, 0x1f
  .p2align 6, 0
Ldsa_avx512_c55:
  .long 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081, 0x406fe081
  .p2align 6, 0
Ldsa_avx512_backward:
  .long 0x61cb9e24, 0x30d996, 0x6017a128, 0x2fffce, 0x58172118, 0x2c008e, 0x61cc1e44, 0x30d9d6, 0x8d187503, 0xffc69a97, 0x8cf87102, 0xffc68a99, 0x6d1f44f6, 0x3681ff, 0x0, 0x0
  .long 0xd88ab2fc, 0x22bfafa, 0xcab5b7d9, 0x47ea4802, 0x576edb08, 0x4418d3ad, 0x44538057, 0xe11c1944, 0x9c768e6b, 0xe0306a5a, 0x3ab8479c, 0xa03d0e0, 0xa25c39ca, 0x24d8b9e5, 0x74a62ea2, 0xf5583e25
  .long 0xffec4a48, 0x115b8, 0xffe56185, 0x23ec27, 0x2bac80, 0x2203e7, 0x222136, 0xfff091e9, 0xffce47b8, 0xfff01c2f, 0x1d54cd, 0x500a8, 0xffd139d1, 0x1267c2, 0x3a4483, 0xfffaad74
  .long 0x91d7069e, 0xf6388e37, 0xe06b792, 0x54e27ff6, 0x4d7cfea, 0xc19f7a5b, 0x13f4b305, 0xae0876c2, 0xe0056b9b, 0x86c8b12, 0xb9594ae0, 0x54cac808, 0x93499940, 0x6bfa35b5, 0x69ed9c93, 0xd690646c
  .long 0xffc8f948, 0xfffb1d80, 0x7019b, 0x2a66a4, 0x26b4d, 0xffe0d789, 0x9f7db, 0xffd70e7a, 0xfff006b5, 0x43538, 0xffdcb57a, 0x2a5acb, 0xffc9b263, 0x35ef9c, 0x34e991, 0xffeb4d60
  .long 0x82839fe, 0xc0634551, 0x98ece808, 0xed0669c0, 0xa0e8c8f0, 0x47cd80d1, 0xa69fb8a1, 0xa3423948, 0xdf0671de, 0x7e004315, 0x2578a7df, 0xb4cf9e7e, 0x6bb702e9, 0xca71c4dc, 0x88d1f56c, 0x28406bca
  .long 0x41318, 0xffe03996, 0xffcc8356, 0xfff68594, 0xffd08047, 0x23ddc7, 0xffd35b08, 0xffd1acb4, 0xffef8758, 0x3ef062, 0x12b7a5, 0xffda7135, 0x35ce0b, 0xffe53f94, 0xffc477e0, 0x141b2e
  .long 0x59871312, 0x87a15d48, 0x4827a75a, 0x44e04588, 0x43e45e90, 0x16f073ef, 0x27b64d44, 0x490aa417, 0xbe219aea, 0xeff7e81a, 0x7fc6f6be, 0xc9620af0, 0xfffea5a9, 0xe96621b6, 0x95a0ad00, 0x4eca1be9
  .long 0x2cb859, 0xffc3dfba, 0x240acf, 0x226787, 0x21e9b3, 0xb755c, 0x13d630, 0x247c31, 0xffdf1909, 0xfff7fdf5, 0x3fd383, 0xffe4b7d9, 0xffffff53, 0xfff4b5e4, 0xffcadda2, 0x275b35
  .long 0x622bb228, 0xf727f60f, 0x9c766c62, 0x61aae9f7, 0x62c76714, 0x3b00b3b7, 0x6348a563, 0xc347063b, 0xd3d6ca0b, 0x1325873c, 0xf8cf15d4, 0x6a8fa113, 0xdd0bab31, 0x8214801c, 0xcaf5cbdd, 0x7f460282
  .long 0x310994, 0xfffb9516, 0xffce47a7, 0x30c940, 0x31575b, 0x1d78fa, 0x3197ea, 0xffe1ab1a, 0xffe9f0ea, 0x9905f, 0xfffc6871, 0x353a7f, 0xffee8a34, 0xffc119fd, 0xffe58187, 0x3f9319
  .long 0x94baad8, 0x9ead0e06, 0x65db5409, 0x5a7d4e9f, 0x6d0c8e49, 0x37be6329, 0xb4c75a6d, 0xdce7c638, 0x4b70d39e, 0x851e0a78, 0xfad1044b, 0xf1419e85, 0xa35aa763, 0xf197c40e, 0x114717a3, 0xd15250f2
  .long 0x4a4ac, 0xffcf62b1, 0x32e0ef, 0x2d3358, 0x3678a6, 0x1bd83a, 0xffda6d14, 0xffee7846, 0x25aefc, 0xffc29e61, 0xfffd6928, 0xfff8a2a7, 0xffd1b8e8, 0xfff8cdaf, 0x8a163, 0xffe8aefe
  .long 0xc9fc1f74, 0xf61e8db7, 0x80fb2fca, 0x748f7cf6, 0xe06ef9fe, 0x727cbe4b, 0x21e490e0, 0xc4cff072, 0xae6072c0, 0x71c4c24d, 0x5b2592ae, 0xc20bd772, 0x8061735c, 0x75266ab0, 0xaa1f5280, 0xb35b6f75
  .long 0xffe504d0, 0xfffb1083, 0xffc08d78, 0x3a392d, 0xfff03b6f, 0x393010, 0x10ee0c, 0xffe26f5e, 0xffd73a6d, 0x38d429, 0x2d8765, 0xffe10daa, 0xffc040ad, 0x3a8491, 0xffd51a65, 0xffd9b74c
  .long 0xbb306ca5, 0x195ce707, 0x85f2fbb, 0x8a54b819, 0xc6bd83d3, 0xcf705877, 0x5f5a15c7, 0x5081c1cf, 0xed95d199, 0x812eb2aa, 0x6272c9ee, 0xd8f8cc81, 0x5d2c5e5d, 0xe5781039, 0x8035765d, 0xa220a6e5
  .long 0xffdda0d0, 0xcab48, 0x42e8c, 0xffc53911, 0xffe365ea, 0xffe7be3e, 0x2fa120, 0x2836d1, 0xfff6cd36, 0xffc0a733, 0x312d17, 0xffec8147, 0x2e8a8a, 0xfff2bf59, 0xffc02ab4, 0xffd11c0f
  .long 0x2d557703, 0xc73aef2d, 0xc73aef2d, 0xc73aef2d, 0x304e1b26, 0xc75efc30, 0xc75efc30, 0xc75efc30, 0x53c0b586, 0x99ca1d54, 0x99ca1d54, 0x99ca1d54, 0x3388d7cf, 0xa6e20534, 0xa6e20534, 0xa6e20534
  .long 0x16a511, 0xffe3a490, 0xffe3a490, 0xffe3a490, 0x182104, 0xffe3b692, 0xffe3b692, 0xffe3b692, 0x29d5e3, 0xffccf1d5, 0xffccf1d5, 0xffccf1d5, 0x19bdfb, 0xffd37c26, 0xffd37c26, 0xffd37c26
  .long 0x528971b7, 0x89c59853, 0x89c59853, 0x89c59853, 0x99efc4bd, 0x9e7b5b9a, 0x9e7b5b9a, 0x9e7b5b9a, 0x75e2d9cb, 0xeefd4f76, 0xeefd4f76, 0xeefd4f76, 0xa7e7327d, 0x588163a8, 0x588163a8, 0x588163a8
  .long 0x293a68, 0xffc4f193, 0xffc4f193, 0xffc4f193, 0xffcd04a4, 0xffcf49de, 0xffcf49de, 0xffcf49de, 0x3ae2b1, 0xfff780c8, 0xfff780c8, 0xfff780c8, 0xffd3fe9c, 0x2c35a2, 0x2c35a2, 0x2c35a2
  .long 0x8b8efca8, 0x78a9f38c, 0x78a9f38c, 0x78a9f38c, 0x1741642b, 0x3b223617, 0x3b223617, 0x3b223617, 0x5c30e380, 0x3473145c, 0x3473145c, 0x3473145c, 0x3e94dcba, 0x8d3d643f, 0x8d3d643f, 0x8d3d643f
  .long 0xffc5d60c, 0x3c45e5, 0x3c45e5, 0x3c45e5, 0xb9dca, 0x1d89b7, 0x1d89b7, 0x1d89b7, 0x2e0cec, 0x1a32fc, 0x1a32fc, 0x1a32fc, 0x1f429c, 0xffc6ad0a, 0xffc6ad0a, 0xffc6ad0a
  .long 0x5974be7d, 0x6d30cf59, 0x6d30cf59, 0x6d30cf59, 0xd63236e1, 0xca41aad6, 0xca41aad6, 0xca41aad6, 0x1d94e8ff, 0x18f93e1e, 0x18f93e1e, 0x18f93e1e, 0x3d33e880, 0x97adb23d, 0x97adb23d, 0x97adb23d
  .long 0x2caf31, 0x368ac2, 0x368ac2, 0x368ac2, 0xffeb1e55, 0xffe5278d, 0xffe5278d, 0xffe5278d, 0xec6c2, 0xc7980, 0xc7980, 0xc7980, 0x1e924e, 0xffcbe3e3, 0xffcbe3e3, 0xffcbe3e3
  .long 0x5d107964, 0xbe23655d, 0xbe23655d, 0xbe23655d, 0x4d092db1, 0x7ac50a4d, 0x7ac50a4d, 0x7ac50a4d, 0x9bb840d9, 0x9cf7569c, 0x9cf7569c, 0x9cf7569c, 0xff93dcf8, 0xc0b60400, 0xc0b60400, 0xc0b60400
  .long 0x2e7c9b, 0xffdf19ee, 0xffdf19ee, 0xffdf19ee, 0x267af6, 0x3d532d, 0x3d532d, 0x3d532d, 0xffcde8a9, 0xffce880c, 0xffce880c, 0xffce880c, 0xffffc9fc, 0xffe062eb, 0xffe062eb, 0xffe062eb
  .long 0x41579964, 0x6b1c5e41, 0x6b1c5e41, 0x6b1c5e41, 0x7c5cfa46, 0xe3a10e7c, 0xe3a10e7c, 0xe3a10e7c, 0x9592cf89, 0xde894a96, 0xde894a96, 0xde894a96, 0x8575f272, 0xf3f5b585, 0xf3f5b585, 0xf3f5b585
  .long 0x20a3a2, 0x3580cc, 0x3580cc, 0x3580cc, 0x3e1ef2, 0xfff1d413, 0xfff1d413, 0xfff1d413, 0xffcad6b5, 0xffef48d4, 0xffef48d4, 0xffef48d4, 0xffc2ca4a, 0xfff9fc5c, 0xfff9fc5c, 0xfff9fc5c
  .long 0xae8864bc, 0xdc919eaf, 0xdc919eaf, 0xdc919eaf, 0x2c6dbb16, 0xbfceb02c, 0xbfceb02c, 0xbfceb02c, 0xd44d83b8, 0x8ed3c7d4, 0x8ed3c7d4, 0x8ed3c7d4, 0x332c2aa, 0x5f070503, 0x5f070503, 0x5f070503
  .long 0xffd74e61, 0xffee4d3d, 0xffee4d3d, 0xffee4d3d, 0x163150, 0xffdfef5e, 0xffdfef5e, 0xffdfef5e, 0xffea2c38, 0xffc77809, 0xffc77809, 0xffc77809, 0x198fb, 0x2f77a2, 0x2f77a2, 0x2f77a2
  .long 0xc4942781, 0x6d8e7ec5, 0x6d8e7ec5, 0x6d8e7ec5, 0x1ffd1305, 0x9ec57620, 0x9ec57620, 0x9ec57620, 0xcca1fee6, 0xac4894cd, 0xac4894cd, 0xac4894cd, 0x66ad5688, 0x91f62a67, 0x91f62a67, 0x91f62a67
  .long 0xffe25181, 0x36b98e, 0x36b98e, 0x36b98e, 0xffa8a, 0xffcf6ee2, 0xffcf6ee2, 0xffcf6ee2, 0xffe6576b, 0xffd62ec1, 0xffd62ec1, 0xffd62ec1, 0x3349d6, 0xffc908d6, 0xffc908d6, 0xffc908d6
  .long 0xc4f77253, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0x857d5e, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201
  .long 0xffe2831a, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0x42ae, 0xffd50969, 0xffd50969, 0xffd50969, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969
  .long 0x220097e2, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x34ca522b, 0x13a17035, 0x13a17035, 0x13a17035, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035
  .long 0x10fc0c, 0x36b44a, 0x36b44a, 0x36b44a, 0x1a5e90, 0x9ce44, 0x9ce44, 0x9ce44, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44
  .long 0x98641fd7, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xf72ac0c2, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7
  .long 0xffcc3f03, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xfffb967b, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21
  .long 0xe775e7ab, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xd640b481, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6
  .long 0xfff3be05, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffeb2592, 0x3140e4, 0x3140e4, 0x3140e4, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4
  .long 0x7b406924, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x67aff92f, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968
  .long 0x3d90cd, 0x146280, 0x146280, 0x146280, 0x33cb07, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0x146280, 0x146280, 0x146280, 0x146280, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12
  .long 0xa022334d, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0x9010c912, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90
  .long 0xffd01d15, 0x69fcd, 0x69fcd, 0x69fcd, 0xffc81662, 0x35c75a, 0x35c75a, 0x35c75a, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a
  .long 0x8792758e, 0x3327b788, 0x3327b788, 0x3327b788, 0xa420fcf7, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4
  .long 0xffc3d848, 0x198d77, 0x198d77, 0x198d77, 0xffd21bfa, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0x198d77, 0x198d77, 0x198d77, 0x198d77, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e
  .long 0x6fe0b74e, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x57acbe80, 0x66f49658, 0x66f49658, 0x66f49658, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658
  .long 0x37e260, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x2bcb6a, 0x336d6d, 0x336d6d, 0x336d6d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d
  .long 0x26ae213b, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527
  .long 0x13523b, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239
  .long 0x48a0f3ac, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49
  .long 0x244766, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e
  .long 0x9581ff5, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09
  .long 0x4aae5, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7
  .long 0x74a0b344, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75
  .long 0x3a41c6, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d
  .long 0x7f3fe6fb, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f
  .long 0x3f900c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c
  .long 0xad0af964, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad
  .long 0xffd68fdb, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250
  .long 0x2ab81bb1, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b
  .long 0x1556b7, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b
  .long 0x2ac835b8, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b
  .long 0x155ec2, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53
  .long 0x23f1c028, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24
  .long 0x11f462, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996
  .long 0x281ac461, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128
  .long 0x14085f, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce
  .long 0x1817c3c1, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118
  .long 0xc08df, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e
  .long 0x43f8c1a8, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44
  .long 0x21f3e2, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6
  .long 0x30fd9f0, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503
  .long 0x1878b, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x24fb1e8, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102
  .long 0x1278f, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0xf6ff35df, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6
  .long 0x7b60bc, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x801c06, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200
  .long 0x3ffe, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx512_c56:
  .long 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff
  .p2align 6, 0
Ldsa_avx512_c57:
  .long 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000
  .p2align 6, 0
Ldsa_avx512_c58:
  .long 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff
  .p2align 6, 0
Ldsa_avx512_c59:
  .short 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400
  .p2align 6, 0
Ldsa_avx512_c60:
  .long 0xc, 0x0, 0xc, 0x0, 0xc, 0x0, 0xc, 0x0, 0xc, 0x0, 0xc, 0x0, 0xc, 0x0, 0xc, 0x0
  .p2align 6, 0
Ldsa_avx512_c61:
  .byte 0x1, 0x2, 0x3, 0x4, 0x5, 0x9, 0xa, 0xb, 0xc, 0xd, 0x11, 0x12, 0x13, 0x14, 0x15, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x21, 0x22, 0x23, 0x24, 0x25, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x31, 0x32, 0x33, 0x34, 0x35, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512_c62:
  .quad 0xffffffffff
  .p2align 6, 0
Ldsa_avx512_c63:
  .short 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000
  .p2align 6, 0
Ldsa_avx512_c64:
  .long 0x6, 0x0, 0x6, 0x0, 0x6, 0x0, 0x6, 0x0, 0x6, 0x0, 0x6, 0x0, 0x6, 0x0, 0x6, 0x0
  .p2align 6, 0
Ldsa_avx512_c65:
  .quad 0x6, 0x2, 0x6, 0x2, 0x6, 0x2, 0x6, 0x2
  .p2align 6, 0
Ldsa_avx512_c66:
  .byte 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512_c67:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512_c68:
  .quad 0xfffffffffffff
  .p2align 6, 0
Ldsa_avx512_c69:
  .long 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100
  .p2align 6, 0
Ldsa_avx512_c70:
  .long 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff
  .p2align 6, 0
Ldsa_avx512_c71:
  .short 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021
  .p2align 6, 0
Ldsa_avx512_c72:
  .short 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00
  .p2align 6, 0
Ldsa_avx512_c73:
  .short 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00
  .p2align 6, 0
Ldsa_avx512_c74:
  .long 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff
  .p2align 6, 0
Ldsa_avx512_c75:
  .long 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000
  .p2align 6, 0
Ldsa_avx512_c76:
  .byte 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf, 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf, 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf, 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf
  .p2align 6, 0
Ldsa_avx512_c77:
  .byte 0x0, 0x1, 0x10, 0x11, 0x20, 0x21, 0x30, 0x31, 0x2, 0x3, 0x12, 0x13, 0x22, 0x23, 0x32, 0x33, 0x4, 0x5, 0x14, 0x15, 0x24, 0x25, 0x34, 0x35, 0x6, 0x7, 0x16, 0x17, 0x26, 0x27, 0x36, 0x37, 0x8, 0x9, 0x18, 0x19, 0x28, 0x29, 0x38, 0x39, 0xa, 0xb, 0x1a, 0x1b, 0x2a, 0x2b, 0x3a, 0x3b, 0xc, 0xd, 0x1c, 0x1d, 0x2c, 0x2d, 0x3c, 0x3d, 0xe, 0xf, 0x1e, 0x1f, 0x2e, 0x2f, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c78:
  .byte 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f
  .p2align 6, 0
Ldsa_avx512_c79:
  .byte 0x0, 0x0, 0x0, 0x0, 0x2, 0x2, 0x2, 0x2, 0x4, 0x4, 0x4, 0x4, 0x6, 0x6, 0x6, 0x6, 0x0, 0x0, 0x0, 0x0, 0x2, 0x2, 0x2, 0x2, 0x4, 0x4, 0x4, 0x4, 0x6, 0x6, 0x6, 0x6, 0x1, 0x1, 0x1, 0x1, 0x3, 0x3, 0x3, 0x3, 0x5, 0x5, 0x5, 0x5, 0x7, 0x7, 0x7, 0x7, 0x1, 0x1, 0x1, 0x1, 0x3, 0x3, 0x3, 0x3, 0x5, 0x5, 0x5, 0x5, 0x7, 0x7, 0x7, 0x7
  .p2align 6, 0
Ldsa_avx512_c80:
  .byte 0x1, 0x2, 0x4, 0x8, 0x1, 0x2, 0x4, 0x8, 0x1, 0x2, 0x4, 0x8, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x10, 0x20, 0x40, 0x80, 0x10, 0x20, 0x40, 0x80, 0x10, 0x20, 0x40, 0x80, 0x1, 0x2, 0x4, 0x8, 0x1, 0x2, 0x4, 0x8, 0x1, 0x2, 0x4, 0x8, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x10, 0x20, 0x40, 0x80, 0x10, 0x20, 0x40, 0x80, 0x10, 0x20, 0x40, 0x80
  .p2align 6, 0
Ldsa_avx512_c81:
  .long 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00
  .p2align 6, 0
Ldsa_avx512_c82:
  .short 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d
  .p2align 6, 0
Ldsa_avx512_c83:
  .short 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0
  .p2align 6, 0
Ldsa_avx512_c84:
  .short 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0
  .p2align 6, 0
Ldsa_avx512_c85:
  .long 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0
  .p2align 6, 0
Ldsa_avx512_c86:
  .long 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000
  .p2align 6, 0
Ldsa_avx512_c87:
  .byte 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b
  .p2align 6, 0
Ldsa_avx512_c88:
  .byte 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40
  .p2align 6, 0
Ldsa_avx512_c89:
  .byte 0x0, 0x1, 0x2, 0x10, 0x11, 0x12, 0x20, 0x21, 0x22, 0x30, 0x31, 0x32, 0x4, 0x5, 0x6, 0x14, 0x15, 0x16, 0x24, 0x25, 0x26, 0x34, 0x35, 0x36, 0x8, 0x9, 0xa, 0x18, 0x19, 0x1a, 0x28, 0x29, 0x2a, 0x38, 0x39, 0x3a, 0xc, 0xd, 0xe, 0x1c, 0x1d, 0x1e, 0x2c, 0x2d, 0x2e, 0x3c, 0x3d, 0x3e, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512_c90:
  .byte 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57
  .p2align 6, 0
Ldsa_avx512_c91:
  .byte 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c
  .p2align 6, 0
Ldsa_avx512_c92:
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c93:
  .long 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763, 0x2e763
  .p2align 6, 0
Ldsa_avx512_c94:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c95:
  .byte 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x0, 0x0, 0x0, 0x4, 0x5, 0x6, 0x7, 0x8, 0x0, 0x0, 0x0, 0x9, 0xa, 0xb, 0xc, 0xd, 0x0, 0x0, 0x0, 0xd, 0xe, 0xf, 0x10, 0x11, 0x0, 0x0, 0x0, 0x12, 0x13, 0x14, 0x15, 0x16, 0x0, 0x0, 0x0, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x0, 0x0, 0x0, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x0, 0x0, 0x0, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512_c96:
  .quad 0x3e3e3e3e3e3e3e3e
  .p2align 6, 0
Ldsa_avx512_c97:
  .quad 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000
  .p2align 6, 0
Ldsa_avx512_c98:
  .long 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0
  .p2align 6, 0
Ldsa_avx512_c99:
  .long 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63, 0xffd8c000, 0x3ff63
  .p2align 6, 0
Ldsa_avx512_c100:
  .long 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f
  .p2align 6, 0
Ldsa_avx512_c101:
  .quad 0xe, 0xa, 0xe, 0xa, 0xe, 0xa, 0xe, 0xa
  .p2align 6, 0
Ldsa_avx512_c102:
  .byte 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512_c103:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0x10, 0x11, 0x12, 0x13, 0x14, 0x19, 0x1a, 0x1b, 0x1c, 0x20, 0x21, 0x22, 0x23, 0x24, 0x29, 0x2a, 0x2b, 0x2c, 0x30, 0x31, 0x32, 0x33, 0x34, 0x39, 0x3a, 0x3b, 0x3c, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512_c104:
  .quad 0xfffffffff
  .p2align 6, 0
Ldsa_avx512_c105:
  .long 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400, 0x17400
  .p2align 6, 0
Ldsa_avx512_c106:
  .byte 0x0, 0x80, 0x80, 0x80, 0x0, 0x1, 0x80, 0x80, 0x1, 0x2, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80, 0x3, 0x4, 0x80, 0x80, 0x4, 0x5, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x6, 0x7, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0x9, 0xa, 0x80, 0x80, 0xa, 0xb, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512_c107:
  .long 0x3f, 0xfc0, 0x3f0, 0xfc, 0x3f, 0xfc0, 0x3f0, 0xfc, 0x3f, 0xfc0, 0x3f0, 0xfc, 0x3f, 0xfc0, 0x3f0, 0xfc
  .p2align 6, 0
Ldsa_avx512_c108:
  .long 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1
  .p2align 6, 0
Ldsa_avx512_c109:
  .long 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx512_c110:
  .long 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1, 0x2e7b1
  .p2align 6, 0
Ldsa_avx512_c111:
  .byte 0x4, 0x80, 0x80, 0x80, 0x4, 0x5, 0x80, 0x80, 0x5, 0x6, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x7, 0x80, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0x8, 0x9, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0xa, 0x80, 0x80, 0x80, 0xa, 0xb, 0x80, 0x80, 0xb, 0xc, 0x80, 0x80, 0xc, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xd, 0xe, 0x80, 0x80, 0xe, 0xf, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512_c112:
  .long 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77, 0x7fc77
  .p2align 6, 0
Ldsa_avx512_c113:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca
  .byte 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c114:
  .byte 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x0, 0x0, 0x0, 0x5, 0x6, 0x7, 0x8, 0x9, 0x0, 0x0, 0x0, 0xa, 0xb, 0xc, 0xd, 0xe, 0x0, 0x0, 0x0, 0xf, 0x10, 0x11, 0x12, 0x13, 0x0, 0x0, 0x0, 0x14, 0x15, 0x16, 0x17, 0x18, 0x0, 0x0, 0x0, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x0, 0x0, 0x0, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x0, 0x0, 0x0, 0x23, 0x24, 0x25, 0x26, 0x27, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx512_c115:
  .long 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77, 0xffe77000, 0xffe77
  .p2align 6, 0
Ldsa_avx512_c116:
  .long 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5
  .p2align 6, 0
Ldsa_avx512_c117:
  .byte 0x0, 0x80, 0x80, 0x80, 0x0, 0x80, 0x80, 0x80, 0x1, 0x80, 0x80, 0x80, 0x1, 0x80, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80, 0x4, 0x80, 0x80, 0x80, 0x4, 0x80, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x7, 0x80, 0x80, 0x80, 0x7, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512_c118:
  .long 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0
  .p2align 6, 0
Ldsa_avx512_c119:
  .long 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b
  .p2align 6, 0
Ldsa_avx512_c120:
  .long 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b, 0x7fd3b
  .p2align 6, 0
Ldsa_avx512_c121:
  .byte 0x8, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0xa, 0x80, 0x80, 0x80, 0xa, 0x80, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80, 0xc, 0x80, 0x80, 0x80, 0xc, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xe, 0x80, 0x80, 0x80, 0xe, 0x80, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx512_c122:
  .long 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f, 0x7fd0f
  .p2align 6, 0
Ldsa_avx512_c123:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .byte 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx512_c124:
  .long 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f, 0xfff0f000, 0xfff0f
  .p2align 6, 0
Ldsa_avx512_c125:
  .long 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79
  .p2align 6, 0
Ldsa_avx512_c126:
  .long 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87
  .p2align 6, 0
Ldsa_avx512_c127:
  .long 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87, 0x7fd87
FASTP_TEXT
