#include "fastp_asm.h"
/* Written by gen/main.py.
 * ML-DSA: the routines of c/machine_dsa.h. */

FASTP_TEXT fastpq_dsa_sample_avx2
/* (a, in, blocks, count): RejNTTPoly. Four registers at a time while all candidates are accepted, else eight candidates at a time. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_sample_avx2
  movabsq $36028792732385279, %r11
  vmovq %r11, %xmm11
  movabsq $-9221960248892194560, %r8
  vpbroadcastq %xmm11, %ymm1
  movabsq $-9220264776191965434, %r9
  movabsq $-9220829933758708476, %r10
  vmovq %r10, %xmm14
  vmovq %r8, %xmm8
  movabsq $35993612655255552, %r11
  vmovq %r11, %xmm4
  movabsq $-9219134461058479350, %r8
  vpinsrq $1, %r8, %xmm14, %xmm11
  vpbroadcastq %xmm4, %ymm2
  movabsq $-9221960248892194560, %r10
  vmovq %r10, %xmm7
  vpinsrq $1, %r9, %xmm8, %xmm4
  movabsq $-9220264776191965434, %r8
  vpinsrq $1, %r8, %xmm7, %xmm8
  vinserti128 $1, %xmm8, %ymm11, %ymm3
  movabsq $35993616950222849, %r9
  vinserti128 $1, %xmm4, %ymm4, %ymm0
  vmovq %r9, %xmm6
  vpbroadcastq %xmm6, %ymm4
  imulq $168, %rdx, %rax
  leaq Ldsa_avx2_gather(%rip), %rdx
  addq %rsi, %rax
  .p2align 4
Lfastpq_dsa_sample_avx2_group:
  movl $4, %r8d
  cmpq $224, %rcx
  ja Lfastpq_dsa_sample_avx2_eight
  leaq 96(%rsi), %r9
  cmpq %rax, %r9
  ja Lfastpq_dsa_sample_avx2_eight
  vmovdqu (%rsi), %xmm10
  vmovdqu 20(%rsi), %ymm5
  vinserti128 $1, 12(%rsi), %ymm10, %ymm8
  vmovdqu 44(%rsi), %ymm15
  vpxor %ymm7, %ymm7, %ymm7
  vpshufb %ymm3, %ymm15, %ymm13
  vpshufb %ymm0, %ymm8, %ymm8
  vpand %ymm1, %ymm8, %ymm9
  vmovdqu 68(%rsi), %ymm6
  vpshufb %ymm3, %ymm5, %ymm5
  vpand %ymm1, %ymm5, %ymm14
  vpcmpgtd %ymm2, %ymm14, %ymm8
  vpcmpgtd %ymm2, %ymm9, %ymm10
  vpshufb %ymm3, %ymm6, %ymm11
  vpor %ymm10, %ymm7, %ymm7
  vpor %ymm8, %ymm7, %ymm5
  vpand %ymm1, %ymm13, %ymm15
  vpcmpgtd %ymm2, %ymm15, %ymm12
  vpor %ymm12, %ymm5, %ymm8
  vmovdqu %ymm9, (%rdi,%rcx,4)
  vpand %ymm1, %ymm11, %ymm10
  vpcmpgtd %ymm2, %ymm10, %ymm7
  vmovdqu %ymm14, 32(%rdi,%rcx,4)
  vmovdqu %ymm15, 64(%rdi,%rcx,4)
  vmovdqu %ymm10, 96(%rdi,%rcx,4)
  vpor %ymm7, %ymm8, %ymm7
  vptest %ymm7, %ymm7
  jne Lfastpq_dsa_sample_avx2_eight
  movq %r9, %rsi
  addq $32, %rcx
  jmp Lfastpq_dsa_sample_avx2_group
Lfastpq_dsa_sample_avx2_eight:
  cmpq $256, %rcx
  jae Lfastpq_dsa_sample_avx2_done
  cmpq %rax, %rsi
  jae Lfastpq_dsa_sample_avx2_done
  vmovdqu (%rsi), %xmm8
  vinserti128 $1, 12(%rsi), %ymm8, %ymm8
  vpshufb %ymm0, %ymm8, %ymm11
  addq $24, %rsi
  vpand %ymm1, %ymm11, %ymm12
  vpcmpgtd %ymm12, %ymm4, %ymm6
  vmovmskps %ymm6, %r11d
  popcntq %r11, %r9
  vpmovzxbd (%rdx,%r11,8), %ymm5
  vpermd %ymm12, %ymm5, %ymm9
  vmovdqu %ymm9, (%rdi,%rcx,4)
  addq %r9, %rcx
  decl %r8d
  jne Lfastpq_dsa_sample_avx2_eight
  jmp Lfastpq_dsa_sample_avx2_group
Lfastpq_dsa_sample_avx2_done:
  movl $256, %eax
  cmpq %rax, %rcx
  cmovbq %rcx, %rax
  retq
FASTP_END fastpq_dsa_sample_avx2

FASTP_TEXT fastpq_dsa_challenge_avx2
/* (offsets, in, length, tau): SampleInBall.
 * Byte n of two registers is the position of term n, which is drawn at step i = 256 - tau + n. A term at the position that is
 * drawn moves to position i. A rejected byte counts as i, where no term is yet, and is overwritten. Terms not yet drawn hold 255. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_challenge_avx2
  movl $256, %r8d
  leaq (%rsi,%rdx,1), %rdx
  leaq 8(%rsi), %r9
  vmovdqa Ldsa_avx2_c2(%rip), %ymm0
  subq %rcx, %r8
  vmovdqa Ldsa_avx2_c2(%rip), %ymm1
  xorl %eax, %eax
  vmovd %r8d, %xmm2
  vmovd %r8d, %xmm3
  vpbroadcastb %xmm2, %ymm2
  vpbroadcastb %xmm3, %ymm3
  vpaddb Ldsa_avx2_c0(%rip), %ymm2, %ymm2
  vpaddb Ldsa_avx2_c1(%rip), %ymm3, %ymm3
  .p2align 4
Lfastpq_dsa_challenge_avx2_next:
  cmpq %rdx, %r9
  jae Lfastpq_dsa_challenge_avx2_done
  vpbroadcastb (%r9), %ymm4
  vmovd %r8d, %xmm5
  movzbl (%r9), %ecx
  incq %r9
  vpbroadcastb %xmm5, %ymm5
  vpcmpeqb %ymm5, %ymm2, %ymm6
  vpcmpeqb %ymm5, %ymm3, %ymm7
  vpminub %ymm4, %ymm5, %ymm4
  cmpq %rcx, %r8
  sbbq $-1, %r8
  vpcmpeqb %ymm4, %ymm0, %ymm8
  vpblendvb %ymm6, %ymm4, %ymm0, %ymm0
  vpcmpeqb %ymm4, %ymm1, %ymm6
  vpblendvb %ymm7, %ymm4, %ymm1, %ymm1
  vpblendvb %ymm8, %ymm5, %ymm0, %ymm0
  vpblendvb %ymm6, %ymm5, %ymm1, %ymm1
  cmpq $256, %r8
  jne Lfastpq_dsa_challenge_avx2_next
  vpbroadcastw (%rsi), %ymm2
  vpbroadcastw 2(%rsi), %ymm3
  vextracti128 $1, %ymm0, %xmm4
  vpbroadcastw 4(%rsi), %ymm5
  vmovdqa Ldsa_avx2_c4(%rip), %ymm6
  vpmovzxbw %xmm0, %ymm0
  vmovdqa Ldsa_avx2_c4(%rip), %ymm7
  vmovdqa Ldsa_avx2_c4(%rip), %ymm8
  vpmovzxbw %xmm1, %ymm9
  vpmovzxbw %xmm4, %ymm4
  vpand Ldsa_avx2_c3(%rip), %ymm2, %ymm2
  vpand Ldsa_avx2_c3(%rip), %ymm3, %ymm3
  vpand Ldsa_avx2_c3(%rip), %ymm5, %ymm5
  vpcmpeqw Ldsa_avx2_c3(%rip), %ymm2, %ymm2
  vpcmpeqw Ldsa_avx2_c3(%rip), %ymm3, %ymm3
  vpcmpeqw Ldsa_avx2_c3(%rip), %ymm5, %ymm5
  vpsllw $8, %ymm2, %ymm2
  vextracti128 $1, %ymm1, %xmm1
  vpsllw $8, %ymm3, %ymm3
  vpaddw %ymm2, %ymm0, %ymm0
  vpbroadcastw 6(%rsi), %ymm2
  vpsllw $8, %ymm5, %ymm5
  vpaddw %ymm3, %ymm4, %ymm3
  vpsubw %ymm0, %ymm6, %ymm0
  vpmovzxbw %xmm1, %ymm1
  vpaddw %ymm5, %ymm9, %ymm4
  vpsubw %ymm3, %ymm7, %ymm3
  vmovdqu %ymm0, (%rdi)
  vmovdqa Ldsa_avx2_c4(%rip), %ymm0
  vpsubw %ymm4, %ymm8, %ymm4
  vmovdqu %ymm3, 32(%rdi)
  movl $1, %eax
  vmovdqu %ymm4, 64(%rdi)
  vpand Ldsa_avx2_c3(%rip), %ymm2, %ymm2
  vpcmpeqw Ldsa_avx2_c3(%rip), %ymm2, %ymm2
  vpsllw $8, %ymm2, %ymm2
  vpaddw %ymm2, %ymm1, %ymm1
  vpsubw %ymm1, %ymm0, %ymm0
  vmovdqu %ymm0, 96(%rdi)
Lfastpq_dsa_challenge_avx2_done:
  retq
FASTP_END fastpq_dsa_challenge_avx2

FASTP_TEXT fastpq_dsa_eta2_avx2
/* (s, in, count): RejBoundedPoly on 136 bytes. Stores start at index count; returns the new count, clamped to 256. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_eta2_avx2
  movabsq $1085102592571150095, %rax
  vmovq %rax, %xmm0
  vpbroadcastq %xmm0, %ymm0
  leaq Ldsa_avx2_gather(%rip), %rax
  leaq 136(%rsi), %rcx
  vmovdqa Ldsa_avx2_c5(%rip), %xmm1
  .p2align 4
Lfastpq_dsa_eta2_avx2_next:
  vpmovzxbw (%rsi), %xmm4
  addq $8, %rsi
  vpsllw $4, %xmm4, %xmm14
  vpor %xmm14, %xmm4, %xmm4
  vpand %xmm0, %xmm4, %xmm7
  vpcmpgtb %xmm7, %xmm0, %xmm3
  vpshufb %xmm7, %xmm1, %xmm7
  vpmovmskb %xmm3, %r9d
  movzbl %r9b, %r8d
  shrl $8, %r9d
  vmovq (%rax,%r8,8), %xmm12
  vmovq (%rax,%r9,8), %xmm14
  popcntq %r8, %r8
  vpshufb %xmm12, %xmm7, %xmm4
  vpsrldq $8, %xmm7, %xmm11
  vpshufb %xmm14, %xmm11, %xmm2
  popcntq %r9, %r10
  vmovq %xmm4, (%rdi,%rdx,1)
  addq %r8, %rdx
  vmovq %xmm2, (%rdi,%rdx,1)
  addq %r10, %rdx
  cmpq $256, %rdx
  jae Lfastpq_dsa_eta2_avx2_done
  cmpq %rcx, %rsi
  jb Lfastpq_dsa_eta2_avx2_next
Lfastpq_dsa_eta2_avx2_done:
  movl $256, %eax
  cmpq %rax, %rdx
  cmovbq %rdx, %rax
  retq
FASTP_END fastpq_dsa_eta2_avx2

FASTP_TEXT fastpq_dsa_pack_eta2_avx2
/* (out, s): BitPack(s, 2, 2). */
  .p2align 6
FASTP_LOCAL fastpq_dsa_pack_eta2_avx2
  vmovdqa Ldsa_avx2_c6(%rip), %ymm0
  vmovdqa Ldsa_avx2_c10(%rip), %ymm1
  vpsubb 96(%rsi), %ymm0, %ymm3
  vpsubb 64(%rsi), %ymm0, %ymm5
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm5, %ymm4
  vpsubb 192(%rsi), %ymm0, %ymm15
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm15, %ymm10
  vpsubb 224(%rsi), %ymm0, %ymm6
  vpsubb 32(%rsi), %ymm0, %ymm13
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm13, %ymm2
  vpsubb 160(%rsi), %ymm0, %ymm12
  vpsubb (%rsi), %ymm0, %ymm8
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm3, %ymm7
  vpsubb 128(%rsi), %ymm0, %ymm13
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm2, %ymm14
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm8, %ymm11
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm11, %ymm8
  vpackusdw %ymm14, %ymm8, %ymm15
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm13, %ymm11
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm4, %ymm3
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm15, %ymm14
  vpermd %ymm14, %ymm1, %ymm14
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm12, %ymm12
  vpmaddubsw Ldsa_avx2_c7(%rip), %ymm6, %ymm9
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm9, %ymm2
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm11, %ymm13
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm7, %ymm8
  vpackusdw %ymm8, %ymm3, %ymm15
  vpshufb Ldsa_avx2_c11(%rip), %ymm14, %ymm5
  vmovdqu %xmm5, (%rdi)
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm15, %ymm9
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm10, %ymm10
  vpackusdw %ymm2, %ymm10, %ymm4
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm4, %ymm3
  vpermd %ymm9, %ymm1, %ymm0
  vextracti128 $1, %ymm5, 12(%rdi)
  vpshufb Ldsa_avx2_c11(%rip), %ymm0, %ymm6
  vmovdqu %xmm6, 24(%rdi)
  vextracti128 $1, %ymm6, 36(%rdi)
  vpmaddwd Ldsa_avx2_c8(%rip), %ymm12, %ymm0
  vpackusdw %ymm0, %ymm13, %ymm13
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm13, %ymm2
  vpermd %ymm2, %ymm1, %ymm11
  vpshufb Ldsa_avx2_c11(%rip), %ymm11, %ymm12
  vmovdqu %xmm12, 48(%rdi)
  vpermd %ymm3, %ymm1, %ymm10
  vpshufb Ldsa_avx2_c11(%rip), %ymm10, %ymm10
  vextracti128 $1, %ymm10, %xmm4
  vextracti128 $1, %ymm12, 60(%rdi)
  vpextrd $2, %xmm4, 92(%rdi)
  vmovdqu %xmm10, 72(%rdi)
  vpextrq $0, %xmm4, 84(%rdi)
  retq
FASTP_END fastpq_dsa_pack_eta2_avx2

FASTP_TEXT fastpq_dsa_windows2_avx2
/* (out, packed): the window, 640 bytes, from BitPack(s, 2, 2); returns 1 if a field is above 4. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows2_avx2
  vmovdqa Ldsa_avx2_c15(%rip), %ymm0
  vpxor %ymm1, %ymm1, %ymm1
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_windows2_avx2_entries:
  vbroadcasti128 (%rsi), %ymm2
  vbroadcasti128 (%rsi), %ymm3
  vbroadcasti128 38(%rsi), %ymm4
  vbroadcasti128 44(%rsi), %ymm5
  vpshufb Ldsa_avx2_c12(%rip), %ymm2, %ymm2
  vpshufb Ldsa_avx2_c14(%rip), %ymm3, %ymm3
  vpshufb Ldsa_avx2_c16(%rip), %ymm4, %ymm4
  vpshufb Ldsa_avx2_c16(%rip), %ymm5, %ymm5
  vpmullw Ldsa_avx2_c13(%rip), %ymm2, %ymm2
  vpmullw Ldsa_avx2_c13(%rip), %ymm3, %ymm3
  vpmullw Ldsa_avx2_c13(%rip), %ymm4, %ymm4
  vpmullw Ldsa_avx2_c13(%rip), %ymm5, %ymm5
  vpsrlw $13, %ymm2, %ymm2
  vpsrlw $13, %ymm3, %ymm3
  vpsrlw $13, %ymm4, %ymm4
  vpackuswb %ymm3, %ymm2, %ymm2
  vpsrlw $13, %ymm5, %ymm3
  vpermq $216, %ymm2, %ymm2
  vpackuswb %ymm3, %ymm4, %ymm3
  vpermq $216, %ymm3, %ymm3
  vpsubb %ymm2, %ymm0, %ymm4
  vpsllw $4, %ymm2, %ymm5
  vpmaxub %ymm2, %ymm1, %ymm1
  vpsllw $4, %ymm4, %ymm6
  addq $12, %rsi
  vpsubb %ymm3, %ymm0, %ymm7
  vpsllw $4, %ymm3, %ymm8
  vpor %ymm6, %ymm3, %ymm6
  vpsllw $4, %ymm7, %ymm9
  vpor %ymm5, %ymm7, %ymm5
  vpor %ymm8, %ymm2, %ymm2
  vmovdqa %ymm6, 384(%rdi)
  vpor %ymm9, %ymm4, %ymm4
  vpmaxub %ymm3, %ymm1, %ymm1
  vmovdqa %ymm5, 128(%rdi)
  vmovdqa %ymm2, 256(%rdi)
  vmovdqa %ymm4, (%rdi)
  vmovdqa %ymm4, 512(%rdi)
  addq $32, %rdi
  decl %eax
  jne Lfastpq_dsa_windows2_avx2_entries
  vpcmpgtb Ldsa_avx2_c15(%rip), %ymm1, %ymm4
  vpmovmskb %ymm4, %eax
  negq %rax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_windows2_avx2

FASTP_TEXT fastpq_dsa_product2_avx2
/* Stores beta + 1 + c s or beta + 1 - c s at r11, from the addresses at r9, each plus r10. The vectors at r8 select the sign
 * and the order. Bytes hold the sums of the 3 rax + 3 terms. rdi, rsi and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_product2_avx2
  pushq %rbx
  .cfi_def_cfa %rsp, 16
  .cfi_offset %rbx, -16
  vmovq 8(%r9), %xmm9
  vmovq 16(%r9), %xmm4
  vmovq %xmm9, %rdx
  vmovq %xmm4, %rbx
  addq %r10, %rbx
  vmovq (%r9), %xmm11
  vmovq %xmm11, %rcx
  addq %r10, %rcx
  vmovdqu 32(%rcx), %ymm6
  vmovdqu 96(%rcx), %ymm11
  addq %r10, %rdx
  vmovdqu 64(%rcx), %ymm12
  vpaddb 32(%rdx), %ymm6, %ymm8
  addq $24, %r9
  vmovdqu (%rcx), %ymm14
  vpaddb (%rdx), %ymm14, %ymm13
  vpaddb 32(%rbx), %ymm8, %ymm1
  vpaddb 96(%rdx), %ymm11, %ymm7
  vpaddb 96(%rbx), %ymm7, %ymm3
  vpaddb 64(%rdx), %ymm12, %ymm12
  vpaddb 64(%rbx), %ymm12, %ymm2
  vpsrlw $4, %ymm3, %ymm7
  vpaddb (%rbx), %ymm13, %ymm0
  vpsrlw $4, %ymm0, %ymm4
  vpsrlw $4, %ymm1, %ymm5
  vpsrlw $4, %ymm2, %ymm6
  .p2align 4
Lfastpq_dsa_product2_avx2_terms:
  vmovq 8(%r9), %xmm12
  vmovq %xmm12, %rdx
  vmovq (%r9), %xmm12
  vmovq %xmm12, %rbx
  vmovq 16(%r9), %xmm8
  addq $24, %r9
  addq %r10, %rbx
  addq %r10, %rdx
  vmovdqu 32(%rbx), %ymm13
  vmovdqu 64(%rbx), %ymm14
  vmovdqu 96(%rbx), %ymm10
  vpaddb 96(%rdx), %ymm10, %ymm12
  vmovq %xmm8, %rcx
  addq %r10, %rcx
  vpaddb 96(%rcx), %ymm12, %ymm8
  vpaddb 64(%rdx), %ymm14, %ymm9
  vpsrlw $4, %ymm8, %ymm12
  vpaddb %ymm12, %ymm7, %ymm7
  vpaddb 32(%rdx), %ymm13, %ymm13
  vpaddb %ymm8, %ymm3, %ymm3
  vpaddb 64(%rcx), %ymm9, %ymm10
  vpaddb 32(%rcx), %ymm13, %ymm13
  vpsrlw $4, %ymm13, %ymm14
  vpsrlw $4, %ymm10, %ymm8
  vpaddb %ymm8, %ymm6, %ymm6
  vpaddb %ymm13, %ymm1, %ymm1
  vmovdqu (%rbx), %ymm13
  vpaddb %ymm14, %ymm5, %ymm5
  vpaddb (%rdx), %ymm13, %ymm8
  vpaddb (%rcx), %ymm8, %ymm8
  vpaddb %ymm8, %ymm0, %ymm0
  vpsrlw $4, %ymm8, %ymm11
  vpaddb %ymm10, %ymm2, %ymm2
  vpaddb %ymm11, %ymm4, %ymm4
  decl %eax
  jne Lfastpq_dsa_product2_avx2_terms
  vpsrlw $4, %ymm2, %ymm14
  vpand Ldsa_avx2_c17(%rip), %ymm14, %ymm12
  vpsrlw $4, %ymm3, %ymm14
  vpsrlw $4, %ymm0, %ymm9
  vpand Ldsa_avx2_c17(%rip), %ymm9, %ymm9
  vpsubb %ymm9, %ymm4, %ymm4
  vpsllw $4, %ymm4, %ymm11
  vpsubb %ymm12, %ymm6, %ymm13
  vpand Ldsa_avx2_c17(%rip), %ymm14, %ymm8
  vpsrlw $4, %ymm1, %ymm10
  vpand Ldsa_avx2_c18(%rip), %ymm11, %ymm9
  vpsllw $4, %ymm13, %ymm12
  vpsubb %ymm9, %ymm0, %ymm11
  vpsubb %ymm8, %ymm7, %ymm7
  vpxor (%r8), %ymm13, %ymm13
  vpxor (%r8), %ymm11, %ymm9
  vpaddb 32(%r8), %ymm9, %ymm6
  vpshufb 96(%r8), %ymm6, %ymm14
  vmovdqa %ymm14, (%r11)
  vpaddb 32(%r8), %ymm13, %ymm11
  vpand Ldsa_avx2_c18(%rip), %ymm12, %ymm8
  vpsubb %ymm8, %ymm2, %ymm2
  vpxor (%r8), %ymm7, %ymm0
  vpsllw $4, %ymm7, %ymm7
  vpand Ldsa_avx2_c17(%rip), %ymm10, %ymm10
  vpsubb %ymm10, %ymm5, %ymm9
  vpxor (%r8), %ymm2, %ymm10
  vpsllw $4, %ymm9, %ymm8
  vpxor (%r8), %ymm9, %ymm12
  vpaddb 32(%r8), %ymm12, %ymm13
  vpxor (%r8), %ymm4, %ymm4
  vpaddb 32(%r8), %ymm10, %ymm6
  vpshufb 96(%r8), %ymm11, %ymm11
  vpaddb 32(%r8), %ymm0, %ymm5
  vmovdqa %ymm11, 192(%r11)
  vpand Ldsa_avx2_c18(%rip), %ymm7, %ymm7
  vpshufb 96(%r8), %ymm13, %ymm10
  vpaddb 32(%r8), %ymm4, %ymm2
  vpand Ldsa_avx2_c18(%rip), %ymm8, %ymm13
  vpshufb 96(%r8), %ymm6, %ymm8
  vpsubb %ymm13, %ymm1, %ymm0
  vpsubb %ymm7, %ymm3, %ymm3
  vpxor (%r8), %ymm3, %ymm11
  vpaddb 32(%r8), %ymm11, %ymm11
  vpxor (%r8), %ymm0, %ymm9
  vpshufb 96(%r8), %ymm11, %ymm12
  vpshufb 96(%r8), %ymm2, %ymm13
  vmovdqa %ymm12, 96(%r11)
  vpaddb 32(%r8), %ymm9, %ymm7
  vpshufb 96(%r8), %ymm7, %ymm7
  vmovdqa %ymm7, 32(%r11)
  vpshufb 96(%r8), %ymm5, %ymm5
  vmovdqa %ymm5, 224(%r11)
  vmovdqa %ymm8, 64(%r11)
  vmovdqa %ymm13, 128(%r11)
  vmovdqa %ymm10, 160(%r11)
  vmovq (%rsp), %xmm0
  vmovq %xmm0, %rbx
  leaq 8(%rsp), %rsp
  .cfi_def_cfa %rsp, 8
  .cfi_restore %rbx
  retq
FASTP_END fastpq_dsa_product2_avx2

FASTP_TEXT fastpq_dsa_eta4_avx2
/* (s, in, count): RejBoundedPoly on 136 bytes. Stores start at index count; returns the new count, clamped to 256. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_eta4_avx2
  movabsq $1085102592571150095, %rcx
  vmovq %rcx, %xmm11
  movabsq $651061555542690057, %rcx
  vmovq %rcx, %xmm6
  vpbroadcastq %xmm6, %ymm0
  vpbroadcastq %xmm11, %ymm1
  leaq Ldsa_avx2_gather(%rip), %rax
  leaq 136(%rsi), %rcx
  vmovdqa Ldsa_avx2_c19(%rip), %xmm2
  .p2align 4
Lfastpq_dsa_eta4_avx2_next:
  vpmovzxbw (%rsi), %xmm5
  vpsllw $4, %xmm5, %xmm3
  vpor %xmm3, %xmm5, %xmm6
  vpand %xmm1, %xmm6, %xmm6
  vpcmpgtb %xmm6, %xmm0, %xmm3
  addq $8, %rsi
  vpshufb %xmm6, %xmm2, %xmm10
  vpsrldq $8, %xmm10, %xmm15
  vpmovmskb %xmm3, %r11d
  movzbl %r11b, %r9d
  shrl $8, %r11d
  vmovq (%rax,%r11,8), %xmm7
  vmovq (%rax,%r9,8), %xmm3
  vpshufb %xmm3, %xmm10, %xmm5
  vpshufb %xmm7, %xmm15, %xmm7
  popcntq %r9, %r8
  vmovq %xmm5, (%rdi,%rdx,1)
  addq %r8, %rdx
  vmovq %xmm7, (%rdi,%rdx,1)
  popcntq %r11, %r10
  addq %r10, %rdx
  cmpq $256, %rdx
  jae Lfastpq_dsa_eta4_avx2_done
  cmpq %rcx, %rsi
  jb Lfastpq_dsa_eta4_avx2_next
Lfastpq_dsa_eta4_avx2_done:
  movl $256, %eax
  cmpq %rax, %rdx
  cmovbq %rdx, %rax
  retq
FASTP_END fastpq_dsa_eta4_avx2

FASTP_TEXT fastpq_dsa_pack_eta4_avx2
/* (out, s): BitPack(s, 4, 4). */
  .p2align 6
FASTP_LOCAL fastpq_dsa_pack_eta4_avx2
  vmovdqa Ldsa_avx2_c15(%rip), %ymm0
  vpsubb 224(%rsi), %ymm0, %ymm13
  vpsubb (%rsi), %ymm0, %ymm5
  vpsubb 192(%rsi), %ymm0, %ymm11
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm11, %ymm15
  vpsubb 128(%rsi), %ymm0, %ymm12
  vpsubb 32(%rsi), %ymm0, %ymm4
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm5, %ymm10
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm4, %ymm2
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm13, %ymm5
  vpsubb 160(%rsi), %ymm0, %ymm7
  vpackuswb %ymm2, %ymm10, %ymm9
  vpsubb 64(%rsi), %ymm0, %ymm6
  vpermq $216, %ymm9, %ymm9
  vmovdqu %ymm9, (%rdi)
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm12, %ymm2
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm7, %ymm14
  vpackuswb %ymm14, %ymm2, %ymm8
  vpsubb 96(%rsi), %ymm0, %ymm3
  vpackuswb %ymm5, %ymm15, %ymm13
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm6, %ymm5
  vpermq $216, %ymm8, %ymm11
  vpermq $216, %ymm13, %ymm7
  vmovdqu %ymm7, 96(%rdi)
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm3, %ymm2
  vpackuswb %ymm2, %ymm5, %ymm12
  vpermq $216, %ymm12, %ymm4
  vmovdqu %ymm11, 64(%rdi)
  vmovdqu %ymm4, 32(%rdi)
  retq
FASTP_END fastpq_dsa_pack_eta4_avx2

FASTP_TEXT fastpq_dsa_windows4_avx2
/* (out, packed): the window, 640 bytes, from BitPack(s, 4, 4); returns 1 if a field is above 8. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_windows4_avx2
  vmovdqa Ldsa_avx2_c22(%rip), %ymm0
  vpxor %ymm1, %ymm1, %ymm1
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_windows4_avx2_entries:
  vpmovzxbw (%rsi), %ymm11
  vpmovzxbw 64(%rsi), %ymm6
  vpsllw $4, %ymm11, %ymm12
  vpsllw $4, %ymm6, %ymm8
  vpor %ymm8, %ymm6, %ymm4
  vpand Ldsa_avx2_c21(%rip), %ymm4, %ymm7
  vpor %ymm12, %ymm11, %ymm2
  addq $16, %rsi
  vpand Ldsa_avx2_c21(%rip), %ymm2, %ymm11
  vpsllw $4, %ymm7, %ymm12
  vpsllw $4, %ymm11, %ymm14
  vpsubb %ymm11, %ymm0, %ymm8
  vpsllw $4, %ymm8, %ymm6
  vpor %ymm6, %ymm7, %ymm4
  vpsubb %ymm7, %ymm0, %ymm10
  vpor %ymm14, %ymm10, %ymm5
  vmovdqa %ymm5, 128(%rdi)
  vmovdqa %ymm4, 384(%rdi)
  vpor %ymm12, %ymm11, %ymm6
  vpsllw $4, %ymm10, %ymm13
  vmovdqa %ymm6, 256(%rdi)
  vpor %ymm13, %ymm8, %ymm14
  vmovdqa %ymm14, 512(%rdi)
  vmovdqa %ymm14, (%rdi)
  vpmaxub %ymm11, %ymm1, %ymm1
  vpmaxub %ymm7, %ymm1, %ymm1
  addq $32, %rdi
  decl %eax
  jne Lfastpq_dsa_windows4_avx2_entries
  vpcmpgtb Ldsa_avx2_c22(%rip), %ymm1, %ymm11
  vpmovmskb %ymm11, %eax
  negq %rax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_windows4_avx2

FASTP_TEXT fastpq_dsa_product4_avx2
/* Stores beta + 1 + c s or beta + 1 - c s at r11, from the addresses at r9, each plus r10. The vectors at r8 select the sign
 * and the order. Two bytewise sums are combined in 16 bits. rdi, rsi and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_product4_avx2
  vmovq (%r9), %xmm1
  vmovq %xmm1, %rcx
  movl $12, %eax
  addq $8, %r9
  addq %r10, %rcx
  vmovdqu 32(%rcx), %ymm1
  vmovdqu 96(%rcx), %ymm3
  vpsrlw $4, %ymm3, %ymm7
  vmovdqu (%rcx), %ymm0
  vmovdqu 64(%rcx), %ymm2
  vpsrlw $4, %ymm2, %ymm6
  vpsrlw $4, %ymm1, %ymm5
  vpsrlw $4, %ymm0, %ymm4
  .p2align 4
Lfastpq_dsa_product4_avx2_terms:
  vmovq (%r9), %xmm10
  addq $8, %r9
  vmovq (%r9), %xmm9
  addq $8, %r9
  vmovq %xmm10, %rcx
  addq %r10, %rcx
  vmovdqu 32(%rcx), %ymm12
  vmovdqu 64(%rcx), %ymm14
  vmovdqu 96(%rcx), %ymm8
  vmovdqu (%rcx), %ymm15
  vpaddb %ymm12, %ymm1, %ymm1
  vpsrlw $4, %ymm12, %ymm13
  vmovq %xmm9, %rcx
  addq %r10, %rcx
  vmovdqu 32(%rcx), %ymm9
  vmovdqu 96(%rcx), %ymm10
  vpsrlw $4, %ymm14, %ymm11
  vpsrlw $4, %ymm8, %ymm12
  vpaddb %ymm8, %ymm3, %ymm3
  vpaddb %ymm15, %ymm0, %ymm8
  vpsrlw $4, %ymm9, %ymm0
  vpaddb %ymm12, %ymm7, %ymm7
  vpaddb %ymm9, %ymm1, %ymm1
  vpaddb %ymm13, %ymm5, %ymm12
  vpaddb %ymm14, %ymm2, %ymm2
  vmovdqu (%rcx), %ymm13
  vmovdqu 64(%rcx), %ymm14
  vpaddb %ymm11, %ymm6, %ymm6
  vpsrlw $4, %ymm15, %ymm15
  vpaddb %ymm15, %ymm4, %ymm15
  vpaddb %ymm0, %ymm12, %ymm5
  vpsrlw $4, %ymm14, %ymm9
  vpsrlw $4, %ymm10, %ymm0
  vpsrlw $4, %ymm13, %ymm12
  vpaddb %ymm0, %ymm7, %ymm7
  vpaddb %ymm13, %ymm8, %ymm0
  vpaddb %ymm9, %ymm6, %ymm6
  vpaddb %ymm12, %ymm15, %ymm4
  vpaddb %ymm10, %ymm3, %ymm3
  vpaddb %ymm14, %ymm2, %ymm2
  decl %eax
  jne Lfastpq_dsa_product4_avx2_terms
  vpsrlw $4, %ymm0, %ymm10
  vpsrlw $4, %ymm1, %ymm11
  vpsrlw $4, %ymm3, %ymm8
  vpand Ldsa_avx2_c17(%rip), %ymm11, %ymm15
  vmovq (%r9), %xmm13
  vpand Ldsa_avx2_c17(%rip), %ymm8, %ymm14
  vpsubb %ymm14, %ymm7, %ymm14
  vpsubb %ymm15, %ymm5, %ymm12
  vpsrlw $4, %ymm2, %ymm15
  vpsllw $4, %ymm12, %ymm9
  addq $8, %r9
  vpand Ldsa_avx2_c17(%rip), %ymm10, %ymm11
  vpsubb %ymm11, %ymm4, %ymm7
  vpxor (%r8), %ymm7, %ymm11
  vpxor (%r8), %ymm12, %ymm12
  vmovq (%r9), %xmm8
  vmovq %xmm8, %rcx
  addq %r10, %rcx
  vpand Ldsa_avx2_c18(%rip), %ymm9, %ymm9
  vpsubb %ymm9, %ymm1, %ymm9
  vpxor (%r8), %ymm9, %ymm9
  vmovdqu 96(%rcx), %ymm1
  addq $8, %r9
  vpsllw $4, %ymm7, %ymm10
  vpand Ldsa_avx2_c17(%rip), %ymm15, %ymm5
  vpsubb %ymm5, %ymm6, %ymm15
  vmovq %xmm13, %rax
  addq %r10, %rax
  vmovdqu 64(%rax), %ymm6
  vpxor (%r8), %ymm14, %ymm8
  vpaddb 32(%r8), %ymm9, %ymm5
  vpsllw $4, %ymm15, %ymm4
  vpaddb 32(%r8), %ymm8, %ymm13
  vpsllw $4, %ymm14, %ymm14
  vpand Ldsa_avx2_c18(%rip), %ymm4, %ymm9
  vpand Ldsa_avx2_c18(%rip), %ymm14, %ymm14
  vpsubb %ymm9, %ymm2, %ymm7
  vpxor (%r8), %ymm15, %ymm15
  vpand Ldsa_avx2_c18(%rip), %ymm10, %ymm10
  vpaddb 32(%r8), %ymm15, %ymm15
  vpsubb %ymm10, %ymm0, %ymm8
  vpaddb 32(%r8), %ymm12, %ymm2
  vmovdqa %ymm5, 544(%r11)
  vpxor (%r8), %ymm8, %ymm8
  vpaddb 32(%r8), %ymm8, %ymm8
  vmovdqu (%rcx), %ymm10
  vpsubb %ymm14, %ymm3, %ymm3
  vmovdqu 32(%rcx), %ymm5
  vpxor (%r8), %ymm3, %ymm9
  vpxor (%r8), %ymm7, %ymm12
  vpaddb 32(%r8), %ymm12, %ymm14
  vmovdqa %ymm14, 576(%r11)
  vmovdqa %ymm2, 672(%r11)
  vmovdqu (%rax), %ymm3
  vpaddb 32(%r8), %ymm9, %ymm7
  vmovdqa %ymm13, 736(%r11)
  vmovdqu 32(%rax), %ymm12
  vmovdqu 96(%rax), %ymm13
  vpaddb %ymm5, %ymm12, %ymm4
  vmovdqa %ymm15, 704(%r11)
  vmovdqu 64(%rcx), %ymm9
  vpaddb %ymm9, %ymm6, %ymm0
  vpsrlw $4, %ymm1, %ymm15
  vmovdqa %ymm8, 512(%r11)
  vpaddb 32(%r8), %ymm11, %ymm11
  vpsrlw $4, %ymm6, %ymm2
  movl $11, %eax
  vmovdqa %ymm11, 640(%r11)
  vpsrlw $4, %ymm5, %ymm14
  vpsrlw $4, %ymm9, %ymm11
  vpaddb %ymm1, %ymm13, %ymm5
  vmovdqa %ymm7, 608(%r11)
  vpsrlw $4, %ymm12, %ymm6
  vpsrlw $4, %ymm10, %ymm12
  vpaddb %ymm14, %ymm6, %ymm6
  vpsrlw $4, %ymm13, %ymm13
  vpsrlw $4, %ymm3, %ymm14
  vpaddb %ymm12, %ymm14, %ymm1
  vpaddb %ymm10, %ymm3, %ymm3
  vpaddb %ymm11, %ymm2, %ymm7
  vpaddb %ymm15, %ymm13, %ymm8
  .p2align 4
Lfastpq_dsa_product4_avx2_more:
  vmovq (%r9), %xmm15
  vmovq %xmm15, %rcx
  addq $8, %r9
  vmovq (%r9), %xmm10
  addq $8, %r9
  addq %r10, %rcx
  vmovdqu 32(%rcx), %ymm14
  vmovdqu 96(%rcx), %ymm2
  vmovdqu 64(%rcx), %ymm9
  vpsrlw $4, %ymm9, %ymm13
  vmovdqu (%rcx), %ymm11
  vpsrlw $4, %ymm11, %ymm12
  vmovq %xmm10, %rcx
  addq %r10, %rcx
  vmovdqu 32(%rcx), %ymm10
  vpaddb %ymm14, %ymm4, %ymm4
  vpsrlw $4, %ymm2, %ymm15
  vpaddb %ymm11, %ymm3, %ymm3
  vpaddb %ymm10, %ymm4, %ymm4
  vpaddb %ymm15, %ymm8, %ymm8
  vpsrlw $4, %ymm14, %ymm15
  vpaddb %ymm12, %ymm1, %ymm1
  vpaddb %ymm9, %ymm0, %ymm0
  vmovdqu 64(%rcx), %ymm9
  vpsrlw $4, %ymm10, %ymm11
  vpaddb %ymm15, %ymm6, %ymm6
  vmovdqu (%rcx), %ymm10
  vmovdqu 96(%rcx), %ymm15
  vpsrlw $4, %ymm9, %ymm12
  vpsrlw $4, %ymm15, %ymm14
  vpaddb %ymm11, %ymm6, %ymm6
  vpaddb %ymm13, %ymm7, %ymm7
  vpaddb %ymm12, %ymm7, %ymm7
  vpsrlw $4, %ymm10, %ymm12
  vpaddb %ymm2, %ymm5, %ymm2
  vpaddb %ymm9, %ymm0, %ymm0
  vpaddb %ymm15, %ymm2, %ymm5
  vpaddb %ymm14, %ymm8, %ymm8
  vpaddb %ymm12, %ymm1, %ymm1
  vpaddb %ymm10, %ymm3, %ymm3
  decl %eax
  jne Lfastpq_dsa_product4_avx2_more
  vpermq $216, 544(%r11), %ymm9
  vpsrlw $4, %ymm3, %ymm13
  vpand Ldsa_avx2_c17(%rip), %ymm13, %ymm13
  vpsrlw $4, %ymm5, %ymm15
  vpsrlw $4, %ymm4, %ymm12
  vpshufb 96(%r8), %ymm9, %ymm11
  vpand Ldsa_avx2_c17(%rip), %ymm12, %ymm10
  vpsubb %ymm10, %ymm6, %ymm2
  vpsllw $4, %ymm2, %ymm9
  vpsubb %ymm13, %ymm1, %ymm1
  vpsllw $4, %ymm1, %ymm14
  vpand Ldsa_avx2_c18(%rip), %ymm14, %ymm14
  vpsubb %ymm14, %ymm3, %ymm3
  vpxor (%r8), %ymm3, %ymm10
  vpermq $216, 512(%r11), %ymm14
  vpsrlw $4, %ymm0, %ymm12
  vpand Ldsa_avx2_c17(%rip), %ymm12, %ymm6
  vpand Ldsa_avx2_c18(%rip), %ymm9, %ymm9
  vpsubb %ymm9, %ymm4, %ymm4
  vpsubb %ymm6, %ymm7, %ymm13
  vpshufb 96(%r8), %ymm14, %ymm7
  vpxor (%r8), %ymm13, %ymm6
  vpxor (%r8), %ymm1, %ymm1
  vpaddb 64(%r8), %ymm1, %ymm1
  vpand Ldsa_avx2_c17(%rip), %ymm15, %ymm15
  vpxor (%r8), %ymm4, %ymm3
  vpsubb %ymm15, %ymm8, %ymm15
  vpaddb 64(%r8), %ymm10, %ymm14
  vpermq $216, %ymm14, %ymm9
  vpermq $216, 576(%r11), %ymm4
  vpshufb 96(%r8), %ymm9, %ymm14
  vpsllw $4, %ymm15, %ymm12
  vpermq $216, %ymm1, %ymm1
  vpaddb 64(%r8), %ymm3, %ymm10
  vpand Ldsa_avx2_c18(%rip), %ymm12, %ymm8
  vpermq $216, %ymm10, %ymm9
  vpunpckhbw %ymm14, %ymm7, %ymm12
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm12, %ymm10
  vpsubb %ymm8, %ymm5, %ymm8
  vpxor (%r8), %ymm8, %ymm12
  vpshufb 96(%r8), %ymm9, %ymm5
  vpunpcklbw %ymm5, %ymm11, %ymm8
  vpaddb 64(%r8), %ymm6, %ymm6
  vpunpcklbw %ymm14, %ymm7, %ymm3
  vpsllw $4, %ymm13, %ymm13
  vmovdqa %ymm10, 32(%r11)
  vpand Ldsa_avx2_c18(%rip), %ymm13, %ymm10
  vpxor (%r8), %ymm15, %ymm15
  vpsubb %ymm10, %ymm0, %ymm9
  vpunpckhbw %ymm5, %ymm11, %ymm14
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm14, %ymm10
  vpaddb 64(%r8), %ymm12, %ymm12
  vpermq $216, 640(%r11), %ymm13
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm3, %ymm11
  vpshufb 96(%r8), %ymm13, %ymm0
  vpxor (%r8), %ymm9, %ymm5
  vpaddb 64(%r8), %ymm5, %ymm5
  vpermq $216, %ymm5, %ymm5
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm8, %ymm8
  vmovdqa %ymm11, (%r11)
  vpaddb 64(%r8), %ymm15, %ymm14
  vpxor (%r8), %ymm2, %ymm15
  vpaddb 64(%r8), %ymm15, %ymm2
  vpermq $216, 672(%r11), %ymm7
  vpermq $216, 608(%r11), %ymm9
  vpshufb 96(%r8), %ymm5, %ymm5
  vpshufb 96(%r8), %ymm4, %ymm13
  vpunpckhbw %ymm5, %ymm13, %ymm15
  vpermq $216, %ymm2, %ymm3
  vpunpcklbw %ymm5, %ymm13, %ymm11
  vpshufb 96(%r8), %ymm3, %ymm2
  vpshufb 96(%r8), %ymm9, %ymm13
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm11, %ymm5
  vmovdqa %ymm5, 128(%r11)
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm15, %ymm15
  vpshufb 96(%r8), %ymm1, %ymm3
  vpermq $216, %ymm12, %ymm4
  vpermq $216, %ymm14, %ymm14
  vpshufb 96(%r8), %ymm4, %ymm5
  vpermq $216, 704(%r11), %ymm9
  vpshufb 96(%r8), %ymm9, %ymm4
  vpunpcklbw %ymm5, %ymm13, %ymm9
  vmovdqa %ymm10, 96(%r11)
  vpshufb 96(%r8), %ymm7, %ymm7
  vmovdqa %ymm8, 64(%r11)
  vpunpckhbw %ymm3, %ymm0, %ymm1
  vpunpckhbw %ymm2, %ymm7, %ymm10
  vpermq $216, 736(%r11), %ymm8
  vpunpcklbw %ymm3, %ymm0, %ymm12
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm10, %ymm3
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm9, %ymm10
  vpshufb 96(%r8), %ymm8, %ymm11
  vpermq $216, %ymm6, %ymm9
  vpshufb 96(%r8), %ymm9, %ymm9
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm12, %ymm0
  vpshufb 96(%r8), %ymm14, %ymm12
  vmovdqa %ymm0, 256(%r11)
  vpunpcklbw %ymm12, %ymm11, %ymm14
  vmovdqa %ymm3, 352(%r11)
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm14, %ymm8
  vpunpckhbw %ymm5, %ymm13, %ymm13
  vpunpcklbw %ymm2, %ymm7, %ymm6
  vpunpckhbw %ymm12, %ymm11, %ymm0
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm0, %ymm2
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm6, %ymm7
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm1, %ymm1
  vmovdqa %ymm10, 192(%r11)
  vmovdqa %ymm7, 320(%r11)
  vmovdqa %ymm8, 448(%r11)
  vpunpcklbw %ymm9, %ymm4, %ymm8
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm8, %ymm7
  vmovdqa %ymm7, 384(%r11)
  vpunpckhbw %ymm9, %ymm4, %ymm6
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm6, %ymm3
  vmovdqa %ymm3, 416(%r11)
  vpmaddubsw Ldsa_avx2_c23(%rip), %ymm13, %ymm5
  vmovdqa %ymm5, 224(%r11)
  vmovdqa %ymm2, 480(%r11)
  vmovdqa %ymm15, 160(%r11)
  vmovdqa %ymm1, 288(%r11)
  retq
FASTP_END fastpq_dsa_product4_avx2

FASTP_TEXT fastpq_dsa_transform_avx2
/* Stores hat at rdi, |x| <= 8.2 q; rax and r10 are preserved. The polynomial is at rdi, after two layers, |x| <= 2.1 q. */
  .p2align 6
FASTP_STATIC fastpq_dsa_transform_avx2
  vmovdqa Ldsa_avx2_c24(%rip), %ymm0
  leaq Ldsa_avx2_forward(%rip), %rcx
  movl $4, %edx
  .p2align 4
Lfastpq_dsa_transform_avx2_forward:
  vmovdqa 192(%rdi), %ymm10
  vmovdqa 224(%rdi), %ymm14
  vmovshdup %ymm14, %ymm5
  vpmuldq (%rcx), %ymm14, %ymm11
  vmovshdup %ymm11, %ymm1
  vpmuldq (%rcx), %ymm5, %ymm5
  vpmuldq (%rcx), %ymm10, %ymm3
  vpblendd $170, %ymm5, %ymm1, %ymm4
  vpmulld %ymm0, %ymm4, %ymm7
  vpmulld 32(%rcx), %ymm10, %ymm8
  vmovdqa 160(%rdi), %ymm1
  vpmulld 32(%rcx), %ymm14, %ymm4
  vpsubd %ymm7, %ymm4, %ymm4
  vmovshdup %ymm10, %ymm2
  vpmuldq (%rcx), %ymm2, %ymm9
  vmovdqa 64(%rdi), %ymm13
  vmovdqa 128(%rdi), %ymm7
  vpmuldq (%rcx), %ymm1, %ymm6
  vmovshdup %ymm3, %ymm10
  vpblendd $170, %ymm9, %ymm10, %ymm14
  vmovshdup %ymm6, %ymm10
  vmovshdup %ymm1, %ymm11
  vpmuldq (%rcx), %ymm7, %ymm5
  vmovdqa 96(%rdi), %ymm12
  vpmuldq (%rcx), %ymm11, %ymm6
  vpsubd %ymm4, %ymm12, %ymm11
  vpmulld 32(%rcx), %ymm1, %ymm3
  vpmulld %ymm0, %ymm14, %ymm14
  vpsubd %ymm14, %ymm8, %ymm2
  vpaddd %ymm4, %ymm12, %ymm8
  vmovshdup %ymm8, %ymm4
  vpmuldq 64(%rcx), %ymm4, %ymm1
  vpmuldq 64(%rcx), %ymm8, %ymm12
  vpblendd $170, %ymm6, %ymm10, %ymm9
  vmovshdup %ymm12, %ymm4
  vmovshdup %ymm11, %ymm14
  vpmuldq 128(%rcx), %ymm14, %ymm12
  vpmulld 160(%rcx), %ymm11, %ymm14
  vpmuldq 128(%rcx), %ymm11, %ymm10
  vmovshdup %ymm10, %ymm10
  vpmulld 96(%rcx), %ymm8, %ymm8
  vmovshdup %ymm7, %ymm6
  vpmulld 32(%rcx), %ymm7, %ymm7
  vpmuldq (%rcx), %ymm6, %ymm6
  vpmulld %ymm0, %ymm9, %ymm9
  vmovshdup %ymm5, %ymm5
  vpblendd $170, %ymm1, %ymm4, %ymm4
  vpblendd $170, %ymm12, %ymm10, %ymm1
  vpaddd %ymm2, %ymm13, %ymm11
  vpmulld %ymm0, %ymm4, %ymm10
  vpsubd %ymm2, %ymm13, %ymm4
  vpblendd $170, %ymm6, %ymm5, %ymm5
  vpmuldq 64(%rcx), %ymm11, %ymm6
  vmovdqa 32(%rdi), %ymm13
  vpsubd %ymm9, %ymm3, %ymm12
  vpmulld %ymm0, %ymm1, %ymm1
  vmovshdup %ymm11, %ymm2
  vpsubd %ymm10, %ymm8, %ymm8
  vpmulld %ymm0, %ymm5, %ymm5
  vmovshdup %ymm6, %ymm6
  vmovshdup %ymm4, %ymm10
  vpsubd %ymm5, %ymm7, %ymm5
  vpmuldq 64(%rcx), %ymm2, %ymm2
  vpblendd $170, %ymm2, %ymm6, %ymm6
  vpsubd %ymm12, %ymm13, %ymm3
  vpaddd %ymm12, %ymm13, %ymm13
  vpmulld 160(%rcx), %ymm4, %ymm12
  vpmuldq 128(%rcx), %ymm4, %ymm4
  vpaddd %ymm8, %ymm13, %ymm9
  vpsubd %ymm1, %ymm14, %ymm7
  vpmuldq 192(%rcx), %ymm9, %ymm14
  vmovshdup %ymm4, %ymm4
  vmovshdup %ymm9, %ymm1
  vmovshdup %ymm14, %ymm2
  vpsubd %ymm8, %ymm13, %ymm14
  vpmuldq 128(%rcx), %ymm10, %ymm8
  vpmulld %ymm0, %ymm6, %ymm6
  vpmuldq 192(%rcx), %ymm1, %ymm1
  vpmuldq 256(%rcx), %ymm14, %ymm13
  vpblendd $170, %ymm1, %ymm2, %ymm1
  vpblendd $170, %ymm8, %ymm4, %ymm4
  vpmulld %ymm0, %ymm4, %ymm4
  vpmulld 96(%rcx), %ymm11, %ymm10
  vmovshdup %ymm14, %ymm11
  vmovshdup %ymm13, %ymm2
  vpmulld %ymm0, %ymm1, %ymm8
  vpmuldq 256(%rcx), %ymm11, %ymm13
  vpsubd %ymm4, %ymm12, %ymm1
  vpaddd %ymm7, %ymm3, %ymm12
  vmovshdup %ymm12, %ymm4
  vpsubd %ymm6, %ymm10, %ymm6
  vmovdqa (%rdi), %ymm10
  vpmulld 224(%rcx), %ymm9, %ymm11
  vpsubd %ymm8, %ymm11, %ymm11
  vpmuldq 320(%rcx), %ymm4, %ymm9
  vpsubd %ymm7, %ymm3, %ymm4
  vpblendd $170, %ymm13, %ymm2, %ymm2
  vpmulld %ymm0, %ymm2, %ymm8
  vpmuldq 320(%rcx), %ymm12, %ymm13
  vmovshdup %ymm13, %ymm7
  vpaddd %ymm5, %ymm10, %ymm3
  vpsubd %ymm6, %ymm3, %ymm2
  vpblendd $170, %ymm9, %ymm7, %ymm13
  vpmulld 288(%rcx), %ymm14, %ymm14
  vpsubd %ymm5, %ymm10, %ymm7
  vpmulld 352(%rcx), %ymm12, %ymm12
  vpaddd %ymm6, %ymm3, %ymm9
  vpmuldq 384(%rcx), %ymm4, %ymm10
  vpmulld %ymm0, %ymm13, %ymm13
  vmovshdup %ymm10, %ymm5
  vmovshdup %ymm4, %ymm3
  vpsubd %ymm8, %ymm14, %ymm6
  vpmuldq 384(%rcx), %ymm3, %ymm14
  vpsubd %ymm11, %ymm9, %ymm10
  vpaddd %ymm11, %ymm9, %ymm3
  vpunpckhqdq %ymm10, %ymm3, %ymm8
  vmovshdup %ymm8, %ymm9
  vpsubd %ymm13, %ymm12, %ymm13
  vpblendd $170, %ymm14, %ymm5, %ymm12
  vpunpcklqdq %ymm10, %ymm3, %ymm5
  vmovshdup 448(%rcx), %ymm10
  vpaddd %ymm6, %ymm2, %ymm3
  vpsubd %ymm6, %ymm2, %ymm2
  vpmulld 416(%rcx), %ymm4, %ymm6
  vpmuldq 448(%rcx), %ymm8, %ymm11
  vpmulld %ymm0, %ymm12, %ymm14
  vpsubd %ymm1, %ymm7, %ymm4
  vpsubd %ymm14, %ymm6, %ymm14
  vpunpckhqdq %ymm2, %ymm3, %ymm12
  vpaddd %ymm1, %ymm7, %ymm7
  vmovshdup %ymm11, %ymm6
  vpmuldq 480(%rcx), %ymm12, %ymm11
  vpmuldq 448(%rcx), %ymm9, %ymm9
  vpblendd $170, %ymm9, %ymm6, %ymm9
  vmovshdup %ymm12, %ymm1
  vpunpcklqdq %ymm2, %ymm3, %ymm6
  vpmulld %ymm10, %ymm8, %ymm3
  vpmuldq 480(%rcx), %ymm1, %ymm1
  vmovshdup %ymm11, %ymm11
  vpmulld %ymm0, %ymm9, %ymm9
  vpsubd %ymm13, %ymm7, %ymm10
  vpaddd %ymm13, %ymm7, %ymm8
  vpsubd %ymm9, %ymm3, %ymm9
  vpunpckhqdq %ymm10, %ymm8, %ymm7
  vpunpcklqdq %ymm10, %ymm8, %ymm8
  vpblendd $170, %ymm1, %ymm11, %ymm10
  vmovshdup %ymm7, %ymm3
  vpaddd %ymm14, %ymm4, %ymm1
  vmovshdup 480(%rcx), %ymm11
  vpsubd %ymm14, %ymm4, %ymm4
  vpmuldq 512(%rcx), %ymm7, %ymm13
  vpmulld %ymm11, %ymm12, %ymm11
  vpmulld %ymm0, %ymm10, %ymm10
  vpunpckhqdq %ymm4, %ymm1, %ymm2
  vpaddd %ymm9, %ymm5, %ymm14
  vpsubd %ymm9, %ymm5, %ymm9
  vpsubd %ymm10, %ymm11, %ymm11
  vmovshdup %ymm13, %ymm13
  vmovshdup %ymm2, %ymm10
  vpmuldq 544(%rcx), %ymm2, %ymm12
  vpmuldq 544(%rcx), %ymm10, %ymm5
  vpmuldq 512(%rcx), %ymm3, %ymm3
  vpblendd $170, %ymm3, %ymm13, %ymm3
  vmovshdup %ymm12, %ymm12
  vmovshdup 512(%rcx), %ymm13
  vpmulld %ymm13, %ymm7, %ymm13
  vperm2i128 $49, %ymm9, %ymm14, %ymm7
  vpmulld %ymm0, %ymm3, %ymm3
  vpunpcklqdq %ymm4, %ymm1, %ymm1
  vpmuldq 576(%rcx), %ymm7, %ymm4
  vpsubd %ymm3, %ymm13, %ymm13
  vpaddd %ymm11, %ymm6, %ymm10
  vperm2i128 $32, %ymm9, %ymm14, %ymm3
  vpsubd %ymm11, %ymm6, %ymm6
  vpblendd $170, %ymm5, %ymm12, %ymm12
  vmovshdup 544(%rcx), %ymm5
  vmovshdup %ymm4, %ymm4
  vperm2i128 $49, %ymm6, %ymm10, %ymm9
  vpmulld %ymm5, %ymm2, %ymm11
  vpmulld %ymm0, %ymm12, %ymm12
  vmovshdup 576(%rcx), %ymm14
  vmovshdup %ymm7, %ymm5
  vpmuldq 608(%rcx), %ymm9, %ymm2
  vpmulld %ymm14, %ymm7, %ymm7
  vpmuldq 576(%rcx), %ymm5, %ymm5
  vpblendd $170, %ymm5, %ymm4, %ymm14
  vpsubd %ymm12, %ymm11, %ymm11
  vmovshdup %ymm9, %ymm5
  vpmuldq 608(%rcx), %ymm5, %ymm4
  vpmulld %ymm0, %ymm14, %ymm12
  vpsubd %ymm13, %ymm8, %ymm5
  vpaddd %ymm13, %ymm8, %ymm14
  vperm2i128 $49, %ymm5, %ymm14, %ymm13
  vmovshdup %ymm2, %ymm8
  vperm2i128 $32, %ymm6, %ymm10, %ymm2
  vpsubd %ymm11, %ymm1, %ymm6
  vmovshdup %ymm13, %ymm10
  vpblendd $170, %ymm4, %ymm8, %ymm8
  vpaddd %ymm11, %ymm1, %ymm4
  vpmuldq 640(%rcx), %ymm10, %ymm1
  vpsubd %ymm12, %ymm7, %ymm12
  vmovshdup 608(%rcx), %ymm10
  vpmuldq 640(%rcx), %ymm13, %ymm7
  vmovshdup %ymm7, %ymm7
  vpmulld %ymm10, %ymm9, %ymm10
  vperm2i128 $32, %ymm5, %ymm14, %ymm9
  vpaddd %ymm12, %ymm3, %ymm5
  vperm2i128 $49, %ymm6, %ymm4, %ymm11
  vpmulld %ymm0, %ymm8, %ymm8
  vpsubd %ymm12, %ymm3, %ymm12
  vpmuldq 672(%rcx), %ymm11, %ymm14
  vmovshdup %ymm14, %ymm3
  vpsubd %ymm8, %ymm10, %ymm10
  vpaddd %ymm10, %ymm2, %ymm14
  vpsubd %ymm10, %ymm2, %ymm2
  vmovshdup 640(%rcx), %ymm10
  vmovshdup %ymm11, %ymm8
  vpblendd $170, %ymm1, %ymm7, %ymm7
  vperm2i128 $32, %ymm6, %ymm4, %ymm1
  vpmulld %ymm10, %ymm13, %ymm13
  vshufps $221, %ymm12, %ymm5, %ymm10
  vpmuldq 672(%rcx), %ymm8, %ymm8
  vpmulld %ymm0, %ymm7, %ymm6
  vpblendd $170, %ymm8, %ymm3, %ymm7
  vshufps $136, %ymm12, %ymm5, %ymm3
  vshufps $221, %ymm2, %ymm14, %ymm5
  vpmulld %ymm0, %ymm7, %ymm7
  vmovshdup 672(%rcx), %ymm4
  vpmulld %ymm4, %ymm11, %ymm4
  vpsubd %ymm6, %ymm13, %ymm13
  vpsubd %ymm13, %ymm9, %ymm12
  vmovshdup %ymm5, %ymm11
  vmovshdup 704(%rcx), %ymm8
  vmovshdup %ymm10, %ymm6
  vpmuldq %ymm8, %ymm6, %ymm6
  vpsubd %ymm7, %ymm4, %ymm7
  vmovshdup 768(%rcx), %ymm4
  vpmuldq 704(%rcx), %ymm10, %ymm8
  vmovshdup %ymm8, %ymm8
  vpblendd $170, %ymm6, %ymm8, %ymm6
  vpmuldq %ymm4, %ymm11, %ymm8
  vshufps $136, %ymm2, %ymm14, %ymm11
  vpaddd %ymm13, %ymm9, %ymm9
  vshufps $221, %ymm12, %ymm9, %ymm2
  vmovshdup 832(%rcx), %ymm13
  vpmuldq 768(%rcx), %ymm5, %ymm14
  vmovshdup %ymm14, %ymm14
  vpmulld 800(%rcx), %ymm5, %ymm4
  vpmulld %ymm0, %ymm6, %ymm5
  vpmulld 736(%rcx), %ymm10, %ymm10
  vpblendd $170, %ymm8, %ymm14, %ymm14
  vpaddd %ymm7, %ymm1, %ymm6
  vpmulld %ymm0, %ymm14, %ymm8
  vpsubd %ymm8, %ymm4, %ymm8
  vpaddd %ymm8, %ymm11, %ymm14
  vpsubd %ymm7, %ymm1, %ymm7
  vshufps $221, %ymm7, %ymm6, %ymm4
  vpsubd %ymm5, %ymm10, %ymm10
  vshufps $136, %ymm12, %ymm9, %ymm9
  vmovshdup 896(%rcx), %ymm5
  vmovshdup %ymm4, %ymm12
  vshufps $136, %ymm7, %ymm6, %ymm7
  vpmulld 864(%rcx), %ymm2, %ymm6
  vmovdqa %ymm14, 64(%rdi)
  vpmuldq %ymm5, %ymm12, %ymm14
  vpmuldq 832(%rcx), %ymm2, %ymm12
  vpsubd %ymm8, %ymm11, %ymm8
  vpaddd %ymm10, %ymm3, %ymm11
  vmovshdup %ymm2, %ymm1
  vpmuldq %ymm13, %ymm1, %ymm5
  vpsubd %ymm10, %ymm3, %ymm3
  vmovshdup %ymm12, %ymm1
  vpmuldq 896(%rcx), %ymm4, %ymm2
  vpmulld 928(%rcx), %ymm4, %ymm13
  addq $960, %rcx
  vmovdqa %ymm8, 96(%rdi)
  vmovshdup %ymm2, %ymm2
  vpblendd $170, %ymm5, %ymm1, %ymm5
  vpblendd $170, %ymm14, %ymm2, %ymm12
  vpmulld %ymm0, %ymm12, %ymm2
  vpmulld %ymm0, %ymm5, %ymm8
  vpsubd %ymm8, %ymm6, %ymm4
  vpsubd %ymm4, %ymm9, %ymm10
  vmovdqa %ymm11, (%rdi)
  vmovdqa %ymm3, 32(%rdi)
  vpsubd %ymm2, %ymm13, %ymm8
  vpsubd %ymm8, %ymm7, %ymm14
  vmovdqa %ymm10, 160(%rdi)
  vpaddd %ymm8, %ymm7, %ymm5
  vmovdqa %ymm5, 192(%rdi)
  vmovdqa %ymm14, 224(%rdi)
  vpaddd %ymm4, %ymm9, %ymm2
  vmovdqa %ymm2, 128(%rdi)
  addq $256, %rdi
  decl %edx
  jne Lfastpq_dsa_transform_avx2_forward
  retq
FASTP_END fastpq_dsa_transform_avx2

FASTP_TEXT fastpq_dsa_opening_avx2
/* Two layers on the first 8 vector registers, |x| <= 2^19, stored to rdi, which is advanced. Changes r11 and vector registers below 14. */
  .p2align 6
FASTP_STATIC fastpq_dsa_opening_avx2
  vmovdqa Ldsa_avx2_c24(%rip), %ymm8
  vmovshdup %ymm3, %ymm12
  leaq Ldsa_avx2_opening(%rip), %r11
  vpmuldq (%r11), %ymm12, %ymm11
  vpmuldq (%r11), %ymm3, %ymm12
  vmovshdup %ymm12, %ymm12
  vpblendd $170, %ymm11, %ymm12, %ymm11
  vpmuldq (%r11), %ymm7, %ymm10
  vmovshdup %ymm7, %ymm9
  vpmulld 32(%r11), %ymm7, %ymm12
  vpmuldq (%r11), %ymm9, %ymm9
  vpmulld 32(%r11), %ymm3, %ymm3
  vpmulld %ymm8, %ymm11, %ymm11
  vpsubd %ymm11, %ymm3, %ymm3
  vpmuldq (%r11), %ymm6, %ymm11
  vmovshdup %ymm10, %ymm10
  vpmuldq (%r11), %ymm2, %ymm7
  vpblendd $170, %ymm9, %ymm10, %ymm10
  vpmulld %ymm8, %ymm10, %ymm10
  vmovshdup %ymm11, %ymm11
  vpsubd %ymm10, %ymm12, %ymm10
  vmovshdup %ymm2, %ymm12
  vmovshdup %ymm6, %ymm9
  vpmuldq (%r11), %ymm12, %ymm12
  vpmulld 32(%r11), %ymm2, %ymm2
  vpmulld 32(%r11), %ymm6, %ymm6
  vpmuldq (%r11), %ymm9, %ymm9
  vpblendd $170, %ymm9, %ymm11, %ymm11
  vmovshdup %ymm7, %ymm7
  vpblendd $170, %ymm12, %ymm7, %ymm9
  vpsubd %ymm10, %ymm5, %ymm7
  vpaddd %ymm3, %ymm1, %ymm12
  vpmulld %ymm8, %ymm9, %ymm9
  vpsubd %ymm3, %ymm1, %ymm1
  vpsubd %ymm9, %ymm2, %ymm2
  vpmulld %ymm8, %ymm11, %ymm11
  vpsubd %ymm11, %ymm6, %ymm6
  vmovshdup %ymm12, %ymm9
  vpmuldq 64(%r11), %ymm12, %ymm11
  vmovshdup %ymm11, %ymm11
  vpaddd %ymm10, %ymm5, %ymm3
  vpmuldq 64(%r11), %ymm9, %ymm9
  vpmulld 96(%r11), %ymm12, %ymm12
  vpaddd %ymm2, %ymm0, %ymm5
  vpblendd $170, %ymm9, %ymm11, %ymm11
  vpmuldq 64(%r11), %ymm3, %ymm9
  vpsubd %ymm2, %ymm0, %ymm0
  vmovshdup %ymm9, %ymm2
  vmovshdup %ymm3, %ymm10
  vpmuldq 64(%r11), %ymm10, %ymm9
  vpblendd $170, %ymm9, %ymm2, %ymm10
  vpmulld %ymm8, %ymm10, %ymm10
  vpmulld 96(%r11), %ymm3, %ymm9
  vpmuldq 128(%r11), %ymm1, %ymm3
  vpmulld %ymm8, %ymm11, %ymm11
  vpsubd %ymm11, %ymm12, %ymm12
  vpsubd %ymm12, %ymm5, %ymm11
  vpaddd %ymm12, %ymm5, %ymm5
  vmovdqa %ymm11, 256(%rdi)
  vpsubd %ymm10, %ymm9, %ymm11
  vmovshdup %ymm3, %ymm3
  vmovshdup %ymm7, %ymm12
  vmovshdup %ymm1, %ymm2
  vpmuldq 128(%r11), %ymm7, %ymm10
  vpmuldq 128(%r11), %ymm2, %ymm2
  vpblendd $170, %ymm2, %ymm3, %ymm3
  vpaddd %ymm6, %ymm4, %ymm2
  vmovdqa %ymm5, (%rdi)
  vpmulld %ymm8, %ymm3, %ymm5
  vmovshdup %ymm10, %ymm9
  vpmulld 160(%r11), %ymm1, %ymm10
  vpmuldq 128(%r11), %ymm12, %ymm1
  vpaddd %ymm11, %ymm2, %ymm12
  vpblendd $170, %ymm1, %ymm9, %ymm9
  vpsubd %ymm6, %ymm4, %ymm6
  vpmulld %ymm8, %ymm9, %ymm9
  vpsubd %ymm11, %ymm2, %ymm3
  vpmulld 160(%r11), %ymm7, %ymm7
  vpsubd %ymm9, %ymm7, %ymm1
  vpsubd %ymm1, %ymm6, %ymm8
  vmovdqa %ymm8, 800(%rdi)
  vpaddd %ymm1, %ymm6, %ymm9
  vmovdqa %ymm12, 32(%rdi)
  vmovdqa %ymm9, 544(%rdi)
  vpsubd %ymm5, %ymm10, %ymm10
  vpaddd %ymm10, %ymm0, %ymm12
  vpsubd %ymm10, %ymm0, %ymm5
  vmovdqa %ymm3, 288(%rdi)
  vmovdqa %ymm12, 512(%rdi)
  vmovdqa %ymm5, 768(%rdi)
  addq $64, %rdi
  retq
FASTP_END fastpq_dsa_opening_avx2

FASTP_TEXT fastpq_dsa_ntt_small_avx2
/* (out, s, scratch): the hat of 256 signed bytes. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_ntt_small_avx2
  vmovdqu (%rsi), %ymm0
  vmovdqu 32(%rsi), %ymm1
  movl $4, %eax
  vmovdqu 64(%rsi), %ymm2
  vmovdqu 96(%rsi), %ymm3
  vmovdqu 128(%rsi), %ymm4
  vmovdqu 160(%rsi), %ymm5
  vmovdqu 192(%rsi), %ymm6
  vmovdqu 224(%rsi), %ymm7
  vpshufb Ldsa_avx2_c25(%rip), %ymm0, %ymm0
  vpshufb Ldsa_avx2_c25(%rip), %ymm1, %ymm1
  vpshufb Ldsa_avx2_c25(%rip), %ymm2, %ymm2
  vpshufb Ldsa_avx2_c25(%rip), %ymm3, %ymm3
  vpshufb Ldsa_avx2_c25(%rip), %ymm4, %ymm4
  vpshufb Ldsa_avx2_c25(%rip), %ymm5, %ymm5
  vpshufb Ldsa_avx2_c25(%rip), %ymm6, %ymm6
  vpshufb Ldsa_avx2_c25(%rip), %ymm7, %ymm7
  vmovdqa %ymm0, (%rdx)
  vmovdqa %ymm1, 32(%rdx)
  vmovdqa %ymm2, 64(%rdx)
  vmovdqa %ymm3, 96(%rdx)
  vmovdqa %ymm4, 128(%rdx)
  vmovdqa %ymm5, 160(%rdx)
  vmovdqa %ymm6, 192(%rdx)
  vmovdqa %ymm7, 224(%rdx)
  .p2align 4
Lfastpq_dsa_ntt_small_avx2_opening:
  vpmovsxbd 200(%rdx), %ymm7
  vpmovsxbd 192(%rdx), %ymm3
  vpmovsxbd 8(%rdx), %ymm4
  vpmovsxbd (%rdx), %ymm0
  vpmovsxbd 128(%rdx), %ymm2
  vpmovsxbd 136(%rdx), %ymm6
  vpmovsxbd 72(%rdx), %ymm5
  vpmovsxbd 64(%rdx), %ymm1
  callq fastpq_dsa_opening_avx2
  addq $16, %rdx
  decl %eax
  jne Lfastpq_dsa_ntt_small_avx2_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx2
FASTP_END fastpq_dsa_ntt_small_avx2

FASTP_TEXT fastpq_dsa_mask_ntt17_avx2
/* (out, packed, scratch): the hat of 2^17 less fields of 18 bits. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt17_avx2
  vmovdqa Ldsa_avx2_c28(%rip), %ymm14
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_mask_ntt17_avx2_opening:
  vmovdqu 450(%rsi), %xmm13
  vinserti128 $1, 452(%rsi), %ymm13, %ymm0
  vpshufb Ldsa_avx2_c29(%rip), %ymm0, %ymm4
  vmovdqu 288(%rsi), %xmm5
  vinserti128 $1, 292(%rsi), %ymm5, %ymm11
  vpsllvd Ldsa_avx2_c27(%rip), %ymm4, %ymm3
  vmovdqu 432(%rsi), %xmm12
  vinserti128 $1, 436(%rsi), %ymm12, %ymm9
  vpshufb Ldsa_avx2_c26(%rip), %ymm9, %ymm2
  vmovdqu 306(%rsi), %xmm4
  vinserti128 $1, 308(%rsi), %ymm4, %ymm6
  vmovdqu 162(%rsi), %xmm1
  vpsrld $14, %ymm3, %ymm7
  vpshufb Ldsa_avx2_c26(%rip), %ymm11, %ymm4
  vpshufb Ldsa_avx2_c29(%rip), %ymm6, %ymm12
  vinserti128 $1, 164(%rsi), %ymm1, %ymm10
  vpsllvd Ldsa_avx2_c27(%rip), %ymm4, %ymm4
  vpsllvd Ldsa_avx2_c27(%rip), %ymm12, %ymm6
  vpsrld $14, %ymm6, %ymm6
  vmovdqu 144(%rsi), %xmm15
  vpsllvd Ldsa_avx2_c27(%rip), %ymm2, %ymm13
  vpsrld $14, %ymm13, %ymm3
  vpsrld $14, %ymm4, %ymm12
  vpshufb Ldsa_avx2_c29(%rip), %ymm10, %ymm2
  vpsllvd Ldsa_avx2_c27(%rip), %ymm2, %ymm13
  vinserti128 $1, 148(%rsi), %ymm15, %ymm10
  vmovdqu (%rsi), %xmm8
  vpsubd %ymm7, %ymm14, %ymm7
  vpsrld $14, %ymm13, %ymm15
  vmovdqu 18(%rsi), %xmm0
  vinserti128 $1, 20(%rsi), %ymm0, %ymm4
  vpshufb Ldsa_avx2_c29(%rip), %ymm4, %ymm11
  vpshufb Ldsa_avx2_c26(%rip), %ymm10, %ymm10
  vpsllvd Ldsa_avx2_c27(%rip), %ymm10, %ymm10
  vpsrld $14, %ymm10, %ymm2
  vpsubd %ymm2, %ymm14, %ymm1
  vinserti128 $1, 4(%rsi), %ymm8, %ymm8
  vpshufb Ldsa_avx2_c26(%rip), %ymm8, %ymm10
  vpsllvd Ldsa_avx2_c27(%rip), %ymm10, %ymm13
  vpsllvd Ldsa_avx2_c27(%rip), %ymm11, %ymm11
  vpsrld $14, %ymm11, %ymm4
  vpsubd %ymm4, %ymm14, %ymm4
  vpsubd %ymm3, %ymm14, %ymm3
  vpsubd %ymm12, %ymm14, %ymm2
  vpsubd %ymm6, %ymm14, %ymm6
  vpsrld $14, %ymm13, %ymm8
  vpsubd %ymm15, %ymm14, %ymm5
  vpsubd %ymm8, %ymm14, %ymm0
  callq fastpq_dsa_opening_avx2
  addq $36, %rsi
  decl %eax
  jne Lfastpq_dsa_mask_ntt17_avx2_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx2
FASTP_END fastpq_dsa_mask_ntt17_avx2

FASTP_TEXT fastpq_dsa_z_by17_avx2
/* (out, packed, scratch): the hat of 2^17 less fields of 18 bits. Returns 1 if an entry is larger than rax. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_z_by17_avx2
  vmovdqa Ldsa_avx2_c28(%rip), %ymm14
  vmovd %eax, %xmm0
  vpxor %ymm15, %ymm15, %ymm15
  movl $4, %eax
  vpbroadcastd %xmm0, %ymm0
  vmovdqa %ymm0, (%rdx)
  .p2align 4
Lfastpq_dsa_z_by17_avx2_opening:
  vmovdqu 288(%rsi), %xmm11
  vmovdqu 450(%rsi), %xmm4
  vinserti128 $1, 452(%rsi), %ymm4, %ymm9
  vmovdqu (%rsi), %xmm13
  vinserti128 $1, 4(%rsi), %ymm13, %ymm13
  vinserti128 $1, 292(%rsi), %ymm11, %ymm8
  vmovdqu 162(%rsi), %xmm1
  vpshufb Ldsa_avx2_c26(%rip), %ymm13, %ymm13
  vinserti128 $1, 164(%rsi), %ymm1, %ymm7
  vpshufb Ldsa_avx2_c29(%rip), %ymm7, %ymm5
  vpshufb Ldsa_avx2_c29(%rip), %ymm9, %ymm3
  vpsllvd Ldsa_avx2_c27(%rip), %ymm3, %ymm1
  vmovdqu 306(%rsi), %xmm3
  vmovdqu 18(%rsi), %xmm4
  vpsllvd Ldsa_avx2_c27(%rip), %ymm5, %ymm5
  vinserti128 $1, 20(%rsi), %ymm4, %ymm9
  vpsllvd Ldsa_avx2_c27(%rip), %ymm13, %ymm13
  vpsrld $14, %ymm1, %ymm12
  vpsrld $14, %ymm5, %ymm5
  vpsubd %ymm5, %ymm14, %ymm5
  vpshufb Ldsa_avx2_c26(%rip), %ymm8, %ymm1
  vpsllvd Ldsa_avx2_c27(%rip), %ymm1, %ymm6
  vmovdqu 432(%rsi), %xmm10
  vmovdqu 144(%rsi), %xmm0
  vinserti128 $1, 148(%rsi), %ymm0, %ymm11
  vpshufb Ldsa_avx2_c26(%rip), %ymm11, %ymm11
  vpsllvd Ldsa_avx2_c27(%rip), %ymm11, %ymm2
  vpsrld $14, %ymm2, %ymm7
  vpsubd %ymm7, %ymm14, %ymm1
  vpabsd %ymm1, %ymm11
  vpsrld $14, %ymm13, %ymm13
  vinserti128 $1, 436(%rsi), %ymm10, %ymm10
  vpshufb Ldsa_avx2_c29(%rip), %ymm9, %ymm4
  vpsubd %ymm13, %ymm14, %ymm0
  vpsrld $14, %ymm6, %ymm2
  vpabsd %ymm0, %ymm13
  vpsllvd Ldsa_avx2_c27(%rip), %ymm4, %ymm4
  vpshufb Ldsa_avx2_c26(%rip), %ymm10, %ymm9
  vpsllvd Ldsa_avx2_c27(%rip), %ymm9, %ymm9
  vpcmpgtd (%rdx), %ymm13, %ymm6
  vpor %ymm6, %ymm15, %ymm15
  vpsubd %ymm12, %ymm14, %ymm7
  vpabsd %ymm5, %ymm8
  vpsrld $14, %ymm9, %ymm9
  vpcmpgtd (%rdx), %ymm11, %ymm11
  vpor %ymm11, %ymm15, %ymm15
  vpsubd %ymm2, %ymm14, %ymm2
  vpabsd %ymm2, %ymm10
  vinserti128 $1, 308(%rsi), %ymm3, %ymm6
  vpsubd %ymm9, %ymm14, %ymm3
  vpabsd %ymm3, %ymm13
  vpsrld $14, %ymm4, %ymm4
  vpcmpgtd (%rdx), %ymm10, %ymm11
  vpor %ymm11, %ymm15, %ymm15
  vpabsd %ymm7, %ymm12
  vpshufb Ldsa_avx2_c29(%rip), %ymm6, %ymm6
  vpsllvd Ldsa_avx2_c27(%rip), %ymm6, %ymm11
  vpsrld $14, %ymm11, %ymm11
  vpsubd %ymm11, %ymm14, %ymm6
  vpcmpgtd (%rdx), %ymm8, %ymm9
  vpcmpgtd (%rdx), %ymm13, %ymm13
  vpor %ymm13, %ymm15, %ymm15
  vpcmpgtd (%rdx), %ymm12, %ymm12
  vpsubd %ymm4, %ymm14, %ymm4
  vpabsd %ymm4, %ymm10
  vpcmpgtd (%rdx), %ymm10, %ymm10
  vpor %ymm10, %ymm15, %ymm15
  vpabsd %ymm6, %ymm11
  vpor %ymm9, %ymm15, %ymm9
  vpcmpgtd (%rdx), %ymm11, %ymm11
  vpor %ymm11, %ymm9, %ymm10
  vpor %ymm12, %ymm10, %ymm15
  callq fastpq_dsa_opening_avx2
  addq $36, %rsi
  decl %eax
  jne Lfastpq_dsa_z_by17_avx2_opening
  vpmovmskb %ymm15, %eax
  subq $256, %rdi
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  jmp fastpq_dsa_transform_avx2
FASTP_END fastpq_dsa_z_by17_avx2

FASTP_TEXT fastpq_dsa_mask_ntt19_avx2
/* (out, packed, scratch): the hat of 2^19 less fields of 20 bits. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_mask_ntt19_avx2
  vmovdqa Ldsa_avx2_c32(%rip), %ymm14
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_mask_ntt19_avx2_opening:
  vmovdqu 340(%rsi), %xmm5
  vinserti128 $1, 344(%rsi), %ymm5, %ymm12
  vpshufb Ldsa_avx2_c33(%rip), %ymm12, %ymm12
  vmovdqu 480(%rsi), %xmm2
  vinserti128 $1, 485(%rsi), %ymm2, %ymm0
  vpshufb Ldsa_avx2_c30(%rip), %ymm0, %ymm7
  vmovdqu 320(%rsi), %xmm3
  vmovdqu 500(%rsi), %xmm15
  vinserti128 $1, 325(%rsi), %ymm3, %ymm1
  vmovdqu 180(%rsi), %xmm8
  vinserti128 $1, 184(%rsi), %ymm8, %ymm3
  vpshufb Ldsa_avx2_c33(%rip), %ymm3, %ymm6
  vpsllvd Ldsa_avx2_c31(%rip), %ymm7, %ymm4
  vpsllvd Ldsa_avx2_c31(%rip), %ymm12, %ymm12
  vpsrld $12, %ymm12, %ymm7
  vinserti128 $1, 504(%rsi), %ymm15, %ymm13
  vpshufb Ldsa_avx2_c30(%rip), %ymm1, %ymm11
  vpsllvd Ldsa_avx2_c31(%rip), %ymm6, %ymm0
  vpsllvd Ldsa_avx2_c31(%rip), %ymm11, %ymm2
  vmovdqu 160(%rsi), %xmm12
  vmovdqu 20(%rsi), %xmm11
  vinserti128 $1, 165(%rsi), %ymm12, %ymm5
  vpshufb Ldsa_avx2_c30(%rip), %ymm5, %ymm12
  vmovdqu (%rsi), %xmm15
  vpsllvd Ldsa_avx2_c31(%rip), %ymm12, %ymm9
  vpsrld $12, %ymm2, %ymm10
  vpsubd %ymm10, %ymm14, %ymm2
  vpsrld $12, %ymm0, %ymm6
  vpsubd %ymm6, %ymm14, %ymm5
  vinserti128 $1, 5(%rsi), %ymm15, %ymm0
  vpsrld $12, %ymm9, %ymm1
  vpsrld $12, %ymm4, %ymm4
  vpshufb Ldsa_avx2_c30(%rip), %ymm0, %ymm9
  vpshufb Ldsa_avx2_c33(%rip), %ymm13, %ymm13
  vpsllvd Ldsa_avx2_c31(%rip), %ymm13, %ymm0
  vpsubd %ymm4, %ymm14, %ymm3
  vinserti128 $1, 24(%rsi), %ymm11, %ymm12
  vpshufb Ldsa_avx2_c33(%rip), %ymm12, %ymm4
  vpsrld $12, %ymm0, %ymm15
  vpsllvd Ldsa_avx2_c31(%rip), %ymm9, %ymm11
  vpsrld $12, %ymm11, %ymm11
  vpsubd %ymm11, %ymm14, %ymm0
  vpsllvd Ldsa_avx2_c31(%rip), %ymm4, %ymm4
  vpsrld $12, %ymm4, %ymm11
  vpsubd %ymm11, %ymm14, %ymm4
  vpsubd %ymm7, %ymm14, %ymm6
  vpsubd %ymm1, %ymm14, %ymm1
  vpsubd %ymm15, %ymm14, %ymm7
  callq fastpq_dsa_opening_avx2
  addq $40, %rsi
  decl %eax
  jne Lfastpq_dsa_mask_ntt19_avx2_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx2
FASTP_END fastpq_dsa_mask_ntt19_avx2

FASTP_TEXT fastpq_dsa_z_by19_avx2
/* (out, packed, scratch): the hat of 2^19 less fields of 20 bits. Returns 1 if an entry is larger than rax. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_z_by19_avx2
  vmovdqa Ldsa_avx2_c32(%rip), %ymm14
  vmovd %eax, %xmm10
  vpxor %ymm15, %ymm15, %ymm15
  movl $4, %eax
  vpbroadcastd %xmm10, %ymm11
  vmovdqa %ymm11, (%rdx)
  .p2align 4
Lfastpq_dsa_z_by19_avx2_opening:
  vmovdqu 160(%rsi), %xmm13
  vinserti128 $1, 165(%rsi), %ymm13, %ymm2
  vmovdqu 320(%rsi), %xmm1
  vinserti128 $1, 325(%rsi), %ymm1, %ymm4
  vmovdqu 480(%rsi), %xmm6
  vinserti128 $1, 485(%rsi), %ymm6, %ymm8
  vpshufb Ldsa_avx2_c30(%rip), %ymm8, %ymm7
  vmovdqu (%rsi), %xmm12
  vinserti128 $1, 5(%rsi), %ymm12, %ymm9
  vpshufb Ldsa_avx2_c30(%rip), %ymm9, %ymm6
  vpsllvd Ldsa_avx2_c31(%rip), %ymm6, %ymm10
  vpshufb Ldsa_avx2_c30(%rip), %ymm4, %ymm6
  vpsrld $12, %ymm10, %ymm9
  vpsubd %ymm9, %ymm14, %ymm0
  vpsllvd Ldsa_avx2_c31(%rip), %ymm7, %ymm3
  vpsrld $12, %ymm3, %ymm3
  vpabsd %ymm0, %ymm11
  vpcmpgtd (%rdx), %ymm11, %ymm11
  vpsllvd Ldsa_avx2_c31(%rip), %ymm6, %ymm7
  vpor %ymm11, %ymm15, %ymm11
  vmovdqu 180(%rsi), %xmm13
  vpshufb Ldsa_avx2_c30(%rip), %ymm2, %ymm12
  vpsubd %ymm3, %ymm14, %ymm3
  vpsllvd Ldsa_avx2_c31(%rip), %ymm12, %ymm12
  vpsrld $12, %ymm12, %ymm12
  vmovdqu 340(%rsi), %xmm15
  vmovdqu 500(%rsi), %xmm6
  vinserti128 $1, 504(%rsi), %ymm6, %ymm10
  vpsubd %ymm12, %ymm14, %ymm1
  vpabsd %ymm1, %ymm4
  vmovdqu 20(%rsi), %xmm6
  vinserti128 $1, 24(%rsi), %ymm6, %ymm6
  vpshufb Ldsa_avx2_c33(%rip), %ymm10, %ymm10
  vpsrld $12, %ymm7, %ymm8
  vpsubd %ymm8, %ymm14, %ymm2
  vinserti128 $1, 344(%rsi), %ymm15, %ymm5
  vpshufb Ldsa_avx2_c33(%rip), %ymm6, %ymm9
  vpabsd %ymm2, %ymm8
  vpcmpgtd (%rdx), %ymm8, %ymm15
  vpsllvd Ldsa_avx2_c31(%rip), %ymm10, %ymm12
  vpsrld $12, %ymm12, %ymm12
  vpsubd %ymm12, %ymm14, %ymm7
  vpabsd %ymm7, %ymm12
  vpabsd %ymm3, %ymm8
  vpshufb Ldsa_avx2_c33(%rip), %ymm5, %ymm10
  vpsllvd Ldsa_avx2_c31(%rip), %ymm10, %ymm6
  vpsrld $12, %ymm6, %ymm6
  vpsllvd Ldsa_avx2_c31(%rip), %ymm9, %ymm9
  vpsrld $12, %ymm9, %ymm10
  vpsubd %ymm6, %ymm14, %ymm6
  vpcmpgtd (%rdx), %ymm4, %ymm9
  vpsubd %ymm10, %ymm14, %ymm4
  vpcmpgtd (%rdx), %ymm8, %ymm8
  vpor %ymm9, %ymm11, %ymm11
  vpor %ymm15, %ymm11, %ymm11
  vpcmpgtd (%rdx), %ymm12, %ymm12
  vpor %ymm8, %ymm11, %ymm11
  vinserti128 $1, 184(%rsi), %ymm13, %ymm5
  vpabsd %ymm4, %ymm9
  vpcmpgtd (%rdx), %ymm9, %ymm13
  vpabsd %ymm6, %ymm9
  vpshufb Ldsa_avx2_c33(%rip), %ymm5, %ymm8
  vpsllvd Ldsa_avx2_c31(%rip), %ymm8, %ymm5
  vpsrld $12, %ymm5, %ymm15
  vpsubd %ymm15, %ymm14, %ymm5
  vpabsd %ymm5, %ymm8
  vpcmpgtd (%rdx), %ymm8, %ymm8
  vpor %ymm13, %ymm11, %ymm13
  vpor %ymm8, %ymm13, %ymm15
  vpcmpgtd (%rdx), %ymm9, %ymm10
  vpor %ymm10, %ymm15, %ymm10
  vpor %ymm12, %ymm10, %ymm15
  callq fastpq_dsa_opening_avx2
  addq $40, %rsi
  decl %eax
  jne Lfastpq_dsa_z_by19_avx2_opening
  vpmovmskb %ymm15, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx2
FASTP_END fastpq_dsa_z_by19_avx2

FASTP_TEXT fastpq_dsa_prepare_t1_avx2
/* (out, packed, scratch): the hat of fields of 10 bits. For public data. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t1_avx2
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_prepare_t1_avx2_opening:
  vbroadcasti128 240(%rsi), %ymm8
  vbroadcasti128 84(%rsi), %ymm12
  vbroadcasti128 160(%rsi), %ymm6
  vpshufb Ldsa_avx2_c34(%rip), %ymm6, %ymm15
  vbroadcasti128 244(%rsi), %ymm11
  vbroadcasti128 164(%rsi), %ymm1
  vpsllvd Ldsa_avx2_c27(%rip), %ymm15, %ymm0
  vpshufb Ldsa_avx2_c34(%rip), %ymm8, %ymm15
  vpsllvd Ldsa_avx2_c27(%rip), %ymm15, %ymm6
  vbroadcasti128 80(%rsi), %ymm9
  vpsrld $22, %ymm0, %ymm2
  vpshufb Ldsa_avx2_c34(%rip), %ymm9, %ymm5
  vpshufb Ldsa_avx2_c35(%rip), %ymm11, %ymm0
  vpshufb Ldsa_avx2_c35(%rip), %ymm1, %ymm1
  vbroadcasti128 4(%rsi), %ymm10
  vpshufb Ldsa_avx2_c35(%rip), %ymm10, %ymm8
  vpsllvd Ldsa_avx2_c27(%rip), %ymm1, %ymm14
  vpsllvd Ldsa_avx2_c27(%rip), %ymm8, %ymm10
  vpsrld $22, %ymm6, %ymm3
  vpsrld $22, %ymm14, %ymm6
  vbroadcasti128 (%rsi), %ymm11
  vpshufb Ldsa_avx2_c34(%rip), %ymm11, %ymm9
  vpsllvd Ldsa_avx2_c27(%rip), %ymm5, %ymm8
  vpsllvd Ldsa_avx2_c27(%rip), %ymm0, %ymm7
  vpsrld $22, %ymm8, %ymm1
  vpsrld $22, %ymm10, %ymm4
  vpsllvd Ldsa_avx2_c27(%rip), %ymm9, %ymm13
  vpsrld $22, %ymm13, %ymm0
  vpshufb Ldsa_avx2_c35(%rip), %ymm12, %ymm12
  vpsllvd Ldsa_avx2_c27(%rip), %ymm12, %ymm15
  vpsrld $22, %ymm15, %ymm5
  vpsrld $22, %ymm7, %ymm7
  callq fastpq_dsa_opening_avx2
  addq $20, %rsi
  decl %eax
  jne Lfastpq_dsa_prepare_t1_avx2_opening
  subq $256, %rdi
  jmp fastpq_dsa_transform_avx2
FASTP_END fastpq_dsa_prepare_t1_avx2

FASTP_TEXT fastpq_dsa_prepare_t0_avx2
/* (out, packed): the tail t0, -t0, t0, 1536 bytes. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_prepare_t0_avx2
  vmovdqa Ldsa_avx2_c39(%rip), %ymm0
  movl $4, %eax
  .p2align 4
Lfastpq_dsa_prepare_t0_avx2_entries:
  vbroadcasti128 (%rsi), %ymm10
  vbroadcasti128 10(%rsi), %ymm8
  vbroadcasti128 23(%rsi), %ymm7
  vbroadcasti128 36(%rsi), %ymm5
  vpshufb Ldsa_avx2_c38(%rip), %ymm8, %ymm6
  vpshufb Ldsa_avx2_c36(%rip), %ymm10, %ymm3
  vpsllvd Ldsa_avx2_c37(%rip), %ymm6, %ymm6
  vpsllvd Ldsa_avx2_c37(%rip), %ymm3, %ymm10
  vbroadcasti128 62(%rsi), %ymm14
  vpsrld $19, %ymm6, %ymm11
  vpshufb Ldsa_avx2_c38(%rip), %ymm5, %ymm1
  vpshufb Ldsa_avx2_c38(%rip), %ymm7, %ymm8
  vpshufb Ldsa_avx2_c38(%rip), %ymm14, %ymm14
  vpsllvd Ldsa_avx2_c37(%rip), %ymm8, %ymm2
  vpsrld $19, %ymm2, %ymm7
  vpsrld $19, %ymm10, %ymm9
  vbroadcasti128 49(%rsi), %ymm3
  vpshufb Ldsa_avx2_c38(%rip), %ymm3, %ymm15
  vbroadcasti128 75(%rsi), %ymm3
  vpackusdw %ymm11, %ymm9, %ymm11
  vpermq $216, %ymm11, %ymm9
  vpsubw %ymm9, %ymm0, %ymm10
  vmovdqa %ymm10, (%rdi)
  vbroadcasti128 88(%rsi), %ymm13
  vpsllvd Ldsa_avx2_c37(%rip), %ymm1, %ymm8
  vpsrld $19, %ymm8, %ymm4
  vpackusdw %ymm4, %ymm7, %ymm11
  vmovdqa %ymm10, 1024(%rdi)
  vpshufb Ldsa_avx2_c38(%rip), %ymm3, %ymm12
  vpshufb Ldsa_avx2_c38(%rip), %ymm13, %ymm8
  vpsllvd Ldsa_avx2_c37(%rip), %ymm8, %ymm4
  vpermq $216, %ymm11, %ymm2
  vpsubw %ymm2, %ymm0, %ymm10
  vmovdqa %ymm10, 32(%rdi)
  vpsllvd Ldsa_avx2_c37(%rip), %ymm15, %ymm3
  vpsllvd Ldsa_avx2_c37(%rip), %ymm14, %ymm5
  vpsrld $19, %ymm3, %ymm6
  vpsrld $19, %ymm5, %ymm13
  vpackusdw %ymm13, %ymm6, %ymm7
  vmovdqa %ymm10, 1056(%rdi)
  vpermq $216, %ymm7, %ymm15
  vpsubw %ymm15, %ymm0, %ymm10
  vpsubw Ldsa_avx2_c39(%rip), %ymm15, %ymm5
  vpsrld $19, %ymm4, %ymm6
  vmovdqa %ymm10, 64(%rdi)
  vpsubw Ldsa_avx2_c39(%rip), %ymm9, %ymm9
  vpsllvd Ldsa_avx2_c37(%rip), %ymm12, %ymm4
  vmovdqa %ymm9, 512(%rdi)
  vmovdqa %ymm10, 1088(%rdi)
  vpsrld $19, %ymm4, %ymm11
  vpackusdw %ymm6, %ymm11, %ymm6
  vpermq $216, %ymm6, %ymm12
  vpsubw Ldsa_avx2_c39(%rip), %ymm12, %ymm6
  vpsubw %ymm12, %ymm0, %ymm13
  vmovdqa %ymm6, 608(%rdi)
  vmovdqa %ymm13, 96(%rdi)
  vpsubw Ldsa_avx2_c39(%rip), %ymm2, %ymm11
  vmovdqa %ymm5, 576(%rdi)
  vmovdqa %ymm11, 544(%rdi)
  addq $104, %rsi
  vmovdqa %ymm13, 1120(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_prepare_t0_avx2_entries
  retq
FASTP_END fastpq_dsa_prepare_t0_avx2

FASTP_TEXT fastpq_dsa_tail_product_avx2
/* Stores -c t0 in 32 bits at r11, from the r8 + 7 rax addresses at r9, each plus r10; r8 <= 7. rdi, rsi and rdx are preserved, r11 is advanced.
 * Seven terms fit in 16 bits. Over such groups g, the sum of g modulo 2^16 and the sum of g >> 4 determine the full sum. */
  .p2align 6
FASTP_STATIC fastpq_dsa_tail_product_avx2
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
  movl $4, %ecx
  .p2align 4
Lfastpq_dsa_tail_product_avx2_part:
  movq %r8, %rbp
  vpxor %ymm3, %ymm3, %ymm3
  vpxor %ymm0, %ymm0, %ymm0
  movq %r9, %rbx
  vpxor %ymm2, %ymm2, %ymm2
  vpxor %ymm1, %ymm1, %ymm1
  .p2align 4
Lfastpq_dsa_tail_product_avx2_first:
  vmovq (%rbx), %xmm9
  vmovq %xmm9, %r15
  addq $8, %rbx
  addq %r10, %r15
  vpaddw 64(%r15), %ymm2, %ymm2
  vpaddw 32(%r15), %ymm1, %ymm1
  vpaddw 96(%r15), %ymm3, %ymm3
  vpaddw (%r15), %ymm0, %ymm0
  decl %ebp
  jne Lfastpq_dsa_tail_product_avx2_first
  movq %rax, %rbp
  vpsraw $4, %ymm3, %ymm7
  vpsraw $4, %ymm1, %ymm5
  vpsraw $4, %ymm0, %ymm4
  vpsraw $4, %ymm2, %ymm6
  .p2align 4
Lfastpq_dsa_tail_product_avx2_group:
  vmovq 8(%rbx), %xmm9
  vmovq (%rbx), %xmm10
  vmovq 32(%rbx), %xmm14
  vmovq %xmm10, %r15
  vmovq %xmm14, %r12
  vmovq 16(%rbx), %xmm12
  vmovq %xmm9, %r13
  vmovq %xmm12, %r14
  vmovq 24(%rbx), %xmm11
  addq %r10, %r12
  addq %r10, %r13
  vmovq 40(%rbx), %xmm12
  addq %r10, %r14
  addq %r10, %r15
  vmovdqu 64(%r15), %ymm13
  vpaddw 64(%r13), %ymm13, %ymm13
  vmovdqu 96(%r15), %ymm10
  vmovdqu (%r15), %ymm8
  vmovdqu 32(%r15), %ymm9
  vmovq %xmm11, %r15
  vpaddw 96(%r13), %ymm10, %ymm14
  vpaddw 96(%r14), %ymm14, %ymm10
  vmovq 48(%rbx), %xmm14
  addq %r10, %r15
  vpaddw (%r13), %ymm8, %ymm8
  vpaddw 32(%r13), %ymm9, %ymm9
  vmovq %xmm12, %r13
  vpaddw (%r14), %ymm8, %ymm8
  addq %r10, %r13
  addq $56, %rbx
  vpaddw 64(%r14), %ymm13, %ymm13
  vpaddw 96(%r15), %ymm10, %ymm12
  vpaddw 32(%r14), %ymm9, %ymm11
  vmovq %xmm14, %r14
  vpaddw 96(%r12), %ymm12, %ymm10
  vpaddw 64(%r15), %ymm13, %ymm13
  vpaddw (%r15), %ymm8, %ymm9
  vpaddw 96(%r13), %ymm10, %ymm12
  addq %r10, %r14
  vpaddw 96(%r14), %ymm12, %ymm10
  vpaddw %ymm10, %ymm3, %ymm3
  vpaddw 64(%r12), %ymm13, %ymm13
  vpaddw 64(%r13), %ymm13, %ymm8
  vpaddw 64(%r14), %ymm8, %ymm14
  vpaddw 32(%r15), %ymm11, %ymm13
  vpaddw %ymm14, %ymm2, %ymm2
  vpaddw (%r12), %ymm9, %ymm8
  vpsraw $4, %ymm14, %ymm9
  vpaddw %ymm9, %ymm6, %ymm6
  vpaddw 32(%r12), %ymm13, %ymm11
  vpaddw 32(%r13), %ymm11, %ymm14
  vpaddw 32(%r14), %ymm14, %ymm12
  vpaddw %ymm12, %ymm1, %ymm1
  vpsraw $4, %ymm10, %ymm10
  vpaddw (%r13), %ymm8, %ymm8
  vpaddw (%r14), %ymm8, %ymm8
  vpsraw $4, %ymm8, %ymm14
  vpaddw %ymm14, %ymm4, %ymm4
  vpaddw %ymm8, %ymm0, %ymm0
  vpsraw $4, %ymm12, %ymm11
  vpaddw %ymm11, %ymm5, %ymm5
  vpaddw %ymm10, %ymm7, %ymm7
  decl %ebp
  jne Lfastpq_dsa_tail_product_avx2_group
  vpsllw $4, %ymm5, %ymm12
  vpermq $216, %ymm7, %ymm9
  vpsllw $4, %ymm7, %ymm8
  vpermq $216, %ymm6, %ymm13
  vpsllw $4, %ymm4, %ymm11
  vpsubw %ymm11, %ymm0, %ymm14
  addq $128, %r10
  vpsubw %ymm12, %ymm1, %ymm1
  vpermq $216, %ymm14, %ymm14
  vpsubw %ymm8, %ymm3, %ymm8
  vpermq $216, %ymm8, %ymm11
  vpermq $216, %ymm4, %ymm8
  vpermq $216, %ymm1, %ymm1
  vpsllw $4, %ymm6, %ymm10
  vpsubw %ymm10, %ymm2, %ymm10
  vpermq $216, %ymm10, %ymm0
  vpunpcklwd %ymm13, %ymm0, %ymm10
  vpunpckhwd %ymm8, %ymm14, %ymm4
  vpermq $216, %ymm5, %ymm6
  vpunpcklwd %ymm8, %ymm14, %ymm7
  vpunpcklwd %ymm6, %ymm1, %ymm2
  vpunpckhwd %ymm6, %ymm1, %ymm14
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm7, %ymm7
  vmovdqa %ymm7, (%r11)
  vpunpcklwd %ymm9, %ymm11, %ymm8
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm14, %ymm3
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm2, %ymm12
  vmovdqa %ymm12, 64(%r11)
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm4, %ymm12
  vmovdqa %ymm3, 96(%r11)
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm8, %ymm6
  vmovdqa %ymm6, 192(%r11)
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm10, %ymm14
  vpunpckhwd %ymm9, %ymm11, %ymm2
  vmovdqa %ymm12, 32(%r11)
  vpunpckhwd %ymm13, %ymm0, %ymm1
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm1, %ymm10
  vmovdqa %ymm10, 160(%r11)
  vpmaddwd Ldsa_avx2_c40(%rip), %ymm2, %ymm5
  vmovdqa %ymm5, 224(%r11)
  vmovdqa %ymm14, 128(%r11)
  addq $256, %r11
  decl %ecx
  jne Lfastpq_dsa_tail_product_avx2_part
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
FASTP_END fastpq_dsa_tail_product_avx2

FASTP_TEXT fastpq_dsa_verify_c_avx2
/* (out, unused, tails, scratch, terms): the transform of -2^13 c as poly, followed by the address tails. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_c_avx2
  vmovdqu (%r8), %ymm0
  vmovdqu 32(%r8), %ymm1
  movq %rdx, 1024(%rdi)
  movq %rdi, %r10
  vmovdqu 64(%r8), %ymm2
  vmovdqu 96(%r8), %ymm3
  movl $4, %eax
  vmovdqu 128(%r8), %ymm4
  vmovdqu 160(%r8), %ymm5
  vmovdqu 192(%r8), %ymm6
  vmovdqu 224(%r8), %ymm7
  vpshufb Ldsa_avx2_c25(%rip), %ymm0, %ymm0
  vpshufb Ldsa_avx2_c25(%rip), %ymm1, %ymm1
  vpshufb Ldsa_avx2_c25(%rip), %ymm2, %ymm2
  vpshufb Ldsa_avx2_c25(%rip), %ymm3, %ymm3
  vpshufb Ldsa_avx2_c25(%rip), %ymm4, %ymm4
  vpshufb Ldsa_avx2_c25(%rip), %ymm5, %ymm5
  vpshufb Ldsa_avx2_c25(%rip), %ymm6, %ymm6
  vpshufb Ldsa_avx2_c25(%rip), %ymm7, %ymm7
  vmovdqa %ymm0, (%rcx)
  vmovdqa %ymm1, 32(%rcx)
  vmovdqa %ymm2, 64(%rcx)
  vmovdqa %ymm3, 96(%rcx)
  vmovdqa %ymm4, 128(%rcx)
  vmovdqa %ymm5, 160(%rcx)
  vmovdqa %ymm6, 192(%rcx)
  vmovdqa %ymm7, 224(%rcx)
  .p2align 4
Lfastpq_dsa_verify_c_avx2_opening:
  vpmovsxbd (%rcx), %ymm0
  vpmovsxbd 64(%rcx), %ymm1
  vpmovsxbd 128(%rcx), %ymm2
  vpmovsxbd 192(%rcx), %ymm3
  vpmovsxbd 8(%rcx), %ymm4
  vpmovsxbd 72(%rcx), %ymm5
  vpmovsxbd 136(%rcx), %ymm6
  vpmovsxbd 200(%rcx), %ymm7
  vpmulld Ldsa_avx2_c41(%rip), %ymm0, %ymm0
  vpmulld Ldsa_avx2_c41(%rip), %ymm1, %ymm1
  vpmulld Ldsa_avx2_c41(%rip), %ymm2, %ymm2
  vpmulld Ldsa_avx2_c41(%rip), %ymm3, %ymm3
  vpmulld Ldsa_avx2_c41(%rip), %ymm4, %ymm4
  vpmulld Ldsa_avx2_c41(%rip), %ymm5, %ymm5
  vpmulld Ldsa_avx2_c41(%rip), %ymm6, %ymm6
  vpmulld Ldsa_avx2_c41(%rip), %ymm7, %ymm7
  callq fastpq_dsa_opening_avx2
  addq $16, %rcx
  decl %eax
  jne Lfastpq_dsa_verify_c_avx2_opening
  subq $256, %rdi
  callq fastpq_dsa_transform_avx2
  movl $16, %eax
  .p2align 4
Lfastpq_dsa_verify_c_avx2_pairs:
  vmovdqa (%r10), %ymm0
  vmovdqa 32(%r10), %ymm1
  vmovsldup %ymm1, %ymm2
  vmovshdup %ymm0, %ymm3
  vpblendd $170, %ymm2, %ymm0, %ymm0
  vpblendd $170, %ymm1, %ymm3, %ymm1
  vmovdqa %ymm0, (%r10)
  vmovdqa %ymm1, 32(%r10)
  addq $64, %r10
  decl %eax
  jne Lfastpq_dsa_verify_c_avx2_pairs
  retq
FASTP_END fastpq_dsa_verify_c_avx2

FASTP_TEXT fastpq_dsa_aim_avx2
/* (out, offsets, first): 64 addresses, first plus the offset. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_aim_avx2
  vmovq %rdx, %xmm0
  movl $4, %eax
  vpbroadcastq %xmm0, %ymm0
  .p2align 4
Lfastpq_dsa_aim_avx2_terms:
  vpmovzxwq (%rsi), %ymm1
  vpmovzxwq 8(%rsi), %ymm2
  vpmovzxwq 16(%rsi), %ymm3
  vpmovzxwq 24(%rsi), %ymm4
  addq $32, %rsi
  vpaddq %ymm0, %ymm1, %ymm1
  vpaddq %ymm0, %ymm2, %ymm2
  vmovdqa %ymm1, (%rdi)
  vpaddq %ymm0, %ymm3, %ymm1
  vmovdqa %ymm2, 32(%rdi)
  vpaddq %ymm0, %ymm4, %ymm2
  vmovdqa %ymm1, 64(%rdi)
  vmovdqa %ymm2, 96(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_aim_avx2_terms
  lfence
  retq
FASTP_END fastpq_dsa_aim_avx2

FASTP_TEXT fastpq_dsa_hint_c_avx2
/* (out, offsets, first): 64 addresses, first plus twice the offset. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_hint_c_avx2
  vmovq %rdx, %xmm0
  movl $4, %eax
  vpbroadcastq %xmm0, %ymm0
  .p2align 4
Lfastpq_dsa_hint_c_avx2_terms:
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
  vmovdqa %ymm1, (%rdi)
  vpaddq %ymm4, %ymm4, %ymm1
  vpaddq %ymm0, %ymm3, %ymm3
  vmovdqa %ymm2, 32(%rdi)
  vpaddq %ymm0, %ymm1, %ymm1
  vmovdqa %ymm3, 64(%rdi)
  vmovdqa %ymm1, 96(%rdi)
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_hint_c_avx2_terms
  lfence
  retq
FASTP_END fastpq_dsa_hint_c_avx2

FASTP_TEXT fastpq_dsa_row_avx2
/* The inverse transform of the product of poly at r8 by hat at r9, plus rcx more from rdi and rsi onward, to rdx.
 * Results lie in [0, 1.6 q]. rax, rdx, r10 and r11 are preserved. */
  .p2align 6
FASTP_STATIC fastpq_dsa_row_avx2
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
  vmovdqa Ldsa_avx2_c24(%rip), %ymm0
  leaq Ldsa_avx2_products(%rip), %rbx
  movl $8, %ebp
  .p2align 4
Lfastpq_dsa_row_avx2_products:
  vmovdqu 64(%r9), %ymm4
  vmovdqu 32(%r9), %ymm11
  vmovdqu 96(%r9), %ymm15
  vmovdqu (%r9), %ymm1
  vmovshdup 32(%r8), %ymm6
  vmovshdup %ymm11, %ymm5
  vmovshdup (%r8), %ymm13
  vpmuldq 64(%r8), %ymm4, %ymm10
  vmovshdup %ymm1, %ymm3
  vpmuldq 32(%r8), %ymm3, %ymm8
  vmovshdup %ymm15, %ymm7
  vpmuldq %ymm13, %ymm11, %ymm2
  movq %rdi, %r13
  movq %rcx, %r12
  vmovshdup 96(%r8), %ymm12
  vmovshdup %ymm4, %ymm14
  vpmuldq %ymm6, %ymm5, %ymm6
  vpmuldq 96(%r8), %ymm14, %ymm3
  vmovshdup 64(%r8), %ymm4
  vpmuldq %ymm4, %ymm15, %ymm4
  vpmuldq (%r8), %ymm1, %ymm1
  vpmuldq %ymm12, %ymm7, %ymm5
  movq %rsi, %r14
  .p2align 4
Lfastpq_dsa_row_avx2_terms:
  vmovdqu 96(%r14), %ymm9
  vmovshdup 64(%r13), %ymm7
  vmovshdup %ymm9, %ymm12
  vmovdqu (%r14), %ymm11
  vpmuldq %ymm7, %ymm9, %ymm9
  vmovshdup (%r13), %ymm13
  vmovdqu 32(%r14), %ymm14
  vpaddq %ymm9, %ymm4, %ymm4
  vmovshdup 32(%r13), %ymm15
  vmovshdup %ymm14, %ymm9
  vpmuldq (%r13), %ymm11, %ymm7
  vpmuldq %ymm13, %ymm14, %ymm14
  vmovshdup %ymm11, %ymm11
  vpmuldq %ymm15, %ymm9, %ymm15
  vmovdqu 64(%r14), %ymm9
  vpmuldq 32(%r13), %ymm11, %ymm13
  vmovshdup %ymm9, %ymm11
  vpaddq %ymm14, %ymm2, %ymm2
  vpaddq %ymm7, %ymm1, %ymm1
  vpmuldq 64(%r13), %ymm9, %ymm9
  vmovshdup 96(%r13), %ymm14
  vpmuldq 96(%r13), %ymm11, %ymm11
  vpmuldq %ymm14, %ymm12, %ymm14
  vpaddq %ymm14, %ymm5, %ymm5
  vpaddq %ymm13, %ymm8, %ymm8
  vpaddq %ymm15, %ymm6, %ymm6
  addq $1024, %r14
  vpaddq %ymm11, %ymm3, %ymm3
  vpaddq %ymm9, %ymm10, %ymm10
  addq $1024, %r13
  decq %r12
  jne Lfastpq_dsa_row_avx2_terms
  vpsubq %ymm6, %ymm8, %ymm9
  vpsubq %ymm2, %ymm1, %ymm15
  vpaddq %ymm2, %ymm1, %ymm11
  vpmuldq Ldsa_avx2_c42(%rip), %ymm15, %ymm1
  vpmuldq Ldsa_avx2_c42(%rip), %ymm9, %ymm14
  vpsubq %ymm5, %ymm3, %ymm13
  vpmuldq Ldsa_avx2_c42(%rip), %ymm13, %ymm7
  vpsubq %ymm4, %ymm10, %ymm12
  vpmuldq %ymm0, %ymm7, %ymm2
  vpmuldq Ldsa_avx2_c42(%rip), %ymm12, %ymm7
  vpmuldq %ymm0, %ymm7, %ymm7
  vpmuldq %ymm0, %ymm14, %ymm14
  vpsubq %ymm7, %ymm12, %ymm7
  vpsubq %ymm14, %ymm9, %ymm12
  vpaddq %ymm5, %ymm3, %ymm5
  vpmuldq %ymm0, %ymm1, %ymm14
  addq $128, %r8
  vpmuldq Ldsa_avx2_c42(%rip), %ymm11, %ymm9
  vpsubq %ymm14, %ymm15, %ymm14
  addq $128, %rdi
  vshufps $221, %ymm12, %ymm14, %ymm12
  vpsubq %ymm2, %ymm13, %ymm13
  vmovshdup (%rbx), %ymm15
  vpmuldq Ldsa_avx2_c42(%rip), %ymm5, %ymm1
  vpmuldq (%rbx), %ymm12, %ymm2
  vmovshdup %ymm2, %ymm2
  vpmuldq %ymm0, %ymm9, %ymm9
  vpaddq %ymm6, %ymm8, %ymm8
  vpmuldq Ldsa_avx2_c42(%rip), %ymm8, %ymm3
  vpmuldq %ymm0, %ymm3, %ymm3
  vmovshdup %ymm12, %ymm6
  vpmuldq %ymm15, %ymm6, %ymm14
  vshufps $221, %ymm13, %ymm7, %ymm15
  vpmuldq 64(%rbx), %ymm15, %ymm13
  vmovshdup %ymm13, %ymm13
  vpaddq %ymm4, %ymm10, %ymm7
  vpmuldq Ldsa_avx2_c42(%rip), %ymm7, %ymm4
  vmovshdup %ymm15, %ymm10
  vpsubq %ymm9, %ymm11, %ymm11
  vpblendd $170, %ymm14, %ymm2, %ymm2
  vpsubq %ymm3, %ymm8, %ymm3
  vmovshdup 64(%rbx), %ymm6
  vshufps $221, %ymm3, %ymm11, %ymm3
  vmovdqa %ymm3, (%rdx)
  vpmuldq %ymm6, %ymm10, %ymm10
  vpblendd $170, %ymm10, %ymm13, %ymm13
  vpmulld 96(%rbx), %ymm15, %ymm15
  vpmuldq %ymm0, %ymm1, %ymm14
  vpsubq %ymm14, %ymm5, %ymm14
  vpmulld 32(%rbx), %ymm12, %ymm12
  vpmulld %ymm0, %ymm2, %ymm9
  vpmuldq %ymm0, %ymm4, %ymm8
  addq $128, %rbx
  addq $128, %r9
  vpsubq %ymm8, %ymm7, %ymm8
  vshufps $221, %ymm14, %ymm8, %ymm6
  addq $128, %rsi
  vpsubd %ymm9, %ymm12, %ymm14
  vmovdqa %ymm14, 32(%rdx)
  vpmulld %ymm0, %ymm13, %ymm5
  vpsubd %ymm5, %ymm15, %ymm12
  vmovdqa %ymm6, 64(%rdx)
  vmovdqa %ymm12, 96(%rdx)
  addq $128, %rdx
  decl %ebp
  jne Lfastpq_dsa_row_avx2_products
  subq $1024, %rdx
  leaq Ldsa_avx2_backward(%rip), %rcx
  movl $4, %esi
  .p2align 4
Lfastpq_dsa_row_avx2_backward:
  vmovdqa (%rdx), %ymm2
  vmovdqa 32(%rdx), %ymm6
  vmovdqa 64(%rdx), %ymm15
  vmovdqa 160(%rdx), %ymm1
  vmovshdup 256(%rcx), %ymm9
  vmovshdup 192(%rcx), %ymm13
  vshufps $136, %ymm6, %ymm2, %ymm8
  vshufps $221, %ymm6, %ymm2, %ymm14
  vmovdqa 128(%rdx), %ymm2
  vpsubd %ymm14, %ymm8, %ymm12
  vmovshdup %ymm12, %ymm4
  vpmuldq %ymm13, %ymm4, %ymm4
  vpmuldq 192(%rcx), %ymm12, %ymm11
  vmovdqa 96(%rdx), %ymm10
  vshufps $136, %ymm10, %ymm15, %ymm13
  vshufps $221, %ymm10, %ymm15, %ymm15
  vpsubd %ymm15, %ymm13, %ymm7
  vpaddd %ymm14, %ymm8, %ymm10
  vshufps $221, %ymm1, %ymm2, %ymm6
  vmovshdup %ymm11, %ymm5
  vshufps $136, %ymm1, %ymm2, %ymm1
  vmovshdup 320(%rcx), %ymm2
  vpsubd %ymm6, %ymm1, %ymm3
  vpaddd %ymm6, %ymm1, %ymm1
  vpmuldq 320(%rcx), %ymm3, %ymm14
  vpaddd %ymm15, %ymm13, %ymm8
  vmovdqa 224(%rdx), %ymm15
  vpblendd $170, %ymm4, %ymm5, %ymm11
  vpmuldq 256(%rcx), %ymm7, %ymm13
  vpmulld 224(%rcx), %ymm12, %ymm4
  vmovshdup %ymm3, %ymm12
  vmovshdup %ymm14, %ymm5
  vpmulld %ymm0, %ymm11, %ymm11
  vpsubd %ymm11, %ymm4, %ymm4
  vmovshdup %ymm13, %ymm11
  vmovshdup %ymm7, %ymm13
  vpmulld 288(%rcx), %ymm7, %ymm7
  vpmuldq %ymm2, %ymm12, %ymm14
  vpblendd $170, %ymm14, %ymm5, %ymm12
  vpmulld %ymm0, %ymm12, %ymm14
  vmovdqa 192(%rdx), %ymm2
  vpmuldq %ymm9, %ymm13, %ymm9
  vpmulld 352(%rcx), %ymm3, %ymm5
  vpblendd $170, %ymm9, %ymm11, %ymm9
  vpmulld %ymm0, %ymm9, %ymm3
  vshufps $136, %ymm15, %ymm2, %ymm6
  vpsubd %ymm14, %ymm5, %ymm14
  vperm2i128 $49, %ymm14, %ymm1, %ymm11
  vperm2i128 $32, %ymm14, %ymm1, %ymm5
  vpsubd %ymm3, %ymm7, %ymm9
  vperm2i128 $32, %ymm4, %ymm10, %ymm7
  vperm2i128 $49, %ymm4, %ymm10, %ymm4
  vshufps $221, %ymm15, %ymm2, %ymm13
  vpsubd %ymm13, %ymm6, %ymm12
  vmovshdup %ymm12, %ymm15
  vperm2i128 $49, %ymm9, %ymm8, %ymm10
  vpmuldq 384(%rcx), %ymm12, %ymm2
  vpaddd %ymm11, %ymm5, %ymm3
  vpsubd %ymm11, %ymm5, %ymm11
  vperm2i128 $32, %ymm9, %ymm8, %ymm9
  vmovshdup 384(%rcx), %ymm1
  vpmuldq %ymm1, %ymm15, %ymm8
  vpmulld 416(%rcx), %ymm12, %ymm15
  vpmuldq 576(%rcx), %ymm11, %ymm1
  vmovshdup %ymm2, %ymm2
  vmovshdup %ymm1, %ymm14
  vpsubd %ymm4, %ymm7, %ymm12
  vpaddd %ymm4, %ymm7, %ymm1
  vmovshdup 448(%rcx), %ymm4
  vpsubd %ymm10, %ymm9, %ymm5
  vpblendd $170, %ymm8, %ymm2, %ymm8
  vpaddd %ymm13, %ymm6, %ymm6
  vmovshdup %ymm12, %ymm13
  vpmulld %ymm0, %ymm8, %ymm7
  vpmulld 608(%rcx), %ymm11, %ymm2
  vpsubd %ymm7, %ymm15, %ymm7
  vpmuldq 448(%rcx), %ymm12, %ymm15
  vmovshdup %ymm15, %ymm8
  vpmuldq %ymm4, %ymm13, %ymm4
  vpblendd $170, %ymm4, %ymm8, %ymm8
  vmovshdup %ymm5, %ymm4
  vmovshdup 512(%rcx), %ymm15
  vperm2i128 $49, %ymm7, %ymm6, %ymm13
  vpmuldq %ymm15, %ymm4, %ymm4
  vpmuldq 512(%rcx), %ymm5, %ymm15
  vmovshdup %ymm15, %ymm15
  vpmulld %ymm0, %ymm8, %ymm8
  vpblendd $170, %ymm4, %ymm15, %ymm15
  vpmulld %ymm0, %ymm15, %ymm15
  vpmulld 480(%rcx), %ymm12, %ymm12
  vpaddd %ymm10, %ymm9, %ymm10
  vpsubd %ymm8, %ymm12, %ymm9
  vpmulld 544(%rcx), %ymm5, %ymm8
  vperm2i128 $32, %ymm7, %ymm6, %ymm7
  vmovshdup 576(%rcx), %ymm5
  vpaddd %ymm13, %ymm7, %ymm6
  vpsubd %ymm13, %ymm7, %ymm12
  vpmuldq 640(%rcx), %ymm12, %ymm13
  vmovshdup %ymm11, %ymm11
  vmovshdup %ymm12, %ymm4
  vpmuldq %ymm5, %ymm11, %ymm7
  vshufps $136, %ymm9, %ymm1, %ymm11
  vmovshdup 640(%rcx), %ymm5
  vshufps $221, %ymm9, %ymm1, %ymm1
  vpmulld 672(%rcx), %ymm12, %ymm9
  vpmuldq %ymm5, %ymm4, %ymm12
  vmovshdup %ymm13, %ymm13
  vpblendd $170, %ymm7, %ymm14, %ymm14
  vpaddd %ymm1, %ymm11, %ymm7
  vpsubd %ymm15, %ymm8, %ymm4
  vpmulld %ymm0, %ymm14, %ymm14
  vpsubd %ymm1, %ymm11, %ymm15
  vpblendd $170, %ymm12, %ymm13, %ymm13
  vpmulld %ymm0, %ymm13, %ymm13
  vpsubd %ymm14, %ymm2, %ymm5
  vshufps $221, %ymm4, %ymm10, %ymm2
  vmovshdup %ymm15, %ymm14
  vmovshdup 896(%rcx), %ymm11
  vshufps $136, %ymm4, %ymm10, %ymm8
  vpaddd %ymm2, %ymm8, %ymm12
  vpsubd %ymm2, %ymm8, %ymm4
  vpmuldq 704(%rcx), %ymm15, %ymm2
  vmovshdup %ymm2, %ymm2
  vmovshdup 704(%rcx), %ymm10
  vpaddd %ymm12, %ymm7, %ymm1
  vpmuldq %ymm10, %ymm14, %ymm8
  vshufps $221, %ymm5, %ymm3, %ymm14
  vpsubd %ymm13, %ymm9, %ymm9
  vshufps $221, %ymm9, %ymm6, %ymm13
  vshufps $136, %ymm5, %ymm3, %ymm10
  vshufps $136, %ymm9, %ymm6, %ymm6
  vpsubd %ymm14, %ymm10, %ymm9
  vpaddd %ymm14, %ymm10, %ymm3
  vpsubd %ymm12, %ymm7, %ymm10
  vpsubd %ymm13, %ymm6, %ymm7
  vpblendd $170, %ymm8, %ymm2, %ymm5
  vmovshdup %ymm4, %ymm2
  vmovshdup %ymm7, %ymm8
  vmovshdup 768(%rcx), %ymm14
  vpmuldq %ymm14, %ymm2, %ymm12
  vpmuldq %ymm11, %ymm8, %ymm14
  vpmuldq 768(%rcx), %ymm4, %ymm11
  vpmulld 800(%rcx), %ymm4, %ymm8
  vpmulld 736(%rcx), %ymm15, %ymm4
  vmovshdup %ymm11, %ymm15
  vmovshdup %ymm9, %ymm11
  vpblendd $170, %ymm12, %ymm15, %ymm15
  vmovshdup 832(%rcx), %ymm2
  vpmuldq %ymm2, %ymm11, %ymm11
  vpaddd %ymm13, %ymm6, %ymm2
  vpmulld %ymm0, %ymm15, %ymm15
  vpmuldq 896(%rcx), %ymm7, %ymm12
  vpsubd %ymm15, %ymm8, %ymm8
  vpmulld 864(%rcx), %ymm9, %ymm15
  vpmulld %ymm0, %ymm5, %ymm13
  vpmuldq 960(%rcx), %ymm10, %ymm5
  vpmuldq 832(%rcx), %ymm9, %ymm6
  vpsubd %ymm13, %ymm4, %ymm9
  vpmulld 928(%rcx), %ymm7, %ymm4
  vpsubd %ymm8, %ymm9, %ymm13
  vpaddd %ymm8, %ymm9, %ymm7
  vmovshdup %ymm12, %ymm12
  vmovshdup %ymm6, %ymm6
  vpmuldq (%rcx), %ymm13, %ymm8
  vpblendd $170, %ymm11, %ymm6, %ymm9
  vpmulld %ymm0, %ymm9, %ymm9
  vpblendd $170, %ymm14, %ymm12, %ymm12
  vpmulld %ymm0, %ymm12, %ymm6
  vmovshdup %ymm13, %ymm14
  vpmulld 32(%rcx), %ymm13, %ymm13
  vpaddd %ymm2, %ymm3, %ymm11
  vpsubd %ymm2, %ymm3, %ymm2
  vpsubd %ymm6, %ymm4, %ymm6
  vpsubd %ymm9, %ymm15, %ymm9
  vpsubd %ymm6, %ymm9, %ymm4
  vmovshdup %ymm8, %ymm15
  vmovshdup %ymm4, %ymm12
  vpmuldq (%rcx), %ymm14, %ymm14
  vpmuldq 64(%rcx), %ymm12, %ymm12
  vpblendd $170, %ymm14, %ymm15, %ymm15
  vpaddd %ymm6, %ymm9, %ymm9
  vpaddd %ymm9, %ymm7, %ymm8
  vpsubd %ymm9, %ymm7, %ymm9
  vmovshdup %ymm5, %ymm5
  vpaddd %ymm11, %ymm1, %ymm7
  vmovdqa %ymm7, (%rdx)
  vpmuldq 1024(%rcx), %ymm2, %ymm3
  vpmuldq 64(%rcx), %ymm4, %ymm6
  vmovshdup %ymm6, %ymm6
  vmovshdup 1024(%rcx), %ymm7
  vmovdqa %ymm8, 32(%rdx)
  vpblendd $170, %ymm12, %ymm6, %ymm8
  vmovshdup %ymm10, %ymm6
  vmovshdup 960(%rcx), %ymm12
  vpmuldq 128(%rcx), %ymm9, %ymm14
  vpmuldq %ymm12, %ymm6, %ymm12
  vpmulld 1056(%rcx), %ymm2, %ymm6
  vpblendd $170, %ymm12, %ymm5, %ymm12
  vpmulld %ymm0, %ymm15, %ymm15
  vpsubd %ymm15, %ymm13, %ymm15
  vpmulld 992(%rcx), %ymm10, %ymm10
  vpsubd %ymm11, %ymm1, %ymm13
  vpmulld %ymm0, %ymm8, %ymm1
  vmovshdup %ymm2, %ymm11
  vpmulld %ymm0, %ymm12, %ymm12
  vpsubd %ymm12, %ymm10, %ymm2
  vmovshdup %ymm9, %ymm10
  vpmulld 96(%rcx), %ymm4, %ymm5
  vpsubd %ymm1, %ymm5, %ymm4
  vpaddd %ymm4, %ymm15, %ymm1
  vmovdqa %ymm1, 96(%rdx)
  vpmuldq %ymm7, %ymm11, %ymm5
  vmovshdup %ymm14, %ymm14
  vpmuldq 1088(%rcx), %ymm13, %ymm8
  vpmuldq 128(%rcx), %ymm10, %ymm12
  vpsubd %ymm4, %ymm15, %ymm11
  vmovshdup 1088(%rcx), %ymm15
  vpmuldq 128(%rcx), %ymm11, %ymm7
  vmovshdup %ymm3, %ymm3
  vpblendd $170, %ymm5, %ymm3, %ymm5
  vpmulld %ymm0, %ymm5, %ymm4
  vpsubd %ymm4, %ymm6, %ymm3
  vmovshdup %ymm11, %ymm10
  vpmulld 160(%rcx), %ymm9, %ymm9
  vmovshdup %ymm8, %ymm8
  vmovshdup %ymm13, %ymm1
  vpmuldq %ymm15, %ymm1, %ymm15
  vpblendd $170, %ymm15, %ymm8, %ymm8
  vpsubd %ymm3, %ymm2, %ymm4
  vmovshdup %ymm4, %ymm1
  vpmuldq 128(%rcx), %ymm1, %ymm6
  vpblendd $170, %ymm12, %ymm14, %ymm14
  vpmuldq 128(%rcx), %ymm10, %ymm15
  vpmuldq 128(%rcx), %ymm4, %ymm5
  vpaddd %ymm3, %ymm2, %ymm3
  vpmulld 160(%rcx), %ymm4, %ymm2
  vmovshdup %ymm7, %ymm4
  vpblendd $170, %ymm15, %ymm4, %ymm15
  vpmulld %ymm0, %ymm14, %ymm14
  vpsubd %ymm14, %ymm9, %ymm9
  vpmulld 160(%rcx), %ymm11, %ymm1
  vmovshdup %ymm5, %ymm12
  vpblendd $170, %ymm6, %ymm12, %ymm5
  vpmulld 1120(%rcx), %ymm13, %ymm10
  vmovdqa %ymm9, 160(%rdx)
  vpmulld %ymm0, %ymm8, %ymm12
  vpmulld %ymm0, %ymm15, %ymm8
  vpmulld %ymm0, %ymm5, %ymm13
  vpsubd %ymm12, %ymm10, %ymm7
  vmovdqa %ymm7, 128(%rdx)
  vpsubd %ymm8, %ymm1, %ymm6
  vpsubd %ymm13, %ymm2, %ymm5
  vmovdqa %ymm6, 224(%rdx)
  vmovdqa %ymm5, 192(%rdx)
  addq $1152, %rcx
  vmovdqa %ymm3, 64(%rdx)
  addq $256, %rdx
  decl %esi
  jne Lfastpq_dsa_row_avx2_backward
  subq $1024, %rdx
  leaq Ldsa_avx2_closing(%rip), %rcx
  movl $4, %esi
  .p2align 4
Lfastpq_dsa_row_avx2_closing:
  vmovdqa 512(%rdx), %ymm13
  vmovdqa 256(%rdx), %ymm2
  vmovdqa 544(%rdx), %ymm9
  vmovshdup 256(%rcx), %ymm10
  vmovdqa 288(%rdx), %ymm6
  vmovshdup 192(%rcx), %ymm4
  vmovdqa 800(%rdx), %ymm14
  vmovdqa 768(%rdx), %ymm5
  vmovdqa (%rdx), %ymm7
  vpaddd %ymm14, %ymm9, %ymm12
  vpsubd %ymm5, %ymm13, %ymm1
  vpmuldq 256(%rcx), %ymm1, %ymm15
  vmovshdup %ymm1, %ymm8
  vpmuldq %ymm10, %ymm8, %ymm8
  vmovdqa 32(%rdx), %ymm3
  vpsubd %ymm6, %ymm3, %ymm11
  vpaddd %ymm6, %ymm3, %ymm3
  vmovshdup %ymm11, %ymm10
  vmovshdup %ymm15, %ymm6
  vpsubd %ymm14, %ymm9, %ymm14
  vpaddd %ymm2, %ymm7, %ymm9
  vpsubd %ymm2, %ymm7, %ymm15
  vpblendd $170, %ymm8, %ymm6, %ymm2
  vpmuldq (%rcx), %ymm11, %ymm6
  vpmuldq (%rcx), %ymm10, %ymm10
  vpmuldq 192(%rcx), %ymm15, %ymm7
  vmovshdup %ymm7, %ymm7
  vmovshdup %ymm15, %ymm8
  vpmuldq %ymm4, %ymm8, %ymm4
  vpmulld 288(%rcx), %ymm1, %ymm8
  vpblendd $170, %ymm4, %ymm7, %ymm4
  vpaddd %ymm5, %ymm13, %ymm1
  vpmulld 224(%rcx), %ymm15, %ymm15
  vpmuldq 64(%rcx), %ymm14, %ymm13
  vmovshdup %ymm14, %ymm5
  vmovshdup %ymm6, %ymm7
  vpaddd Ldsa_avx2_c43(%rip), %ymm9, %ymm6
  vmovshdup %ymm13, %ymm13
  vpblendd $170, %ymm10, %ymm7, %ymm7
  vpmulld %ymm0, %ymm7, %ymm7
  vpmulld %ymm0, %ymm2, %ymm2
  vpmulld 96(%rcx), %ymm14, %ymm10
  vpsubd %ymm2, %ymm8, %ymm14
  vmovshdup 384(%rcx), %ymm8
  vpmulld %ymm0, %ymm4, %ymm2
  vpmuldq 64(%rcx), %ymm5, %ymm4
  vpsubd %ymm2, %ymm15, %ymm15
  vpaddd %ymm1, %ymm6, %ymm9
  vpsubd %ymm1, %ymm6, %ymm1
  vpblendd $170, %ymm4, %ymm13, %ymm6
  vpaddd Ldsa_avx2_c43(%rip), %ymm3, %ymm3
  vmovshdup 320(%rcx), %ymm13
  vpmuludq 320(%rcx), %ymm1, %ymm5
  vmovshdup %ymm5, %ymm5
  vmovshdup %ymm9, %ymm2
  vpmulld 32(%rcx), %ymm11, %ymm11
  vpmuludq %ymm8, %ymm2, %ymm2
  vmovshdup %ymm1, %ymm4
  vpmuludq 384(%rcx), %ymm9, %ymm8
  vpmulld %ymm0, %ymm6, %ymm6
  vpmuludq %ymm13, %ymm4, %ymm13
  vpsubd %ymm12, %ymm3, %ymm4
  vpblendd $170, %ymm13, %ymm5, %ymm13
  vmovshdup %ymm8, %ymm8
  vpblendd $170, %ymm2, %ymm8, %ymm2
  vpmulld %ymm0, %ymm13, %ymm8
  vpmulld 352(%rcx), %ymm1, %ymm13
  vpsubd %ymm6, %ymm10, %ymm10
  vpaddd Ldsa_avx2_c43(%rip), %ymm15, %ymm5
  vpsubd %ymm14, %ymm5, %ymm15
  vmovshdup %ymm15, %ymm1
  vpsubd %ymm8, %ymm13, %ymm13
  vmovshdup %ymm4, %ymm6
  vpmuludq 128(%rcx), %ymm6, %ymm6
  vpsubd %ymm7, %ymm11, %ymm7
  vpaddd %ymm14, %ymm5, %ymm8
  vpaddd Ldsa_avx2_c43(%rip), %ymm7, %ymm7
  vpsubd %ymm10, %ymm7, %ymm11
  vmovdqa %ymm13, 512(%rdx)
  vpaddd %ymm10, %ymm7, %ymm13
  vpmuludq 128(%rcx), %ymm15, %ymm10
  vpaddd %ymm12, %ymm3, %ymm3
  vpmulld 416(%rcx), %ymm9, %ymm5
  vpsrld $23, %ymm8, %ymm9
  vpmulld %ymm0, %ymm2, %ymm7
  vpsubd %ymm7, %ymm5, %ymm7
  vmovshdup %ymm11, %ymm12
  vmovshdup %ymm10, %ymm14
  vpsrld $23, %ymm3, %ymm10
  vpmuludq 128(%rcx), %ymm1, %ymm1
  vpmulld %ymm0, %ymm9, %ymm2
  vpmuludq 128(%rcx), %ymm4, %ymm9
  vpsubd %ymm2, %ymm8, %ymm2
  vmovdqa %ymm7, (%rdx)
  vpsrld $23, %ymm13, %ymm7
  vpmulld 160(%rcx), %ymm4, %ymm8
  vpblendd $170, %ymm1, %ymm14, %ymm1
  vpmuludq 128(%rcx), %ymm12, %ymm12
  vpmulld 160(%rcx), %ymm11, %ymm5
  vmovdqa %ymm2, 256(%rdx)
  vpmuludq 128(%rcx), %ymm11, %ymm2
  vmovshdup %ymm9, %ymm14
  vpblendd $170, %ymm6, %ymm14, %ymm9
  vpmulld 160(%rcx), %ymm15, %ymm15
  vmovshdup %ymm2, %ymm11
  vpmulld %ymm0, %ymm1, %ymm1
  vpmulld %ymm0, %ymm7, %ymm7
  vpsubd %ymm1, %ymm15, %ymm1
  vmovdqa %ymm1, 768(%rdx)
  vpmulld %ymm0, %ymm9, %ymm6
  vpsubd %ymm7, %ymm13, %ymm7
  vpmulld %ymm0, %ymm10, %ymm10
  vmovdqa %ymm7, 288(%rdx)
  vpblendd $170, %ymm12, %ymm11, %ymm2
  vpmulld %ymm0, %ymm2, %ymm14
  addq $448, %rcx
  vpsubd %ymm6, %ymm8, %ymm4
  vmovdqa %ymm4, 544(%rdx)
  vpsubd %ymm14, %ymm5, %ymm2
  vmovdqa %ymm2, 800(%rdx)
  vpsubd %ymm10, %ymm3, %ymm3
  vmovdqa %ymm3, 32(%rdx)
  addq $64, %rdx
  decl %esi
  jne Lfastpq_dsa_row_avx2_closing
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
FASTP_END fastpq_dsa_row_avx2

FASTP_TEXT fastpq_dsa_key_row_avx2
/* (t1, t0, a, s, s2, scratch), with the length of the row in rax. The fields are packed in scratch,
 * where stores may overlap, and then copied out. */
  .p2align 6
FASTP_STATIC fastpq_dsa_key_row_avx2
  vmovdqu (%r8), %ymm4
  movq %rsi, 2312(%r9)
  vpshufb Ldsa_avx2_c25(%rip), %ymm4, %ymm0
  vmovdqu 96(%r8), %ymm1
  vpshufb Ldsa_avx2_c25(%rip), %ymm1, %ymm7
  vmovdqa %ymm7, 96(%r9)
  vmovdqu 160(%r8), %ymm12
  vmovdqu 32(%r8), %ymm3
  vpshufb Ldsa_avx2_c25(%rip), %ymm3, %ymm3
  vmovdqu 224(%r8), %ymm9
  vpshufb Ldsa_avx2_c25(%rip), %ymm12, %ymm2
  vmovdqa %ymm2, 160(%r9)
  vmovdqu 64(%r8), %ymm5
  vpshufb Ldsa_avx2_c25(%rip), %ymm5, %ymm4
  vpshufb Ldsa_avx2_c25(%rip), %ymm9, %ymm10
  vmovdqa %ymm10, 224(%r9)
  vmovdqa %ymm0, (%r9)
  vmovdqu 192(%r8), %ymm8
  vmovdqu 128(%r8), %ymm15
  vmovdqa %ymm4, 64(%r9)
  vmovdqa %ymm3, 32(%r9)
  vpshufb Ldsa_avx2_c25(%rip), %ymm15, %ymm15
  vmovdqa %ymm15, 128(%r9)
  vpshufb Ldsa_avx2_c25(%rip), %ymm8, %ymm13
  movq %rdi, 2304(%r9)
  vmovdqa %ymm13, 192(%r9)
  movq %r9, %r10
  movq %r9, %r11
  leaq 256(%r9), %rsi
  movq %rdx, %r8
  movq %rcx, %r9
  movq %rsi, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx2
  vmovdqa Ldsa_avx2_c45(%rip), %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_key_row_avx2_entries:
  vpmovsxbd 24(%r10), %ymm15
  vpmovsxbd 16(%r10), %ymm13
  vmovdqa (%rdx), %ymm14
  vpmovsxbd 8(%r10), %ymm11
  vmovdqa 96(%rdx), %ymm4
  vmovdqa 32(%rdx), %ymm5
  vpaddd %ymm15, %ymm4, %ymm3
  vpaddd %ymm11, %ymm5, %ymm8
  vpmovsxbd (%r10), %ymm1
  vpaddd Ldsa_avx2_c24(%rip), %ymm3, %ymm2
  vpminud %ymm2, %ymm3, %ymm4
  vpaddd Ldsa_avx2_c24(%rip), %ymm8, %ymm2
  vmovdqa 64(%rdx), %ymm12
  vpminud %ymm2, %ymm8, %ymm10
  vpaddd %ymm1, %ymm14, %ymm7
  vpaddd %ymm13, %ymm12, %ymm15
  vpaddd Ldsa_avx2_c24(%rip), %ymm15, %ymm8
  vpminud %ymm8, %ymm15, %ymm15
  vpsubd Ldsa_avx2_c24(%rip), %ymm15, %ymm12
  vpminud %ymm12, %ymm15, %ymm3
  addq $32, %r10
  vpsubd Ldsa_avx2_c24(%rip), %ymm4, %ymm5
  vpminud %ymm5, %ymm4, %ymm15
  vpsubd %ymm3, %ymm0, %ymm2
  addq $128, %rdx
  vpaddd Ldsa_avx2_c44(%rip), %ymm15, %ymm1
  vpsrld $13, %ymm1, %ymm4
  vpsubd %ymm15, %ymm0, %ymm5
  vpand Ldsa_avx2_c46(%rip), %ymm5, %ymm11
  vpsubd Ldsa_avx2_c24(%rip), %ymm10, %ymm9
  vpminud %ymm9, %ymm10, %ymm15
  vpsubd %ymm15, %ymm0, %ymm10
  vpand Ldsa_avx2_c46(%rip), %ymm10, %ymm1
  vpaddd Ldsa_avx2_c44(%rip), %ymm3, %ymm5
  vpsrld $13, %ymm5, %ymm10
  vpaddd Ldsa_avx2_c24(%rip), %ymm7, %ymm14
  vpminud %ymm14, %ymm7, %ymm8
  vpsubd Ldsa_avx2_c24(%rip), %ymm8, %ymm9
  vpminud %ymm9, %ymm8, %ymm7
  vpaddd Ldsa_avx2_c44(%rip), %ymm7, %ymm12
  vpackusdw %ymm4, %ymm10, %ymm10
  vpand Ldsa_avx2_c46(%rip), %ymm2, %ymm9
  vmovdqa %ymm10, 1312(%r11)
  vpsubd %ymm7, %ymm0, %ymm5
  vpsrld $13, %ymm12, %ymm4
  vpand Ldsa_avx2_c46(%rip), %ymm5, %ymm12
  vpackusdw %ymm11, %ymm9, %ymm11
  vpackusdw %ymm1, %ymm12, %ymm7
  vpaddd Ldsa_avx2_c44(%rip), %ymm15, %ymm10
  vpsrld $13, %ymm10, %ymm14
  vmovdqa %ymm11, 1824(%r11)
  vpackusdw %ymm14, %ymm4, %ymm11
  vmovdqa %ymm11, 1280(%r11)
  vmovdqa %ymm7, 1792(%r11)
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_key_row_avx2_entries
  subq $256, %r10
  subq $512, %r11
  vmovdqa Ldsa_avx2_c47(%rip), %ymm0
  movq %r10, %rax
  leaq 512(%r10), %rcx
  movl $16, %edx
  .p2align 4
Lfastpq_dsa_key_row_avx2_pack:
  vmovdqa 1280(%r11), %ymm8
  vmovdqa 1792(%r11), %ymm13
  vpermd %ymm8, %ymm0, %ymm8
  vpmaddwd Ldsa_avx2_c48(%rip), %ymm8, %ymm10
  vpermd %ymm13, %ymm0, %ymm11
  vpsllvd Ldsa_avx2_c49(%rip), %ymm10, %ymm10
  vpsrlq $4, %ymm10, %ymm2
  vpmaddwd Ldsa_avx2_c51(%rip), %ymm11, %ymm15
  vpsllvd Ldsa_avx2_c52(%rip), %ymm15, %ymm12
  addq $32, %r11
  vpshufb Ldsa_avx2_c50(%rip), %ymm2, %ymm3
  vmovdqu %xmm3, (%rax)
  vextracti128 $1, %ymm3, 10(%rax)
  addq $20, %rax
  vpsrlvq Ldsa_avx2_c53(%rip), %ymm12, %ymm5
  vpshufb Ldsa_avx2_c54(%rip), %ymm5, %ymm14
  vpor %ymm14, %ymm5, %ymm5
  vpshufb Ldsa_avx2_c55(%rip), %ymm5, %ymm10
  vmovdqu %xmm10, (%rcx)
  vextracti128 $1, %ymm10, 13(%rcx)
  addq $26, %rcx
  decl %edx
  jne Lfastpq_dsa_key_row_avx2_pack
  vmovq 2304(%r10), %xmm0
  vmovq 2312(%r10), %xmm1
  vmovdqu (%r10), %ymm2
  vmovdqu 32(%r10), %ymm3
  vmovdqu 64(%r10), %ymm4
  vmovdqu 96(%r10), %ymm5
  vmovdqu 128(%r10), %ymm6
  vmovdqu 160(%r10), %ymm7
  vmovdqu 192(%r10), %ymm8
  vmovdqu 224(%r10), %ymm9
  vmovdqu 256(%r10), %ymm10
  vmovdqu 288(%r10), %ymm11
  vmovdqu 512(%r10), %ymm12
  vmovq %xmm0, %rax
  vmovdqu 544(%r10), %ymm0
  vmovq %xmm1, %rcx
  vmovdqu %ymm2, (%rax)
  vmovdqu 576(%r10), %ymm1
  vmovdqu %ymm3, 32(%rax)
  vmovdqu 608(%r10), %ymm2
  vmovdqu %ymm4, 64(%rax)
  vmovdqu 640(%r10), %ymm3
  vmovdqu %ymm5, 96(%rax)
  vmovdqu 672(%r10), %ymm4
  vmovdqu %ymm6, 128(%rax)
  vmovdqu 704(%r10), %ymm5
  vmovdqu %ymm7, 160(%rax)
  vmovdqu 736(%r10), %ymm6
  vmovdqu %ymm8, 192(%rax)
  vmovdqu 768(%r10), %ymm7
  vmovdqu %ymm9, 224(%rax)
  vmovdqu 800(%r10), %ymm8
  vmovdqu %ymm10, 256(%rax)
  vmovdqu 832(%r10), %ymm9
  vmovdqu %ymm11, 288(%rax)
  vmovdqu 864(%r10), %ymm10
  vmovdqu 896(%r10), %ymm11
  vmovdqu %ymm12, (%rcx)
  vmovdqu %ymm0, 32(%rcx)
  vmovdqu %ymm1, 64(%rcx)
  vmovdqu %ymm2, 96(%rcx)
  vmovdqu %ymm3, 128(%rcx)
  vmovdqu %ymm4, 160(%rcx)
  vmovdqu %ymm5, 192(%rcx)
  vmovdqu %ymm6, 224(%rcx)
  vmovdqu %ymm7, 256(%rcx)
  vmovdqu %ymm8, 288(%rcx)
  vmovdqu %ymm9, 320(%rcx)
  vmovdqu %ymm10, 352(%rcx)
  vmovdqu %ymm11, 384(%rcx)
  retq
FASTP_END fastpq_dsa_key_row_avx2

FASTP_TEXT fastpq_dsa_commit_by32_avx2
/* (w1, low, a, y, scratch), with the length of the row in rax; gamma2 = 261888. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_by32_avx2
  movq %rsi, %r10
  movq %r8, %r11
  movq %rdi, 2048(%r8)
  movq %rdx, %r8
  movq %rcx, %r9
  movq %r11, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx2
  vmovdqa Ldsa_avx2_c56(%rip), %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_commit_by32_avx2_entries:
  vmovdqa 64(%rdx), %ymm10
  vmovdqa 32(%rdx), %ymm14
  vmovdqa 96(%rdx), %ymm5
  vmovdqa (%rdx), %ymm9
  vpsubd %ymm14, %ymm0, %ymm4
  vpsubd %ymm5, %ymm0, %ymm1
  vpaddd Ldsa_avx2_c24(%rip), %ymm4, %ymm5
  vpsubd %ymm10, %ymm0, %ymm11
  vpaddd Ldsa_avx2_c24(%rip), %ymm11, %ymm7
  vpaddd Ldsa_avx2_c24(%rip), %ymm1, %ymm6
  vpminud %ymm6, %ymm1, %ymm8
  vpslld $7, %ymm8, %ymm1
  vpminud %ymm7, %ymm11, %ymm11
  vpsubd %ymm9, %ymm0, %ymm14
  vpaddd Ldsa_avx2_c24(%rip), %ymm14, %ymm9
  vpsrld $9, %ymm11, %ymm15
  vpminud %ymm5, %ymm4, %ymm2
  addq $128, %rdx
  vpslld $7, %ymm2, %ymm6
  vpblendw $170, %ymm1, %ymm15, %ymm1
  vpmulhuw Ldsa_avx2_c57(%rip), %ymm1, %ymm13
  vpand Ldsa_avx2_c58(%rip), %ymm13, %ymm1
  vpminud %ymm9, %ymm14, %ymm4
  vpsrld $9, %ymm4, %ymm12
  vpminuw Ldsa_avx2_c59(%rip), %ymm1, %ymm1
  vpsrlw $9, %ymm1, %ymm5
  vmovdqa %ymm5, 1056(%r11)
  vpblendw $170, %ymm6, %ymm12, %ymm9
  vpmulhuw Ldsa_avx2_c57(%rip), %ymm9, %ymm7
  vpmaddwd Ldsa_avx2_c61(%rip), %ymm1, %ymm3
  vpand Ldsa_avx2_c58(%rip), %ymm7, %ymm14
  vpminuw Ldsa_avx2_c59(%rip), %ymm14, %ymm13
  vpmaddwd Ldsa_avx2_c61(%rip), %ymm13, %ymm7
  vpmaddwd Ldsa_avx2_c60(%rip), %ymm13, %ymm15
  vpsubd %ymm7, %ymm2, %ymm12
  vmovdqa %ymm12, 32(%r10)
  vpmaddwd Ldsa_avx2_c60(%rip), %ymm1, %ymm14
  vpsrlw $9, %ymm13, %ymm5
  vpsubd %ymm15, %ymm4, %ymm15
  vpsubd %ymm3, %ymm8, %ymm1
  vmovdqa %ymm15, (%r10)
  vmovdqa %ymm1, 96(%r10)
  vpsubd %ymm14, %ymm11, %ymm7
  vmovdqa %ymm5, 1024(%r11)
  vmovdqa %ymm7, 64(%r10)
  addq $128, %r10
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_commit_by32_avx2_entries
  subq $512, %r11
  vmovdqa Ldsa_avx2_c62(%rip), %ymm0
  vmovdqa Ldsa_avx2_c10(%rip), %ymm1
  vmovq 2048(%r11), %xmm2
  movl $4, %ecx
  vmovq %xmm2, %rax
  .p2align 4
Lfastpq_dsa_commit_by32_avx2_pack:
  vmovdqa 1056(%r11), %ymm3
  vmovdqa 1088(%r11), %ymm7
  vmovdqa 1120(%r11), %ymm11
  vmovdqa 1024(%r11), %ymm12
  vpackuswb %ymm3, %ymm12, %ymm10
  vpsubb %ymm10, %ymm0, %ymm9
  vpackuswb %ymm11, %ymm7, %ymm6
  vpsubb %ymm6, %ymm0, %ymm6
  vpshufb Ldsa_avx2_c63(%rip), %ymm6, %ymm11
  addq $128, %r11
  vpshufb Ldsa_avx2_c63(%rip), %ymm9, %ymm9
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm9, %ymm3
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm11, %ymm2
  vpackuswb %ymm2, %ymm3, %ymm10
  vpermd %ymm10, %ymm1, %ymm7
  vpshufb Ldsa_avx2_c64(%rip), %ymm7, %ymm11
  vmovdqu %ymm11, (%rax)
  addq $32, %rax
  decl %ecx
  jne Lfastpq_dsa_commit_by32_avx2_pack
  retq
FASTP_END fastpq_dsa_commit_by32_avx2

FASTP_TEXT fastpq_dsa_verify_by32_avx2
/* (w1, a, z, further, c, scratch), with the length of the row in rax; gamma2 = 261888.
 * 2 m - 1 less the quotient by gamma2 is twice the high part, plus 1 if the low part is positive. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_by32_avx2
  vmovdqu (%rdi), %ymm0
  addq 1024(%r8), %rcx
  vmovdqa %ymm0, 2048(%r9)
  movq %rdi, %r10
  movq %r9, %r11
  movq %rsi, %rdi
  movq %rdx, %rsi
  movq %r9, %rdx
  movq %rcx, %r9
  movq %rax, %rcx
  callq fastpq_dsa_row_avx2
  vmovdqa Ldsa_avx2_c56(%rip), %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_verify_by32_avx2_entries:
  vmovdqa (%rdx), %ymm1
  vmovdqa 32(%rdx), %ymm2
  vmovdqa 64(%rdx), %ymm3
  vmovdqa 96(%rdx), %ymm4
  vpsubd %ymm1, %ymm0, %ymm1
  vpsubd %ymm2, %ymm0, %ymm2
  vpsubd %ymm3, %ymm0, %ymm3
  vpsubd %ymm4, %ymm0, %ymm4
  vpaddd Ldsa_avx2_c24(%rip), %ymm1, %ymm5
  vpaddd Ldsa_avx2_c24(%rip), %ymm2, %ymm6
  vpaddd Ldsa_avx2_c24(%rip), %ymm3, %ymm7
  vpaddd Ldsa_avx2_c24(%rip), %ymm4, %ymm8
  vpminud %ymm5, %ymm1, %ymm1
  addq $128, %rdx
  vpminud %ymm6, %ymm2, %ymm2
  vpminud %ymm7, %ymm3, %ymm3
  vpminud %ymm8, %ymm4, %ymm4
  vpsrld $8, %ymm1, %ymm1
  vpsrld $8, %ymm2, %ymm2
  vpsrld $8, %ymm3, %ymm3
  vpsrld $8, %ymm4, %ymm4
  vpackusdw %ymm2, %ymm1, %ymm1
  vpackusdw %ymm4, %ymm3, %ymm2
  vpmulhuw Ldsa_avx2_c57(%rip), %ymm1, %ymm1
  vpmulhuw Ldsa_avx2_c57(%rip), %ymm2, %ymm2
  vpsrlw $9, %ymm1, %ymm1
  vpsrlw $9, %ymm2, %ymm2
  vmovdqa %ymm1, 1024(%r11)
  vmovdqa %ymm2, 1056(%r11)
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_verify_by32_avx2_entries
  subq $512, %r11
  vmovdqa Ldsa_avx2_c65(%rip), %ymm0
  vmovdqa Ldsa_avx2_c10(%rip), %ymm1
  leaq 2048(%r11), %rax
  movl $4, %ecx
  .p2align 4
Lfastpq_dsa_verify_by32_avx2_pack:
  vpbroadcastd (%rax), %ymm2
  vpbroadcastd 4(%rax), %ymm3
  vmovdqa 1024(%r11), %ymm4
  vmovdqa 1056(%r11), %ymm5
  vmovdqa 1088(%r11), %ymm6
  vmovdqa 1120(%r11), %ymm7
  vpshufb Ldsa_avx2_c66(%rip), %ymm2, %ymm2
  vpshufb Ldsa_avx2_c66(%rip), %ymm3, %ymm3
  vpackuswb %ymm5, %ymm4, %ymm4
  vpackuswb %ymm7, %ymm6, %ymm5
  vpsubusb %ymm4, %ymm0, %ymm4
  vpsubusb %ymm5, %ymm0, %ymm5
  vpand Ldsa_avx2_c23(%rip), %ymm4, %ymm6
  vpand Ldsa_avx2_c23(%rip), %ymm5, %ymm7
  vpand Ldsa_avx2_c67(%rip), %ymm2, %ymm2
  vpand Ldsa_avx2_c67(%rip), %ymm3, %ymm3
  vpaddb %ymm6, %ymm6, %ymm8
  vpsubb %ymm6, %ymm4, %ymm4
  vpaddb %ymm7, %ymm7, %ymm6
  vpsubb Ldsa_avx2_c23(%rip), %ymm8, %ymm8
  vpsubb %ymm7, %ymm5, %ymm5
  vpsubb Ldsa_avx2_c23(%rip), %ymm6, %ymm6
  vpsrlw $1, %ymm4, %ymm4
  vpcmpeqb Ldsa_avx2_c67(%rip), %ymm2, %ymm2
  vpsrlw $1, %ymm5, %ymm5
  vpcmpeqb Ldsa_avx2_c67(%rip), %ymm3, %ymm3
  vpand %ymm2, %ymm8, %ymm2
  vpand %ymm3, %ymm6, %ymm3
  vpaddb %ymm2, %ymm4, %ymm2
  vpaddb %ymm3, %ymm5, %ymm3
  vpand Ldsa_avx2_c62(%rip), %ymm2, %ymm2
  addq $128, %r11
  addq $8, %rax
  vpand Ldsa_avx2_c62(%rip), %ymm3, %ymm3
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm2, %ymm2
  vpmaddubsw Ldsa_avx2_c20(%rip), %ymm3, %ymm3
  vpackuswb %ymm3, %ymm2, %ymm2
  vpermd %ymm2, %ymm1, %ymm2
  vpshufb Ldsa_avx2_c64(%rip), %ymm2, %ymm2
  vmovdqu %ymm2, (%r10)
  addq $32, %r10
  decl %ecx
  jne Lfastpq_dsa_verify_by32_avx2_pack
  retq
FASTP_END fastpq_dsa_verify_by32_avx2

FASTP_TEXT fastpq_dsa_commit_by88_avx2
/* (w1, low, a, y, scratch), with the length of the row in rax; gamma2 = 95232. */
  .p2align 6
FASTP_STATIC fastpq_dsa_commit_by88_avx2
  movq %rsi, %r10
  movq %r8, %r11
  movq %rdi, 2048(%r8)
  movq %rdx, %r8
  movq %rcx, %r9
  movq %r11, %rdx
  leaq 1024(%r8), %rdi
  leaq 1024(%r9), %rsi
  leaq -1(%rax), %rcx
  callq fastpq_dsa_row_avx2
  vmovdqa Ldsa_avx2_c68(%rip), %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_commit_by88_avx2_entries:
  vmovdqa (%rdx), %ymm14
  vmovdqa 32(%rdx), %ymm12
  vmovdqa 96(%rdx), %ymm9
  vpsubd %ymm12, %ymm0, %ymm4
  vpsubd %ymm9, %ymm0, %ymm9
  vmovdqa 64(%rdx), %ymm3
  vpaddd Ldsa_avx2_c24(%rip), %ymm9, %ymm1
  vpsubd %ymm3, %ymm0, %ymm2
  vpminud %ymm1, %ymm9, %ymm6
  vpaddd Ldsa_avx2_c24(%rip), %ymm2, %ymm3
  vpminud %ymm3, %ymm2, %ymm13
  vpslld $5, %ymm6, %ymm1
  vpsrld $11, %ymm13, %ymm11
  vpblendw $170, %ymm1, %ymm11, %ymm3
  vpsubd %ymm14, %ymm0, %ymm8
  vpaddd Ldsa_avx2_c24(%rip), %ymm8, %ymm1
  vpaddd Ldsa_avx2_c24(%rip), %ymm4, %ymm5
  vpminud %ymm5, %ymm4, %ymm9
  vpslld $5, %ymm9, %ymm14
  vpmulhuw Ldsa_avx2_c69(%rip), %ymm3, %ymm3
  vpand Ldsa_avx2_c70(%rip), %ymm3, %ymm7
  vpminuw Ldsa_avx2_c71(%rip), %ymm7, %ymm15
  vpminud %ymm1, %ymm8, %ymm12
  vpsrld $11, %ymm12, %ymm10
  vpblendw $170, %ymm14, %ymm10, %ymm11
  vpmulhuw Ldsa_avx2_c69(%rip), %ymm11, %ymm14
  vpsrlw $6, %ymm15, %ymm1
  vmovdqa %ymm1, 1056(%r11)
  vpand Ldsa_avx2_c70(%rip), %ymm14, %ymm5
  vpminuw Ldsa_avx2_c71(%rip), %ymm5, %ymm4
  vpmaddwd Ldsa_avx2_c72(%rip), %ymm4, %ymm10
  vpmaddwd Ldsa_avx2_c72(%rip), %ymm15, %ymm14
  vpsubd %ymm14, %ymm13, %ymm13
  vpsrlw $6, %ymm4, %ymm5
  vmovdqa %ymm13, 64(%r10)
  vpmaddwd Ldsa_avx2_c73(%rip), %ymm4, %ymm3
  vpsubd %ymm3, %ymm9, %ymm11
  addq $128, %rdx
  vpmaddwd Ldsa_avx2_c73(%rip), %ymm15, %ymm2
  vpsubd %ymm10, %ymm12, %ymm10
  vmovdqa %ymm10, (%r10)
  vmovdqa %ymm5, 1024(%r11)
  vmovdqa %ymm11, 32(%r10)
  vpsubd %ymm2, %ymm6, %ymm7
  vmovdqa %ymm7, 96(%r10)
  addq $64, %r11
  addq $128, %r10
  decl %eax
  jne Lfastpq_dsa_commit_by88_avx2_entries
  subq $512, %r11
  vmovdqa Ldsa_avx2_c74(%rip), %ymm0
  vmovdqa Ldsa_avx2_c10(%rip), %ymm1
  vmovq 2048(%r11), %xmm2
  movl $4, %eax
  vmovq %xmm2, %rcx
  .p2align 4
Lfastpq_dsa_commit_by88_avx2_pack:
  vmovdqa 1056(%r11), %ymm9
  vmovdqa 1120(%r11), %ymm11
  vmovdqa 1024(%r11), %ymm14
  vpackuswb %ymm9, %ymm14, %ymm7
  vmovdqa 1088(%r11), %ymm12
  vpackuswb %ymm11, %ymm12, %ymm11
  vpsubb %ymm11, %ymm0, %ymm6
  vpsubb %ymm7, %ymm0, %ymm12
  vpermd %ymm12, %ymm1, %ymm13
  vpermd %ymm6, %ymm1, %ymm8
  vpshufb Ldsa_avx2_c75(%rip), %ymm8, %ymm2
  vpmaddubsw Ldsa_avx2_c76(%rip), %ymm2, %ymm3
  vpshufb Ldsa_avx2_c75(%rip), %ymm13, %ymm6
  vpmaddubsw Ldsa_avx2_c76(%rip), %ymm6, %ymm13
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm13, %ymm11
  vpshufb Ldsa_avx2_c11(%rip), %ymm11, %ymm7
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm3, %ymm5
  vmovdqu %xmm7, (%rcx)
  vextracti128 $1, %ymm7, 12(%rcx)
  vpshufb Ldsa_avx2_c11(%rip), %ymm5, %ymm3
  vmovdqu %xmm3, 24(%rcx)
  addq $128, %r11
  vextracti128 $1, %ymm3, 36(%rcx)
  addq $48, %rcx
  decl %eax
  jne Lfastpq_dsa_commit_by88_avx2_pack
  retq
FASTP_END fastpq_dsa_commit_by88_avx2

FASTP_TEXT fastpq_dsa_verify_by88_avx2
/* (w1, a, z, further, c, scratch), with the length of the row in rax; gamma2 = 95232.
 * 2 m - 1 less the quotient by gamma2 is twice the high part, plus 1 if the low part is positive. For public data. */
  .p2align 6
FASTP_STATIC fastpq_dsa_verify_by88_avx2
  vmovdqu (%rdi), %ymm0
  addq 1024(%r8), %rcx
  vmovdqa %ymm0, 2048(%r9)
  movq %rdi, %r10
  movq %r9, %r11
  movq %rsi, %rdi
  movq %rdx, %rsi
  movq %r9, %rdx
  movq %rcx, %r9
  movq %rax, %rcx
  callq fastpq_dsa_row_avx2
  vmovdqa Ldsa_avx2_c68(%rip), %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_verify_by88_avx2_entries:
  vmovdqa (%rdx), %ymm1
  vmovdqa 32(%rdx), %ymm2
  vmovdqa 64(%rdx), %ymm3
  vmovdqa 96(%rdx), %ymm4
  vpsubd %ymm1, %ymm0, %ymm1
  vpsubd %ymm2, %ymm0, %ymm2
  vpsubd %ymm3, %ymm0, %ymm3
  vpsubd %ymm4, %ymm0, %ymm4
  vpaddd Ldsa_avx2_c24(%rip), %ymm1, %ymm5
  vpaddd Ldsa_avx2_c24(%rip), %ymm2, %ymm6
  vpaddd Ldsa_avx2_c24(%rip), %ymm3, %ymm7
  vpaddd Ldsa_avx2_c24(%rip), %ymm4, %ymm8
  vpminud %ymm5, %ymm1, %ymm1
  addq $128, %rdx
  vpminud %ymm6, %ymm2, %ymm2
  vpminud %ymm7, %ymm3, %ymm3
  vpminud %ymm8, %ymm4, %ymm4
  vpsrld $10, %ymm1, %ymm1
  vpsrld $10, %ymm2, %ymm2
  vpsrld $10, %ymm3, %ymm3
  vpsrld $10, %ymm4, %ymm4
  vpackusdw %ymm2, %ymm1, %ymm1
  vpackusdw %ymm4, %ymm3, %ymm2
  vpmulhuw Ldsa_avx2_c69(%rip), %ymm1, %ymm1
  vpmulhuw Ldsa_avx2_c69(%rip), %ymm2, %ymm2
  vpsrlw $6, %ymm1, %ymm1
  vpsrlw $6, %ymm2, %ymm2
  vmovdqa %ymm1, 1024(%r11)
  vmovdqa %ymm2, 1056(%r11)
  addq $64, %r11
  decl %eax
  jne Lfastpq_dsa_verify_by88_avx2_entries
  subq $512, %r11
  vmovdqa Ldsa_avx2_c77(%rip), %ymm0
  vmovdqa Ldsa_avx2_c10(%rip), %ymm1
  leaq 2048(%r11), %rax
  movl $4, %ecx
  .p2align 4
Lfastpq_dsa_verify_by88_avx2_pack:
  vpbroadcastd (%rax), %ymm2
  vpbroadcastd 4(%rax), %ymm3
  vmovdqa 1024(%r11), %ymm4
  vmovdqa 1056(%r11), %ymm5
  vmovdqa 1088(%r11), %ymm6
  vmovdqa 1120(%r11), %ymm7
  vpshufb Ldsa_avx2_c66(%rip), %ymm2, %ymm2
  vpshufb Ldsa_avx2_c66(%rip), %ymm3, %ymm3
  vpackuswb %ymm5, %ymm4, %ymm4
  vpackuswb %ymm7, %ymm6, %ymm5
  vpsubusb %ymm4, %ymm0, %ymm4
  vpsubusb %ymm5, %ymm0, %ymm5
  vpand Ldsa_avx2_c23(%rip), %ymm4, %ymm6
  vpand Ldsa_avx2_c23(%rip), %ymm5, %ymm7
  vpand Ldsa_avx2_c67(%rip), %ymm2, %ymm2
  vpand Ldsa_avx2_c67(%rip), %ymm3, %ymm3
  vpaddb %ymm6, %ymm6, %ymm8
  vpsubb %ymm6, %ymm4, %ymm4
  vpaddb %ymm7, %ymm7, %ymm6
  vpsubb Ldsa_avx2_c23(%rip), %ymm8, %ymm8
  vpsubb %ymm7, %ymm5, %ymm5
  vpsubb Ldsa_avx2_c23(%rip), %ymm6, %ymm6
  vpsrlw $1, %ymm4, %ymm4
  vpcmpeqb Ldsa_avx2_c67(%rip), %ymm2, %ymm2
  vpsrlw $1, %ymm5, %ymm5
  vpcmpeqb Ldsa_avx2_c67(%rip), %ymm3, %ymm3
  vpand %ymm2, %ymm8, %ymm2
  vpand %ymm3, %ymm6, %ymm3
  vpaddb %ymm2, %ymm4, %ymm2
  vpaddb %ymm3, %ymm5, %ymm3
  vpaddb Ldsa_avx2_c78(%rip), %ymm2, %ymm4
  vpaddb Ldsa_avx2_c78(%rip), %ymm3, %ymm5
  vpminub %ymm4, %ymm2, %ymm2
  vpminub %ymm5, %ymm3, %ymm3
  vpsubb Ldsa_avx2_c78(%rip), %ymm2, %ymm4
  vpsubb Ldsa_avx2_c78(%rip), %ymm3, %ymm5
  vpminub %ymm4, %ymm2, %ymm2
  addq $128, %r11
  addq $8, %rax
  vpminub %ymm5, %ymm3, %ymm3
  vpermd %ymm2, %ymm1, %ymm2
  vpermd %ymm3, %ymm1, %ymm3
  vpshufb Ldsa_avx2_c79(%rip), %ymm2, %ymm2
  vpshufb Ldsa_avx2_c79(%rip), %ymm3, %ymm3
  vpmaddubsw Ldsa_avx2_c76(%rip), %ymm2, %ymm2
  vpmaddubsw Ldsa_avx2_c76(%rip), %ymm3, %ymm3
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm2, %ymm2
  vpmaddwd Ldsa_avx2_c9(%rip), %ymm3, %ymm3
  vpshufb Ldsa_avx2_c11(%rip), %ymm2, %ymm2
  vpshufb Ldsa_avx2_c11(%rip), %ymm3, %ymm3
  vmovdqu %xmm2, (%r10)
  vextracti128 $1, %ymm2, 12(%r10)
  vmovdqu %xmm3, 24(%r10)
  vextracti128 $1, %ymm3, 36(%r10)
  addq $48, %r10
  decl %ecx
  jne Lfastpq_dsa_verify_by88_avx2_pack
  retq
FASTP_END fastpq_dsa_verify_by88_avx2

FASTP_TEXT fastpq_dsa_verify_c44_avx2
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c44_avx2
  jmp fastpq_dsa_verify_c_avx2
FASTP_END fastpq_dsa_verify_c44_avx2

FASTP_TEXT fastpq_dsa_aim44_avx2
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim44_avx2
  jmp fastpq_dsa_aim_avx2
FASTP_END fastpq_dsa_aim44_avx2

FASTP_TEXT fastpq_dsa_hint_c44_avx2
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c44_avx2
  jmp fastpq_dsa_hint_c_avx2
FASTP_END fastpq_dsa_hint_c44_avx2

FASTP_TEXT fastpq_dsa_key_row44_avx2
/* Continues in key_row, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row44_avx2
  movl $4, %eax
  jmp fastpq_dsa_key_row_avx2
FASTP_END fastpq_dsa_key_row44_avx2

FASTP_TEXT fastpq_dsa_commit_row44_avx2
/* Continues in commit_by88, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row44_avx2
  movl $4, %eax
  jmp fastpq_dsa_commit_by88_avx2
FASTP_END fastpq_dsa_commit_row44_avx2

FASTP_TEXT fastpq_dsa_verify_row44_avx2
/* Continues in verify_by88, with 4 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row44_avx2
  movl $4, %eax
  jmp fastpq_dsa_verify_by88_avx2
FASTP_END fastpq_dsa_verify_row44_avx2

FASTP_TEXT fastpq_dsa_z_ntt44_avx2
/* Continues in z_by17, with 130993 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt44_avx2
  movl $130993, %eax
  jmp fastpq_dsa_z_by17_avx2
FASTP_END fastpq_dsa_z_ntt44_avx2

FASTP_TEXT fastpq_dsa_r0_44_avx2
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_44_avx2
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $12, %eax
  leaq Ldsa_avx2_c80(%rip), %r8
  callq fastpq_dsa_product2_avx2
  vpxor %ymm0, %ymm0, %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_r0_44_avx2_entries:
  vpmovzxbd (%r11), %ymm3
  vmovdqa 64(%rdi), %ymm11
  vmovdqa 96(%rdi), %ymm6
  vpmovzxbd 16(%r11), %ymm13
  vpsubd %ymm13, %ymm11, %ymm5
  vmovdqa 32(%rdi), %ymm7
  vpmovzxbd 8(%r11), %ymm10
  vpsubd %ymm10, %ymm7, %ymm4
  vpxor Ldsa_avx2_c81(%rip), %ymm4, %ymm8
  vpmovzxbd 24(%r11), %ymm7
  vmovdqa (%rdi), %ymm15
  vpcmpgtd Ldsa_avx2_c82(%rip), %ymm8, %ymm14
  vpsubd %ymm7, %ymm6, %ymm7
  vpxor Ldsa_avx2_c81(%rip), %ymm7, %ymm12
  vpsubd %ymm3, %ymm15, %ymm10
  vmovdqa %ymm10, (%rdi)
  vpxor Ldsa_avx2_c81(%rip), %ymm10, %ymm1
  vpcmpgtd Ldsa_avx2_c82(%rip), %ymm1, %ymm3
  vpor %ymm3, %ymm0, %ymm1
  vpor %ymm14, %ymm1, %ymm1
  vmovdqa %ymm4, 32(%rdi)
  vpxor Ldsa_avx2_c81(%rip), %ymm5, %ymm2
  vpcmpgtd Ldsa_avx2_c82(%rip), %ymm2, %ymm9
  vpor %ymm9, %ymm1, %ymm14
  vmovdqa %ymm5, 64(%rdi)
  addq $32, %r11
  vmovdqa %ymm7, 96(%rdi)
  vpcmpgtd Ldsa_avx2_c82(%rip), %ymm12, %ymm4
  vpor %ymm4, %ymm14, %ymm0
  addq $128, %rdi
  decl %eax
  jne Lfastpq_dsa_r0_44_avx2_entries
  vpmovmskb %ymm0, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_44_avx2

FASTP_TEXT fastpq_dsa_z_44_avx2
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_44_avx2
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $12, %eax
  leaq Ldsa_avx2_c83(%rip), %r8
  callq fastpq_dsa_product2_avx2
  vpxor %ymm0, %ymm0, %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_z_44_avx2_entries:
  vmovdqu (%rsi), %xmm9
  vpmovzxbd (%r11), %ymm15
  vpsllvd Ldsa_avx2_c86(%rip), %ymm15, %ymm2
  vinserti128 $1, 9(%rsi), %ymm9, %ymm3
  vmovdqu 11(%rsi), %ymm11
  vpshufb Ldsa_avx2_c84(%rip), %ymm3, %ymm12
  vpsllvq Ldsa_avx2_c53(%rip), %ymm12, %ymm9
  vpshufb Ldsa_avx2_c92(%rip), %ymm11, %ymm3
  vpsllvq Ldsa_avx2_c53(%rip), %ymm3, %ymm4
  vpand Ldsa_avx2_c85(%rip), %ymm9, %ymm6
  vpsubd %ymm2, %ymm6, %ymm11
  vpxor Ldsa_avx2_c81(%rip), %ymm11, %ymm10
  vpaddd Ldsa_avx2_c88(%rip), %ymm11, %ymm7
  vpmovzxbd 8(%r11), %ymm15
  vpsllvd Ldsa_avx2_c86(%rip), %ymm15, %ymm14
  vpand Ldsa_avx2_c85(%rip), %ymm4, %ymm4
  vmovdqu 29(%rsi), %ymm13
  vpcmpgtd Ldsa_avx2_c87(%rip), %ymm10, %ymm1
  vpshufb Ldsa_avx2_c92(%rip), %ymm13, %ymm6
  vpsllvq Ldsa_avx2_c53(%rip), %ymm6, %ymm8
  vpsubd %ymm14, %ymm4, %ymm4
  vpaddd Ldsa_avx2_c88(%rip), %ymm4, %ymm12
  vpsrlvq Ldsa_avx2_c89(%rip), %ymm12, %ymm13
  vpshufb Ldsa_avx2_c90(%rip), %ymm13, %ymm5
  vpsrlvq Ldsa_avx2_c89(%rip), %ymm7, %ymm2
  vpshufb Ldsa_avx2_c90(%rip), %ymm2, %ymm14
  vpor %ymm5, %ymm13, %ymm11
  vpshufb Ldsa_avx2_c91(%rip), %ymm11, %ymm11
  vmovdqu 47(%rsi), %ymm5
  vpor %ymm14, %ymm2, %ymm2
  vpshufb Ldsa_avx2_c91(%rip), %ymm2, %ymm2
  vpmovzxbd 16(%r11), %ymm7
  vpmovzxbd 24(%r11), %ymm9
  vpsllvd Ldsa_avx2_c86(%rip), %ymm7, %ymm12
  vpand Ldsa_avx2_c85(%rip), %ymm8, %ymm6
  vpsubd %ymm12, %ymm6, %ymm6
  vpaddd Ldsa_avx2_c88(%rip), %ymm6, %ymm14
  vpsrlvq Ldsa_avx2_c89(%rip), %ymm14, %ymm7
  vpshufb Ldsa_avx2_c90(%rip), %ymm7, %ymm14
  vpor %ymm14, %ymm7, %ymm7
  vpshufb Ldsa_avx2_c91(%rip), %ymm7, %ymm14
  vpxor Ldsa_avx2_c81(%rip), %ymm6, %ymm10
  vpsllvd Ldsa_avx2_c86(%rip), %ymm9, %ymm6
  vpxor Ldsa_avx2_c81(%rip), %ymm4, %ymm15
  vpshufb Ldsa_avx2_c92(%rip), %ymm5, %ymm13
  vpsllvq Ldsa_avx2_c53(%rip), %ymm13, %ymm13
  vpcmpgtd Ldsa_avx2_c87(%rip), %ymm10, %ymm10
  vpand Ldsa_avx2_c85(%rip), %ymm13, %ymm12
  vpsubd %ymm6, %ymm12, %ymm8
  addq $72, %rsi
  vpxor Ldsa_avx2_c81(%rip), %ymm8, %ymm6
  vpaddd Ldsa_avx2_c88(%rip), %ymm8, %ymm9
  vpsrlvq Ldsa_avx2_c89(%rip), %ymm9, %ymm7
  vpshufb Ldsa_avx2_c90(%rip), %ymm7, %ymm5
  vpor %ymm5, %ymm7, %ymm9
  addq $32, %r11
  vpshufb Ldsa_avx2_c91(%rip), %ymm9, %ymm3
  vmovdqu %xmm2, (%rdi)
  vextracti128 $1, %ymm2, 9(%rdi)
  vmovdqu %xmm11, 18(%rdi)
  vpor %ymm1, %ymm0, %ymm5
  vextracti128 $1, %ymm11, 27(%rdi)
  vmovdqu %xmm14, 36(%rdi)
  vpcmpgtd Ldsa_avx2_c87(%rip), %ymm15, %ymm15
  vpor %ymm15, %ymm5, %ymm5
  vpor %ymm10, %ymm5, %ymm13
  vextracti128 $1, %ymm14, 45(%rdi)
  vmovdqu %xmm3, 54(%rdi)
  vextracti128 $1, %ymm3, 63(%rdi)
  addq $72, %rdi
  vpcmpgtd Ldsa_avx2_c87(%rip), %ymm6, %ymm8
  vpor %ymm8, %ymm13, %ymm0
  decl %eax
  jne Lfastpq_dsa_z_44_avx2_entries
  vpmovmskb %ymm0, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_44_avx2

FASTP_TEXT fastpq_dsa_hint44_avx2
/* (bits, low, w1, further, c, scratch): returns the number of hints, plus 1024 if c t0 reaches gamma2.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint44_avx2
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $4, %r8d
  movl $5, %eax
  callq fastpq_dsa_tail_product_avx2
  vmovdqa Ldsa_avx2_c97(%rip), %ymm0
  vmovdqa Ldsa_avx2_c47(%rip), %ymm1
  leaq -1024(%r11), %rax
  xorl %ecx, %ecx
  movl $8, %r8d
  vpxor %ymm2, %ymm2, %ymm2
  .p2align 4
Lfastpq_dsa_hint44_avx2_entries:
  vbroadcasti128 (%rdx), %ymm3
  vbroadcasti128 (%rdx), %ymm4
  vpermq $216, (%rsi), %ymm5
  vpermq $216, 32(%rsi), %ymm6
  vmovdqa (%rax), %ymm7
  vmovdqa 32(%rax), %ymm8
  vpshufb Ldsa_avx2_c94(%rip), %ymm3, %ymm3
  vpshufb Ldsa_avx2_c99(%rip), %ymm4, %ymm4
  vpabsd %ymm7, %ymm9
  vpabsd %ymm8, %ymm10
  vpcmpgtd Ldsa_avx2_c93(%rip), %ymm9, %ymm9
  vpaddd %ymm5, %ymm7, %ymm5
  vpcmpgtd Ldsa_avx2_c93(%rip), %ymm10, %ymm7
  vpaddd %ymm6, %ymm8, %ymm6
  vpcmpgtd %ymm5, %ymm0, %ymm8
  vpcmpgtd %ymm6, %ymm0, %ymm10
  vpand Ldsa_avx2_c95(%rip), %ymm3, %ymm3
  vpand Ldsa_avx2_c95(%rip), %ymm4, %ymm4
  vpor %ymm9, %ymm2, %ymm2
  vpermq $216, 64(%rsi), %ymm9
  vmovdqa 64(%rax), %ymm11
  vpor %ymm7, %ymm2, %ymm2
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm3, %ymm3
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm4, %ymm4
  vpabsd %ymm11, %ymm7
  vpcmpgtd Ldsa_avx2_c93(%rip), %ymm7, %ymm7
  vpaddd %ymm9, %ymm11, %ymm9
  vpaddd %ymm3, %ymm5, %ymm3
  vbroadcasti128 2(%rdx), %ymm5
  vpaddd %ymm4, %ymm6, %ymm4
  vpcmpgtd Ldsa_avx2_c98(%rip), %ymm3, %ymm3
  vpcmpgtd Ldsa_avx2_c98(%rip), %ymm4, %ymm4
  vpor %ymm7, %ymm2, %ymm2
  vpshufb Ldsa_avx2_c100(%rip), %ymm5, %ymm5
  vpor %ymm3, %ymm8, %ymm3
  vbroadcasti128 8(%rdx), %ymm6
  vpermq $216, 96(%rsi), %ymm7
  vmovdqa 96(%rax), %ymm8
  vpcmpgtd %ymm9, %ymm0, %ymm11
  vpor %ymm4, %ymm10, %ymm4
  vpackssdw %ymm4, %ymm3, %ymm3
  vpand Ldsa_avx2_c95(%rip), %ymm5, %ymm4
  vpshufb Ldsa_avx2_c100(%rip), %ymm6, %ymm5
  vpabsd %ymm8, %ymm6
  vpcmpgtd Ldsa_avx2_c93(%rip), %ymm6, %ymm6
  vpaddd %ymm7, %ymm8, %ymm7
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm4, %ymm4
  vpcmpgtd %ymm7, %ymm0, %ymm8
  vpand Ldsa_avx2_c95(%rip), %ymm5, %ymm5
  vpor %ymm6, %ymm2, %ymm2
  vpaddd %ymm4, %ymm9, %ymm4
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm5, %ymm5
  vpcmpgtd Ldsa_avx2_c98(%rip), %ymm4, %ymm4
  vpaddd %ymm5, %ymm7, %ymm5
  vpcmpgtd Ldsa_avx2_c98(%rip), %ymm5, %ymm5
  vpor %ymm4, %ymm11, %ymm4
  addq $128, %rsi
  addq $128, %rax
  addq $24, %rdx
  vpor %ymm5, %ymm8, %ymm5
  vpackssdw %ymm5, %ymm4, %ymm4
  vpacksswb %ymm4, %ymm3, %ymm3
  vpermd %ymm3, %ymm1, %ymm3
  vpmovmskb %ymm3, %r9d
  popcntq %r9, %r10
  movl %r9d, (%rdi)
  addq $4, %rdi
  addq %r10, %rcx
  decl %r8d
  jne Lfastpq_dsa_hint44_avx2_entries
  vpmovmskb %ymm2, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  shll $10, %eax
  addq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint44_avx2

FASTP_TEXT fastpq_dsa_verify_c65_avx2
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c65_avx2
  jmp fastpq_dsa_verify_c_avx2
FASTP_END fastpq_dsa_verify_c65_avx2

FASTP_TEXT fastpq_dsa_aim65_avx2
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim65_avx2
  jmp fastpq_dsa_aim_avx2
FASTP_END fastpq_dsa_aim65_avx2

FASTP_TEXT fastpq_dsa_hint_c65_avx2
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c65_avx2
  jmp fastpq_dsa_hint_c_avx2
FASTP_END fastpq_dsa_hint_c65_avx2

FASTP_TEXT fastpq_dsa_key_row65_avx2
/* Continues in key_row, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row65_avx2
  movl $5, %eax
  jmp fastpq_dsa_key_row_avx2
FASTP_END fastpq_dsa_key_row65_avx2

FASTP_TEXT fastpq_dsa_commit_row65_avx2
/* Continues in commit_by32, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row65_avx2
  movl $5, %eax
  jmp fastpq_dsa_commit_by32_avx2
FASTP_END fastpq_dsa_commit_row65_avx2

FASTP_TEXT fastpq_dsa_verify_row65_avx2
/* Continues in verify_by32, with 5 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row65_avx2
  movl $5, %eax
  jmp fastpq_dsa_verify_by32_avx2
FASTP_END fastpq_dsa_verify_row65_avx2

FASTP_TEXT fastpq_dsa_z_ntt65_avx2
/* Continues in z_by19, with 524091 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt65_avx2
  movl $524091, %eax
  jmp fastpq_dsa_z_by19_avx2
FASTP_END fastpq_dsa_z_ntt65_avx2

FASTP_TEXT fastpq_dsa_r0_65_avx2
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_65_avx2
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $15, %eax
  leaq Ldsa_avx2_c80(%rip), %r8
  callq fastpq_dsa_product4_avx2
  vpxor %ymm0, %ymm0, %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_r0_65_avx2_entries:
  vpmovzxwd 16(%r11), %ymm11
  vmovdqa 64(%rdi), %ymm15
  vpmovzxwd (%r11), %ymm10
  vmovdqa 96(%rdi), %ymm14
  vpmovzxwd 32(%r11), %ymm7
  vmovdqa 32(%rdi), %ymm13
  vmovdqa (%rdi), %ymm8
  vpsubd %ymm10, %ymm8, %ymm12
  vpxor Ldsa_avx2_c81(%rip), %ymm12, %ymm8
  vmovdqa %ymm12, (%rdi)
  vpmovzxwd 48(%r11), %ymm3
  vpsubd %ymm11, %ymm13, %ymm13
  addq $64, %r11
  vpsubd %ymm7, %ymm15, %ymm1
  vpxor Ldsa_avx2_c81(%rip), %ymm1, %ymm2
  vmovdqa %ymm1, 64(%rdi)
  vpcmpgtd Ldsa_avx2_c101(%rip), %ymm8, %ymm6
  vpcmpgtd Ldsa_avx2_c101(%rip), %ymm2, %ymm11
  vpor %ymm6, %ymm0, %ymm0
  vpxor Ldsa_avx2_c81(%rip), %ymm13, %ymm4
  vpsubd %ymm3, %ymm14, %ymm14
  vpcmpgtd Ldsa_avx2_c101(%rip), %ymm4, %ymm10
  vpor %ymm10, %ymm0, %ymm6
  vmovdqa %ymm14, 96(%rdi)
  vpxor Ldsa_avx2_c81(%rip), %ymm14, %ymm7
  vmovdqa %ymm13, 32(%rdi)
  addq $128, %rdi
  vpor %ymm11, %ymm6, %ymm2
  vpcmpgtd Ldsa_avx2_c101(%rip), %ymm7, %ymm12
  vpor %ymm12, %ymm2, %ymm0
  decl %eax
  jne Lfastpq_dsa_r0_65_avx2_entries
  vpmovmskb %ymm0, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_65_avx2

FASTP_TEXT fastpq_dsa_z_65_avx2
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_65_avx2
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $15, %eax
  leaq Ldsa_avx2_c102(%rip), %r8
  callq fastpq_dsa_product4_avx2
  vpxor %ymm0, %ymm0, %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_z_65_avx2_entries:
  vmovdqu 54(%rsi), %ymm5
  vpmovzxwd 32(%r11), %ymm12
  vpshufb Ldsa_avx2_c106(%rip), %ymm5, %ymm14
  vpmovzxwd 16(%r11), %ymm15
  vmovdqu (%rsi), %xmm9
  vmovdqu 34(%rsi), %ymm13
  vpshufb Ldsa_avx2_c106(%rip), %ymm13, %ymm3
  vinserti128 $1, 10(%rsi), %ymm9, %ymm1
  vmovdqu 14(%rsi), %ymm11
  vpmovzxwd 48(%r11), %ymm2
  vpshufb Ldsa_avx2_c106(%rip), %ymm11, %ymm7
  vpsllq $4, %ymm14, %ymm4
  vpmovzxwd (%r11), %ymm11
  vpsllq $4, %ymm3, %ymm10
  vpsllvd Ldsa_avx2_c49(%rip), %ymm12, %ymm12
  vpshufb Ldsa_avx2_c103(%rip), %ymm1, %ymm9
  addq $64, %r11
  vpsllq $4, %ymm7, %ymm8
  vpsllvd Ldsa_avx2_c49(%rip), %ymm15, %ymm6
  vpsubd %ymm6, %ymm8, %ymm1
  vpsllq $4, %ymm9, %ymm6
  vpaddd Ldsa_avx2_c105(%rip), %ymm1, %ymm3
  vpsubd %ymm12, %ymm10, %ymm5
  vpsllvd Ldsa_avx2_c49(%rip), %ymm11, %ymm15
  vpsrlq $4, %ymm3, %ymm13
  vpshufb Ldsa_avx2_c50(%rip), %ymm13, %ymm13
  vpaddd Ldsa_avx2_c105(%rip), %ymm5, %ymm9
  vpsubd %ymm15, %ymm6, %ymm8
  addq $80, %rsi
  vpxor Ldsa_avx2_c81(%rip), %ymm1, %ymm15
  vpcmpgtd Ldsa_avx2_c104(%rip), %ymm15, %ymm1
  vpsllvd Ldsa_avx2_c49(%rip), %ymm2, %ymm2
  vpaddd Ldsa_avx2_c105(%rip), %ymm8, %ymm12
  vpsrlq $4, %ymm12, %ymm14
  vpshufb Ldsa_avx2_c50(%rip), %ymm14, %ymm10
  vmovdqu %xmm10, (%rdi)
  vpsubd %ymm2, %ymm4, %ymm12
  vpxor Ldsa_avx2_c81(%rip), %ymm8, %ymm3
  vpcmpgtd Ldsa_avx2_c104(%rip), %ymm3, %ymm15
  vpsrlq $4, %ymm9, %ymm9
  vpshufb Ldsa_avx2_c50(%rip), %ymm9, %ymm14
  vextracti128 $1, %ymm10, 10(%rdi)
  vmovdqu %xmm13, 20(%rdi)
  vextracti128 $1, %ymm13, 30(%rdi)
  vmovdqu %xmm14, 40(%rdi)
  vpaddd Ldsa_avx2_c105(%rip), %ymm12, %ymm6
  vextracti128 $1, %ymm14, 50(%rdi)
  vpsrlq $4, %ymm6, %ymm7
  vpshufb Ldsa_avx2_c50(%rip), %ymm7, %ymm2
  vpxor Ldsa_avx2_c81(%rip), %ymm5, %ymm7
  vpxor Ldsa_avx2_c81(%rip), %ymm12, %ymm4
  vpcmpgtd Ldsa_avx2_c104(%rip), %ymm4, %ymm10
  vmovdqu %xmm2, 60(%rdi)
  vpor %ymm15, %ymm0, %ymm6
  vpor %ymm1, %ymm6, %ymm13
  vpcmpgtd Ldsa_avx2_c104(%rip), %ymm7, %ymm15
  vpor %ymm15, %ymm13, %ymm9
  vpor %ymm10, %ymm9, %ymm0
  vextracti128 $1, %ymm2, 70(%rdi)
  addq $80, %rdi
  decl %eax
  jne Lfastpq_dsa_z_65_avx2_entries
  vpmovmskb %ymm0, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_65_avx2

FASTP_TEXT fastpq_dsa_hint65_avx2
/* (bits, low, w1, further, c, scratch): returns the number of hints.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint65_avx2
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $7, %r8d
  movl $6, %eax
  callq fastpq_dsa_tail_product_avx2
  vmovdqa Ldsa_avx2_c109(%rip), %ymm0
  vmovdqa Ldsa_avx2_c47(%rip), %ymm1
  leaq -1024(%r11), %rax
  xorl %ecx, %ecx
  movl $8, %r8d
  .p2align 4
Lfastpq_dsa_hint65_avx2_entries:
  vpermq $216, 32(%rsi), %ymm4
  vpermq $216, 64(%rsi), %ymm10
  vbroadcasti128 (%rdx), %ymm6
  vbroadcasti128 (%rdx), %ymm5
  vmovdqa 96(%rax), %ymm13
  vpshufb Ldsa_avx2_c111(%rip), %ymm5, %ymm8
  vbroadcasti128 (%rdx), %ymm3
  vbroadcasti128 (%rdx), %ymm2
  vpshufb Ldsa_avx2_c107(%rip), %ymm2, %ymm5
  vpand Ldsa_avx2_c108(%rip), %ymm8, %ymm8
  vpermq $216, (%rsi), %ymm9
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm8, %ymm8
  vmovdqa 32(%rax), %ymm14
  vpand Ldsa_avx2_c108(%rip), %ymm5, %ymm5
  vpshufb Ldsa_avx2_c112(%rip), %ymm3, %ymm2
  vpermq $216, 96(%rsi), %ymm15
  vpshufb Ldsa_avx2_c113(%rip), %ymm6, %ymm12
  vmovdqa (%rax), %ymm11
  vpaddd %ymm15, %ymm13, %ymm13
  vpaddd %ymm9, %ymm11, %ymm15
  addq $16, %rdx
  vpaddd %ymm4, %ymm14, %ymm14
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm5, %ymm5
  vpand Ldsa_avx2_c108(%rip), %ymm12, %ymm12
  vpand Ldsa_avx2_c108(%rip), %ymm2, %ymm2
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm12, %ymm6
  vmovdqa 64(%rax), %ymm3
  vpaddd %ymm10, %ymm3, %ymm7
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm2, %ymm12
  vpcmpgtd %ymm13, %ymm0, %ymm10
  vpcmpgtd %ymm15, %ymm0, %ymm3
  vpaddd %ymm12, %ymm7, %ymm12
  vpaddd %ymm5, %ymm15, %ymm11
  vpaddd %ymm6, %ymm13, %ymm2
  vpcmpgtd %ymm14, %ymm0, %ymm9
  addq $128, %rax
  vpcmpgtd Ldsa_avx2_c110(%rip), %ymm11, %ymm11
  vpor %ymm11, %ymm3, %ymm15
  addq $128, %rsi
  vpcmpgtd Ldsa_avx2_c110(%rip), %ymm2, %ymm11
  vpcmpgtd %ymm7, %ymm0, %ymm4
  vpaddd %ymm8, %ymm14, %ymm8
  vpcmpgtd Ldsa_avx2_c110(%rip), %ymm8, %ymm13
  vpor %ymm13, %ymm9, %ymm7
  vpackssdw %ymm7, %ymm15, %ymm9
  vpcmpgtd Ldsa_avx2_c110(%rip), %ymm12, %ymm5
  vpor %ymm5, %ymm4, %ymm5
  vpor %ymm11, %ymm10, %ymm11
  vpackssdw %ymm11, %ymm5, %ymm8
  vpacksswb %ymm8, %ymm9, %ymm14
  vpermd %ymm14, %ymm1, %ymm2
  vpmovmskb %ymm2, %r9d
  movl %r9d, (%rdi)
  popcntq %r9, %r10
  addq $4, %rdi
  addq %r10, %rcx
  decl %r8d
  jne Lfastpq_dsa_hint65_avx2_entries
  movq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint65_avx2

FASTP_TEXT fastpq_dsa_verify_c87_avx2
/* Continues in verify_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_c87_avx2
  jmp fastpq_dsa_verify_c_avx2
FASTP_END fastpq_dsa_verify_c87_avx2

FASTP_TEXT fastpq_dsa_aim87_avx2
/* Continues in aim. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_aim87_avx2
  jmp fastpq_dsa_aim_avx2
FASTP_END fastpq_dsa_aim87_avx2

FASTP_TEXT fastpq_dsa_hint_c87_avx2
/* Continues in hint_c. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint_c87_avx2
  jmp fastpq_dsa_hint_c_avx2
FASTP_END fastpq_dsa_hint_c87_avx2

FASTP_TEXT fastpq_dsa_key_row87_avx2
/* Continues in key_row, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_key_row87_avx2
  movl $7, %eax
  jmp fastpq_dsa_key_row_avx2
FASTP_END fastpq_dsa_key_row87_avx2

FASTP_TEXT fastpq_dsa_commit_row87_avx2
/* Continues in commit_by32, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_commit_row87_avx2
  movl $7, %eax
  jmp fastpq_dsa_commit_by32_avx2
FASTP_END fastpq_dsa_commit_row87_avx2

FASTP_TEXT fastpq_dsa_verify_row87_avx2
/* Continues in verify_by32, with 7 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_verify_row87_avx2
  movl $7, %eax
  jmp fastpq_dsa_verify_by32_avx2
FASTP_END fastpq_dsa_verify_row87_avx2

FASTP_TEXT fastpq_dsa_z_ntt87_avx2
/* Continues in z_by19, with 524167 in rax. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_ntt87_avx2
  movl $524167, %eax
  jmp fastpq_dsa_z_by19_avx2
FASTP_END fastpq_dsa_z_ntt87_avx2

FASTP_TEXT fastpq_dsa_r0_87_avx2
/* (low, aimed, further, scratch): subtracts c s2 from the low part; returns 1 if an entry reaches gamma2 - beta. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_r0_87_avx2
  movq %rcx, %r11
  movq %rsi, %r9
  movq %rdx, %r10
  movl $19, %eax
  leaq Ldsa_avx2_c80(%rip), %r8
  callq fastpq_dsa_product2_avx2
  vpxor %ymm0, %ymm0, %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_r0_87_avx2_entries:
  vmovdqa (%rdi), %ymm8
  vpmovzxbd (%r11), %ymm12
  vpmovzxbd 16(%r11), %ymm7
  vpmovzxbd 8(%r11), %ymm4
  vpsubd %ymm12, %ymm8, %ymm5
  vmovdqa 96(%rdi), %ymm9
  vmovdqa 64(%rdi), %ymm11
  vpsubd %ymm7, %ymm11, %ymm2
  vmovdqa %ymm2, 64(%rdi)
  vmovdqa 32(%rdi), %ymm14
  vpxor Ldsa_avx2_c81(%rip), %ymm5, %ymm10
  vpmovzxbd 24(%r11), %ymm7
  vpcmpgtd Ldsa_avx2_c114(%rip), %ymm10, %ymm1
  vpor %ymm1, %ymm0, %ymm3
  vpsubd %ymm4, %ymm14, %ymm14
  vmovdqa %ymm14, 32(%rdi)
  vpsubd %ymm7, %ymm9, %ymm15
  vmovdqa %ymm15, 96(%rdi)
  vpxor Ldsa_avx2_c81(%rip), %ymm15, %ymm4
  vpxor Ldsa_avx2_c81(%rip), %ymm2, %ymm6
  vpxor Ldsa_avx2_c81(%rip), %ymm14, %ymm13
  vpcmpgtd Ldsa_avx2_c114(%rip), %ymm6, %ymm6
  vpcmpgtd Ldsa_avx2_c114(%rip), %ymm13, %ymm8
  vpor %ymm8, %ymm3, %ymm7
  vpor %ymm6, %ymm7, %ymm8
  vmovdqa %ymm5, (%rdi)
  addq $128, %rdi
  addq $32, %r11
  vpcmpgtd Ldsa_avx2_c114(%rip), %ymm4, %ymm9
  vpor %ymm9, %ymm8, %ymm0
  decl %eax
  jne Lfastpq_dsa_r0_87_avx2_entries
  vpmovmskb %ymm0, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_r0_87_avx2

FASTP_TEXT fastpq_dsa_z_87_avx2
/* (out, mask, aimed, further, scratch): z, packed; returns 1 if an entry reaches gamma1 - beta.
 * Two fields are kept together in a 64-bit quadword, the lower one at the top of its 32-bit word. The test is made on the field less beta + 1. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_z_87_avx2
  movq %r8, %r11
  movq %rdx, %r9
  movq %rcx, %r10
  movl $19, %eax
  leaq Ldsa_avx2_c115(%rip), %r8
  callq fastpq_dsa_product2_avx2
  vpxor %ymm0, %ymm0, %ymm0
  movl $8, %eax
  .p2align 4
Lfastpq_dsa_z_87_avx2_entries:
  vmovdqu (%rsi), %xmm11
  vinserti128 $1, 10(%rsi), %ymm11, %ymm9
  vmovdqu 14(%rsi), %ymm14
  vpshufb Ldsa_avx2_c106(%rip), %ymm14, %ymm7
  vmovdqu 34(%rsi), %ymm2
  vmovdqu 54(%rsi), %ymm10
  addq $80, %rsi
  vpshufb Ldsa_avx2_c106(%rip), %ymm10, %ymm4
  vpmovzxbd 8(%r11), %ymm8
  vpsllvd Ldsa_avx2_c49(%rip), %ymm8, %ymm5
  vpmovzxbd 24(%r11), %ymm15
  vpsllq $4, %ymm7, %ymm1
  vpsllvd Ldsa_avx2_c49(%rip), %ymm15, %ymm15
  vpmovzxbd 16(%r11), %ymm3
  vpmovzxbd (%r11), %ymm6
  vpsllvd Ldsa_avx2_c49(%rip), %ymm6, %ymm6
  addq $32, %r11
  vpsubd %ymm5, %ymm1, %ymm11
  vpsllvd Ldsa_avx2_c49(%rip), %ymm3, %ymm3
  vpshufb Ldsa_avx2_c103(%rip), %ymm9, %ymm13
  vpsllq $4, %ymm4, %ymm4
  vpsubd %ymm15, %ymm4, %ymm15
  vpshufb Ldsa_avx2_c106(%rip), %ymm2, %ymm7
  vpaddd Ldsa_avx2_c117(%rip), %ymm11, %ymm10
  vpsllq $4, %ymm13, %ymm12
  vpaddd Ldsa_avx2_c117(%rip), %ymm15, %ymm1
  vpsubd %ymm6, %ymm12, %ymm12
  vpsllq $4, %ymm7, %ymm9
  vpsrlq $4, %ymm10, %ymm4
  vpaddd Ldsa_avx2_c117(%rip), %ymm12, %ymm14
  vpxor Ldsa_avx2_c81(%rip), %ymm11, %ymm8
  vpsrlq $4, %ymm14, %ymm6
  vpshufb Ldsa_avx2_c50(%rip), %ymm6, %ymm6
  vpsubd %ymm3, %ymm9, %ymm9
  vmovdqu %xmm6, (%rdi)
  vextracti128 $1, %ymm6, 10(%rdi)
  vpshufb Ldsa_avx2_c50(%rip), %ymm4, %ymm4
  vmovdqu %xmm4, 20(%rdi)
  vpxor Ldsa_avx2_c81(%rip), %ymm12, %ymm11
  vpaddd Ldsa_avx2_c117(%rip), %ymm9, %ymm2
  vpsrlq $4, %ymm1, %ymm3
  vextracti128 $1, %ymm4, 30(%rdi)
  vpsrlq $4, %ymm2, %ymm14
  vpcmpgtd Ldsa_avx2_c116(%rip), %ymm11, %ymm12
  vpshufb Ldsa_avx2_c50(%rip), %ymm14, %ymm13
  vpor %ymm12, %ymm0, %ymm7
  vpcmpgtd Ldsa_avx2_c116(%rip), %ymm8, %ymm4
  vpor %ymm4, %ymm7, %ymm12
  vmovdqu %xmm13, 40(%rdi)
  vextracti128 $1, %ymm13, 50(%rdi)
  vpshufb Ldsa_avx2_c50(%rip), %ymm3, %ymm1
  vmovdqu %xmm1, 60(%rdi)
  vextracti128 $1, %ymm1, 70(%rdi)
  vpxor Ldsa_avx2_c81(%rip), %ymm9, %ymm14
  vpxor Ldsa_avx2_c81(%rip), %ymm15, %ymm5
  addq $80, %rdi
  vpcmpgtd Ldsa_avx2_c116(%rip), %ymm5, %ymm9
  vpcmpgtd Ldsa_avx2_c116(%rip), %ymm14, %ymm6
  vpor %ymm6, %ymm12, %ymm12
  vpor %ymm9, %ymm12, %ymm0
  decl %eax
  jne Lfastpq_dsa_z_87_avx2_entries
  vpmovmskb %ymm0, %eax
  negl %eax
  sbbl %eax, %eax
  andl $1, %eax
  retq
FASTP_END fastpq_dsa_z_87_avx2

FASTP_TEXT fastpq_dsa_hint87_avx2
/* (bits, low, w1, further, c, scratch): returns the number of hints.
 * x is gamma2 - beta - 1 less the number that is compared with gamma2 and -gamma2. */
  .p2align 6
FASTP_LOCAL fastpq_dsa_hint87_avx2
  movq %r9, %r11
  movq %r8, %r9
  movq %rcx, %r10
  movl $4, %r8d
  movl $8, %eax
  callq fastpq_dsa_tail_product_avx2
  vmovdqa Ldsa_avx2_c118(%rip), %ymm0
  vmovdqa Ldsa_avx2_c47(%rip), %ymm1
  leaq -1024(%r11), %rax
  xorl %ecx, %ecx
  movl $8, %r8d
  .p2align 4
Lfastpq_dsa_hint87_avx2_entries:
  vpermq $216, 64(%rsi), %ymm2
  vmovdqa 96(%rax), %ymm15
  vbroadcasti128 (%rdx), %ymm11
  vpshufb Ldsa_avx2_c107(%rip), %ymm11, %ymm3
  vpermq $216, (%rsi), %ymm10
  vbroadcasti128 (%rdx), %ymm7
  vmovdqa (%rax), %ymm8
  vpermq $216, 32(%rsi), %ymm5
  vpshufb Ldsa_avx2_c113(%rip), %ymm7, %ymm7
  vbroadcasti128 (%rdx), %ymm13
  vpshufb Ldsa_avx2_c112(%rip), %ymm13, %ymm13
  vbroadcasti128 (%rdx), %ymm14
  vpermq $216, 96(%rsi), %ymm6
  vpaddd %ymm10, %ymm8, %ymm12
  vpshufb Ldsa_avx2_c111(%rip), %ymm14, %ymm14
  vpand Ldsa_avx2_c108(%rip), %ymm13, %ymm8
  vmovdqa 32(%rax), %ymm11
  vmovdqa 64(%rax), %ymm10
  addq $16, %rdx
  vpand Ldsa_avx2_c108(%rip), %ymm3, %ymm9
  vpaddd %ymm5, %ymm11, %ymm11
  vpand Ldsa_avx2_c108(%rip), %ymm7, %ymm4
  vpaddd %ymm2, %ymm10, %ymm10
  vpcmpgtd %ymm10, %ymm0, %ymm2
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm4, %ymm13
  addq $128, %rax
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm8, %ymm7
  vpaddd %ymm7, %ymm10, %ymm3
  vpand Ldsa_avx2_c108(%rip), %ymm14, %ymm14
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm14, %ymm8
  vpcmpeqd Ldsa_avx2_c96(%rip), %ymm9, %ymm9
  vpaddd %ymm9, %ymm12, %ymm9
  vpaddd %ymm6, %ymm15, %ymm10
  vpcmpgtd %ymm11, %ymm0, %ymm5
  vpaddd %ymm13, %ymm10, %ymm6
  vpcmpgtd Ldsa_avx2_c119(%rip), %ymm6, %ymm15
  vpcmpgtd Ldsa_avx2_c119(%rip), %ymm9, %ymm9
  vpaddd %ymm8, %ymm11, %ymm6
  vpcmpgtd Ldsa_avx2_c119(%rip), %ymm6, %ymm13
  vpcmpgtd %ymm10, %ymm0, %ymm7
  vpcmpgtd %ymm12, %ymm0, %ymm12
  vpor %ymm9, %ymm12, %ymm14
  vpor %ymm13, %ymm5, %ymm4
  vpackssdw %ymm4, %ymm14, %ymm12
  addq $128, %rsi
  vpor %ymm15, %ymm7, %ymm13
  vpcmpgtd Ldsa_avx2_c119(%rip), %ymm3, %ymm11
  vpor %ymm11, %ymm2, %ymm2
  vpackssdw %ymm13, %ymm2, %ymm2
  vpacksswb %ymm2, %ymm12, %ymm7
  vpermd %ymm7, %ymm1, %ymm3
  vpmovmskb %ymm3, %r9d
  movl %r9d, (%rdi)
  addq $4, %rdi
  popcntq %r9, %r11
  addq %r11, %rcx
  decl %r8d
  jne Lfastpq_dsa_hint87_avx2_entries
  movq %rcx, %rax
  retq
FASTP_END fastpq_dsa_hint87_avx2

FASTP_RODATA dsa_avx2
  .p2align 6, 0
Ldsa_avx2_gather:
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x0, 0x0, 0x0, 0x0, 0x0
  .byte 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x0, 0x0, 0x0, 0x0
  .byte 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x0, 0x0, 0x0, 0x0
  .byte 0x3, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x0, 0x0, 0x0
  .byte 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x0, 0x0, 0x0, 0x0
  .byte 0x3, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x5, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x0, 0x0, 0x0
  .byte 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x0, 0x0, 0x0
  .byte 0x3, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x5, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x0, 0x0
  .byte 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x6, 0x0, 0x0, 0x0, 0x0
  .byte 0x3, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x6, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x6, 0x0, 0x0, 0x0
  .byte 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x6, 0x0, 0x0, 0x0
  .byte 0x3, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x6, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x6, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x6, 0x0, 0x0
  .byte 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x2, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x6, 0x0, 0x0, 0x0
  .byte 0x3, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x6, 0x0, 0x0, 0x0, 0x2, 0x3, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x5, 0x6, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x6, 0x0, 0x0
  .byte 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x2, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x0, 0x0
  .byte 0x3, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x6, 0x0, 0x0, 0x2, 0x3, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x5, 0x6, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x0
  .byte 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x7, 0x0, 0x0, 0x0, 0x0
  .byte 0x3, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x7, 0x0, 0x0, 0x0
  .byte 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x7, 0x0, 0x0, 0x0
  .byte 0x3, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x7, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x7, 0x0, 0x0
  .byte 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x7, 0x0, 0x0, 0x0
  .byte 0x3, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x7, 0x0, 0x0, 0x0, 0x2, 0x3, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x5, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x7, 0x0, 0x0
  .byte 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x2, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x7, 0x0, 0x0
  .byte 0x3, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x7, 0x0, 0x0, 0x2, 0x3, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x5, 0x7, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x7, 0x0
  .byte 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x6, 0x7, 0x0, 0x0, 0x0
  .byte 0x3, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x6, 0x7, 0x0, 0x0, 0x0, 0x2, 0x3, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x6, 0x7, 0x0, 0x0
  .byte 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x2, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x6, 0x7, 0x0, 0x0
  .byte 0x3, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x6, 0x7, 0x0, 0x0, 0x2, 0x3, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x6, 0x7, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x6, 0x7, 0x0
  .byte 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x2, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x2, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x2, 0x5, 0x6, 0x7, 0x0, 0x0
  .byte 0x3, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x3, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x3, 0x5, 0x6, 0x7, 0x0, 0x0, 0x2, 0x3, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x3, 0x5, 0x6, 0x7, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x3, 0x5, 0x6, 0x7, 0x0
  .byte 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x0, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x2, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x2, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x7, 0x0
  .byte 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x0, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x1, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x0, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x0, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7
  .p2align 6, 0
Ldsa_avx2_c0:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx2_c1:
  .byte 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f
  .p2align 6, 0
Ldsa_avx2_c2:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff
  .p2align 6, 0
Ldsa_avx2_c3:
  .short 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000
  .p2align 6, 0
Ldsa_avx2_c4:
  .short 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100, 0x100
  .p2align 6, 0
Ldsa_avx2_c5:
  .byte 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2, 0x1, 0x0, 0xff, 0xfe, 0x2
  .p2align 6, 0
Ldsa_avx2_c6:
  .byte 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2, 0x2
  .p2align 6, 0
Ldsa_avx2_c7:
  .byte 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8, 0x1, 0x8
  .p2align 6, 0
Ldsa_avx2_c8:
  .short 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40
  .p2align 6, 0
Ldsa_avx2_c9:
  .short 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000, 0x1, 0x1000
  .p2align 6, 0
Ldsa_avx2_c10:
  .long 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7
  .p2align 6, 0
Ldsa_avx2_c11:
  .byte 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x8, 0x9, 0xa, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x4, 0x5, 0x6, 0x8, 0x9, 0xa, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c12:
  .byte 0x80, 0x0, 0x80, 0x0, 0x0, 0x1, 0x80, 0x1, 0x80, 0x1, 0x1, 0x2, 0x80, 0x2, 0x80, 0x2, 0x80, 0x3, 0x80, 0x3, 0x3, 0x4, 0x80, 0x4, 0x80, 0x4, 0x4, 0x5, 0x80, 0x5, 0x80, 0x5
  .p2align 6, 0
Ldsa_avx2_c13:
  .short 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1, 0x20, 0x4, 0x80, 0x10, 0x2, 0x40, 0x8, 0x1
  .p2align 6, 0
Ldsa_avx2_c14:
  .byte 0x80, 0x6, 0x80, 0x6, 0x6, 0x7, 0x80, 0x7, 0x80, 0x7, 0x7, 0x8, 0x80, 0x8, 0x80, 0x8, 0x80, 0x9, 0x80, 0x9, 0x9, 0xa, 0x80, 0xa, 0x80, 0xa, 0xa, 0xb, 0x80, 0xb, 0x80, 0xb
  .p2align 6, 0
Ldsa_avx2_c15:
  .byte 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4, 0x4
  .p2align 6, 0
Ldsa_avx2_c16:
  .byte 0x80, 0xa, 0x80, 0xa, 0xa, 0xb, 0x80, 0xb, 0x80, 0xb, 0xb, 0xc, 0x80, 0xc, 0x80, 0xc, 0x80, 0xd, 0x80, 0xd, 0xd, 0xe, 0x80, 0xe, 0x80, 0xe, 0xe, 0xf, 0x80, 0xf, 0x80, 0xf
  .p2align 6, 0
Ldsa_avx2_c17:
  .short 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0
  .p2align 6, 0
Ldsa_avx2_c18:
  .byte 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0, 0xf0
  .p2align 6, 0
Ldsa_avx2_c19:
  .byte 0x4, 0x3, 0x2, 0x1, 0x0, 0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0xfa, 0xf9, 0xf8, 0xf7, 0xf6, 0xf5
  .p2align 6, 0
Ldsa_avx2_c20:
  .byte 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10
  .p2align 6, 0
Ldsa_avx2_c21:
  .byte 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf
  .p2align 6, 0
Ldsa_avx2_c22:
  .byte 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8, 0x8
  .p2align 6, 0
Ldsa_avx2_c23:
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx2_c24:
  .long 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001, 0x7fe001
  .p2align 6, 0
Ldsa_avx2_forward:
  .long 0x9e33e1bc, 0x9e33e1bc, 0x9e33e1bc, 0x9e33e1bc, 0x9e33e1bc, 0x9e33e1bc, 0x9e33e1bc, 0x9e33e1bc, 0xffcf262a, 0xffcf262a, 0xffcf262a, 0xffcf262a, 0xffcf262a, 0xffcf262a, 0xffcf262a, 0xffcf262a
  .long 0xed9ec1d5, 0xed9ec1d5, 0xed9ec1d5, 0xed9ec1d5, 0xed9ec1d5, 0xed9ec1d5, 0xed9ec1d5, 0xed9ec1d5, 0xfff6d1ad, 0xfff6d1ad, 0xfff6d1ad, 0xfff6d1ad, 0xfff6d1ad, 0xfff6d1ad, 0xfff6d1ad, 0xfff6d1ad
  .long 0x6c36b6d5, 0x6c36b6d5, 0x6c36b6d5, 0x6c36b6d5, 0x6c36b6d5, 0x6c36b6d5, 0x6c36b6d5, 0x6c36b6d5, 0x360dd5, 0x360dd5, 0x360dd5, 0x360dd5, 0x360dd5, 0x360dd5, 0x360dd5, 0x360dd5
  .long 0x990b69a8, 0x990b69a8, 0x990b69a8, 0x990b69a8, 0x990b69a8, 0x990b69a8, 0x990b69a8, 0x990b69a8, 0xffcc9293, 0xffcc9293, 0xffcc9293, 0xffcc9293, 0xffcc9293, 0xffcc9293, 0xffcc9293, 0xffcc9293
  .long 0x83e25f90, 0x83e25f90, 0x83e25f90, 0x83e25f90, 0x83e25f90, 0x83e25f90, 0x83e25f90, 0x83e25f90, 0xffc200b3, 0xffc200b3, 0xffc200b3, 0xffc200b3, 0xffc200b3, 0xffc200b3, 0xffc200b3, 0xffc200b3
  .long 0x515bfa5c, 0x515bfa5c, 0x515bfa5c, 0x515bfa5c, 0x515bfa5c, 0x515bfa5c, 0x515bfa5c, 0x515bfa5c, 0x28a3d2, 0x28a3d2, 0x28a3d2, 0x28a3d2, 0x28a3d2, 0x28a3d2, 0x28a3d2, 0x28a3d2
  .long 0xccd84878, 0xccd84878, 0xccd84878, 0xccd84878, 0xccd84878, 0xccd84878, 0xccd84878, 0xccd84878, 0xffe67289, 0xffe67289, 0xffe67289, 0xffe67289, 0xffe67289, 0xffe67289, 0xffe67289, 0xffe67289
  .long 0x6e09d599, 0x36f72a, 0x613a89e0, 0x30911e, 0x6e09d599, 0x36f72a, 0x613a89e0, 0x30911e, 0x53b76b33, 0x29d13f, 0x9271813b, 0xffc94672, 0x53b76b33, 0x29d13f, 0x9271813b, 0xffc94672
  .long 0xa0f8fafd, 0xffd0885e, 0x40314fd4, 0x2010a2, 0xa0f8fafd, 0xffd0885e, 0x40314fd4, 0x2010a2, 0x712c382c, 0x3887f7, 0x236e6151, 0x11b2c3, 0x712c382c, 0x3887f7, 0x236e6151, 0x11b2c3
  .long 0x5ddf591b, 0x2ee3f1, 0xaf7e3e31, 0xffd7c92f, 0x2707337f, 0x137eb9, 0x75ab47e7, 0x3ac6ef, 0x7fca89a3, 0x3fd54c, 0xa0a5ea39, 0xffd05ee0, 0x9d8d3612, 0xffced2e9, 0xf7a0d045, 0xfffbd174
  .long 0x4ca4908b, 0x2648b4, 0x3b300f8e, 0x1d90a2, 0x3df4288e, 0x1ef256, 0x8b70830a, 0xffc5c6d3, 0x55e0ad80, 0x2ae59b, 0xde1b6f20, 0xffef11f4, 0xa4da6d52, 0xffd2789b, 0x7f04d036, 0x3f7288
  .long 0xdb56d, 0x5144c08e, 0xc4e0c0a6, 0xc99e6205, 0xaec2272c, 0xfe317461, 0xd386be08, 0x54b21bde, 0x6d9, 0x289838, 0xffe277c4, 0xffe4d5fd, 0xffd76b3b, 0xffff18f4, 0xffe9c8ee, 0x2a4e78
  .long 0x241d4d0b, 0x8721b760, 0x2a9fa79, 0xb9d9dd04, 0x1374db10, 0x9ba784aa, 0x86dec4a3, 0x8e74fa22, 0x120a23, 0xffc39ff7, 0x154a8, 0xffdcf5b3, 0x9b7ff, 0xffcde04d, 0xffc37e86, 0xffc748ae
  .long 0xff2681a2, 0xc388107d, 0x192061e6, 0x30c75d76, 0x1ed55f1a, 0x872028fc, 0xb50840a6, 0x8d287904, 0xffff935c, 0xffe1cb97, 0xc8d0d, 0x185d96, 0xf66d5, 0xffc39f30, 0xffda8d7f, 0xffc6a297
  .long 0xcc85dfdf, 0x9386a683, 0x97d0e50a, 0x136d432a, 0x51d07f7c, 0xf8597a6e, 0x8cde507a, 0xb4fe9e3e, 0xffe6495f, 0xffc9d0e2, 0xffcbf578, 0x9b434, 0x28de06, 0xfffc2db2, 0xffc67d8c, 0xffda88af
  .long 0xa7e8dee8, 0xa7e8dee8, 0xa7e8dee8, 0xa7e8dee8, 0xa7e8dee8, 0xa7e8dee8, 0xa7e8dee8, 0xa7e8dee8, 0xffd3ff72, 0xffd3ff72, 0xffd3ff72, 0xffd3ff72, 0xffd3ff72, 0xffd3ff72, 0xffd3ff72, 0xffd3ff72
  .long 0x51efdb53, 0x51efdb53, 0x51efdb53, 0x51efdb53, 0x51efdb53, 0x51efdb53, 0x51efdb53, 0x51efdb53, 0x28edb0, 0x28edb0, 0x28edb0, 0x28edb0, 0x28edb0, 0x28edb0, 0x28edb0, 0x28edb0
  .long 0x41100b81, 0x41100b81, 0x41100b81, 0x41100b81, 0x41100b81, 0x41100b81, 0x41100b81, 0x41100b81, 0x207fe4, 0x207fe4, 0x207fe4, 0x207fe4, 0x207fe4, 0x207fe4, 0x207fe4, 0x207fe4
  .long 0x94566270, 0x94566270, 0x94566270, 0x94566270, 0x94566270, 0x94566270, 0x94566270, 0x94566270, 0xffca38a6, 0xffca38a6, 0xffca38a6, 0xffca38a6, 0xffca38a6, 0xffca38a6, 0xffca38a6, 0xffca38a6
  .long 0xf2bd1560, 0xf2bd1560, 0xf2bd1560, 0xf2bd1560, 0xf2bd1560, 0xf2bd1560, 0xf2bd1560, 0xf2bd1560, 0xfff96033, 0xfff96033, 0xfff96033, 0xfff96033, 0xfff96033, 0xfff96033, 0xfff96033, 0xfff96033
  .long 0x14ab0698, 0x14ab0698, 0x14ab0698, 0x14ab0698, 0x14ab0698, 0x14ab0698, 0x14ab0698, 0x14ab0698, 0xa52ee, 0xa52ee, 0xa52ee, 0xa52ee, 0xa52ee, 0xa52ee, 0xa52ee, 0xa52ee
  .long 0xd730cc85, 0xd730cc85, 0xd730cc85, 0xd730cc85, 0xd730cc85, 0xd730cc85, 0xd730cc85, 0xd730cc85, 0xffeb9d80, 0xffeb9d80, 0xffeb9d80, 0xffeb9d80, 0xffeb9d80, 0xffeb9d80, 0xffeb9d80, 0xffeb9d80
  .long 0xc0a4a7b, 0x603a4, 0x1c5ef184, 0xe2bed, 0xc0a4a7b, 0x603a4, 0x1c5ef184, 0xe2bed, 0x2176b56a, 0x10b72c, 0x94e3a1bf, 0xffca7f34, 0x2176b56a, 0x10b72c, 0x94e3a1bf, 0xffca7f34
  .long 0x3f49fc00, 0x1f9d15, 0x853af5b3, 0xffc2acd3, 0x3f49fc00, 0x1f9d15, 0x853af5b3, 0xffc2acd3, 0x6308a964, 0x3177f4, 0x41dc9aa3, 0x20e612, 0x6308a964, 0x3177f4, 0x41dc9aa3, 0x20e612
  .long 0x2eadaf0e, 0x175102, 0x231839c8, 0x1187ba, 0xebe617b, 0x75d59, 0xa582b161, 0xffd2cca8, 0xeeb8e85d, 0xfff75e9d, 0x4b38a593, 0x2592ec, 0x52efbb5, 0x296d8, 0x9a24abf7, 0xffcd1f11
  .long 0x80b9fd7e, 0xffc06ce7, 0x3cb8f9c5, 0x1e54e6, 0x95705eed, 0xffcac581, 0x9e551609, 0xffcf36c0, 0x350a3423, 0x1a7e79, 0x9cb75a9d, 0xffce6816, 0x730ea2c, 0x3978f, 0x6389939e, 0x31b859
  .long 0x8157a6e7, 0x48eead19, 0xc9da1ef4, 0x91ab9fc5, 0x42fd12bf, 0xf7cca339, 0xcb3defe5, 0x9ed866dc, 0xffc0bba8, 0x246e39, 0xffe4f3d4, 0xffc8e39a, 0x21762a, 0xfffbe758, 0xffe5a590, 0xffcf7858
  .long 0x7278011b, 0x619e9ee4, 0x4623ce67, 0x50bc767c, 0x25e045c6, 0x264fefaf, 0x8abe928f, 0xff9ee5ba, 0x392db2, 0x30c31c, 0x230923, 0x285424, 0x12eb67, 0x13232e, 0xffc56df1, 0xffffcf7f
  .long 0x5b967ae8, 0xd69c8f77, 0x4552b42, 0x12bb9ac1, 0xfd45a76f, 0xd7f994b5, 0x4cc42470, 0xbc3b495a, 0x2dbfcb, 0xffeb5374, 0x22a0b, 0x95b76, 0xfffea32b, 0xffec01cb, 0x26587a, 0xffde261d
  .long 0xf1fc9742, 0x3e4a621c, 0xc549bee5, 0xc6931939, 0x7b6ae1c2, 0xe6fd2d7d, 0x95eff2d1, 0xbd703292, 0xfff9000c, 0x1f1d68, 0xffe2ac36, 0xffe350ba, 0x3da604, 0xfff381b7, 0xffcb053b, 0xffdec06b
  .long 0x9fe85ed8, 0x9fe85ed8, 0x9fe85ed8, 0x9fe85ed8, 0x9fe85ed8, 0x9fe85ed8, 0x9fe85ed8, 0x9fe85ed8, 0xffd00032, 0xffd00032, 0xffd00032, 0xffd00032, 0xffd00032, 0xffd00032, 0xffd00032, 0xffd00032
  .long 0x7301c58b, 0x7301c58b, 0x7301c58b, 0x7301c58b, 0x7301c58b, 0x7301c58b, 0x7301c58b, 0x7301c58b, 0x397283, 0x397283, 0x397283, 0x397283, 0x397283, 0x397283, 0x397283, 0x397283
  .long 0xe14ae4f7, 0xe14ae4f7, 0xe14ae4f7, 0xe14ae4f7, 0xe14ae4f7, 0xe14ae4f7, 0xe14ae4f7, 0xe14ae4f7, 0xfff0a949, 0xfff0a949, 0xfff0a949, 0xfff0a949, 0xfff0a949, 0xfff0a949, 0xfff0a949, 0xfff0a949
  .long 0x9d65922a, 0x9d65922a, 0x9d65922a, 0x9d65922a, 0x9d65922a, 0x9d65922a, 0x9d65922a, 0x9d65922a, 0xffcebf1c, 0xffcebf1c, 0xffcebf1c, 0xffcebf1c, 0xffcebf1c, 0xffcebf1c, 0xffcebf1c, 0xffcebf1c
  .long 0x345e0519, 0x345e0519, 0x345e0519, 0x345e0519, 0x345e0519, 0x345e0519, 0x345e0519, 0x345e0519, 0x1a2877, 0x1a2877, 0x1a2877, 0x1a2877, 0x1a2877, 0x1a2877, 0x1a2877, 0x1a2877
  .long 0x4af67b09, 0x4af67b09, 0x4af67b09, 0x4af67b09, 0x4af67b09, 0x4af67b09, 0x4af67b09, 0x4af67b09, 0x2571df, 0x2571df, 0x2571df, 0x2571df, 0x2571df, 0x2571df, 0x2571df, 0x2571df
  .long 0x2c9f0368, 0x2c9f0368, 0x2c9f0368, 0x2c9f0368, 0x2c9f0368, 0x2c9f0368, 0x2c9f0368, 0x2c9f0368, 0x1649ee, 0x1649ee, 0x1649ee, 0x1649ee, 0x1649ee, 0x1649ee, 0x1649ee, 0x1649ee
  .long 0x68524dc3, 0x341c1d, 0x35be552a, 0x1ad873, 0x68524dc3, 0x341c1d, 0x35be552a, 0x1ad873, 0xe706c1e2, 0xfff38680, 0x92cf30a7, 0xffc9753e, 0xe706c1e2, 0xfff38680, 0x92cf30a7, 0xffc9753e
  .long 0x72c29bc1, 0x3952f6, 0xc4ddc9e9, 0xffe27649, 0x72c29bc1, 0x3952f6, 0xc4ddc9e9, 0xffe27649, 0xcb8ceba4, 0xffe5cd04, 0x87560c74, 0xffc3ba1b, 0xcb8ceba4, 0xffe5cd04, 0x87560c74, 0xffc3ba1b
  .long 0xb135e417, 0xffd8a4cb, 0xb6f55be9, 0xffdb83cf, 0x369df510, 0x1b4827, 0xbb1fba78, 0xffdd9879, 0x6a5f5300, 0x35225e, 0xd849b2bc, 0xffec29d0, 0x80390942, 0xffc02c7d, 0xb7d858a6, 0xffdbf531
  .long 0xd7bf9436, 0xffebe4d2, 0x5cbdc6b8, 0x2e534c, 0x4b306182, 0x258ecb, 0x12f99640, 0x97a6c, 0x772e0a94, 0x3b8820, 0x5960475f, 0x2ca4f8, 0xda875821, 0xffed485b, 0x671317f8, 0x337caa
  .long 0xce6926ad, 0x11e87bfb, 0x404f9f67, 0xdbf74419, 0xb777da88, 0x1020e218, 0xc1df5a53, 0xac322731, 0xffe73ac6, 0x8f201, 0x201fc6, 0xffee0023, 0xffdbc4fe, 0x80e6d, 0xffe0f771, 0xffd6238d
  .long 0xd2e1c6cc, 0xf840ee5, 0x3ce9b5f4, 0xdbb693ee, 0x4c1a8008, 0xe9dbef28, 0xd5714ea9, 0xc7f5c1e1, 0xffe97687, 0x7c017, 0x1e6d3e, 0xffeddfd3, 0x2603bd, 0xfff4f0bc, 0xffeabdf9, 0xffe401e2
  .long 0xa353b9a8, 0xb02f2268, 0xf5a98275, 0x7eb99768, 0x50e3ac49, 0x16e5cb45, 0x5bf0a371, 0x851d8c59, 0xffd1b572, 0xffd8218b, 0xfffad60c, 0x3f4cf5, 0x2867ba, 0xb7009, 0x2decd4, 0xffc29e22
  .long 0x7998d342, 0x32df035b, 0x4e7a03e4, 0x3df38866, 0xcea655f8, 0x238b7e99, 0x34a3e28f, 0x9913d3c3, 0x3cbd37, 0x196926, 0x273333, 0x1ef206, 0xffe75956, 0x11c14e, 0x1a4b5d, 0xffcc96c7
  .long 0x9e3461dc, 0x9e3461dc, 0x9e3461dc, 0x9e3461dc, 0x9e3461dc, 0x9e3461dc, 0x9e3461dc, 0x9e3461dc, 0xffcf266a, 0xffcf266a, 0xffcf266a, 0xffcf266a, 0xffcf266a, 0xffcf266a, 0xffcf266a, 0xffcf266a
  .long 0x110765b7, 0x110765b7, 0x110765b7, 0x110765b7, 0x110765b7, 0x110765b7, 0x110765b7, 0x110765b7, 0x88192, 0x88192, 0x88192, 0x88192, 0x88192, 0x88192, 0x88192, 0x88192
  .long 0xdab23ad9, 0xdab23ad9, 0xdab23ad9, 0xdab23ad9, 0xdab23ad9, 0xdab23ad9, 0xdab23ad9, 0xdab23ad9, 0xffed5dc7, 0xffed5dc7, 0xffed5dc7, 0xffed5dc7, 0xffed5dc7, 0xffed5dc7, 0xffed5dc7, 0xffed5dc7
  .long 0xec5e8fcb, 0xec5e8fcb, 0xec5e8fcb, 0xec5e8fcb, 0xec5e8fcb, 0xec5e8fcb, 0xec5e8fcb, 0xec5e8fcb, 0xfff631bc, 0xfff631bc, 0xfff631bc, 0xfff631bc, 0xfff631bc, 0xfff631bc, 0xfff631bc, 0xfff631bc
  .long 0x927c0bde, 0x927c0bde, 0x927c0bde, 0x927c0bde, 0x927c0bde, 0x927c0bde, 0x927c0bde, 0x927c0bde, 0xffc94bb6, 0xffc94bb6, 0xffc94bb6, 0xffc94bb6, 0xffc94bb6, 0xffc94bb6, 0xffc94bb6, 0xffc94bb6
  .long 0x5602adff, 0x5602adff, 0x5602adff, 0x5602adff, 0x5602adff, 0x5602adff, 0x5602adff, 0x5602adff, 0x2af697, 0x2af697, 0x2af697, 0x2af697, 0x2af697, 0x2af697, 0x2af697, 0x2af697
  .long 0x45c31a3b, 0x45c31a3b, 0x45c31a3b, 0x45c31a3b, 0x45c31a3b, 0x45c31a3b, 0x45c31a3b, 0x45c31a3b, 0x22d8d5, 0x22d8d5, 0x22d8d5, 0x22d8d5, 0x22d8d5, 0x22d8d5, 0x22d8d5, 0x22d8d5
  .long 0xa77e9c58, 0xffd3ca5e, 0x6184a466, 0x30b622, 0xa77e9c58, 0xffd3ca5e, 0x6184a466, 0x30b622, 0x1102b08a, 0x87f38, 0x763a67ad, 0x3b0e6d, 0x1102b08a, 0x87f38, 0x763a67ad, 0x3b0e6d
  .long 0x591dfacc, 0x2c83da, 0x38a103d0, 0x1c496e, 0x591dfacc, 0x2c83da, 0x38a103d0, 0x1c496e, 0x6635e2ac, 0x330e2b, 0x38c510d3, 0x1c5b70, 0x6635e2ac, 0x330e2b, 0x38c510d3, 0x1c5b70
  .long 0x296f9b94, 0x14b2a0, 0x51f7893e, 0x28f186, 0xab3537f8, 0xffd5a535, 0xab1d800a, 0xffd5995c, 0x9612636d, 0xffcb166f, 0xec0b4cfb, 0xfff60825, 0x46a6b520, 0x234a86, 0xf1f9486e, 0xfff8fe65
  .long 0xaa7c1db, 0x5528c, 0x1ee3e6bc, 0xf6e17, 0xf5fc2f20, 0xfffaff58, 0xb815b7fe, 0xffdc13d9, 0x8b59d15e, 0xffc5bb7d, 0xbbac7fa9, 0xffdddeca, 0xc547b864, 0xffe2ab33, 0x354a4827, 0x1a9e7b
  .long 0x7a06dec4, 0x66bf5b09, 0xffa31ac7, 0x690640c, 0xd6225eeb, 0x10a8ea19, 0x5c43e240, 0xe8770bf2, 0x3cf42f, 0x3352d6, 0xffffd199, 0x34760, 0xffeb166b, 0x85260, 0x2e1669, 0xfff43e77
  .long 0x5edde2bb, 0x1a467168, 0xde4bb330, 0x68ca79cd, 0xf85c352, 0x448ba26, 0xef15d998, 0xd1bf2025, 0x2f6316, 0xd1ff0, 0xffef2a10, 0x345824, 0x7c0f1, 0x223d4, 0xfff78d0a, 0xffe8e558
  .long 0xbd40589c, 0xa3ead36d, 0x5f6c3e51, 0xcb8e47fb, 0x480acc23, 0x596223d6, 0xbd01c2f7, 0xf400fa57, 0xffdea884, 0xffd200ec, 0x2faa32, 0xffe5cdb2, 0x23fc65, 0x2ca5e6, 0xffde8941, 0xfffa01fd
  .long 0xf6be75b0, 0x3a0aaa36, 0x6bdeb0d4, 0xe81da198, 0x8696fcb2, 0x2036294a, 0x8cb8e921, 0xe9a81632, 0xfffb6063, 0x1cfe14, 0x35e1dd, 0xfff411cd, 0xffc35aab, 0x10170e, 0xffc66add, 0xfff4d6d6
  .p2align 6, 0
Ldsa_avx2_opening:
  .long 0x92e0bb09, 0x92e0bb09, 0x92e0bb09, 0x92e0bb09, 0x92e0bb09, 0x92e0bb09, 0x92e0bb09, 0x92e0bb09, 0xffc97e01, 0xffc97e01, 0xffc97e01, 0xffc97e01, 0xffc97e01, 0xffc97e01, 0xffc97e01, 0xffc97e01
  .long 0x73078efe, 0x73078efe, 0x73078efe, 0x73078efe, 0x73078efe, 0x73078efe, 0x73078efe, 0x73078efe, 0x397567, 0x397567, 0x397567, 0x397567, 0x397567, 0x397567, 0x397567, 0x397567
  .long 0x72e78afd, 0x72e78afd, 0x72e78afd, 0x72e78afd, 0x72e78afd, 0x72e78afd, 0x72e78afd, 0x72e78afd, 0x396569, 0x396569, 0x396569, 0x396569, 0x396569, 0x396569, 0x396569, 0x396569
  .p2align 6, 0
Ldsa_avx2_c25:
  .byte 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xa, 0xb, 0xe, 0xf, 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xa, 0xb, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx2_c26:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0x9, 0xa, 0xb, 0x80, 0xb, 0xc, 0xd, 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0x9, 0xa, 0xb, 0x80, 0xb, 0xc, 0xd
  .p2align 6, 0
Ldsa_avx2_c27:
  .long 0x6, 0x4, 0x6, 0x4, 0x2, 0x0, 0x2, 0x0
  .p2align 6, 0
Ldsa_avx2_c28:
  .long 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000, 0x20000
  .p2align 6, 0
Ldsa_avx2_c29:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0x9, 0xa, 0xb, 0x80, 0xb, 0xc, 0xd, 0x80, 0x2, 0x3, 0x4, 0x80, 0x4, 0x5, 0x6, 0x80, 0xb, 0xc, 0xd, 0x80, 0xd, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx2_c30:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0xa, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe, 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0xa, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe
  .p2align 6, 0
Ldsa_avx2_c31:
  .long 0x4, 0x0, 0x4, 0x0, 0x4, 0x0, 0x4, 0x0
  .p2align 6, 0
Ldsa_avx2_c32:
  .long 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000, 0x80000
  .p2align 6, 0
Ldsa_avx2_c33:
  .byte 0x80, 0x0, 0x1, 0x2, 0x80, 0x2, 0x3, 0x4, 0x80, 0xa, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe, 0x80, 0x1, 0x2, 0x3, 0x80, 0x3, 0x4, 0x5, 0x80, 0xb, 0xc, 0xd, 0x80, 0xd, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx2_c34:
  .byte 0x80, 0x80, 0x0, 0x1, 0x80, 0x80, 0x1, 0x2, 0x80, 0x80, 0x5, 0x6, 0x80, 0x80, 0x6, 0x7, 0x80, 0x80, 0x2, 0x3, 0x80, 0x80, 0x3, 0x4, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0x8, 0x9
  .p2align 6, 0
Ldsa_avx2_c35:
  .byte 0x80, 0x80, 0x6, 0x7, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0xb, 0xc, 0x80, 0x80, 0xc, 0xd, 0x80, 0x80, 0x8, 0x9, 0x80, 0x80, 0x9, 0xa, 0x80, 0x80, 0xd, 0xe, 0x80, 0x80, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx2_c36:
  .byte 0x80, 0x80, 0x0, 0x1, 0x80, 0x1, 0x2, 0x3, 0x80, 0x80, 0x3, 0x4, 0x80, 0x4, 0x5, 0x6, 0x80, 0x6, 0x7, 0x8, 0x80, 0x80, 0x8, 0x9, 0x80, 0x9, 0xa, 0xb, 0x80, 0x80, 0xb, 0xc
  .p2align 6, 0
Ldsa_avx2_c37:
  .long 0x3, 0x6, 0x1, 0x4, 0x7, 0x2, 0x5, 0x0
  .p2align 6, 0
Ldsa_avx2_c38:
  .byte 0x80, 0x80, 0x3, 0x4, 0x80, 0x4, 0x5, 0x6, 0x80, 0x80, 0x6, 0x7, 0x80, 0x7, 0x8, 0x9, 0x80, 0x9, 0xa, 0xb, 0x80, 0x80, 0xb, 0xc, 0x80, 0xc, 0xd, 0xe, 0x80, 0x80, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx2_c39:
  .short 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000
  .p2align 6, 0
Ldsa_avx2_c40:
  .short 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10, 0x1, 0x10
  .p2align 6, 0
Ldsa_avx2_c41:
  .long 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000, 0xffffe000
  .p2align 6, 0
Ldsa_avx2_c42:
  .long 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001, 0x3802001
  .p2align 6, 0
Ldsa_avx2_products:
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
Ldsa_avx2_backward:
  .long 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239
  .long 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e
  .long 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996
  .long 0xd88ab2fc, 0x9c768e6b, 0xcab5b7d9, 0x3ab8479c, 0x576edb08, 0xa25c39ca, 0x44538057, 0x74a62ea2, 0xffec4a48, 0xffce47b8, 0xffe56185, 0x1d54cd, 0x2bac80, 0xffd139d1, 0x222136, 0x3a4483
  .long 0x22bfafa, 0xe0306a5a, 0x47ea4802, 0xa03d0e0, 0x4418d3ad, 0x24d8b9e5, 0xe11c1944, 0xf5583e25, 0x115b8, 0xfff01c2f, 0x23ec27, 0x500a8, 0x2203e7, 0x1267c2, 0xfff091e9, 0xfffaad74
  .long 0x91d7069e, 0xe0056b9b, 0xe06b792, 0xb9594ae0, 0x4d7cfea, 0x93499940, 0x13f4b305, 0x69ed9c93, 0xffc8f948, 0xfff006b5, 0x7019b, 0xffdcb57a, 0x26b4d, 0xffc9b263, 0x9f7db, 0x34e991
  .long 0xf6388e37, 0x86c8b12, 0x54e27ff6, 0x54cac808, 0xc19f7a5b, 0x6bfa35b5, 0xae0876c2, 0xd690646c, 0xfffb1d80, 0x43538, 0x2a66a4, 0x2a5acb, 0xffe0d789, 0x35ef9c, 0xffd70e7a, 0xffeb4d60
  .long 0x2d557703, 0x53c0b586, 0xc73aef2d, 0x99ca1d54, 0xc73aef2d, 0x99ca1d54, 0xc73aef2d, 0x99ca1d54, 0x16a511, 0x29d5e3, 0xffe3a490, 0xffccf1d5, 0xffe3a490, 0xffccf1d5, 0xffe3a490, 0xffccf1d5
  .long 0x304e1b26, 0x3388d7cf, 0xc75efc30, 0xa6e20534, 0xc75efc30, 0xa6e20534, 0xc75efc30, 0xa6e20534, 0x182104, 0x19bdfb, 0xffe3b692, 0xffd37c26, 0xffe3b692, 0xffd37c26, 0xffe3b692, 0xffd37c26
  .long 0x528971b7, 0x75e2d9cb, 0x89c59853, 0xeefd4f76, 0x89c59853, 0xeefd4f76, 0x89c59853, 0xeefd4f76, 0x293a68, 0x3ae2b1, 0xffc4f193, 0xfff780c8, 0xffc4f193, 0xfff780c8, 0xffc4f193, 0xfff780c8
  .long 0x99efc4bd, 0xa7e7327d, 0x9e7b5b9a, 0x588163a8, 0x9e7b5b9a, 0x588163a8, 0x9e7b5b9a, 0x588163a8, 0xffcd04a4, 0xffd3fe9c, 0xffcf49de, 0x2c35a2, 0xffcf49de, 0x2c35a2, 0xffcf49de, 0x2c35a2
  .long 0xc4f77253, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xba3ce5c5, 0xffe2831a, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b, 0xffdd272b
  .long 0x857d5e, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0xa9fd5201, 0x42ae, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969, 0xffd50969
  .long 0x220097e2, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x6d83f422, 0x10fc0c, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a, 0x36b44a
  .long 0x34ca522b, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x13a17035, 0x1a5e90, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44, 0x9ce44
  .long 0x26ae213b, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x254dc527, 0x13523b, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239, 0x12a239
  .long 0x48a0f3ac, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0xeef89a49, 0x244766, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e, 0xfff77e6e
  .long 0x23f1c028, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x61cb9e24, 0x11f462, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996, 0x30d996
  .long 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7
  .long 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d
  .long 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce
  .long 0x82839fe, 0xdf0671de, 0x98ece808, 0x2578a7df, 0xa0e8c8f0, 0x6bb702e9, 0xa69fb8a1, 0x88d1f56c, 0x41318, 0xffef8758, 0xffcc8356, 0x12b7a5, 0xffd08047, 0x35ce0b, 0xffd35b08, 0xffc477e0
  .long 0xc0634551, 0x7e004315, 0xed0669c0, 0xb4cf9e7e, 0x47cd80d1, 0xca71c4dc, 0xa3423948, 0x28406bca, 0xffe03996, 0x3ef062, 0xfff68594, 0xffda7135, 0x23ddc7, 0xffe53f94, 0xffd1acb4, 0x141b2e
  .long 0x59871312, 0xbe219aea, 0x4827a75a, 0x7fc6f6be, 0x43e45e90, 0xfffea5a9, 0x27b64d44, 0x95a0ad00, 0x2cb859, 0xffdf1909, 0x240acf, 0x3fd383, 0x21e9b3, 0xffffff53, 0x13d630, 0xffcadda2
  .long 0x87a15d48, 0xeff7e81a, 0x44e04588, 0xc9620af0, 0x16f073ef, 0xe96621b6, 0x490aa417, 0x4eca1be9, 0xffc3dfba, 0xfff7fdf5, 0x226787, 0xffe4b7d9, 0xb755c, 0xfff4b5e4, 0x247c31, 0x275b35
  .long 0x8b8efca8, 0x5c30e380, 0x78a9f38c, 0x3473145c, 0x78a9f38c, 0x3473145c, 0x78a9f38c, 0x3473145c, 0xffc5d60c, 0x2e0cec, 0x3c45e5, 0x1a32fc, 0x3c45e5, 0x1a32fc, 0x3c45e5, 0x1a32fc
  .long 0x1741642b, 0x3e94dcba, 0x3b223617, 0x8d3d643f, 0x3b223617, 0x8d3d643f, 0x3b223617, 0x8d3d643f, 0xb9dca, 0x1f429c, 0x1d89b7, 0xffc6ad0a, 0x1d89b7, 0xffc6ad0a, 0x1d89b7, 0xffc6ad0a
  .long 0x5974be7d, 0x1d94e8ff, 0x6d30cf59, 0x18f93e1e, 0x6d30cf59, 0x18f93e1e, 0x6d30cf59, 0x18f93e1e, 0x2caf31, 0xec6c2, 0x368ac2, 0xc7980, 0x368ac2, 0xc7980, 0x368ac2, 0xc7980
  .long 0xd63236e1, 0x3d33e880, 0xca41aad6, 0x97adb23d, 0xca41aad6, 0x97adb23d, 0xca41aad6, 0x97adb23d, 0xffeb1e55, 0x1e924e, 0xffe5278d, 0xffcbe3e3, 0xffe5278d, 0xffcbe3e3, 0xffe5278d, 0xffcbe3e3
  .long 0x98641fd7, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xd360fc98, 0xffcc3f03, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612, 0xffe9b612
  .long 0xf72ac0c2, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xb50984f7, 0xfffb967b, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21, 0xffda8e21
  .long 0xe775e7ab, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xcba1fae7, 0xfff3be05, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789, 0xffe5d789
  .long 0xd640b481, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0x629a6dd6, 0xffeb2592, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4, 0x3140e4
  .long 0x9581ff5, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x1eb51b09, 0x4aae5, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7, 0xf56b7
  .long 0x74a0b344, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x8cfe3a75, 0x3a41c6, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d, 0xffc68d7d
  .long 0x281ac461, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x6017a128, 0x14085f, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce, 0x2fffce
  .long 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c
  .long 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250
  .long 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e
  .long 0x622bb228, 0xd3d6ca0b, 0x9c766c62, 0xf8cf15d4, 0x62c76714, 0xdd0bab31, 0x6348a563, 0xcaf5cbdd, 0x310994, 0xffe9f0ea, 0xffce47a7, 0xfffc6871, 0x31575b, 0xffee8a34, 0x3197ea, 0xffe58187
  .long 0xf727f60f, 0x1325873c, 0x61aae9f7, 0x6a8fa113, 0x3b00b3b7, 0x8214801c, 0xc347063b, 0x7f460282, 0xfffb9516, 0x9905f, 0x30c940, 0x353a7f, 0x1d78fa, 0xffc119fd, 0xffe1ab1a, 0x3f9319
  .long 0x94baad8, 0x4b70d39e, 0x65db5409, 0xfad1044b, 0x6d0c8e49, 0xa35aa763, 0xb4c75a6d, 0x114717a3, 0x4a4ac, 0x25aefc, 0x32e0ef, 0xfffd6928, 0x3678a6, 0xffd1b8e8, 0xffda6d14, 0x8a163
  .long 0x9ead0e06, 0x851e0a78, 0x5a7d4e9f, 0xf1419e85, 0x37be6329, 0xf197c40e, 0xdce7c638, 0xd15250f2, 0xffcf62b1, 0xffc29e61, 0x2d3358, 0xfff8a2a7, 0x1bd83a, 0xfff8cdaf, 0xffee7846, 0xffe8aefe
  .long 0x5d107964, 0x9bb840d9, 0xbe23655d, 0x9cf7569c, 0xbe23655d, 0x9cf7569c, 0xbe23655d, 0x9cf7569c, 0x2e7c9b, 0xffcde8a9, 0xffdf19ee, 0xffce880c, 0xffdf19ee, 0xffce880c, 0xffdf19ee, 0xffce880c
  .long 0x4d092db1, 0xff93dcf8, 0x7ac50a4d, 0xc0b60400, 0x7ac50a4d, 0xc0b60400, 0x7ac50a4d, 0xc0b60400, 0x267af6, 0xffffc9fc, 0x3d532d, 0xffe062eb, 0x3d532d, 0xffe062eb, 0x3d532d, 0xffe062eb
  .long 0x41579964, 0x9592cf89, 0x6b1c5e41, 0xde894a96, 0x6b1c5e41, 0xde894a96, 0x6b1c5e41, 0xde894a96, 0x20a3a2, 0xffcad6b5, 0x3580cc, 0xffef48d4, 0x3580cc, 0xffef48d4, 0x3580cc, 0xffef48d4
  .long 0x7c5cfa46, 0x8575f272, 0xe3a10e7c, 0xf3f5b585, 0xe3a10e7c, 0xf3f5b585, 0xe3a10e7c, 0xf3f5b585, 0x3e1ef2, 0xffc2ca4a, 0xfff1d413, 0xfff9fc5c, 0xfff1d413, 0xfff9fc5c, 0xfff1d413, 0xfff9fc5c
  .long 0x7b406924, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x28cf337b, 0x3d90cd, 0x146280, 0x146280, 0x146280, 0x146280, 0x146280, 0x146280, 0x146280
  .long 0x67aff92f, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0xeb54f968, 0x33cb07, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12, 0xfff5ad12
  .long 0xa022334d, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xd42eaa0, 0xffd01d15, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd, 0x69fcd
  .long 0x9010c912, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0x6ba99d90, 0xffc81662, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a, 0x35c75a
  .long 0x7f3fe6fb, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0xbeeff47f, 0x3f900c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c, 0xffdf801c
  .long 0xad0af964, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xae1024ad, 0xffd68fdb, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250, 0xffd71250
  .long 0x1817c3c1, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0x58172118, 0xc08df, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e, 0x2c008e
  .long 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b
  .long 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53
  .long 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6
  .long 0xc9fc1f74, 0xae6072c0, 0x80fb2fca, 0x5b2592ae, 0xe06ef9fe, 0x8061735c, 0x21e490e0, 0xaa1f5280, 0xffe504d0, 0xffd73a6d, 0xffc08d78, 0x2d8765, 0xfff03b6f, 0xffc040ad, 0x10ee0c, 0xffd51a65
  .long 0xf61e8db7, 0x71c4c24d, 0x748f7cf6, 0xc20bd772, 0x727cbe4b, 0x75266ab0, 0xc4cff072, 0xb35b6f75, 0xfffb1083, 0x38d429, 0x3a392d, 0xffe10daa, 0x393010, 0x3a8491, 0xffe26f5e, 0xffd9b74c
  .long 0xbb306ca5, 0xed95d199, 0x85f2fbb, 0x6272c9ee, 0xc6bd83d3, 0x5d2c5e5d, 0x5f5a15c7, 0x8035765d, 0xffdda0d0, 0xfff6cd36, 0x42e8c, 0x312d17, 0xffe365ea, 0x2e8a8a, 0x2fa120, 0xffc02ab4
  .long 0x195ce707, 0x812eb2aa, 0x8a54b819, 0xd8f8cc81, 0xcf705877, 0xe5781039, 0x5081c1cf, 0xa220a6e5, 0xcab48, 0xffc0a733, 0xffc53911, 0xffec8147, 0xffe7be3e, 0xfff2bf59, 0x2836d1, 0xffd11c0f
  .long 0xae8864bc, 0xd44d83b8, 0xdc919eaf, 0x8ed3c7d4, 0xdc919eaf, 0x8ed3c7d4, 0xdc919eaf, 0x8ed3c7d4, 0xffd74e61, 0xffea2c38, 0xffee4d3d, 0xffc77809, 0xffee4d3d, 0xffc77809, 0xffee4d3d, 0xffc77809
  .long 0x2c6dbb16, 0x332c2aa, 0xbfceb02c, 0x5f070503, 0xbfceb02c, 0x5f070503, 0xbfceb02c, 0x5f070503, 0x163150, 0x198fb, 0xffdfef5e, 0x2f77a2, 0xffdfef5e, 0x2f77a2, 0xffdfef5e, 0x2f77a2
  .long 0xc4942781, 0xcca1fee6, 0x6d8e7ec5, 0xac4894cd, 0x6d8e7ec5, 0xac4894cd, 0x6d8e7ec5, 0xac4894cd, 0xffe25181, 0xffe6576b, 0x36b98e, 0xffd62ec1, 0x36b98e, 0xffd62ec1, 0x36b98e, 0xffd62ec1
  .long 0x1ffd1305, 0x66ad5688, 0x9ec57620, 0x91f62a67, 0x9ec57620, 0x91f62a67, 0x9ec57620, 0x91f62a67, 0xffa8a, 0x3349d6, 0xffcf6ee2, 0xffc908d6, 0xffcf6ee2, 0xffc908d6, 0xffcf6ee2, 0xffc908d6
  .long 0x8792758e, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0x3327b788, 0xffc3d848, 0x198d77, 0x198d77, 0x198d77, 0x198d77, 0x198d77, 0x198d77, 0x198d77
  .long 0xa420fcf7, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xaea405a4, 0xffd21bfa, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e, 0xffd75c2e
  .long 0x6fe0b74e, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x7c1da070, 0x37e260, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d, 0x3dff4d
  .long 0x57acbe80, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x66f49658, 0x2bcb6a, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d, 0x336d6d
  .long 0x2ab81bb1, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x93c9492b, 0x1556b7, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b, 0xffc9f22b
  .long 0x2ac835b8, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x12613e2b, 0x155ec2, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53, 0x92e53
  .long 0x43f8c1a8, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x61cc1e44, 0x21f3e2, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6, 0x30d9d6
  .p2align 6, 0
Ldsa_avx2_c43:
  .long 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090, 0x47ee0090
  .p2align 6, 0
Ldsa_avx2_closing:
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x30fd9f0, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x1878b, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x24fb1e8, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x1278f, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0xf6ff35df, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x7b60bc, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x801c06, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x3ffe, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0x8d187503, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97, 0xffc69a97
  .long 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0x8cf87102, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99, 0xffc68a99
  .long 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x6d1f44f6, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff, 0x3681ff
  .long 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x200, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .p2align 6, 0
Ldsa_avx2_c44:
  .long 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff, 0xfff
  .p2align 6, 0
Ldsa_avx2_c45:
  .long 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000, 0x1000
  .p2align 6, 0
Ldsa_avx2_c46:
  .long 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff, 0x1fff
  .p2align 6, 0
Ldsa_avx2_c47:
  .long 0x0, 0x4, 0x1, 0x5, 0x2, 0x6, 0x3, 0x7
  .p2align 6, 0
Ldsa_avx2_c48:
  .short 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400, 0x1, 0x400
  .p2align 6, 0
Ldsa_avx2_c49:
  .long 0xc, 0x0, 0xc, 0x0, 0xc, 0x0, 0xc, 0x0
  .p2align 6, 0
Ldsa_avx2_c50:
  .byte 0x1, 0x2, 0x3, 0x4, 0x5, 0x9, 0xa, 0xb, 0xc, 0xd, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x1, 0x2, 0x3, 0x4, 0x5, 0x9, 0xa, 0xb, 0xc, 0xd, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c51:
  .short 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000, 0x1, 0x2000
  .p2align 6, 0
Ldsa_avx2_c52:
  .long 0x6, 0x0, 0x6, 0x0, 0x6, 0x0, 0x6, 0x0
  .p2align 6, 0
Ldsa_avx2_c53:
  .quad 0x6, 0x2, 0x6, 0x2
  .p2align 6, 0
Ldsa_avx2_c54:
  .byte 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c55:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c56:
  .long 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100, 0x7be100
  .p2align 6, 0
Ldsa_avx2_c57:
  .short 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021, 0x8021
  .p2align 6, 0
Ldsa_avx2_c58:
  .short 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00, 0xfe00
  .p2align 6, 0
Ldsa_avx2_c59:
  .short 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00, 0x1e00
  .p2align 6, 0
Ldsa_avx2_c60:
  .long 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff, 0x3ff
  .p2align 6, 0
Ldsa_avx2_c61:
  .long 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000, 0x3ff0000
  .p2align 6, 0
Ldsa_avx2_c62:
  .byte 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf, 0xf
  .p2align 6, 0
Ldsa_avx2_c63:
  .byte 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf, 0x0, 0x2, 0x4, 0x6, 0x1, 0x3, 0x5, 0x7, 0x8, 0xa, 0xc, 0xe, 0x9, 0xb, 0xd, 0xf
  .p2align 6, 0
Ldsa_avx2_c64:
  .byte 0x0, 0x8, 0x1, 0x9, 0x2, 0xa, 0x3, 0xb, 0x4, 0xc, 0x5, 0xd, 0x6, 0xe, 0x7, 0xf, 0x0, 0x8, 0x1, 0x9, 0x2, 0xa, 0x3, 0xb, 0x4, 0xc, 0x5, 0xd, 0x6, 0xe, 0x7, 0xf
  .p2align 6, 0
Ldsa_avx2_c65:
  .byte 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f
  .p2align 6, 0
Ldsa_avx2_c66:
  .byte 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x2, 0x2, 0x2, 0x2, 0x3, 0x3, 0x3, 0x3, 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x2, 0x2, 0x2, 0x2, 0x3, 0x3, 0x3, 0x3
  .p2align 6, 0
Ldsa_avx2_c67:
  .byte 0x1, 0x2, 0x10, 0x20, 0x1, 0x2, 0x10, 0x20, 0x1, 0x2, 0x10, 0x20, 0x1, 0x2, 0x10, 0x20, 0x4, 0x8, 0x40, 0x80, 0x4, 0x8, 0x40, 0x80, 0x4, 0x8, 0x40, 0x80, 0x4, 0x8, 0x40, 0x80
  .p2align 6, 0
Ldsa_avx2_c68:
  .long 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00, 0x7e6c00
  .p2align 6, 0
Ldsa_avx2_c69:
  .short 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d, 0xb02d
  .p2align 6, 0
Ldsa_avx2_c70:
  .short 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0, 0xffc0
  .p2align 6, 0
Ldsa_avx2_c71:
  .short 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0, 0xac0
  .p2align 6, 0
Ldsa_avx2_c72:
  .long 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0, 0xba0
  .p2align 6, 0
Ldsa_avx2_c73:
  .long 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000, 0xba00000
  .p2align 6, 0
Ldsa_avx2_c74:
  .byte 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b, 0x2b
  .p2align 6, 0
Ldsa_avx2_c75:
  .byte 0x0, 0x2, 0x8, 0xa, 0x4, 0x6, 0xc, 0xe, 0x1, 0x3, 0x9, 0xb, 0x5, 0x7, 0xd, 0xf, 0x0, 0x2, 0x8, 0xa, 0x4, 0x6, 0xc, 0xe, 0x1, 0x3, 0x9, 0xb, 0x5, 0x7, 0xd, 0xf
  .p2align 6, 0
Ldsa_avx2_c76:
  .byte 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40, 0x1, 0x40
  .p2align 6, 0
Ldsa_avx2_c77:
  .byte 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57, 0x57
  .p2align 6, 0
Ldsa_avx2_c78:
  .byte 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c, 0x2c
  .p2align 6, 0
Ldsa_avx2_c79:
  .byte 0x0, 0x1, 0x8, 0x9, 0x2, 0x3, 0xa, 0xb, 0x4, 0x5, 0xc, 0xd, 0x6, 0x7, 0xe, 0xf, 0x0, 0x1, 0x8, 0x9, 0x2, 0x3, 0xa, 0xb, 0x4, 0x5, 0xc, 0xd, 0x6, 0x7, 0xe, 0xf
  .p2align 6, 0
Ldsa_avx2_c80:
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1
  .byte 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x1, 0x4, 0x5, 0x2, 0x3, 0x6, 0x7, 0x8, 0x9, 0xc, 0xd, 0xa, 0xb, 0xe, 0xf, 0x10, 0x11, 0x14, 0x15, 0x12, 0x13, 0x16, 0x17, 0x18, 0x19, 0x1c, 0x1d, 0x1a, 0x1b, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx2_c81:
  .long 0x80000000, 0x80000000, 0x80000000, 0x80000000, 0x80000000, 0x80000000, 0x80000000, 0x80000000
  .p2align 6, 0
Ldsa_avx2_c82:
  .long 0x8002e762, 0x8002e762, 0x8002e762, 0x8002e762, 0x8002e762, 0x8002e762, 0x8002e762, 0x8002e762
  .p2align 6, 0
Ldsa_avx2_c83:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e, 0x9e
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx2_c84:
  .byte 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x4, 0x5, 0x6, 0x7, 0x8, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x4, 0x5, 0x6, 0x7, 0x8, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c85:
  .quad 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000, 0x3ffffffffc000
  .p2align 6, 0
Ldsa_avx2_c86:
  .long 0xe, 0x0, 0xe, 0x0, 0xe, 0x0, 0xe, 0x0
  .p2align 6, 0
Ldsa_avx2_c87:
  .long 0x7fd8bfff, 0x8003ff62, 0x7fd8bfff, 0x8003ff62, 0x7fd8bfff, 0x8003ff62, 0x7fd8bfff, 0x8003ff62
  .p2align 6, 0
Ldsa_avx2_c88:
  .long 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f, 0x13c000, 0x4f
  .p2align 6, 0
Ldsa_avx2_c89:
  .quad 0xe, 0xa, 0xe, 0xa
  .p2align 6, 0
Ldsa_avx2_c90:
  .byte 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c91:
  .byte 0x0, 0x1, 0x2, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x9, 0xa, 0xb, 0xc, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c92:
  .byte 0x80, 0x7, 0x8, 0x9, 0xa, 0xb, 0x80, 0x80, 0x80, 0xb, 0xc, 0xd, 0xe, 0xf, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x4, 0x5, 0x6, 0x7, 0x8, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c93:
  .long 0x173ff, 0x173ff, 0x173ff, 0x173ff, 0x173ff, 0x173ff, 0x173ff, 0x173ff
  .p2align 6, 0
Ldsa_avx2_c94:
  .byte 0x0, 0x80, 0x80, 0x80, 0x0, 0x1, 0x80, 0x80, 0x1, 0x2, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80, 0x3, 0x4, 0x80, 0x80, 0x4, 0x5, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c95:
  .long 0x3f, 0xfc0, 0x3f0, 0xfc, 0x3f, 0xfc0, 0x3f0, 0xfc
  .p2align 6, 0
Ldsa_avx2_c96:
  .long 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0, 0x0
  .p2align 6, 0
Ldsa_avx2_c97:
  .long 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1, 0xffffffb1
  .p2align 6, 0
Ldsa_avx2_c98:
  .long 0x2e7b0, 0x2e7b0, 0x2e7b0, 0x2e7b0, 0x2e7b0, 0x2e7b0, 0x2e7b0, 0x2e7b0
  .p2align 6, 0
Ldsa_avx2_c99:
  .byte 0x6, 0x80, 0x80, 0x80, 0x6, 0x7, 0x80, 0x80, 0x7, 0x8, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0x9, 0xa, 0x80, 0x80, 0xa, 0xb, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c100:
  .byte 0xa, 0x80, 0x80, 0x80, 0xa, 0xb, 0x80, 0x80, 0xb, 0xc, 0x80, 0x80, 0xc, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xd, 0xe, 0x80, 0x80, 0xe, 0xf, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c101:
  .long 0x8007fc76, 0x8007fc76, 0x8007fc76, 0x8007fc76, 0x8007fc76, 0x8007fc76, 0x8007fc76, 0x8007fc76
  .p2align 6, 0
Ldsa_avx2_c102:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca, 0xca
  .byte 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0xc1, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx2_c103:
  .byte 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x5, 0x6, 0x7, 0x8, 0x9, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x5, 0x6, 0x7, 0x8, 0x9, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c104:
  .long 0x7fe76fff, 0x800ffe76, 0x7fe76fff, 0x800ffe76, 0x7fe76fff, 0x800ffe76, 0x7fe76fff, 0x800ffe76
  .p2align 6, 0
Ldsa_avx2_c105:
  .long 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5, 0xc5000, 0xc5
  .p2align 6, 0
Ldsa_avx2_c106:
  .byte 0x80, 0x6, 0x7, 0x8, 0x9, 0xa, 0x80, 0x80, 0x80, 0xb, 0xc, 0xd, 0xe, 0xf, 0x80, 0x80, 0x80, 0x0, 0x1, 0x2, 0x3, 0x4, 0x80, 0x80, 0x80, 0x5, 0x6, 0x7, 0x8, 0x9, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c107:
  .byte 0x0, 0x80, 0x80, 0x80, 0x0, 0x80, 0x80, 0x80, 0x1, 0x80, 0x80, 0x80, 0x1, 0x80, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x2, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80, 0x3, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c108:
  .long 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0, 0xf, 0xf0
  .p2align 6, 0
Ldsa_avx2_c109:
  .long 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b, 0xffffff3b
  .p2align 6, 0
Ldsa_avx2_c110:
  .long 0x7fd3a, 0x7fd3a, 0x7fd3a, 0x7fd3a, 0x7fd3a, 0x7fd3a, 0x7fd3a, 0x7fd3a
  .p2align 6, 0
Ldsa_avx2_c111:
  .byte 0x4, 0x80, 0x80, 0x80, 0x4, 0x80, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80, 0x5, 0x80, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x6, 0x80, 0x80, 0x80, 0x7, 0x80, 0x80, 0x80, 0x7, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c112:
  .byte 0x8, 0x80, 0x80, 0x80, 0x8, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0x9, 0x80, 0x80, 0x80, 0xa, 0x80, 0x80, 0x80, 0xa, 0x80, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80, 0xb, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c113:
  .byte 0xc, 0x80, 0x80, 0x80, 0xc, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xd, 0x80, 0x80, 0x80, 0xe, 0x80, 0x80, 0x80, 0xe, 0x80, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80, 0xf, 0x80, 0x80, 0x80
  .p2align 6, 0
Ldsa_avx2_c114:
  .long 0x8007fd0e, 0x8007fd0e, 0x8007fd0e, 0x8007fd0e, 0x8007fd0e, 0x8007fd0e, 0x8007fd0e, 0x8007fd0e
  .p2align 6, 0
Ldsa_avx2_c115:
  .byte 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2, 0xf2
  .byte 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x1, 0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xa, 0xb, 0xc, 0xd, 0xe, 0xf, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f
  .p2align 6, 0
Ldsa_avx2_c116:
  .long 0x7ff0efff, 0x800fff0e, 0x7ff0efff, 0x800fff0e, 0x7ff0efff, 0x800fff0e, 0x7ff0efff, 0x800fff0e
  .p2align 6, 0
Ldsa_avx2_c117:
  .long 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79, 0x79000, 0x79
  .p2align 6, 0
Ldsa_avx2_c118:
  .long 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87, 0xffffff87
  .p2align 6, 0
Ldsa_avx2_c119:
  .long 0x7fd86, 0x7fd86, 0x7fd86, 0x7fd86, 0x7fd86, 0x7fd86, 0x7fd86, 0x7fd86
FASTP_TEXT
